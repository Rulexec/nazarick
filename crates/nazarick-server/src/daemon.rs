//! The start of the daemon `nazarick-ctl serve`: the log, the database, the admin token and the
//! REST server on the local host.
//!
//! The daemon listens on `127.0.0.1` only. It writes the admin token after the bind: a second
//! `nazarick-ctl serve` gives [`DaemonError::AlreadyRunning`] and does not touch the token of the
//! daemon that runs.
//!
//! A restart of the daemon closes no port: the route `restart` starts a new process on the two
//! listeners of this one ([`crate::handover`]). The old process stops its servers, closes its
//! store, then gives the listeners to the new process with `go`. The new process starts with
//! [`run_taken_over`].
//!
//! A daemon that starts from a config file can read the file again while it runs
//! ([`crate::reload`]): the command `nazarick-ctl reload`. The new process of a restart gets
//! the path of the same file, thus it can reload its config too.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Extension;
use nazarick_app::api::DirectApi;
use nazarick_app::clock::Clock;
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::Config;
use nazarick_core::error::Error;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::auth::AdminToken;
use crate::handover::Handover;
#[cfg(unix)]
use crate::handover::{HandoverFds, Message, read_message, take_handover_fds, write_message};
use crate::reload::ConfigReload;
use crate::router_with_reload;
use crate::web::web_router;

/// The address of the daemon: the local host, and no other address.
const HOST: Ipv4Addr = Ipv4Addr::LOCALHOST;

/// The name of the file of the admin token, in the data directory.
const TOKEN_FILE: &str = "admin.token";

/// The name of the human identity of the daemon: the environment variable `USER`, without white
/// space at the ends. The name is `human` when the variable is empty or absent.
pub fn human_name() -> String {
    human_name_from(std::env::var("USER").ok().as_deref())
}

/// The body of [`human_name`] for the value of the environment variable.
fn human_name_from(value: Option<&str>) -> String {
    match value.map(str::trim) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => "human".to_string(),
    }
}

/// The function that sets the level of the log: the closure that the handle of reload
/// of `tracing` makes for a writer of the log.
type SetLevel = Arc<dyn Fn(&str) -> std::result::Result<(), String> + Send + Sync>;

/// The handle that changes the level of the log while the daemon runs: the command
/// `nazarick-ctl reload` gives the new value of `log.level`.
///
/// The struct holds a closure. The type of the handle of reload of `tracing` depends on the
/// writer of the log, and the two writers of [`init_logging`] have two types.
#[derive(Clone)]
pub struct LogLevelHandle(SetLevel);

impl LogLevelHandle {
    /// Sets the level of the log to `level`: `trace`, `debug`, `info`, `warn` or `error`.
    pub fn set(&self, level: &str) -> std::result::Result<(), String> {
        (self.0)(level)
    }
}

/// Installs the log of the daemon as the global subscriber of `tracing`. The level is
/// `log.level`. The writer is stderr and, when `log.file` is true, the file
/// `<data dir>/nazarick.log` too. The result is the handle that changes the level while the
/// daemon runs.
///
/// A second call in one process changes nothing and gives `Ok(None)`: a global subscriber is
/// already in place, thus the caller gets no handle.
pub fn init_logging(
    config: &Config,
) -> std::result::Result<Option<LogLevelHandle>, Box<dyn std::error::Error + Send + Sync>> {
    use tracing_subscriber::fmt::writer::MakeWriterExt;
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::reload::Handle;
    use tracing_subscriber::util::SubscriberInitExt as _;
    use tracing_subscriber::util::TryInitError;

    type Filter = tracing_subscriber::reload::Layer<
        tracing_subscriber::EnvFilter,
        tracing_subscriber::Registry,
    >;
    type FilterHandle = Handle<tracing_subscriber::EnvFilter, tracing_subscriber::Registry>;

    // The layer of the filter is below the layer of the format: it is the subscriber that
    // `tracing_subscriber::fmt()` builds with `with_env_filter`.
    let (filter, handle): (Filter, FilterHandle) = tracing_subscriber::reload::Layer::new(
        tracing_subscriber::EnvFilter::new(&config.log.level),
    );
    let set: SetLevel = Arc::new(move |level| {
        handle
            .modify(|filter| *filter = tracing_subscriber::EnvFilter::new(level))
            .map_err(|error| error.to_string())
    });
    let handle = LogLevelHandle(set);
    let stderr = std::io::stderr;
    let result: std::result::Result<(), TryInitError> = if config.log.file {
        let dir = config.data_dir();
        std::fs::create_dir_all(dir)?;
        // The subscriber owns the appender, and the subscriber lives for the process.
        let file = tracing_appender::rolling::never(dir, "nazarick.log");
        let format = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(stderr.and(file));
        tracing_subscriber::registry()
            .with(filter)
            .with(format)
            .try_init()
    } else {
        let format = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(stderr);
        tracing_subscriber::registry()
            .with(filter)
            .with(format)
            .try_init()
    };
    match result {
        Ok(()) => Ok(Some(handle)),
        // `try_init` gives an error when a global subscriber is already in place in this
        // process. The caller gets no handle.
        Err(_) => Ok(None),
    }
}

/// The error of the daemon `nazarick-ctl serve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonError {
    /// Another `nazarick-ctl serve` listens on the port.
    AlreadyRunning(u16),
    /// The daemon could not start, or stopped with an error.
    Start(nazarick_core::error::Error),
    /// A restart of the daemon failed after this process closed its store. The text is the
    /// cause. This process must stop: it has no store open.
    Restart(String),
}

impl std::fmt::Display for DaemonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DaemonError::AlreadyRunning(port) => {
                write!(f, "nazarick-ctl serve already runs on {HOST}:{port}")
            }
            DaemonError::Start(error) => error.fmt(f),
            DaemonError::Restart(text) => {
                write!(
                    f,
                    "nazarick-ctl serve: the restart of the daemon failed: {text}"
                )
            }
        }
    }
}

impl std::error::Error for DaemonError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DaemonError::AlreadyRunning(_) => None,
            DaemonError::Start(error) => Some(error),
            DaemonError::Restart(_) => None,
        }
    }
}

/// The limit of the drain at a restart: the wait for the requests in progress when the daemon
/// stops for a handover of its listeners. On the limit, the daemon ends the connections that
/// are still open.
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(10);

/// The cause of the stop of the servers of the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// Ctrl-C or SIGTERM.
    Signal,
    /// The route `restart` asked for a handover of the two listeners.
    Restart,
}

/// Runs the daemon until Ctrl-C or SIGTERM: [`run_daemon_with_shutdown`] with
/// [`shutdown_signals`].
pub async fn run_daemon(
    config: Config,
    clock: Arc<dyn Clock>,
) -> std::result::Result<(), DaemonError> {
    run_daemon_with_shutdown(config, clock, shutdown_signals()).await
}

/// Runs the daemon until the future `shutdown` ends: the REST server on
/// `127.0.0.1:<server.port>` and the web port on `127.0.0.1:<server.web_port>` (the JSON routes
/// `/api/...` and the files of the frontend of `server.web_dir`).
///
/// The daemon binds the two ports before it opens the store and writes the admin token. Thus a
/// second `nazarick-ctl serve` gives [`DaemonError::AlreadyRunning`], runs no migration, and
/// keeps the token of the daemon that runs.
///
/// The daemon has no config file: the route `/v1/admin/reload` gives `not_found` for the
/// operation. [`run_daemon_with_path`] starts a daemon that can reload its config.
pub async fn run_daemon_with_shutdown(
    config: Config,
    clock: Arc<dyn Clock>,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::result::Result<(), DaemonError> {
    run_daemon_with_path(None, config, clock, None, shutdown).await
}

/// Does what [`run_daemon_with_shutdown`] does, with two values of a daemon that started
/// from a config file:
///
/// - `config_path` is the path of the config file that `config` comes from. The daemon keeps
///   it: the route `/v1/admin/reload` reads the file again ([`crate::reload::ConfigReload`]).
///   `None` when the daemon has no file.
/// - `log_level` is the handle of [`init_logging`]. The reload gives it the new value of
///   `log.level`. `None` when the daemon has no handle.
pub async fn run_daemon_with_path(
    config_path: Option<PathBuf>,
    config: Config,
    clock: Arc<dyn Clock>,
    log_level: Option<LogLevelHandle>,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::result::Result<(), DaemonError> {
    // The daemon binds the two ports before it opens the store: a process that cannot listen
    // runs no migration.
    let listener = bind(config.server.port).await?;
    let web_listener = bind(config.server.web_port).await?;
    let real_port = local_port(listener.local_addr())?;

    let app = Arc::new(open_store(config.clone(), clock)?);
    let admin = AdminToken::generate().map_err(DaemonError::Start)?;
    admin
        .write_file(&config.data_dir().join(TOKEN_FILE))
        .map_err(DaemonError::Start)?;
    tracing::info!("nazarick-ctl serve listens on http://{HOST}:{real_port}");
    tracing::info!(
        "The web page of nazarick-ctl serve is on http://{HOST}:{}",
        config.server.web_port
    );

    // The reload holds a copy of the use cases. It lives in the state of the router of the
    // API, and the router leaves with `run_servers`: the daemon can close its store after that.
    let reload = config_path.clone().map(|path| {
        Arc::new(ConfigReload::new(
            app.clone(),
            path,
            config.clone(),
            log_level,
        ))
    });

    serve(
        Servers {
            config,
            app,
            listener,
            web_listener,
            admin,
            reload,
            handover: Handover::new(config_path),
        },
        shutdown,
        None,
    )
    .await
}

/// The parts of a daemon that has its two listeners and its store. [`serve`] runs the servers
/// on them.
struct Servers {
    config: Config,
    app: Arc<UseCases>,
    listener: TcpListener,
    web_listener: TcpListener,
    admin: AdminToken,
    /// The reload of the config. `None` when the daemon has no config file.
    reload: Option<Arc<ConfigReload>>,
    /// The handover of a restart. It keeps the state of the last restart and the path of the
    /// config file, for the new process.
    handover: Arc<Handover>,
}

/// Opens the store of the config: `<data dir>/nazarick.db`, with its migrations.
fn open_store(config: Config, clock: Arc<dyn Clock>) -> std::result::Result<UseCases, DaemonError> {
    let db_path = config.data_dir().join("nazarick.db");
    let existed = db_path.exists();
    let app =
        UseCases::open_configured(config, clock, &human_name()).map_err(DaemonError::Start)?;
    if existed {
        tracing::info!(path = %db_path.display(), "nazarick-ctl serve opens the database");
    } else {
        tracing::info!(path = %db_path.display(), "nazarick-ctl serve created a new empty database");
    }
    Ok(app)
}

/// Runs the daemon on two listeners that exist: the API and the web page. The daemon stops at
/// the end of the future `shutdown`, or at a restart.
///
/// At a restart, the function ends the requests in progress, then closes the store and gives
/// the two listeners to the new process ([`Handover::go`]). At a signal, the function waits
/// for each request in progress, as before.
///
/// `built` gets a message when the 2 servers are ready to accept connections. The new process
/// of a restart writes `ready` to the old process then.
async fn serve(
    parts: Servers,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    built: Option<oneshot::Sender<()>>,
) -> std::result::Result<(), DaemonError> {
    let Servers {
        config,
        app,
        listener,
        web_listener,
        admin,
        reload,
        handover,
    } = parts;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd as _;

        handover.set_listeners(listener.as_raw_fd(), web_listener.as_raw_fd());
    }
    #[cfg(not(unix))]
    handover.set_listeners();
    let api = router_with_reload(Arc::new(DirectApi::new(app.clone())), admin.clone(), reload)
        .layer(Extension(handover.clone()));
    let web = web_router(app.clone(), config.web_dir());
    let outcome = run_servers(
        api,
        web,
        listener,
        web_listener,
        shutdown,
        handover.clone(),
        built,
    )
    .await;
    // The routers left with `run_servers`: no handler holds the use cases now. The reload of
    // the config was in the state of a router, thus it is gone too.
    drop(app);
    tracing::info!("nazarick-ctl serve closes the database");
    match outcome? {
        Stop::Signal => {
            tracing::info!("nazarick-ctl serve stopped");
            Ok(())
        }
        Stop::Restart => handover
            .go(admin.as_str())
            .await
            .map(|_| ())
            .map_err(|error| DaemonError::Restart(error.message)),
    }
}

/// Runs the 2 servers until they stop. The result gives the cause of the stop.
///
/// The 2 listeners share the use cases and stop together. Each listener has its own signal:
/// `notify_one` keeps its permit until the listener reads it.
#[allow(clippy::too_many_arguments)]
async fn run_servers(
    api: axum::Router,
    web: axum::Router,
    listener: TcpListener,
    web_listener: TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    handover: Arc<Handover>,
    built: Option<oneshot::Sender<()>>,
) -> std::result::Result<Stop, DaemonError> {
    let stop_api = Arc::new(tokio::sync::Notify::new());
    let stop_web = Arc::new(tokio::sync::Notify::new());
    let stop_signal_task = stop_api.clone();
    let stop_web_task = stop_web.clone();
    let (cause_tx, mut cause_rx) = oneshot::channel::<Stop>();
    tokio::spawn(async move {
        let cause = tokio::select! {
            _ = shutdown => Stop::Signal,
            _ = handover.wait_for_restart() => Stop::Restart,
        };
        // The cause goes to the channel first: the servers can be fast, and the daemon must
        // know the cause when they are done.
        let _ = cause_tx.send(cause);
        stop_signal_task.notify_one();
        stop_web_task.notify_one();
    });
    // A closed channel says that the caller does not wait for the servers: it stopped.
    if let Some(built) = built {
        let _ = built.send(());
    }
    let stop_signal = {
        let stop = stop_api.clone();
        async move { stop.notified().await }
    };
    let stop_page = {
        let stop = stop_web.clone();
        async move { stop.notified().await }
    };
    let servers = async {
        tokio::try_join!(
            axum::serve(listener, api).with_graceful_shutdown(stop_signal),
            axum::serve(web_listener, web).with_graceful_shutdown(stop_page),
        )
        .map_err(|error| {
            DaemonError::Start(Error::internal(format!(
                "nazarick-ctl serve stopped with an error: {error}"
            )))
        })
    };
    tokio::pin!(servers);
    let cause = tokio::select! {
        result = &mut servers => {
            // The servers are done. The cause of a stop is in the channel: the task of the
            // stop sends it before it notifies the servers. Without this read, a stop for a
            // restart looks like a stop for a signal when the servers are fast.
            return match cause_rx.try_recv() {
                Ok(cause) if cause == Stop::Restart => result.map(|_| cause),
                Ok(cause) => {
                    result?;
                    Ok(cause)
                }
                Err(_) => result.map(|_| Stop::Signal),
            };
        }
        cause = &mut cause_rx => cause.unwrap_or(Stop::Signal),
    };
    if cause == Stop::Restart {
        let drained = tokio::time::timeout(DRAIN_TIMEOUT, &mut servers).await;
        if drained.is_err() {
            tracing::warn!(
                "nazarick-ctl serve ends the requests in progress: they are longer than {DRAIN_TIMEOUT:?}"
            );
        }
    } else {
        servers.await?;
    }
    Ok(cause)
}

/// The start of the new process of a restart: the daemon takes over the 2 listeners of the old
/// process. See [`crate::handover`].
///
/// `option` is the value of the hidden option `--handover` of `serve`: the 4 descriptors that
/// the old process gave to this one. The function writes `prepared`, waits for `go` and the
/// admin token, opens the store, then serves. It writes no file of admin token: the token is
/// the token of the old process.
///
/// `config_path` and `log_level` are the values of [`run_daemon_with_path`]: the new process
/// can reload its config after the restart.
#[cfg(unix)]
pub async fn run_taken_over(
    config: Config,
    clock: Arc<dyn Clock>,
    config_path: Option<PathBuf>,
    log_level: Option<LogLevelHandle>,
    option: &str,
) -> std::result::Result<(), DaemonError> {
    let HandoverFds {
        api,
        web,
        to_parent,
        from_parent,
    } = take_handover_fds(option).map_err(DaemonError::Start)?;
    let listener = inherited_listener(api)?;
    let web_listener = inherited_listener(web)?;
    let real_port = local_port(listener.local_addr())?;
    let real_web_port = local_port(web_listener.local_addr())?;
    let to_parent = std::io::PipeWriter::from(to_parent);
    let mut from_parent = std::io::PipeReader::from(from_parent);

    // The new process says that it has its 2 listeners. It does not accept connections yet.
    let prepared = to_parent.try_clone().map_err(|error| {
        DaemonError::Start(Error::internal(format!(
            "Cannot copy the pipe of the handover: {error}"
        )))
    })?;
    send_message(prepared, Message::Prepared).await?;
    // The old process closed its store when it writes `go`. A pipe that closes first says that
    // the old process is gone.
    let message = tokio::task::spawn_blocking(move || read_message(&mut from_parent))
        .await
        .map_err(task_error)?;
    let token = match message {
        Ok(Message::Go(token)) => token,
        Ok(other) => {
            return Err(DaemonError::Restart(format!(
                "The old daemon sent a message that is not go: {other:?}"
            )));
        }
        Err(error) => {
            return Err(DaemonError::Restart(format!(
                "The old daemon stopped before the handover: {error}"
            )));
        }
    };
    if real_port != config.server.port || real_web_port != config.server.web_port {
        tracing::warn!(
            "The config gives the ports {} and {}. The daemon keeps its 2 listeners, on the ports {real_port} and {real_web_port}.",
            config.server.port,
            config.server.web_port
        );
    }
    // From here, each failure goes to the old process: that one has no store open, and it
    // stops at a failure.
    let failed = to_parent.try_clone().map_err(|error| {
        DaemonError::Start(Error::internal(format!(
            "Cannot copy the pipe of the handover: {error}"
        )))
    })?;
    let app = Arc::new(open_store(config.clone(), clock).inspect_err(|error| {
        report_failure(&failed, &error.to_string());
    })?);
    tracing::info!("nazarick-ctl serve takes over on http://{HOST}:{real_port}");
    tracing::info!(
        "The web page of nazarick-ctl serve takes over on http://{HOST}:{real_web_port}"
    );

    // The new process reads its config again at a reload, as the old one did: it has the path
    // of the same file and its own handle of the level of the log.
    let reload = config_path.clone().map(|path| {
        Arc::new(ConfigReload::new(
            app.clone(),
            path,
            config.clone(),
            log_level,
        ))
    });

    let (built, built_rx) = oneshot::channel::<()>();
    let ready = tokio::spawn(async move {
        if built_rx.await.is_ok() {
            // The old process stops when it has `ready`, or when the pipe closes.
            let _ = send_message(to_parent, Message::Ready).await;
        }
    });
    let result = serve(
        Servers {
            config,
            app,
            listener,
            web_listener,
            admin: AdminToken::new(token),
            reload,
            handover: Handover::new(config_path),
        },
        shutdown_signals(),
        Some(built),
    )
    .await;
    let _ = ready.await;
    result
}

/// The start of the new process of a restart on a system without the descriptors of Unix: that
/// system does not permit the restart.
#[cfg(not(unix))]
pub async fn run_taken_over(
    _config: Config,
    _clock: Arc<dyn Clock>,
    _config_path: Option<PathBuf>,
    _log_level: Option<LogLevelHandle>,
    _option: &str,
) -> std::result::Result<(), DaemonError> {
    Err(DaemonError::Start(Error::internal(
        "The restart of the daemon is not supported on this system.",
    )))
}

/// Writes the cause of a failure of the new process of a restart before it could write
/// `prepared`: for example its config file is bad. The old process reads the message and
/// continues to serve.
///
/// The function writes nothing when `option` is not the value of a correct option `--handover`:
/// the daemon was not started by a handover, or the old process is gone.
#[cfg(unix)]
pub fn report_start_failure(option: &str, text: &str) {
    let to_parent = match take_handover_fds(option) {
        Ok(HandoverFds { to_parent, .. }) => to_parent,
        Err(_) => return,
    };
    let mut to_parent = std::io::PipeWriter::from(to_parent);
    if let Err(error) = write_message(&mut to_parent, &Message::Failed(text.to_string())) {
        tracing::error!("Cannot tell the old daemon that the new process failed: {error}");
    }
}

/// Does nothing: this system does not permit the restart.
#[cfg(not(unix))]
pub fn report_start_failure(_option: &str, _text: &str) {}

/// Writes the message `failed <text>` on the pipe `failed` of the handover. The function blocks
/// until the old process reads the message or closes the pipe. A failure of the write goes to
/// the log: the old process sees a closed pipe in that case.
#[cfg(unix)]
fn report_failure(failed: &std::io::PipeWriter, text: &str) {
    let mut failed = match failed.try_clone() {
        Ok(failed) => failed,
        Err(error) => {
            tracing::error!("Cannot tell the old daemon that the new process failed: {error}");
            return;
        }
    };
    if let Err(error) = write_message(&mut failed, &Message::Failed(text.to_string())) {
        tracing::error!("Cannot tell the old daemon that the new process failed: {error}");
    }
}

/// Makes the listener of a descriptor that the old process gave to this one.
#[cfg(unix)]
fn inherited_listener(fd: std::os::fd::OwnedFd) -> std::result::Result<TcpListener, DaemonError> {
    let listener = std::net::TcpListener::from(fd);
    TcpListener::from_std(listener).map_err(|error| {
        DaemonError::Start(Error::internal(format!(
            "Cannot use a listener of the old daemon: {error}"
        )))
    })
}

/// Writes the message `message` on the pipe `writer` of the handover, on the blocking thread
/// pool.
#[cfg(unix)]
async fn send_message(
    mut writer: std::io::PipeWriter,
    message: Message,
) -> std::result::Result<(), DaemonError> {
    tokio::task::spawn_blocking(move || write_message(&mut writer, &message))
        .await
        .map_err(task_error)?
        .map_err(|error| {
            DaemonError::Start(Error::internal(format!(
                "Cannot write to the pipe of the handover: {error}"
            )))
        })
}

/// The error of a task of the handover that stopped: a panic, or a cancel.
#[cfg(unix)]
fn task_error(error: tokio::task::JoinError) -> DaemonError {
    DaemonError::Start(Error::internal(format!(
        "The task of the handover stopped: {error}"
    )))
}

/// Ends at Ctrl-C or at SIGTERM: the first of the two. When the system refuses one of the two
/// signals, the other one still ends the daemon.
pub async fn shutdown_signals() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::warn!("Cannot listen to Ctrl-C: {error}");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::warn!("Cannot listen to SIGTERM: {error}");
                std::future::pending::<()>().await;
            }
        }
    };
    // A system without SIGTERM: the future never ends, and Ctrl-C ends the daemon.
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

/// The port of the address of a listener.
fn local_port(
    address: std::result::Result<SocketAddr, std::io::Error>,
) -> std::result::Result<u16, DaemonError> {
    address.map(|address| address.port()).map_err(|error| {
        DaemonError::Start(Error::internal(format!(
            "Cannot read the address of the daemon: {error}"
        )))
    })
}

/// Binds the local host on the port `port`. An address in use means that another
/// `nazarick-ctl serve` runs.
async fn bind(port: u16) -> std::result::Result<tokio::net::TcpListener, DaemonError> {
    let address = SocketAddr::from((HOST, port));
    tokio::net::TcpListener::bind(address)
        .await
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AddrInUse {
                DaemonError::AlreadyRunning(port)
            } else {
                DaemonError::Start(Error::internal(format!(
                    "Cannot listen on {HOST}:{port}: {error}"
                )))
            }
        })
}

#[cfg(test)]
mod tests {
    use super::human_name_from;

    #[test]
    fn the_name_is_human_when_the_variable_is_absent() {
        assert_eq!(human_name_from(None), "human");
    }

    #[test]
    fn the_name_is_human_when_the_variable_is_empty() {
        assert_eq!(human_name_from(Some("")), "human");
        assert_eq!(human_name_from(Some("  ")), "human");
    }

    #[test]
    fn the_name_is_the_variable_without_white_space() {
        assert_eq!(human_name_from(Some("ada")), "ada");
        assert_eq!(human_name_from(Some("  ada\n")), "ada");
    }
}

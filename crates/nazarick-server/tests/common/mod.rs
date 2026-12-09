//! The helpers of the tests of the server crate.
//!
//! Each test file includes this module with `mod common;`. Cargo does not compile this module
//! as a test target of its own, because it is in a subdirectory of `tests/`.
//!
//! A test file does not use each helper. The attribute stops the warning for the helpers that
//! a test file does not use.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nazarick_app::clock::SystemClock;
use nazarick_core::config::Config;
use nazarick_server::daemon::{DaemonError, run_daemon_with_path, run_daemon_with_shutdown};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// The result of the task of a daemon of a test.
pub type DaemonResult = std::result::Result<(), DaemonError>;

/// The limit of each wait.
pub const LIMIT: Duration = Duration::from_secs(10);

/// A temporary directory of a test.
pub fn tempdir() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary directory")
}

/// A config with its data directory and its snapshot directory under `dir`.
pub fn config_under(dir: &Path) -> Config {
    Config::default().with_data_dir(dir.join("data"))
}

/// A port that is free: the port of a listener that closes at once.
pub fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener on a free port");
    listener
        .local_addr()
        .expect("the address of the listener")
        .port()
}

/// Starts a daemon in a task of the runtime. The daemon listens on a free port and uses the
/// data directory of `config`. The daemon stops when the test sends on the sender. The
/// function gives the port, the data directory, the sender, and the task of the daemon.
pub fn start(config: Config) -> (u16, PathBuf, oneshot::Sender<()>, JoinHandle<DaemonResult>) {
    let port = free_port();
    let mut web_port = free_port();
    while web_port == port {
        web_port = free_port();
    }
    start_on(config, port, web_port)
}

/// Starts a daemon in a task of the runtime, on the two ports that the test chooses. The
/// ports must be free. The function gives the same four values as [`start`].
pub fn start_on(
    mut config: Config,
    port: u16,
    web_port: u16,
) -> (u16, PathBuf, oneshot::Sender<()>, JoinHandle<DaemonResult>) {
    config.server.port = port;
    config.server.web_port = web_port;
    let data_dir = config.data_dir().to_path_buf();
    let (stop, stopped) = oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        run_daemon_with_shutdown(config, Arc::new(SystemClock), async move {
            stopped.await.ok();
        })
        .await
    });
    (port, data_dir, stop, handle)
}

/// Starts a daemon in a task of the runtime, from the config file `config_path`. The daemon
/// can reload its file: the route `/v1/admin/reload`. `config` is the content of the file,
/// loaded by the test. The daemon has no handle of reload of the log. The function gives the
/// same four values as [`start`].
pub fn start_with_file(
    config_path: PathBuf,
    config: Config,
) -> (u16, PathBuf, oneshot::Sender<()>, JoinHandle<DaemonResult>) {
    start_with_file_and_log(config_path, config, None)
}

/// Starts a daemon as [`start_with_file`] does, with the handle of reload of the log
/// `log_level` (the result of `nazarick_server::daemon::init_logging`).
pub fn start_with_file_and_log(
    config_path: PathBuf,
    config: Config,
    log_level: Option<nazarick_server::daemon::LogLevelHandle>,
) -> (u16, PathBuf, oneshot::Sender<()>, JoinHandle<DaemonResult>) {
    let data_dir = config.data_dir().to_path_buf();
    let port = config.server.port;
    let (stop, stopped) = oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        run_daemon_with_path(
            Some(config_path),
            config,
            Arc::new(SystemClock),
            log_level,
            async move {
                stopped.await.ok();
            },
        )
        .await
    });
    (port, data_dir, stop, handle)
}

/// A config file of a test of the reload: `<dir>/config.yaml`, with its data directory under
/// the same directory and two free ports. The test rewrites the file with the keys that it
/// changes.
pub struct ConfigFile {
    /// The temporary directory: the file, the data and the log.
    pub dir: tempfile::TempDir,
    /// The path of the config file.
    pub path: PathBuf,
    /// The port of the API.
    pub port: u16,
    /// The port of the web page.
    pub web_port: u16,
}

impl ConfigFile {
    /// Makes the directory and writes the file: no project, the log at the level `info` in a
    /// file.
    pub fn new() -> ConfigFile {
        let dir = tempdir();
        let port = free_port();
        let mut web_port = free_port();
        while web_port == port {
            web_port = free_port();
        }
        let file = ConfigFile {
            path: dir.path().join("config.yaml"),
            dir,
            port,
            web_port,
        };
        file.write("", "info");
        file
    }

    /// The text of the file: the data directory, the two ports, the log at the level `level`,
    /// then `keys` (the projects, for example).
    pub fn text(&self, keys: &str, level: &str) -> String {
        self.text_on_web_port(keys, level, self.web_port)
    }

    /// [`ConfigFile::text`] with another port for the web page.
    pub fn text_on_web_port(&self, keys: &str, level: &str, web_port: u16) -> String {
        let data = self.dir.path().join("data");
        format!(
            "data_dir: '{}'\nserver:\n  port: {}\n  web_port: {web_port}\nlog:\n  file: true\n  \
             level: '{level}'\n{keys}",
            data.display(),
            self.port,
        )
    }

    /// Rewrites the file with the keys `keys` and the log at the level `level`.
    pub fn write(&self, keys: &str, level: &str) {
        std::fs::write(&self.path, self.text(keys, level)).expect("the config file is written");
    }

    /// Rewrites the file as [`ConfigFile::write`], with `web_port` for the web page.
    pub fn write_on_web_port(&self, keys: &str, level: &str, web_port: u16) {
        std::fs::write(&self.path, self.text_on_web_port(keys, level, web_port))
            .expect("the config file is written");
    }

    /// The content of the file, loaded as the daemon loads it.
    pub fn load(&self) -> Config {
        Config::load(&self.path).expect("the config file of the test is valid")
    }
}

/// The project `demo` with the trunk `main`, for [`ConfigFile::write`].
pub const PROJECT_DEMO: &str = "projects:\n  demo:\n    trunk: main\n";

/// Waits for the file `path`: the file exists and has its content. The wait is at most 10
/// seconds.
pub async fn wait_for(path: &Path) {
    let limit = Instant::now() + LIMIT;
    while !std::fs::metadata(path).is_ok_and(|meta| meta.len() > 0) {
        assert!(
            Instant::now() < limit,
            "the file {} does not appear",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Stops the daemon: sends on the sender, then waits for the task. The task ends with `Ok(())`.
pub async fn stop_daemon(stop: oneshot::Sender<()>, handle: JoinHandle<DaemonResult>) {
    let _ = stop.send(());
    let result = tokio::time::timeout(LIMIT, handle)
        .await
        .expect("the daemon stops in time")
        .expect("the task of the daemon does not panic");
    assert_eq!(result, Ok(()));
}

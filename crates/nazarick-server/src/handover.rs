//! The handover of the two listeners of the daemon to a new process: the restart that closes
//! no port.
//!
//! The process that runs makes a copy of each descriptor of its listeners, without the flag
//! `FD_CLOEXEC`, then starts its replacement with `Command`. The new process inherits the
//! copies. Thus the two listening sockets have an open descriptor during the whole restart, and
//! no client gets a refused connection: its connection waits in the queue of the listener.
//!
//! The two processes talk through two pipes. One message is one line. The new process writes
//! `prepared`, `ready` or `failed <text>`. The old process writes `go <admin token>`.
//!
//! 1. The old process starts the new one and waits for `prepared`. The new process reads its
//!    config and makes its two listeners. It does not accept connections.
//! 2. The route `restart` answers. The old process stops its two accept loops, ends the requests
//!    in progress, then closes its store.
//! 3. The old process writes `go`. The new process opens the store, runs the migrations and
//!    builds its routers.
//! 4. The new process accepts the connections and writes `ready`. The old process exits.
//!
//! The two processes never have the store open at the same time.
//!
//! The descriptors are a matter of Unix. On a system without Unix, [`Handover::restart`] gives
//! an error and says that the system does not permit the restart.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::Duration;

/// The limit of the wait for each answer of the new process: `prepared` and `ready`. On the
/// limit, the old process stops the new one, and the restart is a failure.
pub const CHILD_LIMIT: Duration = Duration::from_secs(60);

/// The first word of the message that gives the admin token to the new process.
const GO: &str = "go";

/// The messages of the pipe between the two processes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// The new process has its config and its two listeners.
    Prepared,
    /// The new process accepts the connections.
    Ready,
    /// The new process cannot continue. The text is the cause.
    Failed(String),
    /// The old process closed its store. The text is the admin token.
    Go(String),
}

impl Message {
    /// The text of the message on the pipe, without the line break at the end. A line break in
    /// the text of a failure becomes a space: one message is one line.
    pub fn line(&self) -> String {
        match self {
            Message::Prepared => "prepared".to_string(),
            Message::Ready => "ready".to_string(),
            Message::Failed(text) => format!("failed {}", one_line(text)),
            Message::Go(token) => format!("{GO} {}", one_line(token)),
        }
    }
}

/// Reads one line of the pipe as a message. The line break at the end is optional.
///
/// `Err` gives the text of the line without its line break.
pub fn parse_message(line: &str) -> std::result::Result<Message, String> {
    let line = line.trim_end_matches(['\r', '\n']);
    match line.split_once(' ') {
        None if line == "prepared" => Ok(Message::Prepared),
        None if line == "ready" => Ok(Message::Ready),
        Some(("failed", text)) if !text.is_empty() => Ok(Message::Failed(text.to_string())),
        Some((word, text)) if word == GO && !text.is_empty() => Ok(Message::Go(text.to_string())),
        None | Some(_) => Err(line.to_string()),
    }
}

/// The text with each line break as one space.
fn one_line(text: &str) -> String {
    text.split(['\n', '\r'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Writes the message `message` on `writer`: one line. The data goes to the pipe before the
/// function returns.
pub fn write_message(writer: &mut impl Write, message: &Message) -> io::Result<()> {
    writer.write_all(message.line().as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

/// Reads one message on `reader`. A pipe that closes before a full line gives
/// [`io::ErrorKind::UnexpectedEof`]. A line that is not a message gives
/// [`io::ErrorKind::InvalidData`].
pub fn read_message(reader: &mut impl Read) -> io::Result<Message> {
    let mut line = String::new();
    let read = BufReader::new(reader).read_line(&mut line)?;
    if read == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the pipe closed before a message",
        ));
    }
    parse_message(&line).map_err(|text| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the line is not a message: {text}"),
        )
    })
}

/// The text of an error of the system for the log and the errors of the handover. A pipe that
/// closes gives a text that names the two processes.
fn cause(error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        "the pipe between the two processes closed before a message".to_string()
    } else {
        error.to_string()
    }
}

#[cfg(unix)]
mod process {
    use std::io;
    use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::Duration;

    use nazarick_app::dto::{RestartAnswer, RestartState, RestartView, StatusAnswer};
    use nazarick_core::error::{Error, ErrorCode, Result};
    use rustix::io::{FdFlags, fcntl_dupfd_cloexec, fcntl_getfd, fcntl_setfd};
    use rustix::net::SocketType;
    use rustix::net::sockopt::socket_type;

    use super::{CHILD_LIMIT, Message, cause, read_message, write_message};

    /// The smallest number for a copy of a descriptor. The descriptors 0, 1 and 2 are the
    /// standard streams of the process.
    pub(crate) const FIRST_FREE_FD: RawFd = 3;

    /// The limit of the wait for the end of the new process after a failure: it wrote `failed`.
    const EXIT_LIMIT: Duration = Duration::from_secs(5);

    /// Makes a copy of the descriptor `fd` that a child process inherits: the copy has no flag
    /// `FD_CLOEXEC`.
    pub(crate) fn inheritable(fd: impl AsFd) -> io::Result<OwnedFd> {
        let copy = fcntl_dupfd_cloexec(fd, FIRST_FREE_FD)?;
        fcntl_setfd(&copy, FdFlags::empty())?;
        Ok(copy)
    }

    /// The descriptors that the new process inherits: the two listeners and its two ends of the
    /// pipes. The numbers go to the new process in the option `--handover` of `serve`.
    #[derive(Debug)]
    pub struct HandoverFds {
        /// The listener of the API.
        pub api: OwnedFd,
        /// The listener of the web page.
        pub web: OwnedFd,
        /// The end where the new process writes to the old process.
        pub to_parent: OwnedFd,
        /// The end where the new process reads the old process.
        pub from_parent: OwnedFd,
    }

    impl HandoverFds {
        /// The text of the option `--handover` of `serve`: the 4 numbers, separated by commas.
        pub(crate) fn option(&self) -> String {
            format!(
                "{},{},{},{}",
                self.api.as_raw_fd(),
                self.web.as_raw_fd(),
                self.to_parent.as_raw_fd(),
                self.from_parent.as_raw_fd(),
            )
        }
    }

    /// Reads the option `--handover` of `serve`: the 4 numbers of the descriptors that the old
    /// process gave to this one, in the order `api,web,to_parent,from_parent`.
    ///
    /// The function takes the ownership of the 4 descriptors. The 2 first must be sockets of a
    /// stream (the listeners), and the 4 must be open and different. A bad value gives
    /// `invalid_argument` with the field `handover`.
    pub fn take_handover_fds(option: &str) -> Result<HandoverFds> {
        let numbers = option
            .split(',')
            .map(str::trim)
            .map(|number| number.parse::<RawFd>().map_err(|_| bad_option(option)))
            .collect::<Result<Vec<_>>>()?;
        if numbers.len() != 4
            || numbers
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != 4
        {
            return Err(bad_option(option));
        }
        for number in &numbers {
            // SAFETY: the borrow is read only. An error says that the descriptor is not open.
            let open = fcntl_getfd(unsafe { BorrowedFd::borrow_raw(*number) }).is_ok();
            if !open || *number < FIRST_FREE_FD {
                return Err(bad_option(option));
            }
        }
        let mut numbers = numbers.into_iter();
        let mut take = || -> Result<OwnedFd> {
            // SAFETY: the number is a descriptor of this process that the old process made for
            // this one. This process is the only owner: nobody else takes the ownership.
            Ok(unsafe { OwnedFd::from_raw_fd(numbers.next().expect("4 numbers")) })
        };
        let api = take()?;
        let web = take()?;
        // `SO_ACCEPTCONN` and the family of a socket are not available on Apple. The 2
        // descriptors are sockets of a stream here. A socket that is not a TCP listener gives
        // an error when the daemon reads its address.
        let is_stream_socket =
            |fd: &OwnedFd| socket_type(fd).is_ok_and(|kind| kind == SocketType::STREAM);
        if !is_stream_socket(&api) || !is_stream_socket(&web) {
            return Err(Error::invalid(
                "handover",
                format!(
                    "The first 2 descriptors of --handover are not sockets of a stream: {option}"
                ),
            ));
        }
        Ok(HandoverFds {
            api,
            web,
            to_parent: take()?,
            from_parent: take()?,
        })
    }

    /// The error of an option `--handover` that is not 4 open descriptors.
    fn bad_option(option: &str) -> Error {
        Error::invalid(
            "handover",
            format!("--handover takes 4 open descriptors: {option}"),
        )
    }

    /// The handover that runs: the new process, the ends of the pipes in the old process, and
    /// the copies of the listeners. The copies stay open until the end of the handover: the two
    /// listening sockets have an open descriptor in the old process during the whole restart.
    #[derive(Debug)]
    struct Running {
        /// The new process.
        child: Child,
        /// The end where the old process reads the messages of the new process.
        to_parent: std::io::PipeReader,
        /// The end where the old process writes to the new process.
        from_parent: std::io::PipeWriter,
        /// The copies of the two listeners.
        listener_copies: (OwnedFd, OwnedFd),
    }

    /// The handover of the listeners of one process of the daemon.
    ///
    /// The route `restart` calls [`Handover::restart`]. The daemon calls [`Handover::go`] after
    /// its servers stopped: its store is closed then.
    pub struct Handover {
        /// The path of the config file that `serve` read. `None` is the default path or the
        /// environment variable `NAZARICK_CONFIG`. The new process gets the same path.
        config_path: Option<PathBuf>,
        /// The state of the last restart of this process.
        state: Mutex<RestartView>,
        /// The handover that runs.
        running: Mutex<Option<Running>>,
        /// The descriptors of the two listeners of this process. The daemon sets them when its
        /// servers start. They are valid while the servers run.
        listeners: Mutex<Option<(RawFd, RawFd)>>,
        /// The signal to the daemon: stop the servers for a restart.
        restart_signal: tokio::sync::Notify,
    }

    impl Handover {
        /// Makes the handover for a daemon that read its config in `config_path`.
        pub fn new(config_path: Option<PathBuf>) -> Arc<Handover> {
            Arc::new(Handover {
                config_path,
                state: Mutex::new(RestartView {
                    state: RestartState::Idle,
                    error: None,
                }),
                running: Mutex::new(None),
                listeners: Mutex::new(None),
                restart_signal: tokio::sync::Notify::new(),
            })
        }

        /// Sets the descriptors of the two listeners of this process: `api` for the API and
        /// `web` for the web page. The daemon calls this function when its servers start.
        pub fn set_listeners(&self, api: RawFd, web: RawFd) {
            *lock(&self.listeners) = Some((api, web));
        }

        /// The pid of this process and the state of its last restart.
        pub fn status(&self) -> StatusAnswer {
            let state = lock(&self.state);
            StatusAnswer {
                pid: std::process::id(),
                restart: state.clone(),
            }
        }

        /// Starts the new process of the daemon on copies of the two listeners of this process.
        /// The function waits until the new process has its config and its listeners. Then it
        /// asks the daemon to stop its servers. The route answers after this call.
        ///
        /// A restart that is in progress gives `conflict`. A failure before the new process is
        /// `prepared` gives the error: the old process keeps its listeners and continues to
        /// serve.
        pub async fn restart(&self) -> Result<RestartAnswer> {
            let listeners = match *lock(&self.listeners) {
                Some(listeners) => listeners,
                None => {
                    return Err(self.failure(
                        "The daemon has no listener to hand over: its servers do not run.",
                    ));
                }
            };
            {
                let mut state = lock(&self.state);
                if state.state == RestartState::InProgress {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        "A restart of the daemon is in progress.",
                        serde_json::json!({}),
                    ));
                }
                state.state = RestartState::InProgress;
                state.error = None;
            }
            let old_pid = std::process::id();
            let config_path = self.config_path.clone();
            let started = tokio::task::spawn_blocking(move || spawn(config_path, listeners)).await;
            let started = match started {
                Ok(Ok(running)) => running,
                Ok(Err(error)) => return Err(self.failure(&error.message)),
                Err(error) => {
                    return Err(self.failure(&format!("The task of the handover stopped: {error}")));
                }
            };
            let Running {
                mut child,
                mut to_parent,
                from_parent,
                listener_copies,
            } = started;
            let new_pid = child.id();
            let first = tokio::time::timeout(
                CHILD_LIMIT,
                blocking(move || {
                    let message = read_message(&mut to_parent);
                    (to_parent, message)
                }),
            )
            .await;
            let first = match first {
                Ok(Ok((reader, result))) => (Some(reader), result.map_err(|error| cause(&error))),
                Ok(Err(error)) => (None, Err(error.message)),
                Err(_) => {
                    let _ = child.kill();
                    (None, Err(format!("it gives no answer in {CHILD_LIMIT:?}")))
                }
            };
            // The text of the failure, or the pipe when the new process is `prepared`.
            let prepared = match first {
                (reader, Ok(Message::Prepared)) => Ok(reader.expect("the pipe of the messages")),
                (_, Ok(Message::Failed(text))) => Err(text),
                (_, Ok(message)) => Err(format!("its first message is {message:?}")),
                (_, Err(text)) => Err(text),
            };
            let to_parent = match prepared {
                Ok(to_parent) => to_parent,
                Err(text) => {
                    drop(from_parent);
                    drop(listener_copies);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(self.failure(&format!(
                        "The new process of the daemon did not start (pid {new_pid}): {text}. The daemon continues to serve."
                    )));
                }
            };
            *lock(&self.running) = Some(Running {
                child,
                to_parent,
                from_parent,
                listener_copies,
            });
            self.restart_signal.notify_one();
            Ok(RestartAnswer { old_pid, new_pid })
        }

        /// Writes the line of a failure in the log, sets the state of the last restart to
        /// `failed`, and gives the error.
        fn failure(&self, message: &str) -> Error {
            tracing::error!("{message}");
            {
                let mut state = lock(&self.state);
                state.state = RestartState::Failed;
                state.error = Some(message.to_string());
            }
            Error::internal(message)
        }

        /// Ends when the route `restart` asks the daemon to stop its servers for a restart.
        pub async fn wait_for_restart(&self) {
            self.restart_signal.notified().await;
        }

        /// Writes `go` and the admin token `token` for the new process, then waits until the
        /// new process accepts the connections or fails. The daemon calls this function after
        /// its servers stopped: its store is closed.
        ///
        /// The result gives the pid of the new process. An error is a failure after `go`: the
        /// old process has no store open, thus it must exit.
        pub async fn go(&self, token: &str) -> std::result::Result<u32, Error> {
            let running = lock(&self.running).take();
            let Some(running) = running else {
                return Err(Error::internal(
                    "The handover has no new process: no restart is in progress.",
                ));
            };
            let Running {
                mut child,
                mut to_parent,
                mut from_parent,
                // The copies stay open until the end of the function: the two sockets have an
                // open descriptor in the old process while the new process starts its servers.
                listener_copies: _listener_copies,
            } = running;
            let new_pid = child.id();
            let message = Message::Go(token.to_string());
            let written = blocking(move || {
                let written = write_message(&mut from_parent, &message);
                (from_parent, written)
            })
            .await;
            // The pipe stays open until the end: the new process reads the message when it
            // reads its pipe.
            let (_from_parent, written): (Option<_>, _) = match written {
                Ok((parent, written)) => (Some(parent), written.map_err(|error| cause(&error))),
                Err(error) => (None, Err(error.message)),
            };
            let outcome = match written {
                Err(text) => Err(text),
                Ok(()) => {
                    let second = tokio::time::timeout(
                        CHILD_LIMIT,
                        blocking(move || {
                            let message = read_message(&mut to_parent);
                            (to_parent, message)
                        }),
                    )
                    .await;
                    match second {
                        Ok(Ok((_, Ok(Message::Ready)))) => Ok(()),
                        Ok(Ok((_, Ok(Message::Failed(text))))) => Err(format!("it failed: {text}")),
                        Ok(Ok((_, Ok(message)))) => Err(format!("its answer is {message:?}")),
                        Ok(Ok((_, Err(error)))) => Err(cause(&error)),
                        Ok(Err(error)) => Err(error.message),
                        Err(_) => {
                            let _ = child.kill();
                            Err(format!("it gives no answer in {CHILD_LIMIT:?}"))
                        }
                    }
                }
            };
            drop(_from_parent);
            match outcome {
                Ok(()) => {
                    tracing::info!("nazarick-ctl serve hands over to pid {new_pid}");
                    Ok(new_pid)
                }
                Err(text) => {
                    // The new process wrote `failed` and stops: the old process reaps it.
                    let _ = tokio::time::timeout(EXIT_LIMIT, blocking(move || child.wait())).await;
                    Err(self.failure(&format!(
                        "The new process of the daemon (pid {new_pid}) did not take over: {text}. This daemon stops: its store is closed."
                    )))
                }
            }
        }
    }

    /// Runs `work` on the blocking thread pool of Tokio. A panic or a cancel of the task gives
    /// an error of Nazarick.
    async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
        tokio::task::spawn_blocking(work)
            .await
            .map_err(|error| Error::internal(format!("The task of the handover stopped: {error}")))
    }

    /// Starts the new process of the daemon. The command is the executable of this process,
    /// with `--config <path>` when `path` is `Some`, then `serve --handover <4 numbers>`.
    ///
    /// The new process inherits the standard streams of the old process: the log stays in the
    /// terminal and in the file. The new process is in the same group of processes: Ctrl-C
    /// stops it.
    fn spawn(config_path: Option<PathBuf>, listeners: (RawFd, RawFd)) -> Result<Running> {
        let pipe_error = |error: io::Error| {
            Error::internal(format!(
                "Cannot make a pipe for the handover of the daemon: {error}"
            ))
        };
        let copy_error = |error: io::Error| {
            Error::internal(format!(
                "Cannot copy a descriptor for the handover of the daemon: {error}"
            ))
        };
        let (api, web) = listeners;
        let (to_parent, to_new) = std::io::pipe().map_err(pipe_error)?;
        let (from_new, from_parent) = std::io::pipe().map_err(pipe_error)?;
        // SAFETY: the daemon calls this function with the descriptors of its two listeners.
        // They are open, and the borrow is read only: the daemon keeps the ownership.
        let fds = HandoverFds {
            api: inheritable(unsafe { BorrowedFd::borrow_raw(api) }).map_err(copy_error)?,
            web: inheritable(unsafe { BorrowedFd::borrow_raw(web) }).map_err(copy_error)?,
            to_parent: inheritable(&to_new).map_err(copy_error)?,
            from_parent: inheritable(&from_new).map_err(copy_error)?,
        };
        let exe = std::env::current_exe().map_err(|error| {
            Error::internal(format!(
                "Cannot read the path of the executable of the daemon: {error}"
            ))
        })?;
        let mut command = Command::new(exe);
        if let Some(path) = &config_path {
            command.arg("--config").arg(path);
        }
        let option = fds.option();
        command
            .args(["serve", "--handover", &option])
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        let child = command.spawn().map_err(|error| {
            Error::internal(format!(
                "Cannot start the new process of the daemon: {error}"
            ))
        })?;
        // The 4 copies are in the new process now. The 2 ends of the new process are dropped
        // here: the old process keeps its own ends, and its 2 copies of the listeners.
        let HandoverFds {
            api,
            web,
            to_parent: _,
            from_parent: _,
        } = fds;
        Ok(Running {
            child,
            to_parent,
            from_parent,
            listener_copies: (api, web),
        })
    }

    /// Locks the mutex `mutex`. A panic of another thread that held the mutex does not stop
    /// the daemon: each write is one assignment, thus the data of the mutex is complete.
    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(unix)]
pub use process::{Handover, HandoverFds, take_handover_fds};

#[cfg(not(unix))]
use nazarick_app::dto::{RestartAnswer, RestartState, RestartView, StatusAnswer};
#[cfg(not(unix))]
use nazarick_core::error::Error;

/// The handover of a system without the descriptors of Unix. Its API is the API of the handover
/// of Unix. Each call gives an error that says that the system does not permit the restart.
#[cfg(not(unix))]
pub struct Handover {
    state: std::sync::Mutex<RestartView>,
}

#[cfg(not(unix))]
impl Handover {
    /// Makes the handover for a daemon that read its config in `config_path`.
    pub fn new(_config_path: Option<std::path::PathBuf>) -> std::sync::Arc<Handover> {
        std::sync::Arc::new(Handover {
            state: std::sync::Mutex::new(RestartView {
                state: RestartState::Idle,
                error: None,
            }),
        })
    }

    /// The pid of this process and the state of its last restart.
    pub fn status(&self) -> StatusAnswer {
        let state = self
            .state
            .lock()
            .unwrap_or(std::sync::PoisonError::into_inner);
        StatusAnswer {
            pid: std::process::id(),
            restart: state.clone(),
        }
    }

    /// Gives the error: this system does not permit the restart.
    pub async fn restart(&self) -> nazarick_core::error::Result<RestartAnswer> {
        Err(not_supported())
    }

    /// Does nothing: this system has no descriptor to hand over.
    pub fn set_listeners(&self) {}

    /// Never ends: no restart can start on this system.
    pub async fn wait_for_restart(&self) {
        std::future::pending().await
    }

    /// Gives the error: this system does not permit the restart.
    pub async fn go(&self, _token: &str) -> std::result::Result<u32, Error> {
        Err(not_supported())
    }
}

#[cfg(not(unix))]
fn not_supported() -> Error {
    Error::internal("The restart of the daemon is not supported on this system.")
}

#[cfg(all(test, unix))]
mod tests {
    use super::process::{FIRST_FREE_FD, HandoverFds, inheritable, take_handover_fds};
    use super::{Message, cause, parse_message, read_message, write_message};
    use std::io;
    use std::os::fd::AsRawFd as _;

    #[test]
    fn each_message_has_its_line() {
        assert_eq!(Message::Prepared.line(), "prepared");
        assert_eq!(Message::Ready.line(), "ready");
        assert_eq!(
            Message::Failed("the config is bad".to_string()).line(),
            "failed the config is bad"
        );
        assert_eq!(Message::Go("token-1".to_string()).line(), "go token-1");
    }

    #[test]
    fn a_line_break_in_a_failure_becomes_one_space() {
        assert_eq!(
            Message::Failed("line 1\nline 2\r\n".to_string()).line(),
            "failed line 1 line 2"
        );
    }

    #[test]
    fn each_line_of_a_message_gives_the_message() {
        assert_eq!(parse_message("prepared\n"), Ok(Message::Prepared));
        assert_eq!(parse_message("ready"), Ok(Message::Ready));
        assert_eq!(
            parse_message("failed the store does not open\n"),
            Ok(Message::Failed("the store does not open".to_string()))
        );
        assert_eq!(
            parse_message("go token-1\r\n"),
            Ok(Message::Go("token-1".to_string()))
        );
    }

    #[test]
    fn a_line_that_is_not_a_message_gives_its_text() {
        assert_eq!(parse_message("\n"), Err(String::new()));
        assert_eq!(parse_message("failed \n"), Err("failed ".to_string()));
        assert_eq!(parse_message("go \n"), Err("go ".to_string()));
        assert_eq!(parse_message("stop\n"), Err("stop".to_string()));
    }

    #[test]
    fn a_message_goes_through_a_pipe_whole() {
        let (mut reader, mut writer) = std::io::pipe().expect("a pipe");
        write_message(&mut writer, &Message::Failed("a\nb".to_string())).expect("the write");
        assert_eq!(
            read_message(&mut reader).expect("the message"),
            Message::Failed("a b".to_string())
        );
    }

    #[test]
    fn a_pipe_that_closes_before_a_message_gives_an_error() {
        let (mut reader, writer) = std::io::pipe().expect("a pipe");
        drop(writer);
        let error = read_message(&mut reader).expect_err("the pipe is closed");
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(
            cause(&error),
            "the pipe between the two processes closed before a message"
        );
    }

    #[test]
    fn a_copy_for_a_child_has_no_flag_cloexec() {
        use std::os::fd::AsFd as _;

        let (reader, _writer) = std::io::pipe().expect("a pipe");
        assert!(
            rustix::io::fcntl_getfd(reader.as_fd())
                .expect("the flags")
                .contains(rustix::io::FdFlags::CLOEXEC)
        );
        let copy = inheritable(&reader).expect("the copy");
        assert!(
            !rustix::io::fcntl_getfd(copy.as_fd())
                .expect("the flags")
                .contains(rustix::io::FdFlags::CLOEXEC)
        );
        assert!(copy.as_raw_fd() >= FIRST_FREE_FD);
    }

    #[test]
    fn the_option_gives_4_descriptors_and_refuses_a_bad_value() {
        use std::os::fd::AsRawFd as _;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener");
        let (reader, _writer) = std::io::pipe().expect("a pipe");
        let fds = HandoverFds {
            api: listener.try_clone().expect("a copy of the listener").into(),
            web: listener.try_clone().expect("a copy of the listener").into(),
            to_parent: reader.try_clone().expect("a copy of the pipe").into(),
            from_parent: reader.into(),
        };
        let option = fds.option();
        assert_eq!(option.matches(',').count(), 3);
        // `take_handover_fds` takes the ownership of the 4 descriptors: one owner only.
        std::mem::forget(fds);
        let taken = take_handover_fds(&option).expect("the 4 descriptors");
        assert_eq!(taken.option(), option);
        drop(taken);

        let error = take_handover_fds("3,4,5").expect_err("3 numbers");
        assert_eq!(error.code, nazarick_core::error::ErrorCode::InvalidArgument);
        assert_eq!(error.details["field"], "handover");
        assert!(take_handover_fds("3,3,4,5").is_err());
        assert!(take_handover_fds("x,4,5,6").is_err());
        assert!(take_handover_fds("1,2,3,4").is_err());
        let closed = {
            let (reader, _writer) = std::io::pipe().expect("a pipe");
            let number = reader.as_raw_fd();
            drop(reader);
            number
        };
        let text = format!("{closed},{},{}", closed + 100, closed + 101);
        assert!(take_handover_fds(&text).is_err());
        let error = take_handover_fds("a,b").expect_err("no number");
        assert_eq!(error.details["field"], "handover");
    }
}

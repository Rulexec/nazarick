//! The client of the daemon: each command that reads or writes the database sends its
//! requests to the daemon (FR-15). When the daemon does not answer, the command fails with
//! the code `unavailable`. The command opens no database file and makes no file.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::Duration;

use nazarick_app::api::RemoteApi;
use nazarick_core::config::Config;
use nazarick_core::error::{Error, Result};
use nazarick_server::auth::AdminToken;

/// The timeout of the connection to the daemon.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);

/// The name of the file of the admin token, in the data directory.
const ADMIN_TOKEN_FILE: &str = "admin.token";

/// Opens the API on the daemon of the config.
/// The command first tries to connect to the daemon (the probe). A refused connection gives
/// `unavailable`: the daemon does not run. Each other failure of the connection gives
/// `unavailable` too. An accepted connection: the command reads the admin token of the daemon,
/// then makes the `RemoteApi`.
/// The command `reload` is a method of `RemoteApi` only: it is not in the `Api` trait. Thus
/// the function gives the `RemoteApi`, and each command passes it as an `Api`.
pub fn open_api(config: &Config) -> Result<RemoteApi> {
    let address = local_address(config);
    match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
        Ok(_connection) => {
            let path = config.data_dir().join(ADMIN_TOKEN_FILE);
            let token = AdminToken::read_file(&path)?;
            RemoteApi::new(&format!("http://{address}/"), token.as_str())
        }
        Err(error) => Err(unavailable(&address, &error)),
    }
}

/// `true` when a process accepts a connection on the port of the daemon of `config`. The
/// command `restore --snapshot` makes that test: it opens the database file directly, so the
/// daemon must be stopped. The function reads no file.
pub fn daemon_runs(config: &Config) -> bool {
    TcpStream::connect_timeout(&local_address(config), CONNECT_TIMEOUT).is_ok()
}

/// The `unavailable` error of a failure of the connection to the daemon at `address`.
fn unavailable(address: &SocketAddr, error: &io::Error) -> Error {
    if error.kind() == io::ErrorKind::ConnectionRefused {
        Error::unavailable(
            &address.to_string(),
            format!(
                "nazarick-ctl serve does not run on {address}. Start it with: nazarick-ctl serve"
            ),
        )
    } else {
        Error::unavailable(
            &address.to_string(),
            format!(
                "nazarick-ctl serve does not answer on {address}: {error}. Start it with: nazarick-ctl serve"
            ),
        )
    }
}

/// The address of the daemon on this computer.
fn local_address(config: &Config) -> SocketAddr {
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, config.server.port))
}

#[cfg(test)]
mod tests {
    use nazarick_core::error::ErrorCode;
    use serde_json::json;

    use super::*;

    /// The number of the port of a socket that nobody listens on. The test binds a socket to
    /// port 0, reads the number of the port, then closes the socket.
    fn closed_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        port
    }

    #[test]
    fn a_port_that_nobody_listens_on_gives_unavailable() {
        let directory = tempfile::tempdir().unwrap();
        let port = closed_port();
        let mut config = Config::default().with_data_dir(directory.path());
        config.server.port = port;
        let error = open_api(&config).err().expect("nobody listens on the port");
        assert_eq!(error.code, ErrorCode::Unavailable);
        let address = format!("127.0.0.1:{port}");
        assert_eq!(error.details, json!({ "address": address }));
        assert_eq!(
            error.message,
            format!(
                "nazarick-ctl serve does not run on {address}. Start it with: nazarick-ctl serve"
            )
        );
        // The command makes no file.
        assert_eq!(directory.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn the_address_has_the_form_of_the_local_daemon() {
        let directory = tempfile::tempdir().unwrap();
        let mut config = Config::default().with_data_dir(directory.path());
        config.server.port = 8080;
        assert_eq!(local_address(&config).to_string(), "127.0.0.1:8080");
    }

    #[test]
    fn no_daemon_runs_on_a_port_that_nobody_listens_on() {
        let directory = tempfile::tempdir().unwrap();
        let mut config = Config::default().with_data_dir(directory.path());
        config.server.port = closed_port();
        assert!(!daemon_runs(&config));
    }

    #[test]
    fn a_listener_on_the_port_counts_as_a_daemon() {
        let directory = tempfile::tempdir().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config = Config::default().with_data_dir(directory.path());
        config.server.port = listener.local_addr().unwrap().port();
        assert!(daemon_runs(&config));
        assert_eq!(directory.path().read_dir().unwrap().count(), 0);
    }
}

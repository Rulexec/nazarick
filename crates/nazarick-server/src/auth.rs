//! The admin token: the credential of the human identity on the daemon (FR-15).
//!
//! The daemon writes the token in `<data dir>/admin.token` at start: 32 random bytes in
//! base64url, file mode `0600`. The daemon compares the token of a request in constant time.
//! The value is a secret: [`AdminToken`] has no `Debug` and no `Serialize`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use base64::Engine as _;
use nazarick_core::error::{Error, ErrorCode, Result};
use serde_json::json;
use subtle::ConstantTimeEq;

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

/// The number of random bytes of a token.
const RANDOM_BYTES: usize = 32;

/// The file mode of the file of the token: the owner reads and writes it only.
#[cfg(unix)]
const FILE_MODE: u32 = 0o600;

/// The admin token of the daemon.
#[derive(Clone)]
pub struct AdminToken(String);

impl AdminToken {
    /// Makes a token: 32 random bytes in base64url, without padding.
    pub fn generate() -> Result<AdminToken> {
        let mut bytes = [0u8; RANDOM_BYTES];
        getrandom::fill(&mut bytes)
            .map_err(|error| Error::internal(format!("Cannot make the admin token: {error}")))?;
        Ok(AdminToken::new(
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes),
        ))
    }

    /// Makes the token of the value `value`.
    pub fn new(value: String) -> AdminToken {
        AdminToken(value)
    }

    /// The value of the token.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `true` when the candidate is the token. The comparison of the bytes takes a constant
    /// time. An empty candidate is never the token.
    pub fn verify(&self, candidate: &str) -> bool {
        !candidate.is_empty() && bool::from(self.0.as_bytes().ct_eq(candidate.as_bytes()))
    }

    /// Writes the token in the file `path`: the token only, without a line break. The function
    /// makes the directory of the file when necessary. The file mode is `0600`.
    pub fn write_file(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            fs::create_dir_all(dir).map_err(|error| io_error("write", path, &error))?;
        }
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        options.mode(FILE_MODE);
        let mut file = options
            .open(path)
            .map_err(|error| io_error("write", path, &error))?;
        #[cfg(unix)]
        file.set_permissions(fs::Permissions::from_mode(FILE_MODE))
            .map_err(|error| io_error("write", path, &error))?;
        file.write_all(self.0.as_bytes())
            .map_err(|error| io_error("write", path, &error))?;
        Ok(())
    }

    /// Reads the token from the file `path`. A line break at the end of the file is trimmed.
    /// A missing file gives an error with the code `not_found`; the details have the path.
    pub fn read_file(path: &Path) -> Result<AdminToken> {
        let text = fs::read_to_string(path).map_err(|error| io_error("read", path, &error))?;
        Ok(AdminToken::new(
            text.trim_end_matches(['\r', '\n']).to_string(),
        ))
    }
}

/// The error of an operation on the file of the token. A missing file has the code
/// `not_found`; each other failure is `internal`. The details have the path.
fn io_error(action: &str, path: &Path, error: &std::io::Error) -> Error {
    let path = path.to_string_lossy();
    let code = if error.kind() == std::io::ErrorKind::NotFound {
        ErrorCode::NotFound
    } else {
        ErrorCode::Internal
    };
    let details = json!({ "path": path, "io": error.to_string() });
    Error::new(
        code,
        format!("Cannot {action} the admin token file {path}: {error}"),
        details,
    )
}

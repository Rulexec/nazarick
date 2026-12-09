//! The file of the token of the identity for the command `cli`.
//!
//! The file has one token only: 43 characters of base64url, with a line break at the end or
//! not. Another content gives an error. No part of the content is in an error: thus `cli`
//! is not a way to read a file. The file of the token has the mode `0600`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

/// The number of characters of a token.
const TOKEN_LENGTH: usize = 43;

/// The mode of the file of the token: the owner reads and writes it only.
#[cfg(unix)]
const FILE_MODE: u32 = 0o600;

/// `true` when the text is one token: 43 characters of base64url.
pub(crate) fn is_token(text: &str) -> bool {
    text.len() == TOKEN_LENGTH
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Reads the token from the file `path`.
pub(crate) fn read(path: &Path) -> Result<String, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read the token file {}: {error}", path.display()))?;
    let token = text.trim_end_matches(['\r', '\n']).to_string();
    if is_token(&token) {
        Ok(token)
    } else {
        Err(format!("the token file {} has no token", path.display()))
    }
}

/// Writes the token in the file `path`. The function makes the directory of the file when
/// necessary. The mode of the file is `0600`.
pub(crate) fn write(path: &Path, token: &str) -> Result<(), String> {
    if let Some(directory) = path.parent()
        && !directory.as_os_str().is_empty()
    {
        fs::create_dir_all(directory)
            .map_err(|error| format!("cannot write the token file {}: {error}", path.display()))?;
    }
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(FILE_MODE);
    let mut file = options
        .open(path)
        .map_err(|error| format!("cannot write the token file {}: {error}", path.display()))?;
    #[cfg(unix)]
    file.set_permissions(fs::Permissions::from_mode(FILE_MODE))
        .map_err(|error| format!("cannot write the token file {}: {error}", path.display()))?;
    file.write_all(token.as_bytes())
        .map_err(|error| format!("cannot write the token file {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    /// The first 42 characters of a token: the 10 digits, a hyphen, the 26 capital
    /// letters, an underscore, and 4 small letters.
    const BASE: &str = "0123456789-ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcd";

    /// A token: 43 characters.
    fn token() -> String {
        format!("{BASE}Q")
    }

    use super::*;

    #[test]
    fn the_form_of_the_token() {
        assert_eq!(token().len(), 43);
        assert!(is_token(&token()));
        assert!(!is_token(BASE), "42 characters");
        assert!(!is_token(&format!("{}Q", token())), "44 characters");
        assert!(
            !is_token(&format!("{BASE}=")),
            "a character that is not of base64url"
        );
        assert!(!is_token(""), "no text");
    }

    #[test]
    fn read_accepts_a_line_break_at_the_end_only() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cli.token");
        fs::write(&path, format!("{}\n", token())).unwrap();
        assert_eq!(read(&path).unwrap(), token());
        fs::write(&path, token()).unwrap();
        assert_eq!(read(&path).unwrap(), token());
        fs::write(&path, format!("before-{}", token())).unwrap();
        let error = read(&path).unwrap_err();
        assert_eq!(
            error,
            format!("the token file {} has no token", path.display())
        );
        assert!(
            !error.contains("before"),
            "a part of the file is in the error"
        );
    }

    #[test]
    fn write_makes_the_directory_and_the_mode() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("data").join("cli.token");
        write(&path, &token()).unwrap();
        assert_eq!(read(&path).unwrap(), token());
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn write_replaces_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cli.token");
        write(&path, &format!("{BASE}Q")).unwrap();
        write(&path, &format!("{BASE}R")).unwrap();
        assert_eq!(read(&path).unwrap(), format!("{BASE}R"));
    }

    #[test]
    fn read_gives_the_path_of_a_file_that_is_not_there() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("no.token");
        let error = read(&path).unwrap_err();
        assert!(
            error.starts_with(&format!("cannot read the token file {}:", path.display())),
            "{error}"
        );
    }
}

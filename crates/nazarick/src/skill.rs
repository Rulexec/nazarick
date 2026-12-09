//! The command `skill`: prints the skill page of Nazarick on stdout.
//!
//! The page is the file `skills/nazarick/SKILL.md` of the repository, in the binary at the
//! build. The command `nazarick-ctl skill --write` writes that file from the function
//! `skill_text` of the crate `nazarick-app`. This crate has no dependency on a crate
//! `nazarick-*` (see `Cargo.toml`), thus it reads no function of that crate: the test
//! `tests/skill.rs` of this crate checks that the page of the binary is the file, byte for
//! byte.
//!
//! The command needs no daemon, no config and no token. It is for the agents of the other
//! projects, and for a user who wants to know how to use Nazarick.

use std::io::{ErrorKind, Write};
use std::process::ExitCode;

/// The skill page, as the file `skills/nazarick/SKILL.md` of the repository has it.
pub(crate) const TEXT: &str = include_str!("../../../skills/nazarick/SKILL.md");

/// Runs the command `skill`: the page goes on stdout.
///
/// A closed pipe (`nazarick skill | head`) is not a failure: the reader got what it wanted,
/// and the exit code is 0. Each other error of the write gives `error: <message>` on stderr
/// and the exit code 1.
pub(crate) fn run() -> ExitCode {
    match std::io::stdout().lock().write_all(TEXT.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: cannot write the skill page on stdout: {error}");
            ExitCode::FAILURE
        }
    }
}

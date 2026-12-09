//! The command `skill`: prints the skill page of Nazarick (FR-58), or writes it to a file.
//! The command needs no daemon: `main` runs it before the client of the daemon opens.

use std::io::Write;
use std::path::Path;

use nazarick_app::use_cases::skill;
use nazarick_core::error::{Error, Result};

/// The arguments of `skill`.
pub struct SkillArgs {
    /// `true` to write the text to a file; `false` to print it on stdout.
    pub write: bool,
    /// The path of the file with `--write`: the default path, or the argument `--out`.
    pub out: String,
}

/// Prints the skill page on stdout, or writes it to the file `out` (and prints its path).
pub fn skill(out: &mut dyn Write, args: SkillArgs) -> Result<()> {
    let describe = skill::standalone_describe()?;
    let text = skill::skill_text(&describe);
    if !args.write {
        // The text ends with one line break, as the file does.
        out.write_all(text.as_bytes())
            .map_err(|error| Error::internal(format!("Cannot write on stdout: {error}")))?;
        return Ok(());
    }
    let path = Path::new(&args.out);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            Error::internal(format!(
                "Cannot make the directory of {0}: {error}",
                args.out
            ))
        })?;
    }
    std::fs::write(path, &text)
        .map_err(|error| Error::internal(format!("Cannot write {0}: {error}", args.out)))?;
    write_text(out, &args.out)
}

/// Writes `text` and one line break.
fn write_text(out: &mut dyn Write, text: &str) -> Result<()> {
    writeln!(out, "{text}")
        .map_err(|error| Error::internal(format!("Cannot write on stdout: {error}")))
}

//! The short pages of the web port, made with maud. Each text is escaped by maud.
//!
//! The pages of the base are the SPA: the daemon serves its files from `server.web_dir`
//! (`crates/nazarick-server/src/web/mod.rs`). maud makes the one page that needs no
//! frontend: the page that says that the frontend is not built.

use std::path::Path;

use maud::{DOCTYPE, Markup, html};

/// A short page with a title and a message. The lines of the message are kept.
pub fn message(title: &str, text: &str) -> Markup {
    html! {
        (DOCTYPE)
        html {
            head {
                meta charset="utf-8";
                title { (title) }
            }
            body style="font-family: system-ui, sans-serif; margin: 2rem; max-width: 40rem" {
                h1 { (title) }
                p style="white-space: pre-line" { (text) }
            }
        }
    }
}

/// The page of the status `503` when the frontend is not built. The page names the
/// directory that the daemon reads, and the two commands that build the frontend. The
/// daemon must restart after the build: it reads the presence of `index.html` at its start.
pub fn not_built(web_dir: &Path) -> Markup {
    let directory = web_dir.display();
    message(
        "The frontend is not built",
        &format!(
            "The daemon reads the directory {directory} and finds no file index.html there. \
             Build the frontend:\n\n  pnpm --dir web install\n  pnpm --dir web build\n\n\
             Then restart the daemon (nazarick-ctl serve).\n\n\
             The directory is the key `server.web_dir` of the config. Its default is the \
             directory `web` of the data directory."
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_of_a_frontend_that_is_not_built_names_the_directory_and_the_commands() {
        let page = not_built(Path::new("/tmp/web<dist>")).into_string();
        assert!(page.contains("/tmp/web&lt;dist&gt;"), "{page}");
        assert!(page.contains("pnpm --dir web install"), "{page}");
        assert!(page.contains("pnpm --dir web build"), "{page}");
    }

    #[test]
    fn a_message_escapes_its_text() {
        let page = message("Title", "a <b> & c").into_string();
        assert!(page.contains("<h1>Title</h1>"), "{page}");
        assert!(page.contains("a &lt;b&gt; &amp; c"), "{page}");
    }
}

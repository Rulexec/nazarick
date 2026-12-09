//! The transfer of Nazarick: the frontmatter, the block file format, the export, the import and
//! the import rules.
//!
//! The transfer moves items between the database and Markdown files.
//!
//! - [`frontmatter`] is the ordered map of the keys of a frontmatter.
//! - [`full`] has the types of the file format `nazarick-full`, the renderer of a file, its
//!   parser and the reader of an item of the store.
//! - [`export`] writes the files of an export profile, and [`report`] has its report.
//! - [`import_full`] lists and parses the files of a source, and imports the files of the
//!   format `nazarick-full` inside one transaction.
//! - [`import_markdown`] lists and parses the files of a `markdown` source, and imports them
//!   inside one transaction.
//! - [`markdown`] has the rules of a file of a `markdown` source, its links, and the
//!   alignment of the blocks for a re-import.

pub mod export;
pub mod frontmatter;
pub mod full;
pub mod import_full;
pub mod import_markdown;
pub mod markdown;
pub mod report;

//! The export of items to Markdown files (FR-48, FR-49).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use nazarick_core::config::{ExportFilter, ExportProfile, Flavor as ProfileFlavor};
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Gap, Item};
use nazarick_store::error_map::{io, json};
use nazarick_store::repo::items;
use nazarick_store::rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::full::{Flavor, FullItem, load_item, render_full};
use crate::report::{ExportReport, FileEntry, SkippedItem};

/// The path of the manifest, relative to the directory of the export.
pub const MANIFEST: &str = "_nazarick/manifest.json";

/// The reason of an item that is skipped because it has blocks and all of them are left
/// out: gated blocks without `--include-phantom`. An item with no block is not skipped.
pub const NO_COMMON_BLOCK: &str = "no_common_block";

/// The options of an export: the flags of the command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportOptions {
    /// `--include-phantom`: the blocks with a gate stay.
    pub include_phantom: bool,
    /// `--prune`: the files of the previous manifest that this run does not keep go.
    pub prune: bool,
    /// `--dry-run`: the run writes nothing.
    pub dry_run: bool,
}

/// The manifest of an export (`_nazarick/manifest.json`). It gives the id of the item of each
/// file of the export: the import uses it to resolve the links of the files.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    format: String,
    version: i64,
    profile: String,
    at: String,
    files: Vec<ManifestFile>,
}

impl Manifest {
    /// The id of the item of the file at `path` below the directory of the export, with `/`
    /// between the directories.
    pub fn id_of_path(&self, path: &str) -> Option<i64> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.id)
    }

    /// The id of the item of the file whose name is `name.md` when the export writes it with
    /// the name `{id}-{slug}.md` or another name: `name` is the name of a file with no
    /// directory and no `.md`. The first file in the order of the manifest agrees.
    pub fn id_of_name(&self, name: &str) -> Option<i64> {
        let name = format!("{name}.md");
        self.files
            .iter()
            .find(|file| file_name(&file.path) == name)
            .map(|file| file.id)
    }

    /// The number of the files of the manifest.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// `true` when the manifest has no file.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// The name of a file of the path, with no directory.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// One file of the manifest.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    path: String,
    id: i64,
    sha256: String,
}

/// One file of the export: its item, its path relative to `to`, and its content.
struct Draft {
    id: i64,
    path: PathBuf,
    bytes: Vec<u8>,
}

/// Runs the export (FR-48, FR-49): the selection, the render, the comparison with the files
/// that exist, the write of the files, the manifest and the prune. `now` is the time of the
/// manifest. A dry run stops after the comparison and writes nothing.
pub fn run_export(
    conn: &Connection,
    profile: &ExportProfile,
    options: &ExportOptions,
    now: &str,
) -> Result<ExportReport> {
    // Steps 1 and 2: the selection.
    let mut skipped_items = Vec::new();
    let mut selected: Vec<FullItem> = Vec::new();
    for item in select(conn, &profile.where_)? {
        let mut full = load_item(conn, item.id)?;
        let has_blocks = !full.blocks.is_empty();
        if !options.include_phantom {
            full.blocks.retain(|block| block.gate.is_none());
            if let Some(first) = full.blocks.first_mut() {
                first.gap_before = Gap::Blank;
            }
        }
        // An item that has blocks, but whose blocks are all left out, is skipped. An item
        // with an empty page has no block to lose: the export writes it.
        if has_blocks && full.blocks.is_empty() {
            skipped_items.push(SkippedItem {
                id: item.id.0,
                reason: NO_COMMON_BLOCK.to_string(),
            });
        } else {
            selected.push(full);
        }
    }

    // Step 3: the map `id -> path`, then the render of each file.
    let paths: BTreeMap<i64, PathBuf> = selected
        .iter()
        .map(|item| Ok((item.id, file_path(profile, item)?)))
        .collect::<Result<_>>()?;
    // Two items must not have the same file: the check is before any write.
    let mut seen: HashSet<&Path> = HashSet::new();
    for path in paths.values() {
        if !seen.insert(path) {
            return Err(Error::invalid(
                "file_name",
                format!("2 items have the same file: {}", path.display()),
            ));
        }
    }
    let flavor = flavor(profile);
    let drafts: Vec<Draft> = selected
        .iter()
        .map(|item| {
            let path = paths[&item.id].clone();
            let links = link_paths(&paths, item.id, &path);
            let text = render_full(item, flavor, &links);
            Ok(Draft {
                id: item.id,
                path,
                bytes: text.into_bytes(),
            })
        })
        .collect::<Result<_>>()?;

    // Step 4: the comparison with the files that exist.
    let mut report = ExportReport {
        profile: profile.name.clone(),
        flavor: flavor_name(flavor).to_string(),
        to: profile.to.clone(),
        dry_run: options.dry_run,
        written: Vec::new(),
        unchanged: Vec::new(),
        pruned: Vec::new(),
        skipped_items,
        items: selected.len(),
        blocks: selected.iter().map(|item| item.blocks.len()).sum(),
    };
    for draft in &drafts {
        let entry = FileEntry {
            id: draft.id,
            path: draft.path.clone(),
        };
        let same =
            fs::read(profile.to.join(&draft.path)).is_ok_and(|existing| existing == draft.bytes);
        if same {
            report.unchanged.push(entry);
        } else {
            report.written.push(entry);
        }
    }

    // Step 5: a dry run writes nothing.
    if options.dry_run {
        return Ok(report);
    }

    // Step 9: the previous manifest is read before the write of the new one.
    let previous = if options.prune {
        read_manifest(&profile.to)?
    } else {
        None
    };

    // Step 6: no write when the path of a file to write has a symbolic link.
    let manifest_path = Path::new(MANIFEST);
    let to_write: Vec<&Draft> = drafts
        .iter()
        .filter(|draft| report.written.iter().any(|entry| entry.id == draft.id))
        .collect();
    for draft in &to_write {
        check_no_symlink(&profile.to, &draft.path)?;
    }
    check_no_symlink(&profile.to, manifest_path)?;

    // Step 7: write each file of `written`.
    for draft in &to_write {
        write_file(&profile.to.join(&draft.path), &draft.bytes)?;
    }

    // Step 8: the manifest, with the files written and the files kept.
    let mut files: Vec<ManifestFile> = drafts
        .iter()
        .map(|draft| ManifestFile {
            path: portable(&draft.path),
            id: draft.id,
            sha256: sha256(&draft.bytes),
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let manifest = Manifest {
        format: "nazarick-manifest".to_string(),
        version: 1,
        profile: profile.name.clone(),
        at: now.to_string(),
        files,
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|error| json("The export cannot encode the manifest", error))?;
    write_file(&profile.to.join(manifest_path), json.as_bytes())?;

    // Step 9: the prune.
    if let Some(previous) = previous {
        let kept: HashSet<&str> = manifest
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        let mut pruned = Vec::new();
        for file in &previous.files {
            if kept.contains(file.path.as_str()) {
                continue;
            }
            let path = below_to(&profile.to, &file.path)?;
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(io(
                        "The export cannot delete a file of the previous manifest",
                        error,
                    ));
                }
            }
            pruned.push(PathBuf::from(file.path.clone()));
        }
        report.pruned = pruned;
    }
    Ok(report)
}

/// The selection of the export (FR-49): the items that agree with `where` and that are not
/// deleted, in the order of the ids.
fn select(conn: &Connection, filter: &ExportFilter) -> Result<Vec<Item>> {
    let all = items::list(
        conn,
        items::ItemFilter {
            not_deleted: true,
            ..Default::default()
        },
    )?;
    let mut selected: Vec<Item> = all
        .into_iter()
        .filter(|item| accepts(item, filter))
        .collect();
    selected.sort_by_key(|item| item.id);
    Ok(selected)
}

/// `true` when the item agrees with the filter. An empty list accepts each value.
fn accepts(item: &Item, filter: &ExportFilter) -> bool {
    let in_list = <[String]>::contains;
    (filter.kinds.is_empty() || filter.kinds.contains(&item.kind))
        && (filter.projects.is_empty()
            || item
                .project
                .as_ref()
                .is_some_and(|project| in_list(&filter.projects, project)))
        && (filter.sources.is_empty()
            || item
                .source
                .as_ref()
                .is_some_and(|source| in_list(&filter.sources, source)))
        && (filter.statuses.is_empty() || filter.statuses.contains(&item.status))
}

/// The flavor of the format `nazarick-full` for the flavor of the profile.
fn flavor(profile: &ExportProfile) -> Flavor {
    match profile.flavor {
        ProfileFlavor::Obsidian => Flavor::Obsidian,
        ProfileFlavor::Plain => Flavor::Plain,
    }
}

/// The name of the flavor for the report.
fn flavor_name(flavor: Flavor) -> &'static str {
    match flavor {
        Flavor::Obsidian => "obsidian",
        Flavor::Plain => "plain",
    }
}

/// The path of the file of `item`, relative to `to`, with the subfolder of its kind and the
/// pattern of the file name. A path that goes above `to` gives an error that names it.
fn file_path(profile: &ExportProfile, item: &FullItem) -> Result<PathBuf> {
    let subfolder = profile
        .layout
        .get(&item.kind)
        .cloned()
        .unwrap_or_else(|| item.kind.as_str().to_string());
    let name = profile
        .file_name
        .replace("{id}", &item.id.to_string())
        .replace("{slug}", &item.slug)
        .replace("{kind}", item.kind.as_str());
    let path = Path::new(&subfolder).join(&name);
    below(&profile.to, &path, "layout / file_name")
}

/// The components of `path` below `to`, or an error that names the path when a component
/// is a parent, a root or a prefix, or when the path is empty.
fn below(to: &Path, path: &Path, field: &str) -> Result<PathBuf> {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => result.push(part),
            Component::CurDir => {}
            _ => {
                return Err(Error::invalid(
                    field,
                    format!(
                        "The path `{}` is not below `{}`",
                        path.display(),
                        to.display()
                    ),
                ));
            }
        }
    }
    if result.as_os_str().is_empty() {
        return Err(Error::invalid(
            field,
            format!(
                "The path `{}` is not a file below `{}`",
                path.display(),
                to.display()
            ),
        ));
    }
    Ok(result)
}

/// The path of a file of a manifest, made absolute below `to`.
fn below_to(to: &Path, path: &str) -> Result<PathBuf> {
    let relative = below(to, Path::new(path), "manifest")?;
    Ok(to.join(relative))
}

/// The paths of each other item of the export, relative to the directory of the file of the
/// item `id`. An item in the same directory or below gives its relative path; an item above
/// or in another directory gives `../` for each directory to go up.
fn link_paths(paths: &BTreeMap<i64, PathBuf>, id: i64, own: &Path) -> HashMap<i64, String> {
    let own_dir: Vec<&OsStr> = own
        .parent()
        .map(|parent| parent.components().map(|part| part.as_os_str()).collect())
        .unwrap_or_default();
    paths
        .iter()
        .filter(|(other, _)| **other != id)
        .map(|(other, path)| {
            let parts: Vec<&OsStr> = path.components().map(|part| part.as_os_str()).collect();
            let common = own_dir
                .iter()
                .zip(&parts)
                .take_while(|(a, b)| a == b)
                .count();
            let mut text = String::new();
            for _ in common..own_dir.len() {
                text.push_str("../");
            }
            let rest: Vec<&str> = parts[common..]
                .iter()
                .filter_map(|part| part.to_str())
                .collect();
            text.push_str(&rest.join("/"));
            (*other, text)
        })
        .collect()
}

/// `true` when a component of the path `relative` below `to` is a symbolic link. The run
/// stops with an error that names the path.
fn check_no_symlink(to: &Path, relative: &Path) -> Result<()> {
    let mut current = to.to_path_buf();
    for component in relative.components() {
        if fs::symlink_metadata(&current).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(symlink_error(&current));
        }
        current.push(component);
    }
    if fs::symlink_metadata(&current).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(symlink_error(&current));
    }
    Ok(())
}

/// The error for a path with a symbolic link.
fn symlink_error(path: &Path) -> Error {
    Error::invalid(
        "to",
        format!(
            "The export does not write through a symbolic link: `{}`",
            path.display()
        ),
    )
}

/// Writes `bytes` to the file `path`: the directories are made, the content goes to a
/// temporary file of the same directory, then the rename.
fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| io("The export cannot make the directory of a file", error))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temporary = parent.join(format!(".{name}.nazarick-tmp"));
    let write = || -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    };
    write().map_err(|error| io("The export cannot write a file", error))
}

/// Reads the manifest of the export in the directory `to`, or `None` when it does not exist.
pub fn read_manifest(to: &Path) -> Result<Option<Manifest>> {
    let path = to.join(MANIFEST);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(io("The export cannot read the previous manifest", error));
        }
    };
    let manifest: Manifest = serde_json::from_slice(&bytes)
        .map_err(|error| json("The export cannot decode the previous manifest", error))?;
    if manifest.format != "nazarick-manifest" || manifest.version != 1 {
        return Err(Error::internal(format!(
            "The export cannot use the previous manifest `{}`: its format is not `nazarick-manifest` version 1",
            path.display()
        )));
    }
    Ok(Some(manifest))
}

/// The path with `/` between its directories.
fn portable(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The SHA-256 of `bytes`, in lowercase hex.
fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

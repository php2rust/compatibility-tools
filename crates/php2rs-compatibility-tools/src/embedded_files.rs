//! Files that are compiled into the program, with names under
//! `vendor://`, as a phar serves the files packed in it.
//!
//! A PHP application finds the files of its packages in `vendor/` on the
//! disk. A converted application has no such directory: a crate that
//! ports a package gives the files here with [`embed`], and the code that
//! PHP runs on them (`is_file()`, `is_dir()`, `file_get_contents()`, a
//! list of a directory) asks this module for the names of the scheme. The
//! files are the same in all threads, and they never change on the disk.
//!
//! Upstream: none

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, PoisonError, RwLock, RwLockReadGuard};

/// The scheme of the names.
pub const SCHEME: &str = "vendor";

const PREFIX: &[u8] = b"vendor://";

type Files = BTreeMap<Vec<u8>, Vec<u8>>;

static FILES: LazyLock<RwLock<Files>> = LazyLock::new(RwLock::default);

#[expect(
    clippy::disallowed_methods,
    reason = "a panic in another thread leaves the map whole"
)]
fn files() -> RwLockReadGuard<'static, Files> {
    FILES.read().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `name` has the scheme.
#[must_use]
pub fn is_embedded(name: &[u8]) -> bool {
    name.get(..PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(PREFIX))
}

/// The path after `vendor://`, without a `/` at its end, with its `.` and
/// `..` segments resolved, as the phar wrapper resolves them.
fn relative(name: &[u8]) -> Option<Vec<u8>> {
    if !is_embedded(name) {
        return None;
    }
    let mut segments: Vec<&[u8]> = Vec::new();
    for segment in name[PREFIX.len()..].split(|byte| *byte == b'/') {
        match segment {
            b"" | b"." => {}
            b".." => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    Some(segments.join(&b'/'))
}

/// Gives the program the file `path` (relative, with `/`, such as
/// `symfony/dependency-injection/Kernel/ServicesBundle.php`) with
/// `contents`, and returns its name (`vendor://` and the path). The same
/// path again replaces the contents.
#[expect(
    clippy::disallowed_methods,
    reason = "a panic in another thread leaves the map whole"
)]
pub fn embed(path: &str, contents: &[u8]) -> String {
    let path = path.trim_matches('/');
    FILES
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.as_bytes().to_vec(), contents.to_vec());
    format!("{SCHEME}://{path}")
}

/// The name of the embedded file or directory with its `.` and `..`
/// segments resolved and no `/` at its end; another name as it is. Code
/// that keeps something for each path uses it, so that
/// `vendor://a/src/../config/x.php` and `vendor://a/config/x.php` are one
/// file, as they are for PHP.
#[must_use]
pub fn resolve(name: &str) -> String {
    relative(name.as_bytes()).map_or_else(
        || name.to_owned(),
        |path| format!("{SCHEME}://{}", String::from_utf8_lossy(&path)),
    )
}

/// The contents of an embedded file.
#[must_use]
pub fn read(name: &[u8]) -> Option<Vec<u8>> {
    files().get(&relative(name)?).cloned()
}

/// Whether `name` is an embedded file.
#[must_use]
pub fn is_file(name: &[u8]) -> bool {
    relative(name).is_some_and(|path| files().contains_key(&path))
}

/// Whether `name` is a directory with an embedded file below it, or the
/// root of the scheme.
#[must_use]
pub fn is_dir(name: &[u8]) -> bool {
    read_dir(name).is_some()
}

/// The names of the files and directories directly in the directory
/// `name`, sorted; `None` when it is not a directory.
#[must_use]
pub fn read_dir(name: &[u8]) -> Option<Vec<Vec<u8>>> {
    let directory = relative(name)?;
    let names: BTreeSet<Vec<u8>> = below(&directory)
        .iter()
        .filter_map(|path| path.split(|byte| *byte == b'/').next())
        .map(<[u8]>::to_vec)
        .collect();
    (!names.is_empty() || directory.is_empty()).then(|| names.into_iter().collect())
}

/// The paths of all files below the directory `name`, sorted, each one
/// relative to it; `None` when it is not a directory.
#[must_use]
pub fn files_below(name: &[u8]) -> Option<Vec<Vec<u8>>> {
    let directory = relative(name)?;
    let paths = below(&directory);
    (!paths.is_empty() || directory.is_empty()).then_some(paths)
}

fn below(directory: &[u8]) -> Vec<Vec<u8>> {
    let mut prefix = directory.to_vec();
    if !prefix.is_empty() {
        prefix.push(b'/');
    }
    files()
        .range(prefix.clone()..)
        .map_while(|(path, _)| path.strip_prefix(prefix.as_slice()))
        .map(<[u8]>::to_vec)
        .collect()
}

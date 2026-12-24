//! File paths: PHP's byte-string paths and the standard library's
//! [`Path`]/[`PathBuf`], and PHP's `basename()` and `dirname()`.
//!
//! PHP keeps a path as a byte string and `DIRECTORY_SEPARATOR` is `/` on
//! Linux, the system the recorded vectors come from. The crates keep that
//! form for every path PHP shows (messages, return values, keys), and use
//! [`Path`]/[`PathBuf`] for every call to the operating system. This module
//! is the one place that converts between the two, so no crate needs its
//! own `#[cfg(unix)]` code for it.
//!
//! - On Unix the conversion is exact in both directions (`OsStr` is bytes).
//! - On other systems a path must be UTF-8 to name a file: [`to_path`]
//!   gives `None` for other bytes, so a caller never opens a file whose
//!   name was changed by a lossy conversion. [`from_path`] replaces a name
//!   that is not Unicode with U+FFFD, as only such a name can be shown.
//!
//! On Windows, `basename()` and `dirname()` read both `/` and `\` as
//! separators, as the PHP manual says for that system. [`realpath`] gives
//! `/`, the separator the crates show on every system.
//!
//! Upstream: none

use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::str;

/// The [`PathBuf`] for PHP's path bytes, for a call to the system.
/// `None` on systems other than Unix when the bytes are not UTF-8.
/// An empty path gives an empty [`PathBuf`]; callers that treat `""` as
/// no file check for it first.
pub fn to_path(bytes: &[u8]) -> Option<PathBuf> {
    to_os_str(bytes).map(PathBuf::from)
}

/// The [`OsStr`] for PHP's bytes: a path, a program argument or an
/// environment value. `None` on systems other than Unix when the bytes
/// are not UTF-8.
#[cfg_attr(
    unix,
    expect(
        clippy::unnecessary_wraps,
        reason = "always `Some` on Unix; other systems return `None` for bytes that are not UTF-8"
    )
)]
pub fn to_os_str(bytes: &[u8]) -> Option<&OsStr> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    {
        str::from_utf8(bytes).ok().map(OsStr::new)
    }
}

/// The bytes PHP has for a path the system gave.
pub fn from_path(path: &Path) -> Vec<u8> {
    from_os_str(path.as_os_str())
}

/// The bytes PHP has for a string the system gave (a path, an argument,
/// an environment value).
pub fn from_os_str(s: &OsStr) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        s.as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        s.to_string_lossy().into_owned().into_bytes()
    }
}

/// [`from_os_str`] for an owned string, without a copy on Unix.
pub fn from_os_string(s: OsString) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        s.into_vec()
    }
    #[cfg(not(unix))]
    {
        // Valid Unicode without a copy; otherwise as `from_os_str`.
        match s.into_string() {
            Ok(text) => text.into_bytes(),
            Err(s) => from_os_str(&s),
        }
    }
}

/// PHP's `realpath($path)`: the absolute path of an existing file without
/// links, `.` or `..`; `None` for PHP's `false`. As in PHP, `''` is the
/// current directory.
///
/// Windows' canonical paths start with `\\?\` (`\\?\UNC\` for a share).
/// PHP's do not, and Windows reads no `/` after that prefix, so it is
/// removed.
pub fn realpath(path: &[u8]) -> Option<Vec<u8>> {
    let path = if path.is_empty() { b"." } else { path };
    let real = from_os_string(to_path(path)?.canonicalize().ok()?.into_os_string());
    if !cfg!(windows) {
        return Some(real);
    }
    let mut shown = if let Some(share) = real.strip_prefix(br"\\?\UNC\") {
        [br"\\", share].concat()
    } else {
        real.strip_prefix(br"\\?\").unwrap_or(&real).to_vec()
    };
    for c in &mut shown {
        if *c == b'\\' {
            *c = b'/';
        }
    }
    Some(shown)
}

/// Whether PHP's path functions read this byte as a directory separator:
/// `/`, and on Windows also `\`.
pub const fn is_separator(c: u8) -> bool {
    c == b'/' || (cfg!(windows) && c == b'\\')
}

/// The bytes of [`basename`] in the path.
fn basename_range(path: &[u8]) -> Range<usize> {
    let end = path
        .iter()
        .rposition(|&c| !is_separator(c))
        .map_or(0, |i| i + 1);
    let start = path[..end]
        .iter()
        .rposition(|&c| is_separator(c))
        .map_or(0, |i| i + 1);
    start..end
}

/// PHP's `basename($path)` (no suffix): the part after the last separator
/// ([`is_separator`]), trailing separators ignored. `basename('/')` is
/// `''`.
pub fn basename(path: &[u8]) -> &[u8] {
    &path[basename_range(path)]
}

/// PHP extension of a basename, including leading dots.
pub fn basename_extension(name: &[u8]) -> &[u8] {
    name.iter()
        .rposition(|&c| c == b'.')
        .map_or(b"".as_slice(), |at| &name[at + 1..])
}

/// PHP extension of a path, after applying PHP basename rules.
pub fn pathinfo_extension(path: &[u8]) -> &[u8] {
    basename_extension(basename(path))
}

/// [`basename`] of a UTF-8 path. The result is UTF-8, as separators are
/// ASCII.
pub fn basename_str(path: &str) -> &str {
    &path[basename_range(path.as_bytes())]
}

/// The length of a Windows drive (`C:`) at the start of the path, else 0.
const fn drive_len(path: &[u8]) -> usize {
    match path {
        [letter, b':', ..] if cfg!(windows) && letter.is_ascii_alphabetic() => 2,
        _ => 0,
    }
}

/// PHP's `dirname($path)` (one level): the path without its last part and
/// the separator ([`is_separator`]) before it. `'.'` when no separator is
/// left, the separator for a path at the root, and `''` for `''`. On
/// Windows the drive stays: `C:/` for `C:/x` and for `C:/`.
pub fn dirname(path: &[u8]) -> Vec<u8> {
    let (drive, path) = path.split_at(drive_len(path));
    if path.is_empty() {
        return drive.to_vec();
    }
    let name = basename_range(path);
    let dir = &path[..name.start];
    let end = dir
        .iter()
        .rposition(|&c| !is_separator(c))
        .map_or(0, |i| i + 1);
    let dir: &[u8] = match (end, path[0]) {
        (0, first) if is_separator(first) => &path[..1],
        (0, _) => b".",
        _ => &path[..end],
    };
    [drive, dir].concat()
}

/// [`dirname`] of a UTF-8 path. The result is UTF-8, as separators are
/// ASCII.
pub fn dirname_str(path: &str) -> String {
    let dir = dirname(path.as_bytes());
    // `dir` is a prefix of `path` cut before a separator, and "/" or "."
    String::from_utf8(dir).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    // [path, basename(path), dirname(path)] as PHP 8.4 gives them on Linux
    // (PHP manual; the old copies in finder and filesystem agreed). Not yet
    // recorded in the oracle.
    const CASES: &[(&str, &str, &str)] = &[
        ("", "", ""),
        ("/", "", "/"),
        ("//", "", "/"),
        ("a", "a", "."),
        ("a/", "a", "."),
        ("/a", "a", "/"),
        ("/a/", "a", "/"),
        ("//a", "a", "/"),
        ("a//b", "b", "a"),
        ("/a/b", "b", "/a"),
        ("/a/b/", "b", "/a"),
        ("a/b//", "b", "a"),
        (".", ".", "."),
        ("..", "..", "."),
        ("/é/ü", "ü", "/é"),
    ];

    #[test]
    fn basename_and_dirname() {
        for &(path, base, dir) in CASES.iter().chain(SYSTEM_CASES) {
            assert_eq!(
                base.as_bytes(),
                basename(path.as_bytes()),
                "basename({path:?})"
            );
            assert_eq!(base, basename_str(path), "basename({path:?})");
            assert_eq!(
                dir.as_bytes(),
                dirname(path.as_bytes()),
                "dirname({path:?})"
            );
            assert_eq!(dir, dirname_str(path), "dirname({path:?})");
        }
    }

    // The same columns where the systems differ. Windows: the PHP manual
    // ("both slash (/) and backslash (\) are used as directory separator
    // character"); the oracle is Linux and cannot record it.
    #[cfg(unix)]
    const SYSTEM_CASES: &[(&str, &str, &str)] = &[
        (r"a\b", r"a\b", "."),
        (r"C:\a\b", r"C:\a\b", "."),
        ("C:/a", "a", "C:"),
    ];
    #[cfg(windows)]
    const SYSTEM_CASES: &[(&str, &str, &str)] = &[
        (r"a\b", "b", "a"),
        (r"C:\a\b", "b", r"C:\a"),
        (r"C:\a/b\", "b", r"C:\a"),
        ("C:/a", "a", "C:/"),
        (r"C:\a", "a", r"C:\"),
    ];

    #[cfg(windows)]
    #[test]
    fn dirname_of_a_drive_is_the_drive() {
        assert_eq!("C:/", dirname_str("C:/"));
        assert_eq!(r"C:\", dirname_str(r"C:\"));
    }

    #[test]
    fn realpath_has_no_verbatim_prefix() {
        let here = realpath(b"").unwrap_or_default();
        assert_ne!(b"".as_slice(), here);
        assert!(!here.starts_with(br"\"), "{}", here.escape_ascii());
        assert_eq!(Some(here.clone()), realpath(b"."));
        // a part added with `/` names the file
        let manifest = [here.as_slice(), b"/Cargo.toml"].concat();
        assert_eq!(Some(manifest.clone()), realpath(&manifest));
        assert_eq!(None, realpath(b"no/such/file"));
    }

    #[test]
    fn round_trip() {
        for path in ["", "/tmp/a b", "relative/é", "C:/x"] {
            let p = to_path(path.as_bytes()).unwrap_or_default();
            assert_eq!(path.as_bytes(), from_path(&p));
            assert_eq!(path.as_bytes(), from_os_string(p.into_os_string()));
        }
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_bytes_are_kept_on_unix() {
        let bytes = b"/tmp/\xff\xfe";
        let p = to_path(bytes).unwrap_or_default();
        assert_eq!(bytes.to_vec(), from_path(&p));
    }

    #[cfg(not(unix))]
    #[test]
    fn non_utf8_bytes_name_no_file_elsewhere() {
        assert_eq!(None, to_path(b"/tmp/\xff\xfe"));
    }
}

#[cfg(test)]
mod extension_tests {
    use super::*;

    #[test]
    fn extension_preserves_php_dot_rules() {
        assert_eq!(basename_extension(b".env"), b"env");
        assert_eq!(basename_extension(b"name."), b"");
        assert_eq!(pathinfo_extension(b"/dir.with.dot/file"), b"");
        assert_eq!(pathinfo_extension(b"/dir/file.tar.gz"), b"gz");
    }
}

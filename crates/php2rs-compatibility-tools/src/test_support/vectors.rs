//! Vectors recorded from PHP: the JSON files that a recorder in
//! `oracle/recorders` writes, through `scripts/record.sh`, into a crate's
//! `tests/data` directory.
//!
//! This module reads the JSON layer only: files, paths inside them, data
//! provider rows, and the recorders' scalar encodings (base64 and hex byte
//! strings, `["throws", class, message]`). Decoding a recorded PHP value
//! into a `crate::value::Value` stays in `php2rs_compatibility_tools::value` (feature `vectors`),
//! so this crate does not depend on it.
//!
//! Upstream: none

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::{error, fmt, fs, io};

use serde_json::Value as Json;

use crate::test_support::exception::Thrown;

/// Why a recorded file or value could not be read.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The file could not be read (missing: not recorded yet).
    Io { path: PathBuf, source: io::Error },
    /// The file is not valid JSON.
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    /// No value at this path inside the document.
    Missing { path: String },
    /// The value does not have the expected shape.
    Shape {
        expected: &'static str,
        found: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } if source.kind() == io::ErrorKind::NotFound => write!(
                f,
                "{}: {source} (record it with scripts/record.sh)",
                path.display()
            ),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Json { path, source } => write!(f, "{}: invalid JSON: {source}", path.display()),
            Self::Missing { path } => write!(f, "no recorded value at {path}"),
            Self::Shape { expected, found } => write!(f, "expected {expected}, found {found}"),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            Self::Missing { .. } | Self::Shape { .. } => None,
        }
    }
}

fn shape(expected: &'static str, found: &Json) -> Error {
    let mut text = found.to_string();
    if text.len() > 80 {
        let mut end = 77;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("...");
    }
    Error::Shape {
        expected,
        found: text,
    }
}

static LOADED: Mutex<BTreeMap<PathBuf, &'static Json>> = Mutex::new(BTreeMap::new());

fn loaded() -> MutexGuard<'static, BTreeMap<PathBuf, &'static Json>> {
    loop {
        match LOADED.lock() {
            Ok(guard) => return guard,
            // Only a panic while inserting poisons the map; the entries
            // already in it are whole documents.
            Err(_) => LOADED.clear_poison(),
        }
    }
}

/// Reads and parses a recorded JSON file once per test process; later
/// calls with the same path return the same document.
///
/// Use [`data_path!`](crate::test_support::data_path) or [`vectors!`](macro@crate::test_support::vectors)
/// for a file in the calling crate's `tests/data`.
pub fn load(path: impl AsRef<Path>) -> Result<&'static Json, Error> {
    let path = path.as_ref();
    if let Some(json) = loaded().get(path) {
        return Ok(json);
    }
    let text = fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    let json: Json = serde_json::from_str(&text).map_err(|source| Error::Json {
        path: path.to_owned(),
        source,
    })?;
    // Another test may have loaded it meanwhile: keep the first copy.
    Ok(*loaded()
        .entry(path.to_owned())
        .or_insert_with(|| Box::leak(Box::new(json))))
}

/// The value at `path` inside `json`: object keys, or indexes into arrays.
///
/// ```
/// use php2rs_compatibility_tools::test_support::vectors::lookup;
/// let json = serde_json::json!({"providers": {"FooTest": {"rows": [1, 2]}}});
/// assert_eq!(lookup(&json, &["providers", "FooTest", "rows", "1"]).unwrap(), 2);
/// ```
pub fn lookup<'a>(json: &'a Json, path: &[&str]) -> Result<&'a Json, Error> {
    let mut value = json;
    for (depth, segment) in path.iter().enumerate() {
        let next = match value {
            Json::Object(map) => map.get(*segment),
            Json::Array(items) => segment.parse::<usize>().ok().and_then(|i| items.get(i)),
            _ => None,
        };
        value = next.ok_or_else(|| Error::Missing {
            path: path[..=depth].join(" > "),
        })?;
    }
    Ok(value)
}

/// One row of a recorded data provider: PHPUnit's data set name and the
/// arguments as recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The data set name: the provider's key, or `#<index>` for a list,
    /// as PHPUnit names them ("with data set #0").
    pub name: String,
    pub args: Vec<Json>,
}

impl Row {
    /// The argument at `index`.
    pub fn arg(&self, index: usize) -> Result<&Json, Error> {
        self.args.get(index).ok_or_else(|| Error::Missing {
            path: format!("{} > argument {index}", self.name),
        })
    }
}

fn args(json: &Json) -> Result<Vec<Json>, Error> {
    json.as_array()
        .cloned()
        .ok_or_else(|| shape("an argument list", json))
}

/// Rows recorded with their data set names: either an object
/// `{"name": [args...]}` or a list of `[name, [args...]]` pairs (names may
/// be integers, as PHP's list keys are).
pub fn named_rows(json: &Json) -> Result<Vec<Row>, Error> {
    match json {
        Json::Object(map) => map
            .iter()
            .map(|(name, row)| {
                Ok(Row {
                    name: name.clone(),
                    args: args(row)?,
                })
            })
            .collect(),
        Json::Array(rows) => rows
            .iter()
            .map(|row| match row.as_array().map(Vec::as_slice) {
                Some([Json::String(name), row]) => Ok(Row {
                    name: name.clone(),
                    args: args(row)?,
                }),
                Some([Json::Number(index), row]) => Ok(Row {
                    name: format!("#{index}"),
                    args: args(row)?,
                }),
                _ => Err(shape("a [name, [arguments]] row", row)),
            })
            .collect(),
        _ => Err(shape("named provider rows", json)),
    }
}

/// Rows recorded as a plain list of argument lists, named `#0`, `#1`, ...
pub fn rows(json: &Json) -> Result<Vec<Row>, Error> {
    json.as_array()
        .ok_or_else(|| shape("a list of rows", json))?
        .iter()
        .enumerate()
        .map(|(index, row)| {
            Ok(Row {
                name: format!("#{index}"),
                args: args(row)?,
            })
        })
        .collect()
}

/// The rows of `class::method`'s data provider in the recorders' common
/// layout, `{"providers": {class: {method: {"rows": [[name, [args]]]}}}}`.
pub fn provider(json: &Json, class: &str, method: &str) -> Result<Vec<Row>, Error> {
    named_rows(lookup(json, &["providers", class, method, "rows"])?)
}

fn text(json: &Json) -> Result<&str, Error> {
    json.as_str().ok_or_else(|| shape("a string", json))
}

/// Decodes the recorders' base64 (`base64_encode()` output) to bytes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a base64 digit is below 64, and the byte is the low byte"
)]
pub fn base64(json: &Json) -> Result<Vec<u8>, Error> {
    let encoded = text(json)?;
    let mut out = Vec::with_capacity(encoded.len() / 4 * 3);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for c in encoded.bytes().filter(|&c| c != b'=') {
        let digit = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(shape("base64", json)),
        };
        buffer = (buffer << 6) | u32::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// Decodes the recorders' hex (`bin2hex()` output) to bytes.
pub fn hex(json: &Json) -> Result<Vec<u8>, Error> {
    let encoded = text(json)?.as_bytes();
    if encoded.len() % 2 != 0 {
        return Err(shape("hex with an even length", json));
    }
    encoded
        .as_chunks()
        .0
        .iter()
        .map(|&[high, low]| {
            let digit = |c: u8| char::from(c).to_digit(16);
            digit(high)
                .zip(digit(low))
                .and_then(|(high, low)| u8::try_from(high * 16 + low).ok())
                .ok_or_else(|| shape("hex", json))
        })
        .collect()
}

/// The bytes of a typed recorded string, `["string", "<base64>"]` in
/// `oracle/recorders/lib/typed.php`'s format.
pub fn string_bytes(json: &Json) -> Result<Vec<u8>, Error> {
    match json.as_array().map(Vec::as_slice) {
        Some([tag, encoded]) if tag == "string" => base64(encoded),
        _ => Err(shape(r#"["string", "<base64>"]"#, json)),
    }
}

/// A recorded exception, `["throws", class, message]`; `None` when `json`
/// is a recorded value instead.
pub fn thrown(json: &Json) -> Result<Option<Thrown>, Error> {
    match json.as_array().map(Vec::as_slice) {
        Some([tag, class, message]) if tag == "throws" => {
            Ok(Some(Thrown::new(text(class)?, text(message)?)))
        }
        _ => Ok(None),
    }
}

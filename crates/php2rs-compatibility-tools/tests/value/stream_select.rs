//! `stream_select()` with `$read` alone and a user wrapper's
//! `stream_cast()`, against the answers PHP 8.4.27 gave in the oracle
//! (`tests/data/stream_select.json`,
//! `oracle/recorders/php_value_stream_select.php`): the result, the streams
//! left in `$read`, the calls of `stream_cast()`, the warnings and the
//! exception.
//!
//! Upstream: none

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers; a panic is a test failure"
)]

use std::cell::RefCell;
use std::sync::Mutex;

use php2rs_compatibility_tools::value::error_handler::{self, E_ALL, Handler};
use php2rs_compatibility_tools::value::stream::{self, Resource, SEEK_END};
use php2rs_compatibility_tools::value::stream_wrapper::{
    Answer, MethodError, StreamWrapper, stream_wrapper_register,
};
use php2rs_compatibility_tools::value::{PhpArray, Thrown};
use rstest::rstest;
use serde_json::{Value as Json, json};

thread_local! {
    static EVENTS: RefCell<Vec<Json>> = const { RefCell::new(Vec::new()) };
    /// The streams given to `stream_select()`.
    static STREAMS: RefCell<Vec<Resource>> = const { RefCell::new(Vec::new()) };
}

/// The recorder's class `Cast`.
#[derive(Default)]
struct Cast {
    kind: Mutex<String>,
    same: Mutex<Option<Resource>>,
}

impl StreamWrapper for Cast {
    fn stream_open(&self, path: &[u8], _mode: &[u8]) -> Answer<bool> {
        *self.kind.lock().unwrap() = String::from_utf8_lossy(&path["cast://".len()..]).into_owned();
        Ok(true)
    }

    fn stream_read(&self, _count: usize) -> Answer<Option<Vec<u8>>> {
        Ok(Some(b"abcdef".to_vec()))
    }

    fn stream_eof(&self) -> Answer<bool> {
        Ok(false)
    }

    fn stream_cast(&self, cast_as: i64) -> Answer<Option<Resource>> {
        let kind = self.kind.lock().unwrap().clone();
        EVENTS.with_borrow_mut(|events| events.push(json!(["cast", kind, cast_as])));
        let mut parts = kind.split('/');
        Ok(Some(match parts.next().unwrap() {
            "false" | "null" => return Ok(None),
            "throws" => {
                return Err(MethodError::Thrown(Thrown::new(
                    "RuntimeException",
                    "cast",
                    3,
                )));
            }
            "self" => STREAMS.with_borrow(|streams| streams[0].clone()),
            "other" => open("cast://temp"),
            "other-false" => open("cast://false"),
            "same" => self
                .same
                .lock()
                .unwrap()
                .get_or_insert_with(|| open(parts.next().unwrap()))
                .clone(),
            kind => open(kind),
        }))
    }
}

/// The recorder's class `NoCast`.
struct NoCast;

impl StreamWrapper for NoCast {
    fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
        Ok(true)
    }
}

/// Opens a stream of the recorder's `kind`.
fn open(kind: &str) -> Resource {
    let (name, data): (&str, &[u8]) = match kind {
        "temp" => ("php://temp", b""),
        "temp-data" => ("php://temp", b"abc"),
        "memory" | "closed" => ("php://memory", b""),
        "data" => ("data:,abc", b""),
        "file" | "file-end" => (concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"), b""),
        "nocast" => ("nocast://x", b""),
        "context" => return stream::stream_context_create(&PhpArray::new()).unwrap(),
        name => (name, b""),
    };
    let mode: &[u8] = if name.starts_with("php:") {
        b"r+"
    } else {
        b"r"
    };
    let opened = stream::fopen_with_context(name.as_bytes(), mode, None)
        .unwrap()
        .unwrap();
    if !data.is_empty() {
        stream::fwrite(&opened, data).unwrap();
    }
    match kind {
        "file-end" => assert_eq!(0, stream::fseek(&opened, 0, SEEK_END).unwrap()),
        "closed" => assert!(stream::fclose(&opened).unwrap()),
        _ => {}
    }
    opened
}

#[expect(clippy::unnecessary_wraps, reason = "the signature of a handler")]
fn note_error(error: &error_handler::Error) -> Result<bool, Thrown> {
    EVENTS.with_borrow_mut(|events| events.push(json!(["error", 2, error.message.to_string()])));
    Ok(true)
}

/// Whether the case has a `stream_cast()` that returns no resource and not
/// false, which the trait cannot.
fn has_other_value(kinds: &[&str]) -> bool {
    kinds
        .iter()
        .any(|kind| ["cast://true", "cast://int", "cast://string"].contains(kind))
}

/// Whether the case opens `php://temp/maxmemory:0`, which `fopen()` refuses.
fn has_refused_stream(kinds: &[&str]) -> bool {
    kinds.iter().any(|kind| kind.ends_with("temp-small"))
}

#[rstest]
fn stream_of_the_left_out_cases_is_refused() {
    assert!(stream::fopen(b"php://temp/maxmemory:0", b"r+").is_err());
}

#[rstest]
fn recorded_calls() {
    assert!(stream_wrapper_register("cast", "Cast", |_| Box::new(Cast::default())).unwrap());
    assert!(stream_wrapper_register("nocast", "NoCast", |_| Box::new(NoCast)).unwrap());
    let recorded: Json = serde_json::from_str(include_str!("data/stream_select.json")).unwrap();
    let mut compared = 0;
    for case in recorded["cases"].as_array().unwrap() {
        let kinds: Vec<&str> = case["streams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|kind| kind.as_str().unwrap())
            .collect();
        if has_other_value(&kinds) || has_refused_stream(&kinds) {
            continue;
        }
        let streams: Vec<_> = kinds.iter().map(|kind| open(kind)).collect();
        let last = streams.len().wrapping_sub(1);
        for (i, opened) in streams.iter().enumerate() {
            let buffered = match case["state"].as_str().unwrap() {
                "buffered all" => true,
                "buffered first" => i == 0,
                "buffered last" => i == last,
                _ => false,
            };
            if buffered {
                // That of a closed stream, and of NoCast, gives nothing.
                let _ = stream::fread(opened, 1);
            }
        }
        STREAMS.set(streams.clone());
        EVENTS.take();
        error_handler::set_error_handler(Some(Handler::new(note_error)), E_ALL);
        let mut read = streams.clone();
        let answer = match stream::stream_select(&mut read, Some(0), 0) {
            Ok(count) => json!(["result", count]),
            Err(e) => json!(["thrown", e.class, e.message.to_string(), e.code]),
        };
        error_handler::restore_error_handler();
        let left: Vec<usize> = (0..streams.len())
            .filter(|&i| read.iter().any(|stream| stream.same(&streams[i])))
            .collect();
        assert_eq!(
            json!([case["events"], case["answer"], case["left"]]),
            json!([EVENTS.take(), answer, left]),
            "{case}"
        );
        compared += 1;
    }
    STREAMS.take();
    assert_eq!(81, compared);
}

//! `stream_get_line()`, `fgets()`, `stream_set_timeout()` and `stream_set_blocking()`
//! in `php2rs_compatibility_tools::value::stream` against the answers PHP 8.4.27 gave in the
//! oracle (`tests/data/stream_lines.json`,
//! `oracle/recorders/php_value_stream_lines.php`): the same calls on the
//! same streams, with `ftell()`, `feof()` and the warnings after each.
//!
//! Upstream: none

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers; a panic is a test failure"
)]

use std::{env, fs, process};

use php2rs_compatibility_tools::value::stream::{self, Resource, SEEK_SET};
use php2rs_compatibility_tools::value::{PhpString, Thrown, base64};
use rstest::rstest;
use serde_json::{Value as Json, json};

fn text(bytes: Option<&PhpString>) -> Json {
    bytes.map_or(Json::Bool(false), |bytes| json!(bytes.to_string()))
}

/// Opens the stream of a case, as `open()` in the recorder does.
fn open(kind: &str, data: &[u8], path: &str) -> Resource {
    match kind {
        "data" => {
            let uri = format!("data:text/plain;base64,{}", base64::encode(data));
            stream::fopen(uri.as_bytes(), b"r").unwrap().unwrap()
        }
        "file" => {
            fs::write(path, data).unwrap();
            stream::fopen(path.as_bytes(), b"r+").unwrap().unwrap()
        }
        _ => {
            let name = if kind == "closed" {
                "php://memory"
            } else {
                kind
            };
            let opened = stream::fopen(name.as_bytes(), b"r+").unwrap().unwrap();
            stream::fwrite(&opened, data).unwrap();
            stream::rewind(&opened).unwrap();
            if kind == "closed" {
                stream::fclose(&opened).unwrap();
            }
            opened
        }
    }
}

fn run(opened: &Resource, call: &Json) -> Result<Json, Thrown> {
    let int = |n: usize| call[n].as_i64().unwrap();
    Ok(match call[0].as_str().unwrap() {
        "line" => {
            let ending = call[2].as_str().unwrap().as_bytes();
            text(stream::stream_get_line(opened, int(1), ending)?.as_ref())
        }
        "gets" => text(stream::fgets(opened, call.get(1).and_then(Json::as_i64))?.as_ref()),
        "timeout" => json!(stream::stream_set_timeout(opened, int(1), int(2))?),
        "blocking" => {
            json!(stream::stream_set_blocking(
                opened,
                call[1].as_bool().unwrap()
            )?)
        }
        "read" => text(stream::fread(opened, int(1))?.as_ref()),
        "seek" => json!(stream::fseek(opened, int(1), SEEK_SET)?),
        other => panic!("{other}"),
    })
}

#[rstest]
fn recorded_calls() {
    let recorded: Json = serde_json::from_str(include_str!("data/stream_lines.json")).unwrap();
    let path = env::temp_dir().join(format!("php2rust-lines-{}", process::id()));
    let path = path.to_str().unwrap();
    for case in recorded["cases"].as_array().unwrap() {
        let kind = case["stream"].as_str().unwrap();
        let opened = open(kind, case["data"].as_str().unwrap().as_bytes(), path);
        let calls = case["calls"].as_array().unwrap();
        for (call, answer) in calls.iter().zip(case["answers"].as_array().unwrap()) {
            stream::take_warnings();
            let given =
                run(&opened, call).unwrap_or_else(|e| json!([e.class, e.message.to_string()]));
            let warnings = stream::take_warnings();
            let tell = stream::ftell(&opened).ok().flatten();
            let eof = stream::feof(&opened).ok();
            assert_eq!(
                *answer,
                json!([given, tell, eof, warnings]),
                "{call} of {case}"
            );
        }
    }
    fs::remove_file(path).unwrap();
}

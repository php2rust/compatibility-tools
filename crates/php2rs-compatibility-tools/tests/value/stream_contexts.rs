//! The options of a stream's context (`stream_context_set_option()`,
//! `stream_context_set_options()`, `stream_context_get_options()` in
//! `php2rs_compatibility_tools::value::stream`) against the answers PHP 8.4.27 gave in the
//! oracle (`tests/data/stream_contexts.json`,
//! `oracle/recorders/php_value_stream_contexts.php`): each case opens a
//! stream and runs its steps; each step gives PHP's answer, warnings and
//! exception.
//!
//! Upstream: none

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers; a panic is a test failure"
)]

use std::slice;

use php2rs_compatibility_tools::value::stream::{
    self, Resource, WrapperOrOptions, fclose, fopen, stream_context_get_options,
    stream_context_set_option, stream_context_set_options, stream_get_meta_data,
};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, var_dump, vectors};
use rstest::{fixture, rstest};
use serde_json::{Value as Json, json};

#[fixture]
fn recorded() -> Vec<Json> {
    serde_json::from_str::<Json>(include_str!("data/stream_contexts.json"))
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn arg(step: &Json, n: usize) -> Value {
    vectors::decode(&step[n]).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    match value {
        Value::String(s) => s.as_bytes().to_vec(),
        other => panic!("not a string: {other:?}"),
    }
}

fn array(value: &Value) -> PhpArray {
    match value {
        Value::Array(a) => a.clone(),
        other => panic!("not an array: {other:?}"),
    }
}

/// Runs one recorded step, as `run()` in the recorder does.
fn run(step: &Json, f: &Resource) -> Result<Value, Thrown> {
    let op = step[0].as_str().unwrap();
    Ok(match op {
        "set" => {
            let wrapper = bytes(&arg(step, 1));
            let option = bytes(&arg(step, 2));
            stream_context_set_option(
                f,
                WrapperOrOptions::Wrapper(&wrapper),
                Some(&option),
                Some(arg(step, 3)),
            )?
            .into()
        }
        "set3" => {
            let wrapper = bytes(&arg(step, 1));
            let option = bytes(&arg(step, 2));
            stream_context_set_option(f, WrapperOrOptions::Wrapper(&wrapper), Some(&option), None)?
                .into()
        }
        "set_array" => {
            let options = array(&arg(step, 1));
            stream_context_set_option(f, WrapperOrOptions::Options(&options), None, None)?.into()
        }
        "set_array_option" => {
            let options = array(&arg(step, 1));
            let option = bytes(&arg(step, 2));
            stream_context_set_option(f, WrapperOrOptions::Options(&options), Some(&option), None)?
                .into()
        }
        "set_options" => stream_context_set_options(f, &array(&arg(step, 1)))?.into(),
        "get" => Value::Array(stream_context_get_options(f)?),
        "meta" => Value::Array(stream_get_meta_data(f)?),
        "close" => fclose(f)?.into(),
        other => panic!("unknown step {other}"),
    })
}

/// `var_dump()` output, which shows types and key order.
fn dump(value: &Value) -> String {
    String::from_utf8(var_dump::var_dump(slice::from_ref(value)).unwrap()).unwrap()
}

#[rstest]
#[case::fresh_memory_stream("fresh memory stream")]
#[case::fresh_temp_stream("fresh temp stream")]
#[case::fresh_data_stream("fresh data stream")]
#[case::set_then_get("set then get")]
#[case::set_replaces_an_option_in_place("set replaces an option in place")]
#[case::values_of_any_type("values of any type")]
#[case::empty_names("empty names")]
#[case::options_do_not_change_the_meta_data("options do not change the meta data")]
#[case::set_with_an_array_deprecated("set with an array (deprecated)")]
#[case::set_options("set_options")]
#[case::set_options_with_an_empty_array("set_options with an empty array")]
#[case::set_options_with_integer_keys("set_options with integer keys")]
#[case::set_options_with_a_scalar_wrapper("set_options with a scalar wrapper")]
#[case::set_with_an_array_of_a_scalar_wrapper("set with an array of a scalar wrapper")]
#[case::set_without_a_value("set without a value")]
#[case::set_with_an_array_and_an_option_name("set with an array and an option name")]
#[case::closed_stream("closed stream")]
fn stream_context_options(recorded: Vec<Json>, #[case] name: &str) {
    let case = recorded.iter().find(|c| c[0] == name).unwrap();
    let uri = case[1].as_str().unwrap();
    let mode = case[2].as_str().unwrap();
    let f = fopen(uri.as_bytes(), mode.as_bytes()).unwrap().unwrap();
    stream::take_warnings();

    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for recorded_step in case[3].as_array().unwrap() {
        let step = &recorded_step[0];
        let (result, thrown) = match run(step, &f) {
            Ok(value) => (dump(&value), Json::Null),
            Err(e) => (
                dump(&Value::Null),
                json!([e.class, String::from_utf8_lossy(e.message.as_bytes())]),
            ),
        };
        actual.push(json!([step, result, stream::take_warnings(), thrown]));
        expected.push(json!([
            step,
            dump(&vectors::decode(&recorded_step[1]).unwrap()),
            recorded_step[2],
            recorded_step[3],
        ]));
    }
    assert_eq!(actual, expected);
}

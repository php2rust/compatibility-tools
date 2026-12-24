//! Stream resources (`php2rs_compatibility_tools::value::stream`) against the answers PHP
//! 8.4.27 gave in the oracle (`tests/data/streams.json`,
//! `oracle/recorders/php_value_streams.php`): the same script of stream
//! calls on each stream, step by step, with the warnings and exceptions
//! each step raised; then a resource as a value.
//!
//! Upstream: none

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers; a panic is a test failure"
)]

use std::{env, fs, process, slice};

use php2rs_compatibility_tools::value::compare::loose_equals;
use php2rs_compatibility_tools::value::ops::{spaceship, to_float, to_int};
use php2rs_compatibility_tools::value::stream::{
    self, Resource, SEEK_CUR, SEEK_END, SEEK_SET, fclose, feof, fopen, fread, fseek, ftell, fwrite,
    rewind, stream_get_contents, stream_get_meta_data, stream_size, temp_stream, tmpfile,
};
use php2rs_compatibility_tools::value::{
    Key, PhpArray, PhpString, Thrown, Value, json, serialize, var_dump,
};
use serde_json::{Value as Json, json};

fn data() -> Json {
    serde_json::from_str(include_str!("data/streams.json")).unwrap()
}

fn text(bytes: &[u8]) -> Json {
    Json::String(String::from_utf8_lossy(bytes).into_owned())
}

/// A PHP value as the recorder's `json_encode()` wrote it.
fn to_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Int(i) => json!(i),
        Value::Float(f) => json!(f),
        Value::String(s) => text(s.as_bytes()),
        Value::Array(a) => Json::Object(
            a.iter()
                .map(|(k, v)| {
                    let key = match k {
                        Key::Int(i) => i.to_string(),
                        Key::Str(s) => String::from_utf8_lossy(s.as_bytes()).into_owned(),
                    };
                    (key, to_json(v))
                })
                .collect(),
        ),
        Value::Resource(_) => json!("resource"),
        Value::Object(_) => panic!("no objects here"),
    }
}

fn masked(json: Json, file: &str, id: i64) -> Json {
    match json {
        Json::String(s) => {
            let mut s = s.replace(file, "<file>");
            for prefix in ["Resource id #", "resource(", "ID#", "("] {
                s = s.replace(&format!("{prefix}{id}"), &format!("{prefix}<id>"));
            }
            Json::String(s)
        }
        Json::Array(items) => Json::Array(items.into_iter().map(|j| masked(j, file, id)).collect()),
        Json::Object(map) => Json::Object(
            map.into_iter()
                .map(|(k, v)| (k, masked(v, file, id)))
                .collect(),
        ),
        other => other,
    }
}

type Answer = Result<Json, Thrown>;
type Step = (&'static str, Box<dyn Fn(&Resource) -> Answer>);

fn false_or<T>(value: Option<T>, f: impl FnOnce(T) -> Json) -> Json {
    value.map_or(json!(false), f)
}

fn string(value: Option<PhpString>) -> Json {
    false_or(value, |s| text(s.as_bytes()))
}

/// The recorder's script, step by step.
fn script() -> Vec<Step> {
    fn step(name: &'static str, f: impl Fn(&Resource) -> Answer + 'static) -> Step {
        (name, Box::new(f))
    }
    let is_resource = |f: &Resource| Ok(json!(stream::is_resource(&Value::Resource(f.clone()))));
    let resource_type = |f: &Resource| Ok(json!(stream::get_resource_type(f)));
    let gettype = |f: &Resource| Ok(json!(f.type_name()));
    let debug_type = |f: &Resource| Ok(json!(Value::Resource(f.clone()).debug_type()));
    let eof = |f: &Resource| feof(f).map(|b| json!(b));
    let tell = |f: &Resource| ftell(f).map(|t| false_or(t, |t| json!(t)));
    let read = |n: i64| move |f: &Resource| fread(f, n).map(string);
    let write = |s: &'static str| {
        move |f: &Resource| fwrite(f, s.as_bytes()).map(|n| false_or(n, |n| json!(n)))
    };
    let seek = |o: i64, w: i64| move |f: &Resource| fseek(f, o, w).map(|r| json!(r));
    let contents =
        |l: Option<i64>, o: i64| move |f: &Resource| stream_get_contents(f, l, o).map(string);
    let close = |f: &Resource| fclose(f).map(|b| json!(b));
    let rewound = |f: &Resource| rewind(f).map(|b| json!(b));
    vec![
        step("is_resource", is_resource),
        step("get_resource_type", resource_type),
        step("gettype", gettype),
        step("get_debug_type", debug_type),
        step("feof", eof),
        step("ftell", tell),
        step("fread 4", read(4)),
        step("feof", eof),
        step("fwrite hello world", write("hello world")),
        step("ftell", tell),
        step("rewind", rewound),
        step("fread 5", read(5)),
        step("feof", eof),
        step("fread 100", read(100)),
        step("feof", eof),
        step("ftell", tell),
        step("fread 1", read(1)),
        step("feof", eof),
        step("fseek 2", seek(2, SEEK_SET)),
        step("feof", eof),
        step("stream_get_contents", contents(None, -1)),
        step("feof", eof),
        step("fseek -3 end", seek(-3, SEEK_END)),
        step("fread 10", read(10)),
        step("fseek 1 cur", seek(1, SEEK_CUR)),
        step("ftell", tell),
        step("fseek -100", seek(-100, SEEK_SET)),
        step("ftell", tell),
        step("fseek 20", seek(20, SEEK_SET)),
        step("ftell", tell),
        step("fwrite XY", write("XY")),
        step("ftell", tell),
        step("stream_get_contents -1 0", contents(Some(-1), 0)),
        step("stream_get_contents 3 1", contents(Some(3), 1)),
        step("stream_get_contents null 50", contents(None, 50)),
        step("rewind", rewound),
        step("fread 3", read(3)),
        step("feof", eof),
        step("stream_get_contents 2", contents(Some(2), -1)),
        step("feof", eof),
        step("stream_get_contents 0", contents(Some(0), -1)),
        step("stream_get_contents -2", contents(Some(-2), -1)),
        step("fread 0", read(0)),
        step("fwrite empty", write("")),
        step("fclose", close),
        step("is_resource", is_resource),
        step("get_resource_type", resource_type),
        step("gettype", gettype),
        step("get_debug_type", debug_type),
        step("fread 1", read(1)),
        step("fwrite a", write("a")),
        step("feof", eof),
        step("ftell", tell),
        step("fseek 0", seek(0, SEEK_SET)),
        step("rewind", rewound),
        step("stream_get_contents", contents(None, -1)),
        step("stream_get_meta_data", |f| {
            stream_get_meta_data(f).map(|m| to_json(&Value::Array(m)))
        }),
        step("fclose", close),
    ]
}

fn answer(result: Answer) -> (Json, Json) {
    match result {
        Ok(json) => (json, Json::Null),
        Err(e) => (Json::Null, json!([e.class, text(e.message.as_bytes())])),
    }
}

#[test]
fn stream_scripts() {
    let file = env::temp_dir().join(format!("php2rust-stream-test-{}.txt", process::id()));
    let file_name = file.to_string_lossy().into_owned();
    for case in data()["streams"].as_array().unwrap() {
        let (uri, mode) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        let _ = fs::remove_file(&file);
        if uri == "<file>" && mode != "x+" {
            fs::write(&file, "0123456789").unwrap();
        }
        let path = match uri {
            "<file>" | "<missing>" => file_name.as_str(),
            other => other,
        };
        stream::take_warnings();
        let opened = if uri == "<tmpfile>" {
            tmpfile()
        } else {
            fopen(path.as_bytes(), mode.as_bytes()).unwrap()
        };
        let warnings = json!(stream::take_warnings());
        let Some(f) = opened else {
            assert_eq!(case[2], json!(false), "{uri} {mode} opens in PHP");
            assert_eq!(masked(warnings, &file_name, 0), case[3], "{uri} {mode}");
            continue;
        };
        assert_eq!(case[2], json!(true), "{uri} {mode} fails in PHP");
        let id = f.id();
        assert_eq!(masked(warnings, &file_name, id), case[3], "{uri} {mode}");
        let steps = case[4].as_array().unwrap();
        let mut meta = to_json(&Value::Array(stream_get_meta_data(&f).unwrap()));
        if uri == "<tmpfile>" {
            meta["uri"] = json!("<tmpfile>");
        }
        assert_eq!(
            masked(meta, &file_name, id),
            steps[0][1],
            "{uri} {mode} meta"
        );
        let script = script();
        assert_eq!(
            script.len() + 1,
            steps.len() - usize::from(path == file_name)
        );
        for ((name, call), expected) in script.iter().zip(&steps[1..]) {
            assert_eq!(*name, expected[0], "{uri} {mode}");
            let (result, thrown) = answer(call(&f));
            let got = json!([name, result, stream::take_warnings(), thrown]);
            assert_eq!(masked(got, &file_name, id), *expected, "{uri} {mode}");
        }
        if path == file_name {
            let contents = fs::read(&file).ok().map_or(json!(false), |b| text(&b));
            assert_eq!(contents, steps[steps.len() - 1][1], "{uri} {mode} file");
        }
    }
    let _ = fs::remove_file(&file);
}

#[test]
fn size_of_a_file_is_known_on_all_systems() {
    let file = tmpfile().unwrap();
    assert_eq!(stream_size(&file).unwrap(), Some(0));
    fwrite(&file, b"some text").unwrap();
    assert_eq!(stream_size(&file).unwrap(), Some(9));
    let memory = temp_stream(b"text");
    assert_eq!(stream_size(&memory).unwrap(), Some(4));
    fclose(&file).unwrap();
    assert_eq!(stream_size(&file).unwrap_err().class, "TypeError");
}

#[test]
#[expect(
    clippy::float_cmp,
    clippy::cast_precision_loss,
    reason = "(float) of a small resource id is exact"
)]
fn resource_as_a_value() {
    let a = fopen(b"php://memory", b"r+").unwrap().unwrap();
    let b = fopen(b"php://memory", b"r+").unwrap().unwrap();
    let (va, vb) = (Value::Resource(a.clone()), Value::Resource(b.clone()));
    let id = a.id();
    let dump = |v: &Value| text(&var_dump::var_dump(slice::from_ref(v)).unwrap());
    let encoded = json::encode(&va, 0, 512).unwrap();
    let mut answers = vec![
        json!(["(int) is the id", to_int(&va) == id]),
        json!(["(string)", text(va.to_php_string().unwrap().as_bytes())]),
        json!(["(bool)", va.is_truthy()]),
        json!(["(float) is the id", to_float(&va) == id as f64]),
        json!(["== its id", loose_equals(&va, &Value::Int(id))]),
        json!([
            "== its id as string",
            loose_equals(&va, &Value::from(id.to_string()))
        ]),
        json!([
            "== \"Resource id #N\"",
            loose_equals(&va, &Value::from(format!("Resource id #{id}")))
        ]),
        json!(["== true", loose_equals(&va, &Value::Bool(true))]),
        json!(["== null", loose_equals(&va, &Value::Null)]),
        json!(["== itself", loose_equals(&va, &va)]),
        json!(["== another", loose_equals(&va, &vb)]),
        json!(["=== itself", va.identical(&va)]),
        json!(["=== another", va.identical(&vb)]),
        json!(["<=> another", spaceship(&va, &vb)]),
        json!(["id order", id < b.id()]),
        json!(["var_dump", dump(&va)]),
        json!(["serialize", text(&serialize::serialize(&va))]),
        json!([
            "serialize in array",
            text(&serialize::serialize(&Value::Array(PhpArray::list([
                va.clone()
            ]))))
        ]),
        json!([
            "json_encode",
            encoded.json.as_ref().map_or(json!(false), |s| json!(s))
        ]),
        json!([
            "json_last_error_msg",
            encoded.error.map_or("No error", |e| e.message())
        ]),
        json!([
            "json_encode partial",
            json::encode(
                &Value::Array(PhpArray::list([va.clone(), Value::Int(1)])),
                json::JSON_PARTIAL_OUTPUT_ON_ERROR,
                512
            )
            .unwrap()
            .json
        ]),
        json!(["is_scalar", va.is_scalar_or_stringable()]),
        json!(["empty", !va.is_truthy()]),
        // PHP's warning for the key is not reproduced.
        json!(["array key", Key::from_value(&va) == Some(Key::Int(id))]),
    ];
    fclose(&a).unwrap();
    answers.extend([
        json!([
            "closed (string)",
            text(va.to_php_string().unwrap().as_bytes())
        ]),
        json!(["closed (int) is the id", to_int(&va) == id]),
        json!(["closed (bool)", va.is_truthy()]),
        json!(["closed var_dump", dump(&va)]),
        json!(["closed == itself", loose_equals(&va, &va)]),
    ]);
    let expected: Vec<Json> = data()["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| Json::Array(row.as_array().unwrap()[..2].to_vec()))
        .collect();
    assert_eq!(
        masked(Json::Array(answers), "<no file>", id),
        Json::Array(expected)
    );
}

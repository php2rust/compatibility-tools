//! User stream wrappers, contexts, `fstat()`, `fflush()` and the errors of
//! the stream functions, recorded from PHP 8.4.27
//! (`tests/data/stream_wrappers.json`,
//! `oracle/recorders/php_value_stream_wrappers.php`). The wrapper classes
//! here do what the recorder's do: each call is noted and answered from a
//! script.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::cell::{Cell, RefCell};
use std::sync::Mutex;
use std::{env, fs, process};

use php2rs_compatibility_tools::value::error_handler::{
    E_ALL, Handler, set_error_handler, with_handler,
};
use php2rs_compatibility_tools::value::stream::{
    self, Resource, SEEK_CUR, SEEK_END, SEEK_SET, StreamError, WrapperOrOptions, fclose, feof,
    fflush, fopen, fopen_with_context, fread, fseek, fstat, ftell, fwrite, rewind,
    stream_context_create, stream_context_get_default, stream_context_get_options,
    stream_context_set_option, stream_get_contents, stream_get_meta_data,
};
use php2rs_compatibility_tools::value::stream_wrapper::{
    self, Answer, MethodError, NewWrapper, StreamWrapper, stream_get_wrappers,
    stream_wrapper_register, stream_wrapper_restore, stream_wrapper_unregister,
};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value};
use rstest::{fixture, rstest};
use serde_json::{Map, Value as Json, json};

thread_local! {
    static SCRIPT: RefCell<Json> = const { RefCell::new(Json::Null) };
    static CALLS: RefCell<Vec<Json>> = const { RefCell::new(Vec::new()) };
    static ERRORS: RefCell<Vec<Json>> = const { RefCell::new(Vec::new()) };
    static THROWING: Cell<bool> = const { Cell::new(false) };
    static SEEN: RefCell<Option<Resource>> = const { RefCell::new(None) };
}

const CLASSES: [(&str, NewWrapper); 8] = [
    ("Full", new::<0>),
    ("NoRead", new::<1>),
    ("NoWrite", new::<2>),
    ("NoEof", new::<3>),
    ("NoTell", new::<4>),
    ("NoSeek", new::<5>),
    ("NoFlush", new::<6>),
    ("NoStat", new::<7>),
];

/// A wrapper of the class at `CLASS`.
fn new<const CLASS: usize>(context: Option<Resource>) -> Box<dyn StreamWrapper> {
    Box::new(Scripted {
        class: CLASSES[CLASS].0,
        context,
        file: Mutex::default(),
    })
}

struct Scripted {
    class: &'static str,
    context: Option<Resource>,
    file: Mutex<File>,
}

#[derive(Default)]
struct File {
    data: Vec<u8>,
    position: i64,
}

impl File {
    fn end(&self) -> i64 {
        int(self.data.len())
    }
}

/// The recorder's `bytes()`: every five name their position.
fn bytes(length: usize) -> Vec<u8> {
    let mut out: Vec<u8> = (0..=length / 5)
        .flat_map(|i| format!("{i:04}|").into_bytes())
        .collect();
    out.truncate(length);
    out
}

fn int(length: usize) -> i64 {
    i64::try_from(length).unwrap()
}

impl Scripted {
    /// Notes a call of a method the class may lack: its scripted answer.
    fn call(&self, method: &str, arguments: &[Json]) -> Answer<Json> {
        if self.class.to_ascii_lowercase() == format!("no{method}") {
            return Err(MethodError::NotImplemented);
        }
        let mut call = vec![json!(method)];
        call.extend_from_slice(arguments);
        CALLS.with_borrow_mut(|calls| calls.push(Json::Array(call)));
        let answer = SCRIPT.with_borrow(|script| script.get(method).cloned());
        match answer {
            Some(answer) if answer == "throw" => {
                Err(Thrown::new("LogicException", method, 0).into())
            }
            answer => Ok(answer.unwrap_or_else(|| json!("ok"))),
        }
    }
}

fn text(bytes: &[u8]) -> Json {
    json!(String::from_utf8_lossy(bytes))
}

impl StreamWrapper for Scripted {
    fn stream_open(&self, path: &[u8], mode: &[u8]) -> Answer<bool> {
        SEEN.set(self.context.clone());
        let size = SCRIPT.with_borrow(|script| script["size"].as_u64().unwrap_or(10));
        self.file.lock().unwrap().data = bytes(usize::try_from(size).unwrap());
        Ok(self.call("open", &[text(path), text(mode)])? == "ok")
    }

    fn stream_read(&self, count: usize) -> Answer<Option<Vec<u8>>> {
        let answer = self.call("read", &[json!(count)])?;
        if answer == "fail" {
            return Ok(None);
        }
        let mut file = self.file.lock().unwrap();
        if answer == "over" && file.position < file.end() {
            file.position += int(count);
            return Ok(Some(vec![b'z'; count + 10]));
        }
        let most = answer
            .as_u64()
            .map_or(count, |most| count.min(usize::try_from(most).unwrap()));
        let from = usize::try_from(file.position.clamp(0, file.end())).unwrap();
        let to = file.data.len().min(from + most);
        file.position += int(to - from);
        Ok(Some(file.data[from..to].to_vec()))
    }

    fn stream_write(&self, data: &[u8]) -> Answer<Option<usize>> {
        let answer = self.call("write", &[json!(data.len())])?;
        Ok(match answer.as_str() {
            Some("ok") => Some(data.len()),
            Some("over") => Some(data.len() + 5),
            Some(_) => None,
            None => {
                let most = usize::try_from(answer.as_u64().unwrap()).unwrap();
                Some(data.len().min(most))
            }
        })
    }

    fn stream_eof(&self) -> Answer<bool> {
        let answer = self.call("eof", &[])?;
        let file = self.file.lock().unwrap();
        Ok(match answer.as_str() {
            Some("never") => false,
            Some("always") => true,
            _ => file.position >= file.end(),
        })
    }

    fn stream_tell(&self) -> Answer<Option<i64>> {
        let answer = self.call("tell", &[])?;
        Ok((answer == "ok").then(|| self.file.lock().unwrap().position))
    }

    fn stream_seek(&self, offset: i64, whence: i64) -> Answer<bool> {
        if self.call("seek", &[json!(offset), json!(whence)])? != "ok" {
            return Ok(false);
        }
        let mut file = self.file.lock().unwrap();
        let target = match whence {
            SEEK_CUR => file.position + offset,
            SEEK_END => file.end() + offset,
            _ => offset,
        };
        if target >= 0 {
            file.position = target;
        }
        drop(file);
        Ok(target >= 0)
    }

    fn stream_flush(&self) -> Answer<bool> {
        Ok(self.call("flush", &[])? == "ok")
    }

    fn stream_stat(&self) -> Answer<Option<PhpArray>> {
        if self.call("stat", &[])? != "ok" {
            return Ok(None);
        }
        let mut stat = PhpArray::new();
        stat.insert("size", Value::Int(self.file.lock().unwrap().end()));
        stat.insert("mode", Value::Int(33060));
        stat.insert("mtime", "12".into());
        Ok(Some(stat))
    }

    fn stream_close(&self) -> Answer<()> {
        self.call("close", &[]).map(|_| ())
    }

    fn url_stat(&self, path: &[u8]) -> Answer<Option<PhpArray>> {
        SEEN.set(self.context.clone());
        if self.call("url_stat", &[text(path)])? != "ok" {
            return Ok(None);
        }
        let mut stat = PhpArray::new();
        stat.insert("size", Value::Int(7));
        stat.insert("mode", Value::Int(33060));
        Ok(Some(stat))
    }
}

/// The vectors, with the recorder's error handler and wrappers in place.
#[fixture]
fn recorded() -> Json {
    set_error_handler(
        Some(Handler::new(|error| {
            let message = error.message.to_string_lossy().into_owned();
            ERRORS.with_borrow_mut(|errors| {
                errors.push(json!([error.level.constant(), message]));
            });
            if THROWING.get() {
                let message = format!("handler: {message}");
                return Err(Thrown::new("RuntimeException", message, 0));
            }
            Ok(true)
        })),
        E_ALL,
    );
    for (class, new) in CLASSES {
        assert!(stream_wrapper_register(&class.to_ascii_lowercase(), class, new).unwrap());
    }
    serde_json::from_str(include_str!("data/stream_wrappers.json")).unwrap()
}

/// The recorder's `shown()`.
fn shown(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Int(i) => json!(i),
        Value::String(s) if s.len() > 24 => {
            json!({"length": s.len(), "start": text(&s[..10]), "end": text(&s[s.len() - 10..])})
        }
        Value::String(s) => text(s),
        Value::Array(array) => shown_array(array),
        other => panic!("not recorded: {other:?}"),
    }
}

fn shown_array(array: &PhpArray) -> Json {
    let entries: Map<String, Json> = array
        .iter()
        .map(|(key, value)| {
            let key = match key {
                Key::Int(i) => i.to_string(),
                Key::Str(s) => s.to_string(),
            };
            (key, shown(value))
        })
        .collect();
    if entries.is_empty() {
        json!([])
    } else {
        Json::Object(entries)
    }
}

/// A `stat()` array without its numbered half.
fn named(stat: Option<PhpArray>) -> Json {
    let Some(stat) = stat else {
        return json!(false);
    };
    let mut entries = shown_array(&stat);
    entries
        .as_object_mut()
        .unwrap()
        .retain(|name, _| name.parse::<i64>().is_err());
    entries
}

fn string_or_false(string: Option<PhpString>) -> Json {
    string.map_or(json!(false), |s| shown(&Value::String(s)))
}

fn int_or_false(int: Option<i64>) -> Json {
    int.map_or(json!(false), |i| json!(i))
}

/// The recorder's `run()`.
fn run<E: Into<StreamError>>(f: impl FnOnce() -> Result<Json, E>) -> Json {
    CALLS.take();
    ERRORS.take();
    stream::take_warnings();
    let mut answer = match f().map_err(Into::into) {
        Ok(result) => json!({"result": result}),
        Err(StreamError::Thrown(e)) => {
            json!({"thrown": [e.class, e.message.to_string_lossy()]})
        }
        Err(StreamError::Unsupported(what)) => panic!("refused: {what:?}"),
    };
    answer["calls"] = Json::Array(CALLS.take());
    let errors = ERRORS.take();
    if !THROWING.get() {
        let messages: Vec<_> = errors.iter().map(|error| error[1].clone()).collect();
        assert_eq!(
            json!(stream::take_warnings()),
            json!(messages),
            "take_warnings() has what the handler got"
        );
    }
    answer["errors"] = Json::Array(errors);
    answer
}

fn operate(stream: &Resource, operation: &Json) -> Result<Json, Thrown> {
    let argument = |i: usize| operation[i].as_i64();
    Ok(match operation[0].as_str().unwrap() {
        "fread" => string_or_false(fread(stream, argument(1).unwrap())?),
        "fwrite" => {
            let length = usize::try_from(argument(1).unwrap()).unwrap();
            int_or_false(fwrite(stream, &vec![b'x'; length])?)
        }
        "fseek" => json!(fseek(stream, argument(1).unwrap(), argument(2).unwrap())?),
        "ftell" => int_or_false(ftell(stream)?),
        "feof" => json!(feof(stream)?),
        "rewind" => json!(rewind(stream)?),
        "fflush" => json!(fflush(stream)?),
        "fstat" => named(fstat(stream)?),
        "stream_get_contents" => string_or_false(stream_get_contents(
            stream,
            argument(1),
            argument(2).unwrap(),
        )?),
        "meta" => {
            let mut meta = stream_get_meta_data(stream)?;
            assert!(meta.remove(&"wrapper_data".into()).is_some());
            shown_array(&meta)
        }
        "fclose" => json!(fclose(stream)?),
        other => panic!("unknown operation {other}"),
    })
}

/// The recorder's `sequence()`.
fn sequence(recorded: &Json) -> Vec<Json> {
    SCRIPT.set(recorded["script"].clone());
    let class = recorded["class"].as_str().unwrap().to_ascii_lowercase();
    let mode = recorded["mode"].as_str().unwrap();
    let mut stream = None;
    let mut steps = vec![run(|| {
        stream = fopen_with_context(format!("{class}://p").as_bytes(), mode.as_bytes(), None)?;
        Ok::<_, StreamError>(json!(stream.is_some()))
    })];
    if let Some(stream) = stream {
        for operation in recorded["operations"].as_array().unwrap() {
            steps.push(run(|| operate(&stream, operation)));
        }
        steps.push(run(|| {
            drop(stream);
            Ok::<_, Thrown>(Json::Null)
        }));
    }
    steps
}

#[rstest]
#[case::any_calls("sequences", 800, false)]
#[case::contents_of_any_size("sizes", 300, false)]
#[case::a_method_throws("throws", 11, false)]
#[case::the_handler_throws("handler_throws", 7, true)]
fn sequences_like_php(
    recorded: Json,
    #[case] name: &str,
    #[case] count: usize,
    #[case] throwing: bool,
) {
    THROWING.set(throwing);
    let sequences = recorded[name].as_array().unwrap();
    assert_eq!(sequences.len(), count);
    for (number, recorded) in sequences.iter().enumerate() {
        for (step, (got, php)) in sequence(recorded)
            .iter()
            .zip(recorded["steps"].as_array().unwrap())
            .enumerate()
        {
            assert_eq!(
                got, php,
                "sequence {number}, step {step}: {} {} {} {}",
                recorded["class"], recorded["mode"], recorded["script"], recorded["operations"]
            );
        }
    }
}

#[rstest]
fn registered_names_like_php(recorded: Json) {
    for (number, step) in recorded["registry"].as_array().unwrap().iter().enumerate() {
        SCRIPT.set(step["script"].clone());
        let argument = |i: usize| step["arguments"][i].as_str();
        let name = argument(0).unwrap_or_default();
        let got = run(|| {
            let result: Json = match step["function"].as_str().unwrap() {
                "stream_get_wrappers" => json!(stream_get_wrappers()),
                "stream_wrapper_register" => {
                    json!(stream_wrapper_register(name, "Full", new::<0>)?)
                }
                "stream_wrapper_unregister" => json!(stream_wrapper_unregister(name)?),
                "stream_wrapper_restore" => json!(stream_wrapper_restore(name)?),
                "fopen" => {
                    let mode = argument(1).unwrap_or("r");
                    json!(fopen_with_context(name.as_bytes(), mode.as_bytes(), None)?.is_some())
                }
                "file_get_contents" => string_or_false(stream_wrapper::file_get_contents(
                    name.as_bytes(),
                    None,
                    step["arguments"][1].as_i64().unwrap_or(0),
                    step["arguments"][2].as_i64(),
                )?),
                "stat" => named(stream_wrapper::stat(name.as_bytes())?),
                other => panic!("unknown function {other}"),
            };
            Ok::<_, StreamError>(result)
        });
        let mut php = step.clone();
        let php = php.as_object_mut().unwrap();
        php.retain(|key, _| !["script", "function", "arguments"].contains(&key.as_str()));
        assert_eq!(got, Json::Object(php.clone()), "step {number}: {step}");
    }
}

fn options(wrapper: &str, option: &str, value: i64) -> PhpArray {
    let mut inner = PhpArray::new();
    inner.insert(option, Value::Int(value));
    let mut outer = PhpArray::new();
    outer.insert(wrapper, Value::Array(inner));
    outer
}

fn set(target: &Resource, option: &str, value: i64) {
    let wrapper = WrapperOrOptions::Wrapper(b"full");
    let value = Some(Value::Int(value));
    assert!(stream_context_set_option(target, wrapper, Some(option.as_bytes()), value).unwrap());
}

fn shown_options(target: &Resource) -> Json {
    shown_array(&stream_context_get_options(target).unwrap())
}

#[rstest]
fn contexts_like_php(recorded: Json) {
    SCRIPT.set(json!({}));
    let php = &recorded["contexts"];
    let open = |context| {
        fopen_with_context(b"full://x", b"r", context)
            .unwrap()
            .unwrap()
    };
    let context = stream_context_create(&options("full", "k", 5)).unwrap();
    assert_eq!(
        php["type"],
        json!([
            context.resource_type(),
            context.debug_type(),
            context.is_open()
        ])
    );
    let stream = open(Some(&context));
    assert_eq!(php["same"], SEEN.take().unwrap().same(&context));
    set(&context, "late", 6);
    set(&stream, "own", 7);
    assert_eq!(php["given"], shown_options(&context));
    assert_eq!(php["of_stream"], shown_options(&stream));

    let _first = open(None);
    let default = SEEN.take().unwrap();
    assert_eq!(php["default_type"], default.debug_type());
    let _second = open(None);
    assert_eq!(php["default_same"], SEEN.take().unwrap().same(&default));
    assert_eq!(
        php["default_is_default"],
        stream_context_get_default().same(&default)
    );
    SEEN.set(Some(default));
    stream_wrapper::stat(b"full://context").unwrap();
    assert_eq!(php["stat"], "null");
    assert!(SEEN.take().is_none());
    let memory = fopen_with_context(b"php://memory", b"r", Some(&context)).unwrap();
    assert_eq!(php["memory"], shown_options(&memory.unwrap()));

    let mut int_wrapper = PhpArray::new();
    int_wrapper.insert(5, Value::Array(PhpArray::new()));
    let mut not_array = PhpArray::new();
    not_array.insert("a", Value::Int(5));
    let memory = fopen(b"php://memory", b"r").unwrap();
    let created = |options: &PhpArray| Ok(shown_options(&stream_context_create(options)?));
    let opened = |context| {
        Ok(json!(
            fopen_with_context(b"full://x", b"r", context)?.is_some()
        ))
    };
    let contents = |context| {
        stream_wrapper::file_get_contents(b"full://x", context, 0, None).map(string_or_false)
    };
    let on_context = |name: &str| run(|| operate(&context, &json!([name, 3])));
    let runs = json!({
        "create_int_wrapper": run::<Thrown>(|| created(&int_wrapper)),
        "create_not_array": run::<Thrown>(|| created(&not_array)),
        "create_empty": run::<Thrown>(|| created(&PhpArray::new())),
        "stream_as_context": run::<StreamError>(|| opened(memory.as_ref())),
        "contents_stream_as_context": run(|| contents(memory.as_ref())),
        "fread_context": on_context("fread"),
        "fclose_context": on_context("fclose"),
        "feof_context": on_context("feof"),
        "meta_context": on_context("meta"),
        "fstat_context": on_context("fstat"),
    });
    assert_eq!(php["runs"], runs);

    THROWING.set(true);
    let target = stream_context_create(&PhpArray::new()).unwrap();
    let array = options("a", "b", 1);
    let set = stream_context_set_option(&target, WrapperOrOptions::Options(&array), None, None);
    assert!(set.is_err());
    assert_eq!(php["set_when_handler_throws"], shown_options(&target));
}

#[rstest]
fn fstat_of_memory_like_php(recorded: Json) {
    for case in recorded["fstat"].as_array().unwrap() {
        let name = |i: usize| case[i].as_str().unwrap().as_bytes();
        let stream = fopen(name(0), name(1)).unwrap().unwrap();
        fwrite(&stream, b"hello").unwrap();
        let stat = fstat(&stream).unwrap().unwrap();
        assert_eq!(case[2], shown_array(&stat), "{case}");
    }
}

/// A file with `contents`, removed at the end.
struct TemporaryFile(String);

impl TemporaryFile {
    fn new(name: &str, contents: &str) -> Self {
        let path = env::temp_dir().join(format!("php2rust-{name}-{}", process::id()));
        fs::write(&path, contents).unwrap();
        Self(path.to_string_lossy().into_owned())
    }

    fn open(&self, mode: &[u8]) -> Resource {
        fopen(self.0.as_bytes(), mode).unwrap().unwrap()
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
#[rstest]
fn fstat_of_a_file_like_php(recorded: Json) {
    let php = &recorded["fstat_file"];
    let file = TemporaryFile::new("fstat", "abc");
    let stream = file.open(b"r+");
    let stat = named(fstat(&stream).unwrap());
    for name in ["nlink", "rdev", "size"] {
        assert_eq!(php[name], stat[name], "{name}");
    }
    // The permissions are the recorder's tempnam()'s; the type is not.
    let kind = |mode: &Json| mode.as_i64().unwrap() & 0o170_000;
    assert_eq!(kind(&php["mode"]), kind(&stat["mode"]));
    assert!(stat["ino"].as_i64().unwrap() > 0);
    assert!(stat["mtime"].as_i64().unwrap() > 0);
    fwrite(&stream, b"abcdef").unwrap();
    assert_eq!(php["size_after"], named(fstat(&stream).unwrap())["size"]);
}

#[rstest]
fn fflush_like_php(recorded: Json) {
    let file = TemporaryFile::new("fflush", "");
    for (name, php) in recorded["fflush"].as_object().unwrap() {
        let stream = match name.strip_prefix("file ") {
            Some(mode) => file.open(mode.as_bytes()),
            None => fopen(name.as_bytes(), b"r").unwrap().unwrap(),
        };
        assert_eq!(*php, fflush(&stream).unwrap(), "{name}");
    }
}

#[rstest]
fn errors_reach_the_handler_like_php(recorded: Json) {
    let file = TemporaryFile::new("levels", "");
    let write_only = file.open(b"w");
    let read_only = file.open(b"r");
    let context = stream_context_create(&PhpArray::new()).unwrap();
    let array = options("a", "b", 1);
    let opened = |name: &[u8], mode: &[u8]| {
        fopen_with_context(name, mode, None).map(|stream| json!(stream.is_some()))
    };
    let data = || fopen(b"data:,x", b"r").unwrap().unwrap();
    for (name, php) in recorded["levels"].as_object().unwrap() {
        let case = name.strip_suffix(" throwing");
        THROWING.set(case.is_some());
        let got = run(|| {
            Ok::<_, StreamError>(match case.unwrap_or(name) {
                "fread" => string_or_false(fread(&write_only, 2)?),
                "stream_get_contents" => {
                    string_or_false(stream_get_contents(&write_only, None, -1)?)
                }
                "fwrite" => int_or_false(fwrite(&read_only, b"x")?),
                "fwrite_data" => int_or_false(fwrite(&data(), b"x")?),
                "seek" => string_or_false(stream_get_contents(&data(), None, 9)?),
                "php" => opened(b"php://zzz", b"r")?,
                "data" => opened(b"data:x", b"r")?,
                "missing" => opened(b"/no/such", b"r")?,
                "mode" => opened(b"/no/such", b"zz")?,
                "options" => json!(stream_context_set_option(
                    &context,
                    WrapperOrOptions::Options(&array),
                    None,
                    None
                )?),
                other => panic!("unknown case {other}"),
            })
        });
        assert_eq!(got, *php, "{name}");
    }
}

/// `fopen()` cannot say what a handler throws: its errors go to the list.
#[rstest]
#[case::a_missing_file(
    "/no/such",
    "fopen(/no/such): Failed to open stream: No such file or directory"
)]
#[case::a_wrapper(
    "full://x",
    "fopen(full://x): Failed to open stream: \"Full::stream_open\" call failed"
)]
fn fopen_calls_no_handler(recorded: Json, #[case] name: &str, #[case] message: &str) {
    drop(recorded);
    THROWING.set(true);
    SCRIPT.set(json!({"open": "fail"}));
    assert!(fopen(name.as_bytes(), b"r").unwrap().is_none());
    assert_eq!(stream::take_warnings(), [message]);
    assert_eq!(Json::Array(ERRORS.take()), json!([]));
}

#[rstest]
fn fopen_refuses_a_wrapper_that_throws(recorded: Json) {
    drop(recorded);
    SCRIPT.set(json!({"open": "throw"}));
    let refused = fopen(b"full://x", b"r").unwrap_err();
    assert_eq!(
        refused.0,
        "fopen(full://x): its wrapper threw LogicException: open"
    );
}

/// PHP lets a handler use the stream whose error it handles.
#[rstest]
fn a_handler_may_use_the_stream() {
    let stream = fopen(b"data:,abc", b"r").unwrap().unwrap();
    let used = stream.clone();
    let written = with_handler(
        E_ALL,
        move |_| {
            fread(&used, 2)?;
            Ok(true)
        },
        || fwrite(&stream, b"x"),
    );
    assert_eq!(written, Ok(None));
    assert_eq!(ftell(&stream), Ok(Some(2)));
}

/// A wrapper around another stream, as PSR-7's is.
struct Around(Resource);

impl StreamWrapper for Around {
    fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
        Ok(true)
    }

    fn stream_read(&self, count: usize) -> Answer<Option<Vec<u8>>> {
        Ok(fread(&self.0, int(count))?.map(|bytes| bytes.to_vec()))
    }

    fn stream_write(&self, data: &[u8]) -> Answer<Option<usize>> {
        Ok(fwrite(&self.0, data)?.and_then(|written| usize::try_from(written).ok()))
    }

    fn stream_eof(&self) -> Answer<bool> {
        Ok(feof(&self.0)?)
    }

    fn object(&self) -> Value {
        Value::Resource(self.0.clone())
    }
}

/// Opens the stream in the context's `around` `stream` option.
fn around(context: Option<Resource>) -> Box<dyn StreamWrapper> {
    let options = stream_context_get_options(&context.unwrap()).unwrap();
    let Some(Value::Array(options)) = options.get(&"around".into()) else {
        panic!("no options");
    };
    let Some(Value::Resource(stream)) = options.get(&"stream".into()) else {
        panic!("no stream");
    };
    Box::new(Around(stream.clone()))
}

#[rstest]
fn a_wrapper_around_a_stream_from_the_context() {
    let inner = fopen(b"php://memory", b"r+").unwrap().unwrap();
    let mut wrapper = PhpArray::new();
    wrapper.insert("stream", Value::Resource(inner.clone()));
    let mut options = PhpArray::new();
    options.insert("around", Value::Array(wrapper));
    let context = stream_context_create(&options).unwrap();
    assert!(stream_wrapper_register("around", "Around", around).unwrap());
    let stream = fopen_with_context(b"around://x", b"r+", Some(&context))
        .unwrap()
        .unwrap();

    assert_eq!(fwrite(&stream, b"hello"), Ok(Some(5)));
    assert_eq!(fseek(&inner, 0, SEEK_SET), Ok(0));
    assert_eq!(
        stream_get_contents(&stream, None, -1).unwrap().unwrap(),
        "hello"
    );
    let meta = stream_get_meta_data(&stream).unwrap();
    let Some(Value::Resource(data)) = meta.get(&"wrapper_data".into()) else {
        panic!("no wrapper_data");
    };
    assert!(data.same(&inner));
}

/// The inner stream's error is raised once, when the inner call is done.
#[rstest]
fn an_error_inside_a_wrapper_is_raised_once() {
    let inner = fopen(b"data:,abc", b"r").unwrap().unwrap();
    let seen = with_handler(
        E_ALL,
        |error| {
            let message = error.message.to_string_lossy().into_owned();
            ERRORS.with_borrow_mut(|errors| errors.push(json!(message)));
            Ok(true)
        },
        || {
            let wrapper = Around(inner);
            assert_eq!(wrapper.stream_write(b"x"), Ok(None));
            ERRORS.take()
        },
    );
    assert_eq!(seen, [json!("fwrite(): Stream is not writable")]);
}

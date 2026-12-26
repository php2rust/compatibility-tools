//! `rename()`, `unlink()`, `copy()`, `file_put_contents()`, `file_exists()`
//! and the like on the names of user stream wrappers, and
//! `stream_copy_to_stream()`, recorded from PHP 8.4.27
//! (`tests/value/data/stream_files.json`,
//! `oracle/recorders/php_value_stream_files.php`). The wrapper classes here
//! do what the recorder's do: each call is noted and answered from a script.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::cell::{Cell, RefCell};
use std::sync::Mutex;

use php2rs_compatibility_tools::value::error_handler::{E_ALL, Handler, set_error_handler};
use php2rs_compatibility_tools::value::stream::{
    Resource, StreamError, fclose, feof, fopen, fread, ftell, fwrite, rewind,
    stream_context_create, stream_context_get_options, stream_copy_to_stream, tmpfile,
};
use php2rs_compatibility_tools::value::stream_files::{
    copy, file_exists, file_put_contents, filemtime, filesize, filetype, is_dir, is_file, is_link,
    rename, unlink,
};
use php2rs_compatibility_tools::value::stream_wrapper::{
    Answer, MethodError, StreamWrapper, stream_wrapper_register,
};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use rstest::{fixture, rstest};
use serde_json::{Value as Json, json};

thread_local! {
    static SCRIPT: RefCell<Json> = const { RefCell::new(Json::Null) };
    static SIZE: Cell<usize> = const { Cell::new(0) };
    static CALLS: RefCell<Vec<Json>> = const { RefCell::new(Vec::new()) };
    static ERRORS: RefCell<Vec<Json>> = const { RefCell::new(Vec::new()) };
    static THROWING: Cell<bool> = const { Cell::new(false) };
}

struct Scripted {
    /// Whether the class has the methods that take names.
    full: bool,
    context: Option<Resource>,
    position: Mutex<usize>,
}

fn new<const FULL: bool>(context: Option<Resource>) -> Box<dyn StreamWrapper> {
    Box::new(Scripted {
        full: FULL,
        context,
        position: Mutex::new(0),
    })
}

fn text(bytes: &[u8]) -> Json {
    json!(String::from_utf8_lossy(bytes))
}

fn int(length: usize) -> i64 {
    i64::try_from(length).unwrap()
}

impl Scripted {
    /// Notes a call: its next scripted answer.
    fn call(&self, method: &str, arguments: &[Json]) -> Answer<Json> {
        if !self.full && ["rename", "unlink", "url_stat"].contains(&method) {
            return Err(MethodError::NotImplemented);
        }
        let mut call = vec![json!(method)];
        call.extend_from_slice(arguments);
        CALLS.with_borrow_mut(|calls| calls.push(Json::Array(call)));
        let answer = SCRIPT.with_borrow_mut(|script| {
            let answers = script.get_mut(method)?.as_array_mut()?;
            Some(if answers.len() > 1 {
                answers.remove(0)
            } else {
                answers[0].clone()
            })
        });
        match answer {
            Some(answer) if answer == "throw" => {
                Err(Thrown::new("LogicException", method, 0).into())
            }
            answer => Ok(answer.unwrap_or_else(|| json!("ok"))),
        }
    }

    /// The options of the context this instance got.
    fn context(&self) -> Json {
        self.context.as_ref().map_or(Json::Null, |context| {
            if stream_context_get_options(context).unwrap().is_empty() {
                json!([])
            } else {
                json!({"full": {"a": 1}})
            }
        })
    }
}

impl StreamWrapper for Scripted {
    fn stream_open(&self, path: &[u8], mode: &[u8]) -> Answer<bool> {
        Ok(self.call("open", &[text(path), text(mode), self.context()])? == "ok")
    }

    fn stream_read(&self, count: usize) -> Answer<Option<Vec<u8>>> {
        let answer = self.call("read", &[json!(count)])?;
        if answer == "fail" {
            return Ok(None);
        }
        let most = answer
            .as_u64()
            .map_or(count, |most| count.min(usize::try_from(most).unwrap()));
        let mut position = self.position.lock().unwrap();
        let length = most.min(SIZE.get() - *position);
        *position += length;
        drop(position);
        Ok(Some(vec![b'r'; length]))
    }

    fn stream_write(&self, data: &[u8]) -> Answer<Option<usize>> {
        let answer = self.call("write", &[json!(data.len())])?;
        Ok(match answer.as_str() {
            Some("ok") => Some(data.len()),
            Some("fail") => None,
            Some("over") => Some(data.len() + 5),
            _ => Some(
                data.len()
                    .min(usize::try_from(answer.as_u64().unwrap()).unwrap()),
            ),
        })
    }

    fn stream_eof(&self) -> Answer<bool> {
        self.call("eof", &[])?;
        Ok(*self.position.lock().unwrap() >= SIZE.get())
    }

    fn stream_tell(&self) -> Answer<Option<i64>> {
        self.call("tell", &[])?;
        Ok(Some(int(*self.position.lock().unwrap())))
    }

    fn stream_seek(&self, offset: i64, whence: i64) -> Answer<bool> {
        if self.call("seek", &[json!(offset), json!(whence)])? != "ok" || whence != 0 {
            return Ok(false);
        }
        *self.position.lock().unwrap() = usize::try_from(offset).unwrap().min(SIZE.get());
        Ok(true)
    }

    fn stream_flush(&self) -> Answer<bool> {
        Ok(self.call("flush", &[])? == "ok")
    }

    fn stream_close(&self) -> Answer<()> {
        self.call("close", &[]).map(|_| ())
    }

    fn url_stat(&self, path: &[u8]) -> Answer<Option<PhpArray>> {
        let answer = self.call("url_stat", &[text(path), self.context()])?;
        Ok(answer.as_object().map(|stat| {
            let mut array = PhpArray::new();
            for (name, value) in stat {
                array.insert(name.as_str(), Value::Int(value.as_i64().unwrap()));
            }
            array
        }))
    }

    fn rename(&self, from: &[u8], to: &[u8]) -> Answer<bool> {
        Ok(self.call("rename", &[text(from), text(to), self.context()])? == "ok")
    }

    fn unlink(&self, path: &[u8]) -> Answer<bool> {
        Ok(self.call("unlink", &[text(path), self.context()])? == "ok")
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
    assert!(stream_wrapper_register("full", "Full", new::<true>).unwrap());
    assert!(stream_wrapper_register("other", "Full", new::<true>).unwrap());
    assert!(stream_wrapper_register("none", "None", new::<false>).unwrap());
    serde_json::from_str(include_str!("data/stream_files.json")).unwrap()
}

/// The recorder's `run()`.
fn run<E: Into<StreamError>>(f: impl FnOnce() -> Result<Json, E>) -> Json {
    CALLS.take();
    ERRORS.take();
    let mut answer = match f().map_err(Into::into) {
        Ok(result) => json!({"result": result}),
        Err(StreamError::Thrown(e)) => {
            json!({"thrown": [e.class, e.message.to_string_lossy()]})
        }
        Err(StreamError::Unsupported(what)) => panic!("refused: {what:?}"),
    };
    answer["calls"] = Json::Array(CALLS.take());
    answer["errors"] = Json::Array(ERRORS.take());
    answer
}

fn or_false<T: Into<Json>>(value: Option<T>) -> Json {
    value.map_or(json!(false), Into::into)
}

fn call(case: &Json, context: Option<&Resource>) -> Result<Json, StreamError> {
    let name = |i: usize| case["names"][i].as_str().unwrap().as_bytes();
    Ok(match case["function"].as_str().unwrap() {
        "rename" => json!(rename(name(0), name(1), context)?),
        "unlink" => json!(unlink(name(0), context)?),
        "copy" => json!(copy(name(0), name(1), context)?),
        "file_put_contents" => {
            let data = vec![b'x'; SIZE.get()];
            let flags = case["flags"].as_i64().unwrap();
            or_false(file_put_contents(name(0), &data, flags, context)?)
        }
        "file_exists" => json!(file_exists(name(0))?),
        "is_file" => json!(is_file(name(0))?),
        "is_dir" => json!(is_dir(name(0))?),
        "is_link" => json!(is_link(name(0))?),
        "filetype" => or_false(filetype(name(0))?),
        "filesize" => or_false(filesize(name(0))?),
        "filemtime" => or_false(filemtime(name(0))?),
        other => panic!("unknown function {other}"),
    })
}

#[rstest]
fn functions_that_take_names_like_php(recorded: Json) {
    let mut options = PhpArray::new();
    let mut full = PhpArray::new();
    full.insert("a", Value::Int(1));
    options.insert("full", Value::Array(full));
    let context = stream_context_create(&options).unwrap();
    let cases = recorded["named"].as_array().unwrap();
    assert_eq!(cases.len(), 400);
    for (number, case) in cases.iter().enumerate() {
        SCRIPT.set(case["script"].clone());
        SIZE.set(usize::try_from(case["size"].as_u64().unwrap()).unwrap());
        THROWING.set(case["throwing"] == true);
        let context = (case["context"] == true).then_some(&context);
        let answer = run(|| call(case, context));
        THROWING.set(false);
        assert_eq!(answer, case["answer"], "case {number}: {case}");
    }
}

/// The recorder's `end_of_copy()`.
fn end_of_copy(kind: &str, size: usize) -> Resource {
    let stream = match kind {
        "user" => return fopen(b"full://p", b"r+").unwrap().unwrap(),
        "memory" => fopen(b"php://memory", b"w+").unwrap().unwrap(),
        _ => tmpfile().unwrap(),
    };
    fwrite(&stream, &vec![b'm'; size]).unwrap();
    rewind(&stream).unwrap();
    stream
}

#[rstest]
fn stream_copy_to_stream_like_php(recorded: Json) {
    let cases = recorded["copies"].as_array().unwrap();
    assert_eq!(cases.len(), 400);
    for (number, case) in cases.iter().enumerate() {
        SCRIPT.set(Json::Null);
        SIZE.set(usize::try_from(case["size"].as_u64().unwrap()).unwrap());
        let from = end_of_copy(case["kinds"][0].as_str().unwrap(), SIZE.get());
        let to = end_of_copy(case["kinds"][1].as_str().unwrap(), 20);
        for (i, stream) in [&from, &to].into_iter().enumerate() {
            let length = case["read_first"][i].as_i64().unwrap();
            if length > 0 {
                fread(stream, length).unwrap();
            }
        }
        SCRIPT.set(case["script"].clone());
        THROWING.set(case["throwing"] == true);
        let (length, offset) = (case["length"].as_i64(), case["offset"].as_i64().unwrap());
        let answer = run(|| stream_copy_to_stream(&from, &to, length, offset).map(or_false));
        THROWING.set(false);
        SCRIPT.set(Json::Null);
        assert_eq!(answer, case["answer"], "case {number}: {case}");
        if case["after"].is_null() {
            continue;
        }
        let after = run(|| {
            Ok::<_, Thrown>(json!([
                or_false(ftell(&from)?),
                or_false(ftell(&to)?),
                fread(&from, 5)?.map_or(0, |bytes| bytes.len()),
                feof(&from)?,
                fclose(&from)?,
                fclose(&to)?,
            ]))
        });
        assert_eq!(after, case["after"], "after case {number}: {case}");
    }
}

#[rstest]
fn refuses_what_php_answers_otherwise(recorded: Json) {
    drop(recorded);
    let refused = |error| matches!(error, StreamError::Unsupported(_));
    assert!(refused(rename(b"/a", b"/b", None).unwrap_err()));
    assert!(refused(unlink(b"/a", None).unwrap_err()));
    assert!(refused(copy(b"full://a", b"/b", None).unwrap_err()));
    assert!(refused(file_exists(b"php://memory").unwrap_err()));
}

#[rstest]
#[case::rename(|| rename(b"full://a", b"full://b\0", None), "rename(): Argument #2 ($to)")]
#[case::unlink(|| unlink(b"full://a\0", None), "unlink(): Argument #1 ($filename)")]
fn a_name_has_no_null_byte(
    recorded: Json,
    #[case] f: fn() -> Result<bool, StreamError>,
    #[case] argument: &str,
) {
    drop(recorded);
    let error = Thrown::new(
        "ValueError",
        format!("{argument} must not contain any null bytes"),
        0,
    );
    assert_eq!(f().unwrap_err(), StreamError::Thrown(error));
}

//! Wrapper methods and an error handler that use the stream they run for,
//! recorded from PHP 8.4.27 (`tests/data/stream_reentry.json`,
//! `oracle/recorders/php_value_stream_reentry.php`). The wrapper classes
//! here do what the recorder's do.
//!
//! Each test runs on a thread of its own with a time limit, so that a call
//! that blocks fails the test instead of hanging it.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::cell::{Cell, RefCell};
use std::panic::resume_unwind;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use php2rs_compatibility_tools::value::error_handler::{E_ALL, Handler, set_error_handler};
use php2rs_compatibility_tools::value::stream::{
    self, CustomStream, Resource, SEEK_END, SEEK_SET, WrapperOrOptions, fclose, feof, fflush,
    fopen_with_context, fread, fseek, fstat, ftell, fwrite, rewind, stream_context_get_options,
    stream_context_set_option, stream_get_contents, stream_get_meta_data,
};
use php2rs_compatibility_tools::value::stream_wrapper::{
    Answer, MethodError, NewWrapper, StreamWrapper, stream_get_wrappers, stream_wrapper_register,
    stream_wrapper_unregister,
};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use rstest::rstest;
use serde_json::{Value as Json, json};

/// How long a single case may take.
const LIMIT: Duration = Duration::from_secs(20);

/// Runs `f` on a thread of its own. It sends the name of each case it starts,
/// and fails if one takes longer than [`LIMIT`].
fn limited(f: impl FnOnce(&Sender<String>) + Send + 'static) {
    let (started, cases) = mpsc::channel();
    let running = thread::spawn(move || f(&started));
    let mut case = "the start".to_owned();
    loop {
        match cases.recv_timeout(LIMIT) {
            Ok(next) => case = next,
            Err(RecvTimeoutError::Timeout) => panic!("{case} blocks"),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if let Err(panic) = running.join() {
        resume_unwind(panic);
    }
}

thread_local! {
    static SCRIPT: RefCell<Json> = const { RefCell::new(Json::Null) };
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    static STREAM: RefCell<Option<Resource>> = const { RefCell::new(None) };
    static LOG: RefCell<Vec<Json>> = const { RefCell::new(Vec::new()) };
    /// Where the log ends once a call was refused.
    static END: Cell<Option<usize>> = const { Cell::new(None) };
}

struct Hook {
    place: String,
    nth: u64,
    operations: Vec<Json>,
}

fn log(entry: Json) {
    LOG.with_borrow_mut(|log| log.push(entry));
}

/// The recorder's `hooked()`.
fn hooked(place: &str) {
    let due = HOOK.with_borrow_mut(|hook| {
        hook.take_if(|hook| {
            if hook.place != place {
                return false;
            }
            hook.nth -= 1;
            hook.nth == 0
        })
    });
    for operation in due.into_iter().flat_map(|hook| hook.operations) {
        log(json!(["enter", operation[0]]));
        let answer = answer(&operation);
        let refused = answer == json!(["refused"]);
        let mut entry = vec![json!("leave")];
        entry.extend_from_slice(answer.as_array().unwrap());
        log(Json::Array(entry));
        if refused {
            END.set(Some(LOG.with_borrow(Vec::len)));
            break;
        }
    }
}

/// The recorder's `answer()`.
fn answer(operation: &Json) -> Json {
    let stream = STREAM.with_borrow(Clone::clone).unwrap();
    match operate(&stream, operation) {
        Ok(result) => json!(["result", result]),
        Err(e)
            if e.message
                .to_string_lossy()
                .ends_with("no defined result for this") =>
        {
            assert_eq!(e.class, "LogicException");
            json!(["refused"])
        }
        Err(e) => json!(["thrown", e.class, e.message.to_string_lossy()]),
    }
}

fn string(string: Option<PhpString>) -> Json {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    match string {
        None => json!(false),
        Some(s) if s.len() > 24 => {
            json!({"length": s.len(), "start": text(&s[..10]), "end": text(&s[s.len() - 10..])})
        }
        Some(s) => json!(text(&s)),
    }
}

fn int_or_false(int: Option<i64>) -> Json {
    int.map_or(json!(false), |i| json!(i))
}

fn shown(value: Option<&Value>) -> Json {
    match value {
        Some(Value::Bool(b)) => json!(b),
        Some(Value::Int(i)) => json!(i),
        other => panic!("not recorded: {other:?}"),
    }
}

fn operate(stream: &Resource, operation: &Json) -> Result<Json, Thrown> {
    let argument = |i: usize| operation[i].as_i64();
    let wrapper = || operation[1].as_str().unwrap();
    Ok(match operation[0].as_str().unwrap() {
        "fread" => string(fread(stream, argument(1).unwrap())?),
        "fwrite" => {
            let length = usize::try_from(argument(1).unwrap()).unwrap();
            int_or_false(fwrite(stream, &vec![b'x'; length])?)
        }
        "fseek" => json!(fseek(stream, argument(1).unwrap(), argument(2).unwrap())?),
        "ftell" => int_or_false(ftell(stream)?),
        "feof" => json!(feof(stream)?),
        "rewind" => json!(rewind(stream)?),
        "fflush" => json!(fflush(stream)?),
        "fstat" => shown(fstat(stream)?.unwrap().get(&"size".into())),
        "stream_get_contents" => string(stream_get_contents(
            stream,
            argument(1),
            argument(2).unwrap(),
        )?),
        "meta" => {
            let meta = stream_get_meta_data(stream)?;
            let shown = |name: &str| shown(meta.get(&name.into()));
            json!({
                "eof": shown("eof"),
                "unread_bytes": shown("unread_bytes"),
                "seekable": shown("seekable"),
            })
        }
        "fclose" => json!(fclose(stream)?),
        "is_resource" => json!(stream.is_open()),
        "unregister" => json!(stream_wrapper_unregister(wrapper())?),
        "register" => json!(stream_wrapper_register(wrapper(), "Full", new::<0>)?),
        "other" => other(wrapper())?,
        other => panic!("unknown operation {other}"),
    })
}

/// The recorder's `other()`.
fn other(wrapper: &str) -> Result<Json, Thrown> {
    if !stream_get_wrappers().iter().any(|name| name == wrapper) {
        return Ok(Json::Null);
    }
    let other = open(&format!("{wrapper}://q"));
    let read = fread(&other, 3)?;
    fclose(&other)?;
    Ok(string(read))
}

fn open(name: &str) -> Resource {
    fopen_with_context(name.as_bytes(), b"r+", None)
        .unwrap()
        .unwrap()
}

const CLASSES: [(&str, NewWrapper); 3] = [
    ("Full", new::<0>),
    ("NoEof", new::<1>),
    ("NoSeek", new::<2>),
];

/// A wrapper of the class at `CLASS`.
fn new<const CLASS: usize>(_context: Option<Resource>) -> Box<dyn StreamWrapper> {
    Box::new(Scripted {
        class: CLASSES[CLASS].0,
        file: Mutex::default(),
    })
}

/// The recorder's `Base`.
struct Scripted {
    class: &'static str,
    file: Mutex<File>,
}

#[derive(Default)]
struct File {
    data: Vec<u8>,
    position: usize,
}

impl File {
    fn size(&self) -> i64 {
        i64::try_from(self.data.len()).unwrap()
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

impl Scripted {
    fn call<T>(
        &self,
        method: &str,
        arguments: &[Json],
        body: impl FnOnce(&Json, &mut File) -> T,
    ) -> Answer<T> {
        if self.class.to_ascii_lowercase() == format!("no{method}") {
            return Err(MethodError::NotImplemented);
        }
        let mut call = vec![json!("call"), json!(method)];
        call.extend_from_slice(arguments);
        log(Json::Array(call));
        hooked(&format!("before {method}"));
        let answer = SCRIPT.with_borrow(|script| script.get(method).cloned());
        let answer = answer.unwrap_or_else(|| json!("ok"));
        if answer == "throw" {
            return Err(Thrown::new("LogicException", method, 0).into());
        }
        // The file is free again when the hook runs.
        let answer = body(&answer, &mut self.file.lock().unwrap());
        hooked(&format!("after {method}"));
        Ok(answer)
    }
}

impl StreamWrapper for Scripted {
    fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
        let size = SCRIPT.with_borrow(|script| script["size"].as_u64().unwrap_or(10));
        self.file.lock().unwrap().data = bytes(usize::try_from(size).unwrap());
        Ok(true)
    }

    fn stream_read(&self, count: usize) -> Answer<Option<Vec<u8>>> {
        self.call("read", &[json!(count)], |answer, file| {
            if answer == "fail" {
                return None;
            }
            if answer == "over" && file.position < file.data.len() {
                file.position += count;
                return Some(vec![b'z'; count + 10]);
            }
            let most = answer
                .as_u64()
                .map_or(count, |most| count.min(usize::try_from(most).unwrap()));
            let from = file.position.min(file.data.len());
            let read = file.data[from..file.data.len().min(from + most)].to_vec();
            file.position += read.len();
            Some(read)
        })
    }

    fn stream_write(&self, data: &[u8]) -> Answer<Option<usize>> {
        self.call("write", &[json!(data.len())], |answer, file| {
            let written = match answer.as_str() {
                Some("ok") => Some(data.len()),
                Some("over") => Some(data.len() + 5),
                Some(_) => None,
                None => Some(
                    data.len()
                        .min(usize::try_from(answer.as_u64().unwrap()).unwrap()),
                ),
            };
            let kept = data.len().min(written.unwrap_or(0));
            let from = file.position.min(file.data.len());
            let to = file.data.len().min(file.position + kept);
            file.data.splice(from..to, data[..kept].iter().copied());
            file.position += kept;
            written
        })
    }

    fn stream_eof(&self) -> Answer<bool> {
        self.call("eof", &[], |_, file| file.position >= file.data.len())
    }

    fn stream_tell(&self) -> Answer<Option<i64>> {
        self.call("tell", &[], |_, file| i64::try_from(file.position).ok())
    }

    fn stream_seek(&self, offset: i64, whence: i64) -> Answer<bool> {
        self.call("seek", &[json!(offset), json!(whence)], |answer, file| {
            let target = if whence == SEEK_END {
                file.size() + offset
            } else {
                offset
            };
            match usize::try_from(target) {
                Ok(target) if answer == "ok" => {
                    file.position = target.min(file.data.len());
                    true
                }
                _ => false,
            }
        })
    }

    fn stream_flush(&self) -> Answer<bool> {
        self.call("flush", &[], |answer, _| answer == "ok")
    }

    fn stream_stat(&self) -> Answer<Option<PhpArray>> {
        self.call("stat", &[], |_, file| {
            let mut stat = PhpArray::new();
            stat.insert("size", Value::Int(file.size()));
            Some(stat)
        })
    }

    fn stream_close(&self) -> Answer<()> {
        self.call("close", &[], |_, _| ())
    }
}

/// The recorder's error handler.
fn install_handler() {
    let handler = Handler::new(|error| {
        let message = error.message.to_string_lossy();
        log(json!(["error", error.level.constant(), message]));
        hooked("handler");
        Ok(true)
    });
    set_error_handler(Some(handler), E_ALL);
}

/// The recorder's `record()`.
fn steps(case: &Json) -> Vec<Json> {
    let (class, new) = *CLASSES
        .iter()
        .find(|(class, _)| *class == case["class"])
        .unwrap();
    let wrapper = class.to_ascii_lowercase();
    // A hook may have left the name to no class, or to another one.
    if stream_get_wrappers().contains(&wrapper) {
        stream_wrapper_unregister(&wrapper).unwrap();
    }
    stream_wrapper_register(&wrapper, class, new).unwrap();
    SCRIPT.set(case["script"].clone());
    END.set(None);
    let stream = open(&format!("{wrapper}://p"));
    STREAM.set(Some(stream));
    HOOK.set(Some(Hook {
        place: case["hook"]["place"].as_str().unwrap().to_owned(),
        nth: case["hook"]["nth"].as_u64().unwrap(),
        operations: case["hook"]["operations"].as_array().unwrap().clone(),
    }));
    let mut steps = Vec::new();
    for operation in case["operations"].as_array().unwrap() {
        LOG.take();
        let answer = answer(operation);
        let mut log = LOG.take();
        if let Some(end) = END.get() {
            log.truncate(end);
            steps.push(json!({"log": log}));
            break;
        }
        steps.push(json!({"answer": answer, "log": log}));
    }
    assert!(HOOK.take().is_none(), "the hook was not due");
    LOG.take();
    drop(STREAM.take());
    let log = LOG.take();
    if END.get().is_none() {
        steps.push(json!({"log": log}));
    }
    steps
}

#[test]
fn calls_inside_calls_like_php() {
    limited(|started| {
        install_handler();
        let cases: Vec<Json> =
            serde_json::from_str(include_str!("data/stream_reentry.json")).unwrap();
        assert_eq!(cases.len(), 1501);
        for (number, case) in cases.iter().enumerate() {
            let described = format!(
                "case {number}: {} {} {} {}",
                case["class"], case["script"], case["hook"], case["operations"]
            );
            started.send(described.clone()).unwrap();
            assert_eq!(case["steps"], Json::Array(steps(case)), "{described}");
        }
    });
}

/// A custom stream that uses its own resource in a method.
struct Reentrant {
    own: &'static OnceLock<Resource>,
    seen: &'static Mutex<Vec<String>>,
}

impl Reentrant {
    fn note(&self, what: Result<bool, Thrown>) {
        let text = match what {
            Ok(answer) => answer.to_string(),
            Err(e) => format!("{}: {}", e.class, e.message.to_string_lossy()),
        };
        self.seen.lock().unwrap().push(text);
    }
}

impl CustomStream for Reentrant {
    fn read(&mut self, length: usize) -> Result<Option<Vec<u8>>, Thrown> {
        let own = self.own.get().unwrap();
        self.note(feof(own));
        self.note(fclose(own));
        self.note(Ok(own.is_open()));
        let wrapper = WrapperOrOptions::Wrapper(b"w");
        self.note(stream_context_set_option(
            own,
            wrapper,
            Some(b"o"),
            Some(Value::Null),
        ));
        self.note(stream_context_get_options(own).map(|options| options.is_empty()));
        Ok(Some(vec![b'a'; length]))
    }

    fn write(&mut self, _data: &[u8]) -> Result<Option<i64>, Thrown> {
        Ok(None)
    }

    fn eof(&mut self) -> Result<bool, Thrown> {
        Ok(false)
    }

    fn tell(&mut self) -> Option<i64> {
        None
    }

    fn seek(&mut self, _offset: i64, _whence: i64) -> Result<i64, Thrown> {
        Ok(-1)
    }

    fn contents(&mut self, _length: Option<usize>) -> Result<Option<Vec<u8>>, Thrown> {
        Ok(None)
    }

    fn meta_data(&mut self) -> PhpArray {
        PhpArray::new()
    }

    fn close(&mut self) {
        self.note(feof(self.own.get().unwrap()));
    }
}

#[test]
fn a_custom_stream_that_uses_itself_is_refused() {
    static OWN: OnceLock<Resource> = OnceLock::new();
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    limited(|_| {
        let stream = OWN.get_or_init(|| {
            Resource::custom(Reentrant {
                own: &OWN,
                seen: &SEEN,
            })
        });
        assert_eq!(fread(stream, 2).unwrap().unwrap(), "aa");
        assert_eq!(fclose(stream), Ok(true));
        let refused = "the custom stream is in use by the call this one is made from";
        assert_eq!(
            *SEEN.lock().unwrap(),
            [
                format!("LogicException: feof(): {refused}"),
                format!("LogicException: fclose(): {refused}"),
                "true".to_owned(),
                "true".to_owned(),
                "false".to_owned(),
                "TypeError: feof(): supplied resource is not a valid stream resource".to_owned(),
            ]
        );
    });
}

/// A wrapper that shows a second thread inside one of its calls.
struct Alone {
    inside: Mutex<()>,
}

impl StreamWrapper for Alone {
    fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
        Ok(true)
    }

    fn stream_write(&self, data: &[u8]) -> Answer<Option<usize>> {
        let alone = self.inside.try_lock().is_ok_and(|inside| {
            thread::sleep(Duration::from_millis(1));
            drop(inside);
            true
        });
        Ok(alone.then_some(data.len()))
    }
}

#[test]
fn threads_take_turns() {
    limited(|_| {
        let new = |_| -> Box<dyn StreamWrapper> {
            Box::new(Alone {
                inside: Mutex::new(()),
            })
        };
        assert!(stream_wrapper_register("alone", "Alone", new).unwrap());
        let stream = open("alone://x");
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..25 {
                        assert_eq!(fwrite(&stream, b"x"), Ok(Some(1)));
                    }
                });
            }
        });
        assert_eq!(ftell(&stream), Ok(Some(100)));
    });
}

type Read = fn(&Resource) -> Result<Option<PhpString>, Thrown>;

/// A read inside a read is refused however often it nests, and the stream
/// works afterwards.
#[rstest]
#[case::fread(|s: &Resource| fread(s, 1))]
#[case::stream_get_contents(|s: &Resource| stream_get_contents(s, None, -1))]
fn a_read_that_reads_itself_ends(#[case] read: Read) {
    thread_local! {
        static READ: Cell<Option<Read>> = const { Cell::new(None) };
    }
    struct Endless;
    impl StreamWrapper for Endless {
        fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
            Ok(true)
        }

        fn stream_read(&self, _count: usize) -> Answer<Option<Vec<u8>>> {
            if let Some(read) = READ.get() {
                let own = STREAM.with_borrow(Clone::clone).unwrap();
                return Ok(read(&own)?.map(|bytes| bytes.to_vec()));
            }
            Ok(Some(b"abc".to_vec()))
        }

        fn stream_eof(&self) -> Answer<bool> {
            Ok(false)
        }
    }
    limited(move |_| {
        assert!(stream_wrapper_register("endless", "Endless", |_| Box::new(Endless)).unwrap());
        let stream = open("endless://x");
        STREAM.set(Some(stream.clone()));
        READ.set(Some(read));
        let thrown = fread(&stream, 3).unwrap_err();
        assert_eq!(thrown.class, "LogicException");
        READ.set(None);
        assert_eq!(fseek(&stream, 0, SEEK_SET), Ok(-1));
        assert_eq!(fread(&stream, 3).unwrap().unwrap(), "abc");
        stream::take_warnings();
    });
}

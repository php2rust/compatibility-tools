//! The cases of `oracle/recorders/php_http_stream_cases.json`: the requests,
//! the answers of `fopen()` and of every call, and the notifications and
//! warnings in their order are PHP's (`tests/data/http_stream.json`). Cases
//! with `enable_crypto` open a socket and encrypt it in place of `fopen()`.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers; a panic is a test failure"
)]

use std::cell::RefCell;
use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use std::{str, thread};

use php2rs_compatibility_tools::http_stream::{
    Ini, Notification, Notifier, OpenSslCertificate, TlsStream, enable_crypto, fopen, set_ini,
};
use php2rs_compatibility_tools::value::error_handler::{self, E_ALL};
use php2rs_compatibility_tools::value::ops::to_float;
use php2rs_compatibility_tools::value::stream::{self, Resource, StreamError};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, base64};
use serde_json::{Map, Value as Json, json};
use x509_parser::prelude::{FromDer as _, X509Certificate};

use crate::certificates::Certificates;
use crate::server::{self, Observed};

/// Cases at the same time. Most of a case is waiting.
const WORKERS: usize = 8;

/// Without a route the connection does not time out as it did for PHP.
const NO_ROUTE: &str = "Network is unreachable";

thread_local! {
    static EVENTS: RefCell<Vec<Json>> = const { RefCell::new(Vec::new()) };
}

fn record(event: Json) {
    EVENTS.with_borrow_mut(|events| events.push(event));
}

#[test]
fn recorded_cases() {
    let recorded: Json = serde_json::from_str(include_str!("data/http_stream.json")).unwrap();
    let cases = recorded["cases"].as_array().unwrap();
    let certificates = Certificates::new();
    let next = AtomicUsize::new(0);
    let wrong = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    // On a thread of its own: the settings and the error
                    // handler are a thread's
                    let result =
                        thread::scope(|scope| scope.spawn(|| check(case, &certificates)).join());
                    let problem = result.unwrap_or_else(|_| Some("panicked".to_owned()));
                    if let Some(problem) = problem {
                        let name = case["name"].as_str().unwrap();
                        wrong.lock().unwrap().push(format!("{name}: {problem}"));
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    let (count, all) = (wrong.len(), cases.len());
    assert!(wrong.is_empty(), "{count} of {all}:\n{}", wrong.join("\n"));
}

/// Puts the recording's placeholders into what the test sees.
#[derive(Clone)]
struct Recorder {
    port: String,
    dir: String,
}

impl Recorder {
    /// Text as the recording has it.
    fn text(&self, bytes: &[u8]) -> Json {
        let Ok(text) = str::from_utf8(bytes) else {
            return json!({"base64": base64::encode(bytes)});
        };
        let text = text
            .replace(&self.dir, "{dir}")
            .replace(&format!(":{}", self.port), ":{port}")
            // Without a name server
            .replace(
                "Temporary failure in name resolution",
                "Name or service not known",
            );
        Json::String(text)
    }

    /// Text, or PHP's `false`.
    fn text_or_false(&self, text: Option<&PhpString>) -> Json {
        text.map_or(Json::Bool(false), |text| self.text(text.as_bytes()))
    }

    fn array(&self, values: &PhpArray) -> Json {
        if values.is_list() {
            return values.values().map(|value| self.value(value)).collect();
        }
        let entries = values.iter().map(|(key, value)| {
            let key = String::from_utf8_lossy(&key.bytes()).into_owned();
            (key, self.value(value))
        });
        Json::Object(entries.collect::<Map<_, _>>())
    }

    fn value(&self, value: &Value) -> Json {
        match value {
            Value::Null => Json::Null,
            Value::Bool(value) => json!(value),
            Value::Int(value) => json!(value),
            Value::String(value) => self.text(value.as_bytes()),
            Value::Array(values) => self.array(values),
            other => panic!("{other:?}"),
        }
    }

    fn thrown(&self, thrown: &Thrown) -> Json {
        let message = self.text(thrown.message.as_bytes());
        json!(["thrown", thrown.class, message, thrown.code])
    }

    /// Runs `f` and records the errors that it raises. The handler throws at
    /// one that has the text `throw_at`.
    fn handle<R>(&self, throw_at: Option<&str>, f: impl FnOnce() -> R) -> R {
        let this = self.clone();
        let throw_at = throw_at.map(str::to_owned);
        let handler = move |error: &error_handler::Error| {
            let message = this.text(error.message.as_bytes());
            record(json!(["error", error.level.constant(), message]));
            let text = error.message.to_string_lossy();
            if throw_at.as_ref().is_some_and(|part| text.contains(part)) {
                return Err(Thrown::new("RuntimeException", "thrown by the handler", 8));
            }
            Ok(true)
        };
        error_handler::with_handler(E_ALL, handler, f)
    }

    /// The notification callback of a case.
    fn notifier(&self, case: &Json) -> Notifier {
        let this = self.clone();
        let throw_at = case["throw_at"].as_i64();
        let nth = case["throw_nth"].as_u64().unwrap_or(1);
        let count = AtomicU64::new(0);
        Notifier::new(move |notification: &Notification| {
            let code = notification.code as i64;
            let message = notification.message.as_ref();
            record(json!([
                "notification",
                code,
                notification.severity as i64,
                message.map(|message| this.text(message.as_bytes())),
                notification.message_code,
                notification.bytes_transferred,
                notification.bytes_max,
            ]));
            if throw_at == Some(code) && count.fetch_add(1, Ordering::Relaxed) + 1 == nth {
                return Err(Thrown::new("RuntimeException", "thrown by the callback", 7));
            }
            Ok(())
        })
    }
}

/// Replaces the placeholders of a case by `places`.
fn fill(value: &Json, places: &[(String, String)]) -> Json {
    match value {
        Json::String(text) => {
            let places = places.iter();
            let filled = places.fold(text.clone(), |text, (name, value)| {
                text.replace(name, value)
            });
            Json::String(filled)
        }
        Json::Array(values) => values.iter().map(|value| fill(value, places)).collect(),
        Json::Object(values) => {
            let values = values.iter();
            let filled = values.map(|(name, value)| (name.clone(), fill(value, places)));
            Json::Object(filled.collect())
        }
        other => other.clone(),
    }
}

/// An option of a case.
fn value(json: &Json) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(value) => Value::Bool(*value),
        Json::Number(number) => number
            .as_i64()
            .map_or_else(|| Value::Float(number.as_f64().unwrap()), Value::Int),
        Json::String(text) => Value::from(text.as_str()),
        Json::Array(values) => Value::Array(PhpArray::list(values.iter().map(value))),
        Json::Object(_) => Value::Array(array(json)),
    }
}

/// An object of a case as an array; empty when the case has none.
fn array(json: &Json) -> PhpArray {
    let entries = json.as_object().into_iter().flatten();
    entries
        .map(|(name, json)| (Key::from(name.as_str()), value(json)))
        .collect()
}

/// Runs a case; what differs from PHP.
fn check(case: &Json, certificates: &Certificates) -> Option<String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let recorder = Recorder {
        port: listener.local_addr().unwrap().port().to_string(),
        dir: certificates.dir().to_owned(),
    };
    let mut places = certificates.placeholders.clone();
    places.push(("{port}".to_owned(), recorder.port.clone()));
    places.push(("{dir}".to_owned(), recorder.dir.clone()));
    let filled = fill(case, &places);

    let mut ssl = fill(&json!({"local_cert": "{dir}/server.pem"}), &places);
    if let Some(options) = filled["server_ssl"].as_object() {
        ssl.as_object_mut().unwrap().extend(options.clone());
    }
    let connections = filled["connections"].as_array();
    let connections = connections.cloned().unwrap_or_default();
    // Without steps the recorder has no server either
    let observations = server::start(listener, connections, ssl);

    set_ini(ini(&case["ini"]));
    let started = Instant::now();
    let is_refused = if case["enable_crypto"] == true {
        encrypt(&filled, &recorder)
    } else {
        client(&filled, &recorder)
    };
    let elapsed = started.elapsed();
    let events = Json::Array(EVENTS.take());

    // What the crate refuses and PHP does has the reason in "refused"
    let refusal = case["refused"].as_str();
    if is_refused || refusal.is_some() {
        let is_known = is_refused && refusal.is_some();
        return (!is_known).then(|| format!("refused: {is_refused}, expected: {refusal:?}"));
    }
    // What PHP trusts and the crate does not has the reason in "stricter"
    if case["stricter"].is_string() {
        let is_untrusted = events
            .as_array()
            .unwrap()
            .contains(&json!(["fopen", false]));
        return (!is_untrusted).then(|| format!("trusted: {events}"));
    }
    if events.to_string().contains(NO_ROUTE) {
        return None;
    }
    let mut seen = observe(&observations, case, &recorder);
    seen["events"] = events;
    let mut wrong = Vec::new();
    for what in ["events", "requests", "client", "crypto"] {
        let (is, should) = (&seen[what], &case[what]);
        if is != should {
            wrong.push(format!("{what}\n  Rust {is}\n  PHP  {should}"));
        }
    }
    let expected = Duration::from_millis(case["tenths"].as_u64().unwrap() * 100);
    let is_in_time = elapsed + Duration::from_millis(100) >= expected
        && elapsed <= expected + Duration::from_secs(1);
    if !is_in_time {
        wrong.push(format!("took {elapsed:?}, PHP {expected:?}"));
    }
    (!wrong.is_empty()).then(|| wrong.join("\n"))
}

/// The settings of a case.
fn ini(settings: &Json) -> Ini {
    let text = |name: &str| settings[name].as_str().map(|text| text.as_bytes().to_vec());
    let mut ini = Ini {
        user_agent: text("user_agent"),
        from: text("from"),
        ..Ini::default()
    };
    if let Some(timeout) = settings["default_socket_timeout"].as_str() {
        ini.default_socket_timeout = to_float(&Value::from(timeout));
    }
    ini
}

/// What the server saw, once that is as much as in the recording.
fn observe(observations: &Receiver<Observed>, case: &Json, recorder: &Recorder) -> Json {
    let expected = case["requests"].as_array().unwrap().len();
    let mut requests = Vec::new();
    let mut seen = json!({});
    loop {
        let has = |what: &str| case[what].is_null() || !seen[what].is_null();
        let is_complete = requests.len() >= expected && has("client") && has("crypto");
        let wait = if is_complete { 30 } else { 1000 };
        match observations.recv_timeout(Duration::from_millis(wait)) {
            Ok(Observed::Request(request)) => requests.push(recorder.text(&request)),
            Ok(Observed::Client(name)) => seen["client"] = Json::String(name),
            Ok(Observed::Crypto(crypto)) => seen["crypto"] = crypto,
            Err(_) => break,
        }
    }
    seen["requests"] = Json::Array(requests);
    seen
}

/// A case with `enable_crypto`; whether the crate refused the options.
fn encrypt(case: &Json, recorder: &Recorder) -> bool {
    let context = stream::stream_context_create(&array(&case["options"])).unwrap();
    let port: u16 = recorder.port.parse().unwrap();
    let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    let mut line = Vec::new();
    while !line.ends_with(b"\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        line.extend(byte);
    }
    record(json!(["line", recorder.text(&line)]));

    let timeout = Some(Duration::from_secs(5));
    let function = "stream_socket_enable_crypto";
    let encrypted = recorder.handle(None, || {
        enable_crypto(socket, b"127.0.0.1", &context, timeout, function)
    });
    let encrypted = match encrypted {
        Ok(encrypted) => encrypted,
        Err(StreamError::Unsupported(_)) => return true,
        Err(StreamError::Thrown(thrown)) => panic!("{thrown:?}"),
    };
    record(json!(["enable_crypto", encrypted.is_some()]));
    if let Some(mut tls) = encrypted {
        for call in case["calls"].as_array().unwrap() {
            record(json!([call[0], call_encrypted(&mut tls, call, recorder)]));
        }
    }
    false
}

fn call_encrypted(tls: &mut TlsStream<TcpStream>, call: &Json, recorder: &Recorder) -> Json {
    match call[0].as_str().unwrap() {
        "write" => {
            let data = call[1].as_str().unwrap().as_bytes();
            tls.write_all(data).unwrap();
            tls.flush().unwrap();
            json!(data.len())
        }
        "select" => json!(i32::from(tls.is_ready())),
        "sleep" => {
            thread::sleep(Duration::from_millis(call[1].as_u64().unwrap()));
            Json::Null
        }
        "fread" => {
            let mut buffer = vec![0; usize::try_from(call[1].as_u64().unwrap()).unwrap()];
            let count = tls.read(&mut buffer).unwrap();
            recorder.text(&buffer[..count])
        }
        "contents" => {
            let mut contents = Vec::new();
            tls.read_to_end(&mut contents).unwrap();
            recorder.text(&contents)
        }
        other => panic!("{other}"),
    }
}

#[test]
fn encrypted_streams_go_to_other_threads() {
    const fn is_send<T: Send>() {}
    is_send::<TlsStream<TcpStream>>();
}

/// The recorder's calls; whether the crate refused the URL.
fn client(case: &Json, recorder: &Recorder) -> bool {
    let context = stream::stream_context_create(&array(&case["options"])).unwrap();
    let notifier = recorder.notifier(case);
    let throw_at = case["throw_at_error"].as_str();
    let default = format!("http://127.0.0.1:{}/", recorder.port);
    let url = case["url"].as_str().unwrap_or(&default).as_bytes();
    let mode = case["mode"].as_str().unwrap_or("r").as_bytes();

    let opened = recorder.handle(throw_at, || {
        fopen(url, mode, Some(&context), Some(&notifier))
    });
    let opened = match opened {
        Ok(opened) => {
            record(json!(["fopen", opened.is_some()]));
            opened
        }
        Err(StreamError::Thrown(thrown)) => {
            record(recorder.thrown(&thrown));
            None
        }
        Err(StreamError::Unsupported(_)) => return true,
    };
    let Some(opened) = opened else {
        return false;
    };
    let calls = match &case["calls"] {
        Json::Null => json!([["meta"], ["contents"], ["meta"]]),
        calls => calls.clone(),
    };
    for call in calls.as_array().unwrap() {
        let result = recorder.handle(throw_at, || run(&opened, &context, call, recorder));
        record(match result {
            Ok(result) => json!([call[0], result]),
            Err(thrown) => recorder.thrown(&thrown),
        });
    }
    false
}

fn run(
    opened: &Resource,
    context: &Resource,
    call: &Json,
    recorder: &Recorder,
) -> Result<Json, Thrown> {
    let int = |n: usize| call[n].as_i64();
    let int_or_false = |count: Option<i64>| count.map_or(Json::Bool(false), Json::from);
    Ok(match call[0].as_str().unwrap() {
        "meta" => recorder.array(&stream::stream_get_meta_data(opened)?),
        "context" => recorder.array(&stream::stream_context_get_options(opened)?),
        "fread" => recorder.text_or_false(stream::fread(opened, int(1).unwrap())?.as_ref()),
        "line" => {
            let ending = call[2].as_str().unwrap_or_default().as_bytes();
            let line = stream::stream_get_line(opened, int(1).unwrap(), ending)?;
            recorder.text_or_false(line.as_ref())
        }
        "contents" => {
            let contents = stream::stream_get_contents(opened, int(1), int(2).unwrap_or(-1))?;
            recorder.text_or_false(contents.as_ref())
        }
        "timeout" => {
            let (seconds, microseconds) = (int(1).unwrap(), int(2).unwrap_or_default());
            json!(stream::stream_set_timeout(opened, seconds, microseconds)?)
        }
        "blocking" => {
            let enable = call[1].as_bool().unwrap();
            json!(stream::stream_set_blocking(opened, enable)?)
        }
        "eof" => json!(stream::feof(opened)?),
        "tell" => int_or_false(stream::ftell(opened)?),
        "write" => {
            let data = call[1].as_str().unwrap().as_bytes();
            int_or_false(stream::fwrite(opened, data)?)
        }
        "seek" => {
            let (offset, whence) = (int(1).unwrap(), int(2).unwrap_or_default());
            json!(stream::fseek(opened, offset, whence)?)
        }
        "rewind" => json!(stream::rewind(opened)?),
        "flush" => json!(stream::fflush(opened)?),
        "stat" => {
            let stat = stream::fstat(opened)?;
            stat.map_or(Json::Bool(false), |stat| recorder.array(&stat))
        }
        "close" => json!(stream::fclose(opened)?),
        "sleep" => {
            thread::sleep(Duration::from_millis(call[1].as_u64().unwrap()));
            Json::Null
        }
        "select" => {
            let mut read = vec![opened.clone()];
            let microseconds = int(1).unwrap() * 1000;
            json!(stream::stream_select(&mut read, Some(0), microseconds)?)
        }
        "is_resource" => json!(opened.is_open()),
        "type" => json!(stream::get_resource_type(opened)),
        "certificates" => certificate_names(context)?,
        other => panic!("{other}"),
    })
}

/// The common names of the certificates that TLS put in the context.
fn certificate_names(context: &Resource) -> Result<Json, Thrown> {
    let name = |certificate: &Value| {
        let object = certificate.as_object().unwrap();
        let certificate: &OpenSslCertificate = object.downcast_ref().unwrap();
        let (_, certificate) = X509Certificate::from_der(certificate.der()).unwrap();
        let mut names = certificate.subject().iter_common_name();
        Json::from(names.next().unwrap().as_str().unwrap())
    };
    let options = stream::stream_context_get_options(context)?;
    let Some(Value::Array(ssl)) = options.get(&Key::from("ssl")) else {
        return Ok(json!([null, null]));
    };
    let certificate = ssl.get(&Key::from("peer_certificate")).map(name);
    let chain = match ssl.get(&Key::from("peer_certificate_chain")) {
        Some(Value::Array(chain)) => Some(chain.values().map(name).collect::<Json>()),
        _ => None,
    };
    Ok(json!([certificate, chain]))
}

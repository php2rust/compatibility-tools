//! `error_reporting()`, `@`, the stack of `set_error_handler()`,
//! `trigger_error()` and `error_get_last()`, recorded from PHP 8.4.27
//! (`tests/data/error_state.json`,
//! `oracle/recorders/php_value_error_state.php`). Each scenario runs the
//! recorder's steps and notes what the recorder noted.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::cell::RefCell;
use std::panic;

use php2rust_value::error_handler::{
    self, E_ALL, E_COMPILE_ERROR, E_COMPILE_WARNING, E_CORE_ERROR, E_CORE_WARNING, E_DEPRECATED,
    E_ERROR, E_NOTICE, E_PARSE, E_RECOVERABLE_ERROR, E_USER_DEPRECATED, E_USER_ERROR,
    E_USER_NOTICE, E_USER_WARNING, E_WARNING, Error, ErrorLevel, Handler, TriggerError,
    error_clear_last, error_get_last, error_reporting, restore_error_handler, set_error_handler,
    set_error_reporting, silence, trigger_error,
};
use php2rust_value::{PhpArray, Thrown, Value, ops};
use rstest::rstest;
use serde_json::{Value as Json, json};

thread_local! {
    static LOG: RefCell<Vec<Json>> = const { RefCell::new(Vec::new()) };
    /// The recorder's `$previous`, which a handler captures by reference.
    static PREVIOUS: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

fn recorded() -> Json {
    serde_json::from_str(include_str!("data/error_state.json")).unwrap()
}

fn note(entry: Json) {
    LOG.with_borrow_mut(|log| log.push(entry));
}

fn text(error: &Error) -> String {
    error.message.to_string_lossy().into_owned()
}

/// The recorder's `handler()`: notes the call and answers `answer`.
fn handler(name: &'static str, answer: bool) -> Handler {
    Handler::new(move |error| {
        note(json!([
            name,
            error.level.constant(),
            text(error),
            error_reporting()
        ]));
        Ok(answer)
    })
}

/// The recorder's `last()`.
fn note_last() {
    note(error_get_last().map_or(Json::Null, |e| json!([e.level.constant(), text(&e)])));
}

/// `trigger_error()` under the recorder's `attempt()`.
fn attempt(message: &str, level: i64) -> Json {
    match trigger_error(message, level) {
        Ok(()) => json!(true),
        Err(TriggerError::Thrown(thrown)) => {
            json!([thrown.class, thrown.message.to_string_lossy()])
        }
        Err(TriggerError::ScriptEnd(error)) => panic!("the script ended: {error:?}"),
    }
}

/// `trigger_error($message)`.
fn notice(message: &str) {
    assert_eq!(json!(true), attempt(message, E_USER_NOTICE));
}

/// `note(set_error_handler(null))` where PHP returns null.
fn note_no_handler() {
    assert!(set_error_handler(None, E_ALL).is_none());
    note(Json::Null);
}

fn note_is(previous: Option<Handler>, expected: &Handler) {
    note(json!(previous.is_some_and(|p| p.same(expected))));
}

/// `restore_error_handler()`, which always returns true.
fn note_restore() {
    restore_error_handler();
    note(json!(true));
}

fn error_reporting_levels() {
    note(json!(error_reporting()));
    note(json!(set_error_reporting(E_WARNING)));
    note(json!(error_reporting()));
    note(json!(set_error_reporting(E_ALL)));
    note(json!(set_error_reporting(-1)));
    note(json!(error_reporting()));
}

fn silence_keeps_fatal() {
    note(json!(silence(error_reporting)));
    for level in [E_WARNING | E_USER_ERROR, E_WARNING, 0] {
        set_error_reporting(level);
        note(json!(silence(error_reporting)));
    }
    note(json!(error_reporting()));
}

fn level_set_inside_silence() {
    for (before, inside) in [
        (E_ALL, E_NOTICE),
        (E_ALL, E_USER_ERROR),
        (E_ALL, 0),
        (E_USER_ERROR, E_ERROR),
    ] {
        set_error_reporting(before);
        note(json!(silence(|| {
            set_error_reporting(inside);
            error_reporting()
        })));
        note(json!(error_reporting()));
    }
}

fn nested_silence() {
    note(silence(|| {
        json!([silence(error_reporting), error_reporting()])
    }));
    note(json!(error_reporting()));
    let thrown = silence(|| Err::<(), _>(Thrown::new("LogicException", "x", 0))).unwrap_err();
    note(json!([thrown.class, thrown.message.to_string_lossy()]));
    note(json!(error_reporting()));
}

fn silenced_error_reaches_handler() {
    set_error_handler(Some(handler("h", true)), E_ALL);
    note(silence(|| attempt("m", E_USER_WARNING)));
    set_error_reporting(0);
    note(attempt("n", E_USER_NOTICE));
    note_last();
}

fn levels() {
    set_error_handler(Some(handler("h", true)), E_ALL);
    note(attempt("default", E_USER_NOTICE));
    note(attempt("w", E_USER_WARNING));
    note(attempt("n", E_USER_NOTICE));
    note(attempt("d", E_USER_DEPRECATED));
    note(attempt("e", E_USER_ERROR));
    for level in [
        0,
        1,
        E_WARNING,
        E_DEPRECATED,
        E_USER_WARNING | E_USER_NOTICE,
        -1,
    ] {
        note(attempt("bad", level));
    }
}

fn previous_is_returned() {
    let a = handler("a", true);
    assert!(set_error_handler(Some(a.clone()), E_ALL).is_none());
    note(Json::Null);
    note_is(set_error_handler(Some(handler("b", true)), E_ALL), &a);
    notice("1");
    note_restore();
    notice("2");
    note_restore();
    notice("3");
    note_last();
    note_restore();
    note_no_handler();
}

fn null_handler() {
    let a = handler("a", true);
    set_error_handler(Some(a.clone()), E_ALL);
    note_is(set_error_handler(None, E_ALL), &a);
    notice("1");
    note_last();
    note_no_handler();
    restore_error_handler();
    notice("2");
    restore_error_handler();
    notice("3");
    note_last();
    restore_error_handler();
    notice("4");
    note_last();
}

fn earlier_handler_not_asked() {
    set_error_handler(Some(handler("a", true)), E_ALL);
    set_error_handler(Some(handler("b", true)), E_USER_WARNING);
    notice("1");
    note_last();
    attempt("2", E_USER_WARNING);
    restore_error_handler();
    notice("3");
}

fn mask_comes_back() {
    set_error_handler(Some(handler("a", true)), E_USER_WARNING);
    set_error_handler(Some(handler("b", true)), E_ALL);
    restore_error_handler();
    notice("1");
    attempt("2", E_USER_WARNING);
}

/// PHP takes any answer but false for "handled".
fn answers() {
    for answer in [true, false, true, true, true] {
        error_clear_last();
        set_error_handler(Some(handler("h", answer)), E_ALL);
        note(attempt("m", E_USER_WARNING));
        note_last();
        restore_error_handler();
    }
}

fn handler_calls_previous() {
    set_error_handler(Some(handler("a", false)), E_USER_NOTICE);
    let replaced = set_error_handler(
        Some(Handler::new(move |error| {
            note(json!(["b", error.level.constant()]));
            PREVIOUS.with_borrow(Clone::clone).unwrap().call(error)
        })),
        E_ALL,
    );
    PREVIOUS.set(replaced);
    attempt("1", E_USER_WARNING);
    note_last();
}

fn last_error() {
    note_last();
    silence(|| notice("silenced"));
    note_last();
    set_error_reporting(0);
    attempt("not reported", E_USER_WARNING);
    note_last();
    set_error_handler(Some(handler("h", true)), E_ALL);
    notice("handled");
    note_last();
    error_clear_last();
    note_last();
}

fn throwing_handler() {
    let h = Handler::new(|error| Err(Thrown::new("ErrorException", error.message.clone(), 0)));
    set_error_handler(Some(h.clone()), E_ALL);
    note(attempt("m", E_USER_WARNING));
    note_last();
    note_is(set_error_handler(None, E_ALL), &h);
}

fn error_inside_handler() {
    set_error_handler(Some(handler("a", true)), E_ALL);
    set_error_handler(
        Some(Handler::new(|error| {
            note(json!(["b", text(error)]));
            attempt("inner", E_USER_WARNING);
            note_last();
            Ok(true)
        })),
        E_ALL,
    );
    notice("outer");
    note_last();
    notice("again");
}

fn current_inside_handler() {
    set_error_handler(Some(handler("a", true)), E_ALL);
    let b = Handler::new(|error| {
        note(json!(["b", text(error)]));
        note_no_handler();
        note_restore();
        Ok(true)
    });
    set_error_handler(Some(b.clone()), E_ALL);
    notice("1");
    note_is(set_error_handler(None, E_ALL), &b);
}

fn installed_inside_handler() {
    set_error_handler(Some(handler("a", true)), E_ALL);
    set_error_handler(
        Some(Handler::new(|error| {
            note(json!(["b", text(error)]));
            set_error_handler(Some(handler("c", true)), E_ALL);
            notice("inner");
            Ok(true)
        })),
        E_ALL,
    );
    notice("1");
    for message in ["2", "3", "4", "5"] {
        notice(message);
        if message != "5" {
            restore_error_handler();
        }
    }
    note_last();
}

fn restored_inside_handler() {
    set_error_handler(Some(handler("a", true)), E_ALL);
    set_error_handler(
        Some(Handler::new(|error| {
            note(json!(["b", text(error)]));
            restore_error_handler();
            notice("inner");
            Ok(true)
        })),
        E_ALL,
    );
    notice("1");
    notice("2");
    restore_error_handler();
    notice("3");
    note_last();
}

fn engine_warning() {
    let cast = || {
        let string = ops::to_string(&Value::Array(PhpArray::new())).unwrap();
        note(json!(string.to_string_lossy()));
    };
    silence(cast);
    note_last();
    error_clear_last();
    set_error_handler(Some(handler("h", false)), E_ALL);
    cast();
    note_last();
}

#[rstest]
#[case("error_reporting returns the old level", error_reporting_levels)]
#[case("silence keeps the fatal levels", silence_keeps_fatal)]
#[case("a level set inside silence", level_set_inside_silence)]
#[case("silence is nested and restored after a throw", nested_silence)]
#[case(
    "a silenced error reaches the handler",
    silenced_error_reaches_handler
)]
#[case("levels and defaults", levels)]
#[case("the previous handler is returned", previous_is_returned)]
#[case("a null handler hides the previous one", null_handler)]
#[case("an earlier handler is not asked", earlier_handler_not_asked)]
#[case("the mask comes back with its handler", mask_comes_back)]
#[case("what a handler answers", answers)]
#[case("a handler calls the previous one", handler_calls_previous)]
#[case("error_get_last and error_clear_last", last_error)]
#[case("a handler that throws", throwing_handler)]
#[case("an error inside a handler", error_inside_handler)]
#[case("the current handler inside a handler", current_inside_handler)]
#[case("a handler installed inside a handler", installed_inside_handler)]
#[case("a handler restored inside itself", restored_inside_handler)]
#[case("an engine warning follows the same path", engine_warning)]
fn scenario_like_php(#[case] name: &str, #[case] steps: fn()) {
    steps();
    assert_eq!(
        Json::Array(LOG.take()),
        recorded()["scenarios"][name],
        "{name}"
    );
}

/// `trigger_error('e', E_USER_ERROR)` as the recorder's processes run it:
/// a script that ends prints nothing more and exits with 255, past its
/// `catch (\Throwable)`.
#[rstest]
#[case("no handler", None, E_ALL)]
#[case("silenced", None, E_ALL)]
#[case("handler answers false", Some(Ok(false)), E_ALL)]
#[case("mask without the level", Some(Ok(true)), E_USER_WARNING)]
#[case("handler answers true", Some(Ok(true)), E_ALL)]
#[case("handler throws", Some(Err("LogicException")), E_ALL)]
fn user_error_ends_the_script_like_php(
    #[case] name: &str,
    #[case] answer: Option<Result<bool, &'static str>>,
    #[case] levels: i64,
) {
    if let Some(answer) = answer {
        set_error_handler(
            Some(Handler::new(move |error| match answer {
                Ok(answer) => Ok(answer),
                // The recorder's handler leaves the deprecation alone
                Err(_) if error.level != ErrorLevel::UserError => Ok(true),
                Err(class) => Err(Thrown::new(class, error.message.clone(), 0)),
            })),
            levels,
        );
    }
    let result = if name == "silenced" {
        silence(|| trigger_error("e", E_USER_ERROR))
    } else {
        trigger_error("e", E_USER_ERROR)
    };
    let (output, status) = match &result {
        Ok(()) => ("after".to_owned(), 0),
        Err(TriggerError::Thrown(thrown)) => (format!("caught {}", thrown.class), 0),
        Err(TriggerError::ScriptEnd(error)) => {
            assert_eq!(
                (ErrorLevel::UserError, "e"),
                (error.level, &*text(error)),
                "{name}"
            );
            (String::new(), 255)
        }
    };
    let last = error_get_last().map(|e| json!([e.level.constant(), text(&e)]));
    let output = format!("{output}|{}", last.unwrap_or(Json::Null));
    assert_eq!(
        json!([output, status]),
        recorded()["script_ends"][name],
        "{name}"
    );
}

/// Not PHP: `trigger()` cannot say that the script ends, so it refuses.
#[test]
fn trigger_refuses_a_user_error() {
    set_error_handler(Some(handler("h", true)), E_ALL);
    let thrown = error_handler::trigger(ErrorLevel::UserError, "e").unwrap_err();
    assert_eq!("LogicException", thrown.class);
    assert!(LOG.take().is_empty());
}

#[test]
fn constants_are_php_values() {
    let constants = &recorded()["constants"];
    for (name, value) in [
        ("E_ERROR", E_ERROR),
        ("E_WARNING", E_WARNING),
        ("E_PARSE", E_PARSE),
        ("E_NOTICE", E_NOTICE),
        ("E_CORE_ERROR", E_CORE_ERROR),
        ("E_CORE_WARNING", E_CORE_WARNING),
        ("E_COMPILE_ERROR", E_COMPILE_ERROR),
        ("E_COMPILE_WARNING", E_COMPILE_WARNING),
        ("E_USER_ERROR", E_USER_ERROR),
        ("E_USER_WARNING", E_USER_WARNING),
        ("E_USER_NOTICE", E_USER_NOTICE),
        ("E_RECOVERABLE_ERROR", E_RECOVERABLE_ERROR),
        ("E_DEPRECATED", E_DEPRECATED),
        ("E_USER_DEPRECATED", E_USER_DEPRECATED),
        ("E_ALL", E_ALL),
    ] {
        assert_eq!(constants[name], value, "{name}");
    }
}

/// Not PHP: a Rust panic leaves the state as PHP leaves it after a throw.
#[test]
fn a_panic_restores_the_state() {
    let unwound = panic::catch_unwind(|| {
        error_handler::with_handler(
            E_ALL,
            |_| panic!("in the handler"),
            || silence(|| notice("m")),
        );
    });
    assert!(unwound.is_err());
    assert_eq!(E_ALL, error_reporting());
    assert!(set_error_handler(None, E_ALL).is_none());
}

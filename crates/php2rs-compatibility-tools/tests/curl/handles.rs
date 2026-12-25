//! What PHP does not have: threads, panics, and handles that go while
//! libcurl still knows them.

#![allow(
    clippy::unwrap_used,
    reason = "a handle that cannot be made fails the test"
)]

use std::panic::{self, AssertUnwindSafe};
use std::thread;

use php2rs_compatibility_tools::curl::constants::{
    CURL_LOCK_DATA_COOKIE, CURL_LOCK_DATA_DNS, CURLOPT_COOKIEFILE, CURLOPT_NOPROGRESS,
    CURLOPT_POSTFIELDS, CURLOPT_PREREQFUNCTION, CURLOPT_PRIVATE, CURLOPT_RETURNTRANSFER,
    CURLOPT_SHARE, CURLOPT_URL, CURLOPT_WRITEFUNCTION, CURLOPT_XFERINFOFUNCTION, CURLSHOPT_SHARE,
};
use php2rs_compatibility_tools::curl::{
    CurlHandle, curl_copy_handle, curl_errno, curl_exec, curl_init, curl_multi_add_handle,
    curl_multi_exec, curl_multi_getcontent, curl_multi_init, curl_multi_remove_handle,
    curl_multi_select, curl_setopt, curl_share_init, curl_share_setopt,
};
use php2rs_compatibility_tools::value::object::{Closure, StdClass};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use rstest::{fixture, rstest};

use crate::server;

#[fixture]
#[once]
fn port() -> u16 {
    server::start()
}

fn handle(port: u16, path: &str) -> CurlHandle {
    let url = format!("http://127.0.0.1:{port}/{path}");
    let handle = curl_init(Some(&url.into())).unwrap();
    assert!(curl_setopt(&handle, CURLOPT_RETURNTRANSFER, &Value::Bool(true)).unwrap());
    handle
}

/// `===` on handles.
#[test]
fn equality_is_identity() {
    let handle = curl_init(None).unwrap();
    assert_eq!(handle, handle.clone());
    assert_ne!(handle, curl_copy_handle(&handle).unwrap());
    let share = curl_share_init().unwrap();
    assert_eq!(share, share.clone());
    assert_ne!(share, curl_share_init().unwrap());
    let multi = curl_multi_init().unwrap();
    assert_eq!(multi, multi.clone());
    assert_ne!(multi, curl_multi_init().unwrap());
}

/// The number of a handle is its own, and a clone's.
#[test]
fn numbers() {
    let handles = [(); 3].map(|()| curl_init(None).unwrap());
    assert_eq!(handles[0].id(), handles[0].clone().id());
    assert_ne!(handles[0].id(), handles[1].id());
    assert_ne!(handles[1].id(), handles[2].id());
}

/// One handle for several threads: each has a whole transfer to itself.
#[rstest]
fn threads_take_turns(port: &u16) {
    let handle = handle(*port, "ok");
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..20 {
                    assert!(curl_exec(&handle).unwrap().identical(&Value::from("ok")));
                }
            });
        }
    });
}

/// Handles on several threads with one share handle.
#[rstest]
fn threads_share_a_share_handle(port: &u16) {
    let share = curl_share_init().unwrap();
    for data in [CURL_LOCK_DATA_COOKIE, CURL_LOCK_DATA_DNS] {
        assert!(curl_share_setopt(&share, CURLSHOPT_SHARE, &Value::Int(data)).unwrap());
    }
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..10 {
                    let handle = handle(*port, "cookie");
                    curl_setopt(&handle, CURLOPT_SHARE, &share.to_value()).unwrap();
                    curl_setopt(&handle, CURLOPT_COOKIEFILE, &Value::from("")).unwrap();
                    assert!(curl_exec(&handle).unwrap().identical(&Value::from("")));
                }
            });
        }
    });
}

/// A thread reads a handle while another one runs it in a multi handle.
#[rstest]
fn threads_and_a_multi_handle(port: &u16) {
    let multi = curl_multi_init().unwrap();
    let handles = [(); 3].map(|()| handle(*port, "chunks"));
    for handle in &handles {
        assert_eq!(curl_multi_add_handle(&multi, handle).unwrap(), 0);
    }
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut running = 1;
            while running > 0 {
                assert_eq!(curl_multi_exec(&multi, &mut running).unwrap(), 0);
                curl_multi_select(&multi, 0.005).unwrap();
            }
        });
        for handle in &handles {
            scope.spawn(move || {
                let is_done = || curl_multi_getcontent(handle).is_some_and(|body| body.len() == 11);
                while !is_done() {
                    thread::yield_now();
                }
                assert_eq!(curl_errno(handle), 0);
            });
        }
    });
}

/// A panic in a callback comes out of `curl_exec()`, and the handle works
/// after it.
#[rstest]
#[expect(
    clippy::disallowed_methods,
    reason = "the test is about where the panic comes out"
)]
fn panic_in_a_callback(port: &u16) {
    let handle = handle(*port, "ok");
    let callback = Closure::object(|_| panic!("in the callback"));
    curl_setopt(&handle, CURLOPT_WRITEFUNCTION, &callback).unwrap();
    let panic = panic::catch_unwind(AssertUnwindSafe(|| curl_exec(&handle))).unwrap_err();
    assert_eq!(*panic.downcast::<&str>().unwrap(), "in the callback");

    curl_setopt(&handle, CURLOPT_RETURNTRANSFER, &Value::Bool(true)).unwrap();
    assert!(curl_exec(&handle).unwrap().identical(&Value::from("ok")));
}

/// The exception of a closure comes out of `curl_exec()` with its object.
#[rstest]
fn exception_of_a_closure(port: &u16) {
    let handle = handle(*port, "ok");
    let exception = StdClass::object(PhpArray::new());
    let object = exception.as_object().unwrap().clone();
    let callback = Closure::throwing_object(move |_| {
        Err(Thrown::new("RuntimeException", "x", 3).with_object(object.clone()))
    });
    curl_setopt(&handle, CURLOPT_WRITEFUNCTION, &callback).unwrap();
    let thrown = curl_exec(&handle).unwrap_err();
    assert_eq!(thrown, Thrown::new("RuntimeException", "x", 3));
    assert!(Value::Object(thrown.object.unwrap()).identical(&exception));
}

/// Dropping the handles in the middle of a transfer, in both orders.
#[rstest]
fn drop_while_running(port: &u16, #[values(true, false)] multi_first: bool) {
    let multi = curl_multi_init().unwrap();
    let handle = handle(*port, "slow");
    curl_multi_add_handle(&multi, &handle).unwrap();
    let mut running = 0;
    curl_multi_exec(&multi, &mut running).unwrap();
    assert_eq!(running, 1);
    if multi_first {
        drop(multi);
        curl_setopt(&handle, CURLOPT_URL, &Value::from("x:")).unwrap();
        drop(handle);
    } else {
        drop(handle);
        drop(multi);
    }
}

/// A callback that removes its option runs to its end.
#[rstest]
fn callback_that_replaces_itself(port: &u16) {
    let handle = handle(*port, "ok");
    let callback = Closure::object(|arguments| {
        let handle = CurlHandle::from_value(&arguments[0]).unwrap();
        curl_setopt(&handle, CURLOPT_WRITEFUNCTION, &Value::Null).unwrap();
        curl_setopt(&handle, CURLOPT_RETURNTRANSFER, &Value::Bool(true)).unwrap();
        Value::Int(2)
    });
    curl_setopt(&handle, CURLOPT_WRITEFUNCTION, &callback).unwrap();
    assert!(curl_exec(&handle).unwrap().identical(&Value::from("")));
    assert!(curl_exec(&handle).unwrap().identical(&Value::from("ok")));
}

/// The copy of a handle has its own lists, and a removed handle works alone.
#[rstest]
fn copies_and_removed_handles(port: &u16) {
    let multi = curl_multi_init().unwrap();
    let handle = handle(*port, "ok");
    curl_multi_add_handle(&multi, &handle).unwrap();
    let copy = curl_copy_handle(&handle).unwrap();
    assert_eq!(curl_multi_remove_handle(&multi, &handle).unwrap(), 0);
    drop(multi);
    for handle in [handle, copy] {
        assert!(curl_exec(&handle).unwrap().identical(&Value::from("ok")));
    }
}

/// The copy of a handle whose hooks were set and removed does not use the
/// first handle.
#[rstest]
fn copy_outlives_removed_hooks(port: &u16) {
    let first = handle(*port, "chunks");
    curl_setopt(&first, CURLOPT_NOPROGRESS, &Value::Bool(false)).unwrap();
    for option in [CURLOPT_XFERINFOFUNCTION, CURLOPT_PREREQFUNCTION] {
        let callback = Closure::object(|_| Value::Int(0));
        curl_setopt(&first, option, &callback).unwrap();
        curl_setopt(&first, option, &Value::Null).unwrap();
    }
    let copy = curl_copy_handle(&first).unwrap();
    drop(first);
    assert!(
        curl_exec(&copy)
            .unwrap()
            .identical(&Value::from("onetwothree"))
    );
}

/// A handle in its own option lives on, as in PHP until its cycle collector
/// runs; it must not be a deadlock or a crash.
#[rstest]
fn handle_in_its_own_option() {
    let handle = curl_init(None).unwrap();
    assert!(curl_setopt(&handle, CURLOPT_PRIVATE, &handle.to_value()).unwrap());
    drop(handle);
}

#[rstest]
fn multipart_is_refused() {
    let handle = curl_init(None).unwrap();
    let mut fields = PhpArray::new();
    fields.insert("a", Value::Int(1));
    let thrown = curl_setopt(&handle, CURLOPT_POSTFIELDS, &Value::Array(fields)).unwrap_err();
    assert_eq!(thrown.class, "LogicException");
}

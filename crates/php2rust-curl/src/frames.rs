//! What callbacks throw while libcurl runs.
//!
//! An exception cannot cross libcurl. PHP keeps it, calls no other callback,
//! and throws it when the `curl_*` function returns; so does this module,
//! with one frame for each running function of the thread. A Rust panic in a
//! callback (a failed assertion in a test) takes the same way: unwinding
//! through C code would abort the process.
//!
//! Upstream: none

use std::any::Any;
use std::cell::RefCell;
use std::mem;
use std::panic::{self, AssertUnwindSafe};

use php2rust_value::{Thrown, error_handler};

#[derive(Default)]
struct Frame {
    thrown: Option<Thrown>,
    panic: Option<Box<dyn Any + Send>>,
}

thread_local! {
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

/// The frame of a running function, removed also when the function panics
/// outside of libcurl (in an error handler).
struct Entered;

impl Entered {
    fn new() -> Self {
        FRAMES.with_borrow_mut(|frames| frames.push(Frame::default()));
        Self
    }

    /// What was thrown into the frame.
    fn finish(self) -> Frame {
        let frame = FRAMES.with_borrow_mut(|frames| frames.last_mut().map(mem::take));
        drop(self);
        frame.unwrap_or_default()
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        // Dropped after the borrow: an exception may own anything
        let frame = FRAMES.with_borrow_mut(Vec::pop);
        drop(frame);
    }
}

/// Runs `f`, which calls libcurl; gives what a callback threw meanwhile.
pub fn run<T>(f: impl FnOnce() -> T) -> Result<T, Thrown> {
    let entered = Entered::new();
    let result = f();
    let frame = entered.finish();
    if let Some(panic) = frame.panic {
        panic::resume_unwind(panic);
    }
    frame.thrown.map_or(Ok(result), Err)
}

/// Whether the running function will throw.
pub fn is_throwing() -> bool {
    FRAMES.with_borrow(|frames| {
        let frame = frames.last();
        frame.is_some_and(|frame| frame.thrown.is_some() || frame.panic.is_some())
    })
}

/// Throws when the running function returns.
pub fn throw(thrown: Thrown) {
    FRAMES.with_borrow_mut(|frames| {
        if let Some(frame) = frames.last_mut() {
            frame.thrown = Some(match frame.thrown.take() {
                Some(previous) => thrown.append_previous(previous),
                None => thrown,
            });
        }
    });
}

/// `E_WARNING` inside the running function.
pub fn warn(message: String) {
    if let Err(thrown) = error_handler::warning(message) {
        throw(thrown);
    }
}

/// Runs the body of a callback that libcurl calls: `default` when it
/// panics.
#[expect(
    clippy::disallowed_methods,
    reason = "a panic must not reach libcurl's frames; `run` resumes it behind them"
)]
pub fn guard<T>(default: T, f: impl FnOnce() -> T) -> T {
    panic::catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|panic| {
        FRAMES.with_borrow_mut(|frames| {
            if let Some(frame) = frames.last_mut() {
                frame.panic.get_or_insert(panic);
            }
        });
        default
    })
}

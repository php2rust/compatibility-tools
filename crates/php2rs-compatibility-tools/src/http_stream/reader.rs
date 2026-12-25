//! PHP's reads: a buffer before the connection, with the notifications of
//! the body.

use std::mem;

use crate::http_stream::context::Wait;
use crate::http_stream::dechunk::Dechunk;
use crate::http_stream::events::Events;
use crate::http_stream::notification::{Notification, NotifyCode};
use crate::http_stream::transport::{Link, Received};
use crate::value::Thrown;
use crate::value::stream::find_line;

/// What one read of the connection did to the buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Got {
    /// Bytes came; a chunked body may still have nothing more for the
    /// buffer.
    Bytes,
    End,
    Reset,
    Nothing,
}

/// What the last read of the connection found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Open,
    TimedOut,
    Ended,
}

/// How far the body is.
#[derive(Debug, Clone, Copy, Default)]
struct Progress {
    done: i64,
    size: i64,
}

impl Progress {
    const fn notification(self, code: NotifyCode) -> Notification {
        let mut notification = Notification::new(code);
        notification.bytes_transferred = self.done;
        notification.bytes_max = self.size;
        notification
    }
}

/// The reading side of a stream.
pub struct Reader {
    pub link: Link,
    /// How long a read waits while the stream is blocking.
    pub timeout: Wait,
    pub is_blocking: bool,
    buffer: Vec<u8>,
    state: State,
    dechunk: Option<Dechunk>,
    /// `None` until the body begins.
    progress: Option<Progress>,
    pub events: Events,
}

impl Reader {
    pub const fn new(link: Link, timeout: Wait, events: Events) -> Self {
        Self {
            link,
            timeout,
            is_blocking: true,
            buffer: Vec::new(),
            state: State::Open,
            dechunk: None,
            progress: None,
            events,
        }
    }

    pub const fn state(&self) -> State {
        self.state
    }

    /// The bytes that are read and not taken.
    pub const fn buffered(&self) -> usize {
        self.buffer.len()
    }

    /// Whether the body is decoded from chunks.
    pub const fn is_dechunked(&self) -> bool {
        self.dechunk.is_some()
    }

    /// Decodes the body from here on.
    pub fn dechunk(&mut self) {
        let mut dechunk = Dechunk::new();
        self.buffer = dechunk.decode(&self.buffer);
        self.dechunk = Some(dechunk);
    }

    /// Tells the callback that a body of `size` bytes begins, and what is
    /// there of it.
    pub fn start(&mut self, size: i64) {
        self.progress = Some(Progress { done: 0, size });
        self.notify(NotifyCode::Progress);
        if !self.buffer.is_empty() {
            self.advance(self.buffer.len());
        }
    }

    /// Counts bytes that went over the connection, and tells the callback.
    pub fn advance(&mut self, count: usize) {
        let Some(progress) = &mut self.progress else {
            return;
        };
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        progress.done = progress.done.saturating_add(count);
        self.notify(NotifyCode::Progress);
    }

    fn notify(&mut self, code: NotifyCode) {
        let progress = self.progress.unwrap_or_default();
        self.events.notify(&progress.notification(code));
    }

    /// The answer of a function: `result`, unless the callback threw.
    pub fn finish<T>(&mut self, result: T) -> Result<T, Thrown> {
        self.events.take_thrown().map_or(Ok(result), Err)
    }

    const fn wait(&self) -> Wait {
        if self.is_blocking {
            self.timeout
        } else {
            Wait::No
        }
    }

    /// Reads the connection once, into the buffer.
    fn receive(&mut self, wait: Wait) -> Got {
        if self.state == State::Ended {
            return Got::End;
        }
        let got = match self.link.read(wait) {
            Received::Bytes(bytes) => {
                self.state = State::Open;
                let count = bytes.len();
                match &mut self.dechunk {
                    Some(dechunk) => self.buffer.extend(dechunk.decode(&bytes)),
                    None => self.buffer.extend(bytes),
                }
                self.advance(count);
                return Got::Bytes;
            }
            // A read that does not wait keeps `timed_out`: after a head
            // that timed out, PHP's non-blocking `fread()` gives "" and
            // `timed_out` stays (symfony-rs's `native_wrapper.json`).
            Received::Nothing => {
                if wait != Wait::No {
                    self.state = State::TimedOut;
                }
                return Got::Nothing;
            }
            Received::End => Got::End,
            Received::Reset => Got::Reset,
        };
        self.state = State::Ended;
        if self.dechunk.is_none() {
            self.notify(NotifyCode::Completed);
        }
        got
    }

    /// Takes up to `count` bytes out of the buffer.
    fn take(&mut self, count: usize) -> Vec<u8> {
        if count >= self.buffer.len() {
            return mem::take(&mut self.buffer);
        }
        let rest = self.buffer.split_off(count);
        mem::replace(&mut self.buffer, rest)
    }

    /// `fread()`: with bytes in the buffer, those and what can be had
    /// without waiting, else one read of the connection. `taken` counts the
    /// bytes, also when the callback threw.
    pub fn read(&mut self, length: usize, taken: &mut i64) -> Result<Option<Vec<u8>>, Thrown> {
        let got = if self.buffer.is_empty() {
            self.receive_chunks(length)
        } else if self.buffer.len() < length {
            self.receive(Wait::No)
        } else {
            Got::Bytes
        };
        let data = self.take(length);
        count(taken, data.len());
        let is_failure = got == Got::Reset || self.state == State::TimedOut;
        self.finish((!data.is_empty() || !is_failure).then_some(data))
    }

    /// One read, or for a chunked body as many as `length` takes.
    fn receive_chunks(&mut self, length: usize) -> Got {
        loop {
            let got = self.receive(self.wait());
            if self.dechunk.is_none() || got != Got::Bytes || self.buffer.len() >= length {
                return got;
            }
        }
    }

    /// `stream_get_contents()`: what comes before the end or the timeout.
    pub fn contents(&mut self, length: usize, taken: &mut i64) -> Result<Vec<u8>, Thrown> {
        while self.buffer.len() < length && self.receive(self.wait()) == Got::Bytes {}
        let data = self.take(length);
        count(taken, data.len());
        self.finish(data)
    }

    /// `stream_get_line()`: the line in the buffer, else reads; a chunked
    /// body is read up to `length` bytes or the end before the line is
    /// looked for again.
    pub fn line(
        &mut self,
        length: usize,
        ending: &[u8],
        taken: &mut i64,
    ) -> Result<Option<Vec<u8>>, Thrown> {
        let line = self.take_line(length, ending, taken);
        self.finish(line)
    }

    fn take_line(&mut self, length: usize, ending: &[u8], taken: &mut i64) -> Option<Vec<u8>> {
        loop {
            if let Some((line, end)) = find_line(&self.buffer, length, ending) {
                let data = self.take(line);
                self.take(end);
                count(taken, line + end);
                return Some(data);
            }
            if self.state == State::Ended {
                let data = self.take(usize::MAX);
                count(taken, data.len());
                return (!data.is_empty()).then_some(data);
            }
            // A chunked body is read ahead as for `fread()`: up to `length`
            // bytes or the end, after the line too.
            if self.receive_chunks(length) == Got::Nothing {
                return None;
            }
        }
    }

    /// Passes over `left` bytes; whether there were as many. At the end it
    /// tells the callback so each time.
    pub fn skip(&mut self, left: usize, taken: &mut i64) -> Result<bool, Thrown> {
        let is_there = self.pass_over(left, taken);
        self.finish(is_there)
    }

    fn pass_over(&mut self, mut left: usize, taken: &mut i64) -> bool {
        while left > 0 {
            if self.buffer.is_empty() && self.state == State::Ended {
                if self.dechunk.is_none() {
                    self.notify(NotifyCode::Completed);
                }
                return false;
            }
            if self.buffer.is_empty() && self.receive(self.wait()) != Got::Bytes {
                return false;
            }
            let skipped = self.take(left).len();
            count(taken, skipped);
            left -= skipped;
        }
        true
    }

    /// A line of the head with its line feed; without one when the
    /// connection or the time ends first, and `None` when nothing is left.
    pub fn head_line(&mut self) -> Option<Vec<u8>> {
        loop {
            if let Some(at) = self.buffer.iter().position(|&byte| byte == b'\n') {
                return Some(self.take(at + 1));
            }
            if self.receive(self.wait()) != Got::Bytes {
                let rest = self.take(usize::MAX);
                return (!rest.is_empty()).then_some(rest);
            }
        }
    }

    /// `feof()`: also notices that the other side has closed.
    pub fn is_at_end(&mut self) -> bool {
        if !self.buffer.is_empty() {
            return false;
        }
        if self.state != State::Ended && self.link.is_closed() {
            self.state = State::Ended;
        }
        self.state == State::Ended
    }
}

/// Adds `bytes` to the position.
fn count(position: &mut i64, bytes: usize) {
    *position = position.saturating_add(i64::try_from(bytes).unwrap_or(i64::MAX));
}

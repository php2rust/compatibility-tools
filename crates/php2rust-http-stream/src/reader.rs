//! PHP's reads: a buffer before the connection, with the notifications of
//! the body.

use std::mem;

use php2rust_value::Thrown;
use php2rust_value::stream::find_line;

use crate::context::Wait;
use crate::dechunk::Dechunk;
use crate::notification::{Notification, Notifier, NotifyCode};
use crate::transport::{Link, Received};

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
    notifier: Option<Notifier>,
}

impl Reader {
    pub const fn new(link: Link, timeout: Wait, notifier: Option<Notifier>) -> Self {
        Self {
            link,
            timeout,
            is_blocking: true,
            buffer: Vec::new(),
            state: State::Open,
            dechunk: None,
            progress: None,
            notifier,
        }
    }

    pub const fn state(&self) -> State {
        self.state
    }

    /// The bytes that are read and not taken.
    pub const fn buffered(&self) -> usize {
        self.buffer.len()
    }

    /// Decodes the body from here on.
    pub fn dechunk(&mut self) {
        let mut dechunk = Dechunk::new();
        self.buffer = dechunk.decode(&self.buffer);
        self.dechunk = Some(dechunk);
    }

    /// Tells the callback that a body of `size` bytes begins, and what is
    /// there of it.
    pub fn start(&mut self, size: i64) -> Result<(), Thrown> {
        self.progress = Some(Progress { done: 0, size });
        self.notify(NotifyCode::Progress)?;
        if self.buffer.is_empty() {
            return Ok(());
        }
        self.advance(self.buffer.len())
    }

    /// Counts bytes that went over the connection, and tells the callback.
    pub fn advance(&mut self, count: usize) -> Result<(), Thrown> {
        let Some(progress) = &mut self.progress else {
            return Ok(());
        };
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        progress.done = progress.done.saturating_add(count);
        self.notify(NotifyCode::Progress)
    }

    fn notify(&self, code: NotifyCode) -> Result<(), Thrown> {
        let progress = self.progress.unwrap_or_default();
        match &self.notifier {
            Some(notifier) => notifier.call(&progress.notification(code)),
            None => Ok(()),
        }
    }

    const fn wait(&self) -> Wait {
        if self.is_blocking {
            self.timeout
        } else {
            Wait::No
        }
    }

    /// Reads the connection once, into the buffer.
    fn receive(&mut self, wait: Wait) -> Result<Got, Thrown> {
        if self.state == State::Ended {
            return Ok(Got::End);
        }
        self.state = State::Open;
        let got = match self.link.read(wait) {
            Received::Bytes(bytes) => {
                let count = bytes.len();
                match &mut self.dechunk {
                    Some(dechunk) => self.buffer.extend(dechunk.decode(&bytes)),
                    None => self.buffer.extend(bytes),
                }
                self.advance(count)?;
                return Ok(Got::Bytes);
            }
            Received::Nothing => {
                if wait != Wait::No {
                    self.state = State::TimedOut;
                }
                return Ok(Got::Nothing);
            }
            Received::End => Got::End,
            Received::Reset => Got::Reset,
        };
        self.state = State::Ended;
        if self.dechunk.is_none() {
            self.notify(NotifyCode::Completed)?;
        }
        Ok(got)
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
    /// bytes, also when the callback throws.
    pub fn read(&mut self, length: usize, taken: &mut i64) -> Result<Option<Vec<u8>>, Thrown> {
        let got = if self.buffer.is_empty() {
            self.receive_chunks(length)
        } else if self.buffer.len() < length {
            self.receive(Wait::No)
        } else {
            Ok(Got::Bytes)
        };
        let data = self.take(length);
        count(taken, data.len());
        let got = got?;
        let is_failure = got == Got::Reset || self.state == State::TimedOut;
        Ok((!data.is_empty() || !is_failure).then_some(data))
    }

    /// One read, or for a chunked body as many as `length` takes.
    fn receive_chunks(&mut self, length: usize) -> Result<Got, Thrown> {
        loop {
            let got = self.receive(self.wait())?;
            if self.dechunk.is_none() || got != Got::Bytes || self.buffer.len() >= length {
                return Ok(got);
            }
        }
    }

    /// `stream_get_contents()`: what comes before the end or the timeout.
    pub fn contents(&mut self, length: usize, taken: &mut i64) -> Result<Vec<u8>, Thrown> {
        let result = loop {
            if self.buffer.len() >= length {
                break Ok(());
            }
            match self.receive(self.wait()) {
                Ok(Got::Bytes) => {}
                Ok(_) => break Ok(()),
                Err(thrown) => break Err(thrown),
            }
        };
        let data = self.take(length);
        count(taken, data.len());
        result.map(|()| data)
    }

    /// `stream_get_line()`.
    pub fn line(
        &mut self,
        length: usize,
        ending: &[u8],
        taken: &mut i64,
    ) -> Result<Option<Vec<u8>>, Thrown> {
        loop {
            if let Some((line, end)) = find_line(&self.buffer, length, ending) {
                let data = self.take(line);
                self.take(end);
                count(taken, line + end);
                return Ok(Some(data));
            }
            if self.state == State::Ended {
                let data = self.take(usize::MAX);
                count(taken, data.len());
                return Ok((!data.is_empty()).then_some(data));
            }
            if self.receive(self.wait())? == Got::Nothing {
                return Ok(None);
            }
        }
    }

    /// Passes over `left` bytes; whether there were as many. At the end it
    /// tells the callback so each time.
    pub fn skip(&mut self, mut left: usize, taken: &mut i64) -> Result<bool, Thrown> {
        while left > 0 {
            if self.buffer.is_empty() && self.state == State::Ended {
                if self.dechunk.is_none() {
                    self.notify(NotifyCode::Completed)?;
                }
                return Ok(false);
            }
            if self.buffer.is_empty() && self.receive(self.wait())? != Got::Bytes {
                return Ok(false);
            }
            let skipped = self.take(left).len();
            count(taken, skipped);
            left -= skipped;
        }
        Ok(true)
    }

    /// A line of the head with its line feed; without one when the
    /// connection or the time ends first, and `None` when nothing is left.
    pub fn head_line(&mut self) -> Result<Option<Vec<u8>>, Thrown> {
        loop {
            if let Some(at) = self.buffer.iter().position(|&byte| byte == b'\n') {
                return Ok(Some(self.take(at + 1)));
            }
            if self.receive(self.wait())? != Got::Bytes {
                let rest = self.take(usize::MAX);
                return Ok((!rest.is_empty()).then_some(rest));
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

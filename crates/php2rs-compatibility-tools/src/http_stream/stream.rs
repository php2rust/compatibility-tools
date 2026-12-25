//! The open stream: PHP's stream functions on an answer's body.

use std::time::Duration;

use crate::http_stream::context::Wait;
use crate::http_stream::reader::{Reader, State};
use crate::http_stream::transport::{Link, system_text};
use crate::value::stream::{CustomStream, notice_custom, warn_custom};
use crate::value::{PhpArray, Thrown, Value};

const SEEK_SET: i64 = 0;
const SEEK_CUR: i64 = 1;

/// The stream that `fopen()` returns.
pub struct HttpStream {
    reader: Reader,
    position: i64,
    /// The lines of all heads, for `wrapper_data`.
    wrapper_data: Vec<Vec<u8>>,
    mode: Vec<u8>,
    uri: Vec<u8>,
}

impl HttpStream {
    pub fn new(reader: Reader, wrapper_data: Vec<Vec<u8>>, mode: &[u8], uri: &[u8]) -> Self {
        Self {
            reader,
            position: 0,
            wrapper_data,
            mode: mode.to_vec(),
            uri: uri.to_vec(),
        }
    }
}

impl CustomStream for HttpStream {
    fn read(&mut self, length: usize) -> Result<Option<Vec<u8>>, Thrown> {
        self.reader.read(length, &mut self.position)
    }

    fn write(&mut self, data: &[u8]) -> Result<Option<i64>, Thrown> {
        let is_tls = matches!(self.reader.link, Link::Tls(_));
        if is_tls && self.reader.state() == State::Ended {
            return Ok(Some(0));
        }
        if let Err(error) = self.reader.link.write(data) {
            if is_tls {
                return Ok(Some(0));
            }
            notice_custom(format!(
                "fwrite(): Send of {} bytes failed with errno={} {}",
                data.len(),
                error.raw_os_error().unwrap_or_default(),
                system_text(&error)
            ));
            return Ok(None);
        }
        let count = i64::try_from(data.len()).unwrap_or(i64::MAX);
        self.position = self.position.saturating_add(count);
        self.reader.advance(data.len());
        self.reader.finish(Some(count))
    }

    fn eof(&mut self) -> Result<bool, Thrown> {
        Ok(self.reader.is_at_end())
    }

    fn tell(&mut self) -> Option<i64> {
        Some(self.position)
    }

    fn seek(&mut self, offset: i64, whence: i64) -> Result<i64, Thrown> {
        self.seek_for("fseek", offset, whence)
    }

    /// Only forward: to a place in the buffer, and from the current
    /// position (or for `stream_get_contents()`) as far as bytes come.
    fn seek_for(&mut self, function: &str, offset: i64, whence: i64) -> Result<i64, Thrown> {
        let buffered = self.reader.buffered();
        let ahead = match whence {
            SEEK_SET => offset
                .checked_sub(self.position)
                .and_then(|ahead| usize::try_from(ahead).ok())
                .filter(|ahead| {
                    function == "stream_get_contents" || (1..=buffered).contains(ahead)
                }),
            SEEK_CUR => usize::try_from(offset).ok(),
            _ => None,
        };
        let Some(ahead) = ahead else {
            warn_custom(format!("{function}(): Stream does not support seeking"));
            return Ok(-1);
        };
        let is_there = self.reader.skip(ahead, &mut self.position)?;
        Ok(if is_there { 0 } else { -1 })
    }

    fn contents(&mut self, length: Option<usize>) -> Result<Option<Vec<u8>>, Thrown> {
        let length = length.unwrap_or(usize::MAX);
        self.reader.contents(length, &mut self.position).map(Some)
    }

    fn line(&mut self, length: usize, ending: &[u8]) -> Result<Option<Vec<u8>>, Thrown> {
        self.reader.line(length, ending, &mut self.position)
    }

    fn set_timeout(&mut self, timeout: Option<Duration>) -> Result<bool, Thrown> {
        self.reader.timeout = Wait::from_duration(timeout);
        Ok(true)
    }

    fn set_blocking(&mut self, enable: bool) -> Result<bool, Thrown> {
        self.reader.is_blocking = enable;
        Ok(true)
    }

    fn readable(&mut self, timeout: Option<Duration>) -> Result<bool, Thrown> {
        let wait = Wait::from_duration(timeout);
        Ok(self.reader.buffered() > 0 || self.reader.link.is_ready(wait))
    }

    fn flush(&mut self) -> Result<bool, Thrown> {
        Ok(true)
    }

    fn stat(&mut self) -> Result<Option<PhpArray>, Thrown> {
        Ok(None)
    }

    fn meta_data(&mut self) -> PhpArray {
        let reader = &self.reader;
        let unread = reader.buffered();
        // A chunked body that is read to its end is at the end, whatever is
        // left in the buffer.
        let is_at_end = reader.state() == State::Ended && (unread == 0 || reader.is_dechunked());
        let text = |bytes: &[u8]| Value::String(bytes.into());
        let wrapper_data = PhpArray::list(self.wrapper_data.iter().map(|line| text(line)));
        let mut data = PhpArray::new();
        if let Some(crypto) = crypto(&reader.link) {
            data.insert("crypto", Value::Array(crypto));
        }
        data.extend([
            ("timed_out", Value::Bool(reader.state() == State::TimedOut)),
            ("blocked", Value::Bool(reader.is_blocking)),
            ("eof", Value::Bool(is_at_end)),
            ("wrapper_data", Value::Array(wrapper_data)),
            ("wrapper_type", Value::from("http")),
            ("stream_type", Value::from("tcp_socket/ssl")),
            ("mode", text(&self.mode)),
            (
                "unread_bytes",
                Value::Int(i64::try_from(unread).unwrap_or(i64::MAX)),
            ),
            ("seekable", Value::Bool(false)),
            ("uri", text(&self.uri)),
        ]);
        data
    }

    fn close(&mut self) {
        self.reader.link.close();
    }
}

/// The entry `crypto`, for a TLS connection.
fn crypto(link: &Link) -> Option<PhpArray> {
    let Link::Tls(tls) = link else {
        return None;
    };
    let tls = tls.crypto()?;
    let mut crypto = PhpArray::new();
    crypto.insert("protocol", Value::from(tls.protocol));
    crypto.insert("cipher_name", Value::from(tls.cipher_name));
    crypto.insert("cipher_bits", Value::Int(tls.cipher_bits));
    // OpenSSL names the version that has the cipher, here the same
    crypto.insert("cipher_version", Value::from(tls.protocol));
    Some(crypto)
}

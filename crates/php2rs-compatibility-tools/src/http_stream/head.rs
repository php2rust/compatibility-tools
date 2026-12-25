//! The status line and the headers of an answer.

use crate::http_stream::events::Events;
use crate::http_stream::failure::Failure;
use crate::http_stream::notification::{Notification, NotifyCode, Severity};
use crate::http_stream::reader::Reader;

/// How much of a status line PHP keeps.
const STATUS_LENGTH: usize = 126;

/// How an answer's head is read: the context's options.
#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "two options of the context, as PHP names them"
)]
pub struct Reading {
    /// `auto_decode`.
    pub auto_decode: bool,
    /// `ignore_errors`.
    pub ignore_errors: bool,
}

/// What the head says.
#[derive(Debug, Default)]
pub struct Head {
    pub code: i64,
    /// `Content-Length`, or 0.
    pub size: i64,
    pub location: Option<Vec<u8>>,
    pub is_chunked: bool,
}

impl Reading {
    /// Reads a head and adds its lines to `wrapper_data`.
    pub fn head(
        self,
        reader: &mut Reader,
        wrapper_data: &mut Vec<Vec<u8>>,
    ) -> Result<Head, Failure> {
        let Some(mut status) = status_line(reader) else {
            return Err(Failure::reason("HTTP request failed!"));
        };
        if matches!(status_code(&status), 100 | 102..=199) {
            status = after_interim(reader, status);
        }
        let mut head = Head {
            code: status_code(&status),
            ..Head::default()
        };
        let is_error = !matches!(head.code, 200..=399);
        if is_error {
            let code = if head.code == 403 {
                NotifyCode::AuthResult
            } else {
                NotifyCode::Failure
            };
            let mut notification = Notification::with_message(code, &status);
            notification.severity = Severity::Err;
            notification.message_code = head.code;
            reader.events.notify(&notification);
        }
        wrapper_data.push(without_line_end(&status).to_vec());
        self.headers(reader, &mut head, wrapper_data)?;
        if is_error && !self.ignore_errors {
            let reason = [b"HTTP request failed! ".as_slice(), &status].concat();
            return Err(Failure::Reason(reason.into()));
        }
        Ok(head)
    }

    /// The lines up to a blank one. A line that begins with white space
    /// goes on with the header before it.
    fn headers(
        self,
        reader: &mut Reader,
        head: &mut Head,
        wrapper_data: &mut Vec<Vec<u8>>,
    ) -> Result<(), Failure> {
        let mut header: Option<Vec<u8>> = None;
        while let Some(line) = reader.head_line() {
            if is_blank(&line) {
                return match header {
                    Some(header) => self.header(&header, head, wrapper_data, &mut reader.events),
                    None => Ok(()),
                };
            }
            let text = without_line_end(&line);
            if text.starts_with(b" ") || text.starts_with(b"\t") {
                let Some(header) = &mut header else {
                    return Err(Failure::reason(
                        "HTTP invalid response format (folding header at the start)!",
                    ));
                };
                let more = text.trim_ascii();
                if !more.is_empty() {
                    header.push(b' ');
                    header.extend_from_slice(more);
                }
            } else if let Some(header) = header.replace(text.trim_ascii_end().to_vec()) {
                self.header(&header, head, wrapper_data, &mut reader.events)?;
            }
        }
        // The head was cut: PHP drops a last line that is not a header yet.
        match header {
            Some(header) if header.contains(&b':') => {
                self.header(&header, head, wrapper_data, &mut reader.events)
            }
            _ => Ok(()),
        }
    }

    fn header(
        self,
        header: &[u8],
        head: &mut Head,
        wrapper_data: &mut Vec<Vec<u8>>,
        events: &mut Events,
    ) -> Result<(), Failure> {
        let Some(colon) = header.iter().position(|&byte| byte == b':') else {
            return Err(Failure::reason(
                "HTTP invalid response format (no colon in header line)!",
            ));
        };
        let (name, value) = (&header[..colon], header[colon + 1..].trim_ascii_start());
        if name.iter().any(|byte| matches!(byte, b' ' | b'\t')) {
            return Err(Failure::reason(
                "HTTP invalid response format (space in header name)!",
            ));
        }
        if name.eq_ignore_ascii_case(b"Location") {
            head.location = Some(value.to_vec());
        } else if name.eq_ignore_ascii_case(b"Content-Type") {
            events.notify(&Notification::with_message(NotifyCode::MimeTypeIs, value));
        } else if name.eq_ignore_ascii_case(b"Content-Length") {
            if let Some(size) = whole_number(value) {
                head.size = size;
                let mut notification = Notification::with_message(NotifyCode::FileSizeIs, header);
                notification.bytes_max = size;
                events.notify(&notification);
            }
        } else if name.eq_ignore_ascii_case(b"Transfer-Encoding")
            && value.eq_ignore_ascii_case(b"chunked")
            && self.auto_decode
        {
            head.is_chunked = true;
            return Ok(());
        }
        wrapper_data.push(header.to_vec());
        Ok(())
    }
}

/// A status line, as much as PHP keeps of it.
fn status_line(reader: &mut Reader) -> Option<Vec<u8>> {
    let mut line = reader.head_line()?;
    line.truncate(STATUS_LENGTH);
    Some(line)
}

/// The status line after an interim answer (100, 103): when none comes, the
/// last line read stands for it.
fn after_interim(reader: &mut Reader, status: Vec<u8>) -> Vec<u8> {
    let mut last = status;
    while let Some(line) = status_line(reader) {
        let was_blank = is_blank(&last);
        last = line;
        if was_blank {
            break;
        }
    }
    last
}

/// The digits after `HTTP/1.1 `.
fn status_code(line: &[u8]) -> i64 {
    let digits = line.get(9..).unwrap_or_default();
    let digits = digits.iter().map_while(|&byte| digit(byte));
    digits.fold(0, |code, digit| {
        code.saturating_mul(10).saturating_add(digit)
    })
}

/// A number that is all of `text`, no larger than PHP's largest.
fn whole_number(text: &[u8]) -> Option<i64> {
    if text.is_empty() {
        return None;
    }
    text.iter().try_fold(0_i64, |number, &byte| {
        let digit = digit(byte)?;
        Some(number.saturating_mul(10).saturating_add(digit))
    })
}

fn digit(byte: u8) -> Option<i64> {
    char::from(byte).to_digit(10).map(i64::from)
}

const fn is_blank(line: &[u8]) -> bool {
    matches!(line, b"\r\n" | b"\n")
}

fn without_line_end(line: &[u8]) -> &[u8] {
    let Some(text) = line.strip_suffix(b"\n") else {
        // Also the return of a status line that was cut before its line feed
        return line;
    };
    text.strip_suffix(b"\r").unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{status_code, whole_number};

    #[rstest]
    #[case::usual("HTTP/1.1 200 OK\r\n", 200)]
    #[case::short("HTTP/1.1 20\r\n", 20)]
    #[case::letters("HTTP/1.1 abc OK\r\n", 0)]
    #[case::http_2("HTTP/2 200\r\n", 0)]
    #[case::blank("\r\n", 0)]
    fn status_codes(#[case] line: &str, #[case] code: i64) {
        assert_eq!(code, status_code(line.as_bytes()));
    }

    #[rstest]
    #[case::number("12", Some(12))]
    #[case::text("2abc", None)]
    #[case::negative("-5", None)]
    #[case::huge("99999999999999999999", Some(i64::MAX))]
    #[case::empty("", None)]
    fn whole_numbers(#[case] text: &str, #[case] number: Option<i64>) {
        assert_eq!(number, whole_number(text.as_bytes()));
    }
}

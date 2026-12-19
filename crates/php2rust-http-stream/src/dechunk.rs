//! The body of `Transfer-Encoding: chunked`, decoded as PHP's stream filter
//! `dechunk` decodes it: from an error on, the bytes are passed on as they
//! came.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Before the first digit of a size.
    Size,
    /// After a digit, with the size so far.
    Digits(u64),
    /// In the text after a size, up to the end of the line.
    Extension(u64),
    /// After the line's CR.
    SizeLf(u64),
    /// In a chunk, with the bytes that are left.
    Data(u64),
    /// After a chunk.
    DataEnd,
    /// After the CR behind a chunk.
    DataLf,
    /// After the last chunk: the rest is dropped.
    Finished,
    /// After an error.
    Raw,
}

impl State {
    const fn after_size(size: u64) -> Self {
        if size == 0 {
            Self::Finished
        } else {
            Self::Data(size)
        }
    }

    /// The state after `byte`, `None` for an error.
    fn next(self, byte: u8) -> Option<Self> {
        match (self, byte) {
            (Self::Digits(size) | Self::Extension(size), b'\r') => Some(Self::SizeLf(size)),
            (Self::Digits(size) | Self::Extension(size) | Self::SizeLf(size), b'\n') => {
                Some(Self::after_size(size))
            }
            (Self::Size, _) => digit(byte).map(Self::Digits),
            (Self::Digits(size), _) => match digit(byte) {
                Some(digit) => size
                    .checked_mul(16)
                    .and_then(|size| size.checked_add(digit))
                    .map(Self::Digits),
                None => Some(Self::Extension(size)),
            },
            (Self::Extension(size), _) => Some(Self::Extension(size)),
            (Self::DataEnd, b'\r') => Some(Self::DataLf),
            (Self::DataEnd | Self::DataLf, b'\n') => Some(Self::Size),
            _ => None,
        }
    }
}

fn digit(byte: u8) -> Option<u64> {
    char::from(byte).to_digit(16).map(u64::from)
}

/// The decoder: takes the body in pieces.
#[derive(Debug)]
pub struct Dechunk(State);

impl Dechunk {
    pub const fn new() -> Self {
        Self(State::Size)
    }

    /// The bytes of the body in `data`.
    pub fn decode(&mut self, mut data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some((&byte, rest)) = data.split_first() {
            match self.0 {
                State::Data(left) => {
                    let count = usize::try_from(left).unwrap_or(usize::MAX).min(data.len());
                    let (chunk, rest) = data.split_at(count);
                    out.extend_from_slice(chunk);
                    data = rest;
                    let left = left - u64::try_from(count).unwrap_or(left);
                    self.0 = if left == 0 {
                        State::DataEnd
                    } else {
                        State::Data(left)
                    };
                }
                State::Raw => {
                    out.extend_from_slice(data);
                    break;
                }
                State::Finished => break,
                state => match state.next(byte) {
                    Some(next) => {
                        self.0 = next;
                        data = rest;
                    }
                    None => self.0 = State::Raw,
                },
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::Dechunk;

    /// The same bytes give the same body, however they are cut. The results
    /// are PHP's (the cases "chunked odd" of the recording).
    #[rstest]
    #[case::extension(b"5\r\nhello\r\n1g\r\nx\r\n0\r\n\r\n", b"hellox")]
    #[case::data_after_cr(b"2\r\nok\rx\r\n0\r\n\r\n", b"okx\r\n0\r\n\r\n")]
    #[case::size_without_lf(b"5\rhello\r\n0\r\n\r\n", b"hello\r\n0\r\n\r\n")]
    #[case::size_too_large(b"FFFFFFFFFFFFFFFFFF\r\nhello", b"FF\r\nhello")]
    #[case::line_feeds(b"5;a\nhello\n0\nrest", b"hello")]
    fn pieces(#[case] data: &[u8], #[case] body: &[u8]) {
        for size in 1..=data.len() {
            let mut dechunk = Dechunk::new();
            let decoded: Vec<u8> = data
                .chunks(size)
                .flat_map(|piece| dechunk.decode(piece))
                .collect();
            assert_eq!(body, decoded, "in pieces of {size}");
        }
    }
}

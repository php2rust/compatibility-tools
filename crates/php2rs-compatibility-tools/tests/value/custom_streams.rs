//! A [`CustomStream`] gets the stream functions' calls, and a registered
//! URL opener gets `fopen()`'s URLs of its scheme. No PHP behaviour is
//! claimed: the stream answers as it says.

use php2rs_compatibility_tools::value::array::PhpArray;
use php2rs_compatibility_tools::value::dateparse::Unsupported;
use php2rs_compatibility_tools::value::stream::{self, CustomStream, Resource, StreamError};
use php2rs_compatibility_tools::value::value::{Thrown, Value};
use rstest::{fixture, rstest};

/// A read-only stream over bytes, which seeks only to the start.
struct Bytes {
    data: Vec<u8>,
    position: usize,
}

impl CustomStream for Bytes {
    fn read(&mut self, length: usize) -> Result<Option<Vec<u8>>, Thrown> {
        let end = self.data.len().min(self.position + length);
        let out = self.data[self.position..end].to_vec();
        self.position = end;
        Ok(Some(out))
    }

    fn write(&mut self, _data: &[u8]) -> Result<Option<i64>, Thrown> {
        stream::warn_custom("fwrite(): not writable".to_owned());
        Ok(None)
    }

    fn eof(&mut self) -> Result<bool, Thrown> {
        Ok(self.position == self.data.len())
    }

    fn tell(&mut self) -> Option<i64> {
        i64::try_from(self.position).ok()
    }

    fn seek(&mut self, offset: i64, whence: i64) -> Result<i64, Thrown> {
        if offset == 0 && whence == stream::SEEK_SET {
            self.position = 0;
            return Ok(0);
        }
        Ok(-1)
    }

    fn contents(&mut self, length: Option<usize>) -> Result<Option<Vec<u8>>, Thrown> {
        self.read(length.unwrap_or(usize::MAX - self.position))
    }

    fn meta_data(&mut self) -> PhpArray {
        let mut meta = PhpArray::new();
        meta.insert("wrapper_type", Value::from("bytes"));
        meta
    }
}

#[fixture]
fn bytes() -> Resource {
    Resource::custom(Bytes {
        data: b"hello world".to_vec(),
        position: 0,
    })
}

#[expect(clippy::unnecessary_wraps, reason = "the signature of a URL opener")]
fn open_bytes(url: &[u8], _mode: &[u8]) -> Result<Option<Resource>, Unsupported> {
    Ok(Some(Resource::custom(Bytes {
        data: url.to_vec(),
        position: 0,
    })))
}

#[rstest]
fn fread_and_feof(bytes: Resource) {
    assert_eq!(
        b"hello",
        stream::fread(&bytes, 5).unwrap().unwrap().as_bytes()
    );
    assert!(!stream::feof(&bytes).unwrap());
    assert_eq!(Some(5), stream::ftell(&bytes).unwrap());
}

#[rstest]
fn stream_get_contents_reads_the_rest(bytes: Resource) {
    stream::fread(&bytes, 6).unwrap();
    assert_eq!(
        b"world",
        stream::stream_get_contents(&bytes, None, -1)
            .unwrap()
            .unwrap()
            .as_bytes()
    );
}

#[rstest]
fn stream_get_contents_seeks_to_the_offset(bytes: Resource) {
    stream::fread(&bytes, 6).unwrap();
    assert_eq!(
        b"hello world",
        stream::stream_get_contents(&bytes, None, 0)
            .unwrap()
            .unwrap()
            .as_bytes()
    );
}

#[rstest]
fn failed_seek(bytes: Resource) {
    assert_eq!(-1, stream::fseek(&bytes, 3, stream::SEEK_SET).unwrap());
}

#[rstest]
fn fwrite_warning(bytes: Resource) {
    stream::take_warnings();
    assert_eq!(None, stream::fwrite(&bytes, b"x").unwrap());
    assert_eq!(
        vec!["fwrite(): not writable".to_owned()],
        stream::take_warnings()
    );
}

#[rstest]
fn meta_data(bytes: Resource) {
    assert_eq!(
        Some(&Value::from("bytes")),
        stream::stream_get_meta_data(&bytes)
            .unwrap()
            .get(&"wrapper_type".into())
    );
}

#[rstest]
fn fclose_then_type_error(bytes: Resource) {
    assert!(stream::fclose(&bytes).unwrap());
    assert_eq!(
        "fread(): supplied resource is not a valid stream resource",
        stream::fread(&bytes, 1).unwrap_err().message.to_string()
    );
}

#[rstest]
fn registered_url_opener() {
    stream::register_url_opener("x-bytes", open_bytes);
    let opened = stream::fopen(b"X-Bytes://abc", b"r").unwrap().unwrap();
    assert_eq!(
        b"X-Bytes://abc",
        stream::stream_get_contents(&opened, None, -1)
            .unwrap()
            .unwrap()
            .as_bytes()
    );
}

#[expect(clippy::unnecessary_wraps, reason = "the signature of a wrapper")]
fn open_context(
    _url: &[u8],
    _mode: &[u8],
    context: Option<&Resource>,
) -> Result<Option<Resource>, StreamError> {
    Ok(context.cloned())
}

/// The opener gets the context of the call.
#[rstest]
fn registered_context_opener() {
    stream::register_context_opener("x-context", open_context);
    let context = stream::stream_context_create(&PhpArray::new()).unwrap();
    let opened = stream::fopen_with_context(b"x-context://", b"r", Some(&context));
    assert!(opened.unwrap().unwrap().same(&context));
}

#[rstest]
fn unregistered_scheme_is_false_with_warnings() {
    stream::take_warnings();
    assert!(stream::fopen(b"x-none://abc", b"r").unwrap().is_none());
    assert_eq!(
        stream::take_warnings(),
        [
            "fopen(): Unable to find the wrapper \"x-none\" - did you forget to enable it when you configured PHP?",
            "fopen(x-none://abc): Failed to open stream: No such file or directory",
        ]
    );
}

/// `glob://` is PHP's own, but nothing here opens it.
#[rstest]
fn built_in_scheme_without_an_opener_is_refused() {
    assert!(stream::fopen(b"glob:///tmp", b"r").is_err());
}

#[rstest]
#[case::fflush(stream::fflush(&bytes()).map(|_| ()), "fflush")]
#[case::fstat(stream::fstat(&bytes()).map(|_| ()), "fstat")]
#[case::stream_get_line(stream::stream_get_line(&bytes(), 1, b"").map(|_| ()), "stream_get_line")]
#[case::stream_set_timeout(
    stream::stream_set_timeout(&bytes(), 1, 0).map(|_| ()),
    "stream_set_timeout"
)]
#[case::stream_set_blocking(
    stream::stream_set_blocking(&bytes(), true).map(|_| ()),
    "stream_set_blocking"
)]
#[case::stream_select(
    stream::stream_select(&mut vec![bytes()], Some(0), 0).map(|_| ()),
    "stream_select"
)]
fn unanswered_functions_throw(#[case] result: Result<(), Thrown>, #[case] function: &str) {
    let thrown = result.unwrap_err();
    assert_eq!(thrown.class, "LogicException");
    assert_eq!(
        thrown.message,
        format!("{function}(): this custom stream does not answer it").as_str()
    );
}

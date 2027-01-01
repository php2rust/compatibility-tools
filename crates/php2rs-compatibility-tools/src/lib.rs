//! PHP's runtime behaviour in Rust, for code that is ported from PHP.
//!
//! Each module copies one area of PHP and is behind the feature of the same
//! name; no feature is on by default. The README lists what each one covers.

#[cfg(feature = "curl")]
pub mod curl;
// With `value`, whose dates it reads and writes.
#[cfg(any(feature = "dom", feature = "dom-html"))]
mod charsets;
#[cfg(feature = "value")]
#[forbid(unsafe_code)]
pub mod date;
#[cfg(feature = "dom")]
#[forbid(unsafe_code)]
pub mod dom;
#[cfg(feature = "dom-html")]
#[forbid(unsafe_code)]
pub mod dom_html;
#[cfg(feature = "embedded-files")]
#[forbid(unsafe_code)]
pub mod embedded_files;
#[cfg(feature = "hash")]
#[forbid(unsafe_code)]
pub mod hash;
#[cfg(feature = "http-stream")]
#[forbid(unsafe_code)]
pub mod http_stream;
#[cfg(feature = "intl")]
#[forbid(unsafe_code)]
pub mod intl;
#[cfg(feature = "intl-format")]
#[forbid(unsafe_code)]
pub mod intl_format;
#[cfg(feature = "regex")]
#[forbid(unsafe_code)]
pub mod regex;
#[cfg(feature = "runtime")]
#[forbid(unsafe_code)]
pub mod runtime;
#[cfg(feature = "test-support")]
#[forbid(unsafe_code)]
pub mod test_support;
#[cfg(feature = "value")]
#[forbid(unsafe_code)]
pub mod value;

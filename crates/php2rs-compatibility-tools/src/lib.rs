//! PHP's runtime behaviour in Rust, for code that is ported from PHP.
//!
//! A Rust program that replaces a PHP program must often give the same
//! answers, also where PHP is unusual. The functions here have the names, the
//! results and the error messages of PHP 8.4:
//!
//! ```
//! # #[cfg(feature = "value")] {
//! use php2rs_compatibility_tools::value::compare::loose_equals;
//! use php2rs_compatibility_tools::value::{Key, PhpArray, Value};
//!
//! // `"1" == "01"` is true, and `"abc" == 0` is false.
//! assert!(loose_equals(&Value::string("1"), &Value::string("01")));
//! assert!(!loose_equals(&Value::string("abc"), &Value::Int(0)));
//!
//! // A key that is a decimal number becomes an integer.
//! let mut array = PhpArray::new();
//! array.insert("7", Value::string("seven"));
//! assert_eq!(array.get(&Key::Int(7)), Some(&Value::string("seven")));
//! # }
//! ```
//!
//! # Modules and features
//!
//! Each module copies one area of PHP and needs a Cargo feature. No feature
//! is on by default.
//!
//! | Module | Feature | What it has | Contract |
//! |---|---|---|---|
//! | [`value`] | `value` | PHP values, arrays and objects, the conversions and operators, and built-in functions (JSON, `serialize`, `filter_var`, URLs, streams) | [value.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/value.md) |
//! | [`date`] | `value` | `DateTimeImmutable`, `DateTimeZone`, `DatePeriod`, and the parser of date texts | [date.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/date.md) |
//! | [`regex`] | `regex` | `preg_*` patterns | [regex.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/regex.md) |
//! | [`hash`] | `hash` | `hash()`, `hash_hmac()`, `hash_equals()` | [hash.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/hash.md) |
//! | [`intl`] | `intl` | `Locale`, `Collator`, `idn_to_ascii()` | [intl.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/intl.md) |
//! | [`intl_format`] | `intl-format` | `IntlDateFormatter`, `NumberFormatter`, `IntlCalendar`, `MessageFormatter` | [intl-format.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/intl-format.md) |
//! | [`dom`] | `dom` | `DOMDocument::loadXML()`, XML Schema validation, a part of XPath | [dom.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/dom.md) |
//! | [`dom_html`] | `dom-html` | `DOMDocument::loadHTML()` and `saveHTML()` | [dom-html.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/dom-html.md) |
//! | [`curl`] | `curl` | `curl_*`, `curl_multi_*` and `curl_share_*` | [curl.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/curl.md) |
//! | [`http_stream`] | `http-stream` | `fopen()` on `http://` and `https://` URLs | [http-stream.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/http-stream.md) |
//! | [`embedded_files`] | `embedded-files` | Files of PHP packages compiled into the program | [embedded-files.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/embedded-files.md) |
//! | [`runtime`] | `runtime` | The runtime for code that the php2rust converter generates | [runtime.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/runtime.md) |
//! | [`test_support`] | `test-support` | Helpers for the tests of a port | [test-support.md](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/test-support.md) |
//!
//! The contract of a module lists what is ported and checked against PHP,
//! and the differences. What it does not list is not ported.
//!
//! Two more features: `regex-pcre2` runs the patterns that `regex` cannot
//! translate with the C library PCRE2, and `vectors` adds
//! [`value::vectors`], which reads values recorded from PHP, for tests.
//!
//! [`value`] and [`runtime`] each have a type `Value`. Use [`value`] for code
//! that you write; [`runtime`] is for generated code.

#![cfg_attr(docsrs, feature(doc_cfg))]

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

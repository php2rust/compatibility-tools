//! PHP's values and the engine behaviour symfony-rs components rely on:
//! byte strings, ordered arrays with PHP's key rules, objects, and the
//! string/number conversions. Written from PHP 8.4's observed behaviour
//! (vectors recorded in the oracle container); no PHP source code is used
//! (PLAN.md decisions 3 and 8).
//!
//! Upstream: none

pub mod args;
pub mod array;
pub mod base64;
pub mod bcmath;
pub mod clock;
pub mod compare;
pub mod constants;
pub mod date_create;
pub mod date_interval;
pub mod dateparse;
pub mod datetime;
pub mod deep_clone;
pub mod env;
pub mod error_handler;
pub mod filter;
pub mod functions;
pub mod handle;
pub mod hash_context;
pub mod html;
pub mod iteration;
pub mod json;
pub mod lazy_properties;
pub mod net;
pub mod numeric;
pub mod object;
pub mod object_id;
pub mod ops;
pub mod path;
pub mod pcre;
pub mod random;
pub mod reflection;
pub mod serialize;
pub mod spl;
pub mod stream;
pub mod stream_files;
pub mod stream_wrapper;
pub mod string;
pub mod strip_tags;
pub mod url;
#[expect(clippy::module_inception, reason = "the path that the ports use")]
pub mod value;
pub mod var_dump;
pub mod vars;
#[cfg(feature = "vectors")]
pub mod vectors;
pub mod version;

pub use array::{Key, KeyCase, NextElementOccupied, PhpArray};
pub use handle::{Handle, WeakHandle};
pub use numeric::Number;
pub use string::PhpString;
pub use value::{Object, PhpObject, Thrown, Value};

pub use crate::php_array;

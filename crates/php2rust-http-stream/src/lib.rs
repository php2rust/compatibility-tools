//! PHP's `http://` and `https://` stream wrapper: [`fopen()`] with a stream
//! context, and the stream functions of [`php2rust_value::stream`] on the
//! resource it returns.
//!
//! The behaviour comes from running PHP 8.4.27 (README.md); no PHP source
//! code is used. What PHP raises goes to
//! [`php2rust_value::error_handler`], in PHP's order with the
//! notifications, and what PHP throws is an `Err`.
//!
//! - [`fopen()`] takes the notification callback, PHP's context parameter
//!   `notification`, as a Rust function ([`Notifier`]).
//! - [`register()`] lets `php2rust_value::stream::fopen()` and
//!   `fopen_with_context()` open such URLs, without a callback.
//! - [`enable_crypto()`] is TLS on a socket that is already open, PHP's
//!   `stream_socket_enable_crypto()`.
//! - [`Certificate`] reads a certificate for checks of one's own.
//! - [`set_ini()`] holds the php.ini settings the wrapper reads.
//!
//! Upstream: none

mod certificate;
mod ciphers;
mod context;
mod dechunk;
mod events;
mod failure;
mod head;
mod ini;
mod notification;
mod open;
mod reader;
mod request;
mod stream;
mod tls;
mod transport;
mod url;

pub use certificate::{Certificate, OpenSslCertificate};
pub use ini::{Ini, ini, set_ini};
pub use notification::{Notification, Notifier, NotifyCode, Severity};
pub use open::{fopen, register};
pub use tls::{TlsStream, enable_crypto};

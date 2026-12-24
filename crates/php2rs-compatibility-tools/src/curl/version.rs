//! `curl_version()`.
//!
//! Upstream: none

use curl::Version;

use crate::curl::ffi;
use crate::value::{PhpArray, Value};

/// The names and bits of `feature_list`, in PHP's order.
const FEATURES: &[(&str, u32)] = &[
    ("AsynchDNS", 7),
    ("CharConv", 12),
    ("Debug", 6),
    ("GSS-Negotiate", 5),
    ("IDN", 10),
    ("IPv6", 0),
    ("krb4", 1),
    ("Largefile", 9),
    ("libz", 3),
    ("NTLM", 4),
    ("NTLMWB", 15),
    ("SPNEGO", 8),
    ("SSL", 2),
    ("SSPI", 11),
    ("TLS-SRP", 14),
    ("HTTP2", 16),
    ("GSSAPI", 17),
    ("KERBEROS5", 18),
    ("UNIX_SOCKETS", 19),
    ("PSL", 20),
    ("HTTPS_PROXY", 21),
    ("MULTI_SSL", 22),
    ("BROTLI", 23),
    ("ALTSVC", 24),
    ("HTTP3", 25),
    ("UNICODE", 27),
    ("ZSTD", 26),
    ("HSTS", 28),
    ("GSASL", 29),
];

/// `CURL_VERSION_LARGEFILE`.
const LARGE_FILES: i64 = 1 << 9;

/// `curl_version()`, about the libcurl of this process.
#[must_use]
pub fn curl_version() -> PhpArray {
    let version = Version::get();
    let (age, mut features) = ffi::version_bits();
    if cfg!(all(unix, target_pointer_width = "64")) {
        // curl-sys does not tell libcurl that `off_t` has 64 bits. libcurl
        // uses the size for nothing but this bit.
        features |= LARGE_FILES;
    }
    let text = |text: Option<&str>| Value::from(text.unwrap_or_default());
    let number = |number: Option<u32>| Value::Int(number.map_or(0, i64::from));

    let mut feature_list = PhpArray::new();
    for &(name, bit) in FEATURES {
        feature_list.insert(name, Value::Bool((features >> bit) & 1 == 1));
    }
    let protocols = version.protocols().map(Value::from);

    let mut array = PhpArray::new();
    array.insert("version_number", i64::from(version.version_num()).into());
    array.insert("age", Value::Int(age));
    array.insert("features", Value::Int(features));
    array.insert("feature_list", Value::Array(feature_list));
    // Always 0
    array.insert("ssl_version_number", Value::Int(0));
    array.insert("version", version.version().into());
    array.insert("host", version.host().into());
    array.insert("ssl_version", text(version.ssl_version()));
    array.insert("libz_version", text(version.libz_version()));
    array.insert("protocols", Value::Array(PhpArray::list(protocols)));
    array.insert("ares", text(version.ares_version()));
    array.insert("ares_num", number(version.ares_version_num()));
    array.insert("libidn", text(version.libidn_version()));
    array.insert("iconv_ver_num", number(version.iconv_version_num()));
    array.insert("libssh_version", text(version.libssh_version()));
    array.insert("brotli_ver_num", number(version.brotli_version_num()));
    array.insert("brotli_version", text(version.brotli_version()));
    array
}

//! The constants, `curl_version()` and the error texts.

#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::collections::BTreeMap;
use std::sync::LazyLock;

use php2rs_compatibility_tools::curl;
use php2rs_compatibility_tools::curl::constants::CURLOPT_URL;
use php2rs_compatibility_tools::value::{Key, PhpString, Value};
use rstest::rstest;
use serde_json::Value as Json;

use crate::script::describe;

/// `oracle/recorders/php_curl_constants.php`
static RECORDED: LazyLock<Json> =
    LazyLock::new(|| serde_json::from_str(include_str!("data/constants.json")).unwrap());

/// The constants of PHP's extension.
pub static CONSTANTS: LazyLock<BTreeMap<String, i64>> =
    LazyLock::new(|| serde_json::from_value(RECORDED["constants"].clone()).unwrap());

#[test]
fn constants() {
    assert_eq!(CONSTANTS["CURLOPT_URL"], CURLOPT_URL);
    assert_eq!(CONSTANTS.len(), 679);
}

/// Of several names for one number it is PHP's first.
#[rstest]
#[case::one_name(10_002, Some("CURLOPT_URL"))]
#[case::encoding(10_102, Some("CURLOPT_ENCODING"))]
#[case::infile(10_009, Some("CURLOPT_INFILE"))]
#[case::unknown(999_999, None)]
fn option_name(#[case] option: i64, #[case] name: Option<&str>) {
    assert_eq!(curl::option_name(option), name);
}

/// The values that are the same for every build of this libcurl: not its
/// libraries' versions and the host.
#[test]
fn version() {
    let version = curl::curl_version();
    let recorded = RECORDED["version"].as_object().unwrap();

    let mut keys: Vec<_> = version.iter().map(|(key, _)| describe_key(key)).collect();
    let mut recorded_keys: Vec<_> = recorded.keys().map(String::as_str).collect();
    keys.sort_unstable();
    recorded_keys.sort_unstable();
    assert_eq!(keys, recorded_keys);

    let same = [
        "version_number",
        "age",
        "ssl_version_number",
        "ares",
        "ares_num",
        "libidn",
        "iconv_ver_num",
        "libssh_version",
        "brotli_ver_num",
        "brotli_version",
        "protocols",
    ];
    for key in same {
        let value = version.get(&Key::from(key)).unwrap();
        assert_eq!(describe(value), recorded[key], "{key}");
    }
}

#[test]
fn features() {
    let version = curl::curl_version();
    let Some(Value::Array(features)) = version.get(&Key::from("feature_list")) else {
        panic!("no feature_list");
    };
    let recorded = RECORDED["version"]["feature_list"].as_object().unwrap();
    assert_eq!(features.len(), recorded.len());
    // Windows' own TLS and authentication (Schannel and SSPI)
    let sspi = ["SPNEGO", "SSPI", "KERBEROS5"];
    for (name, value) in features.iter() {
        let name = describe_key(name);
        if cfg!(windows) && sspi.contains(&name) {
            assert_eq!(describe(value), true, "{name}");
            continue;
        }
        assert_eq!(describe(value), recorded[name], "{name}");
    }
}

fn describe_key(key: &Key) -> &str {
    let Key::Str(key) = key else {
        panic!("{key:?}");
    };
    str::from_utf8(key.as_bytes()).unwrap()
}

#[rstest]
#[case::easy("strerror", curl::curl_strerror)]
#[case::multi("multi_strerror", curl::curl_multi_strerror)]
#[case::share("share_strerror", curl::curl_share_strerror)]
fn error_texts(#[case] name: &str, #[case] strerror: fn(i64) -> PhpString) {
    for (code, text) in (-1..).zip(RECORDED[name].as_array().unwrap()) {
        assert_eq!(strerror(code).to_string_lossy(), text.as_str().unwrap());
    }
}

# php2rs_compatibility_tools::curl

PHP's curl extension: the `curl_*` functions over libcurl, with
php2rs_compatibility_tools::value's types. For ports of PHP code that uses curl itself
(guzzlehttp/guzzle's handlers, symfony/http-client's `CurlHttpClient`).
Written from PHP's observed behaviour; no php-src and no libcurl source. MIT.

**The recordings are from PHP 8.4.27 with libcurl 8.22.0, not with the
7.88.1 of Debian and the official `php:8.4.27` image.** 8.22.0 is the version
that `curl-sys` 0.4.91 bundles, so PHP and this crate call the same libcurl,
built with the same protocols and features (`oracle/curl.Dockerfile`). What
libcurl decides (error texts, the codes of options, features) can differ in a
PHP with another libcurl.

| Contract | Evidence |
|---|---|
| The extension's 679 constants, with the numbers of PHP 8.4 on libcurl 8.22.0 (`constants`) | generated from `tests/curl/data/constants.json` by `scripts/curl_constants.py` |
| `option_name()`: the name of a `CURLOPT_*` number, the first in `get_defined_constants()` | `tests/curl/constants.rs` |
| `$a === $b` on handles: `==` in Rust; `(int) $handle`: `CurlHandle::id()` and `CurlMultiHandle::id()`, unique while the handle lives | `tests/curl/handles.rs` |
| `curl_setopt()`: which options exist, how each converts null, bool, int, float, string, array, object, closure, stream and handle values, the `ValueError`s, `TypeError`s, warnings and notices, and `curl_errno()` after it, also where it keeps an earlier error | `tests/curl/setopt.rs`: 26 values for every option, `oracle/recorders/php_curl_setopt.php` |
| `curl_init()`, `curl_setopt_array()`, `curl_exec()`, `curl_reset()`, `curl_copy_handle()`, `curl_close()`, `curl_errno()`, `curl_error()`, `curl_getinfo()` (the array with its order, and each `CURLINFO_*`), `curl_escape()`, `curl_unescape()`, `curl_pause()`, `curl_upkeep()` | `tests/curl/replay.rs`: the scripts of `oracle/recorders/php_curl_cases.json`, recorded by `oracle/recorders/php_curl.php` |
| The callbacks (write, header, read, progress, xferinfo, debug, prereq): arguments, results of every type, exceptions, and the `curl_*` functions called inside them; `CURLOPT_FILE`, `CURLOPT_WRITEHEADER`, `CURLOPT_INFILE`, `CURLOPT_STDERR`, also when their stream is closed | the same scripts |
| `curl_multi_*()` (with `curl_multi_setopt()` and `curl_multi_getcontent()`) and `curl_share_*()` | the same scripts |
| `curl_version()`, `curl_strerror()`, `curl_multi_strerror()`, `curl_share_strerror()` | `tests/curl/constants.rs` |
| Threads, panics in callbacks, and dropping handles in any order, which PHP does not have | `tests/curl/handles.rs` |

## What differs from PHP

- `CurlHandle::id()` and `CurlMultiHandle::id()` are unique as PHP's
  `(int) $handle` is, but not PHP's small number; `int_cast()` of a handle's
  `Value` does not give it.
- A `CURLOPT_POSTFIELDS` array that is not empty (multipart/form-data,
  `CURLFile`) and `CURLMOPT_PUSHFUNCTION` are refused with a
  `LogicException`.
- There is no table of PHP functions and classes, so a callback given by the
  name of a function or a static method is "not found". Closures, `[$object, 'method']` and objects with
  `__invoke()` work. A callback that throws has to be an object with a
  `call_method()`: php2rs_compatibility_tools::value's `Closure` cannot throw.
- Without `CURLOPT_RETURNTRANSFER`, `CURLOPT_FILE` or a write callback the
  body goes to the process's standard output. There is no output buffering
  (`ob_start()`).
- `CURLOPT_CAINFO` and `CURLOPT_CAPATH` of a new handle are the system's
  certificates as the crate openssl-probe finds them; PHP's are fixed when
  libcurl is built, or come from `curl.cainfo` in php.ini. `CURLINFO_CAINFO`
  and `CURLINFO_CAPATH` give the same two paths.
- NTLM needs a build setting: `curl-sys` 0.4.91 does not turn it on in its
  libcurl, even with its feature `ntlm`. The root workspace of every
  application needs this in its `.cargo/config.toml`, as Cargo does not take it
  from a dependency:

  ```toml
  [env]
  CFLAGS = "-DCURL_ENABLE_NTLM -DHAVE_DES_ECB_ENCRYPT"
  ```

  A `CFLAGS` set in the environment takes precedence, so it needs the two
  defines as well. Without them, `CURLOPT_HTTPAUTH` and `CURLOPT_PROXYAUTH`
  fail with `CURLE_NOT_BUILT_IN` for `CURLAUTH_NTLM` alone, and drop it from a
  mask with other methods.
- libcurl here has HTTP, HTTPS, HTTP/2, WebSocket, MQTT and `file`; no FTP,
  SSH, IDN, public suffix list, brotli or zstd. Options for them give
  libcurl's error. `CURLOPT_FNMATCH_FUNCTION` and
  `CURLOPT_SSH_HOSTKEYFUNCTION` are accepted and never called.
- On Windows this libcurl uses the system's TLS (Schannel); PHP's builds for
  Windows use OpenSSL. `CURLOPT_CAPATH`, `CURLOPT_CRLFILE`,
  `CURLOPT_ISSUERCERT`, `CURLOPT_ISSUERCERT_BLOB`, `CURLOPT_SSLENGINE`,
  `CURLOPT_SSL_EC_CURVES`, `CURLOPT_SSL_VERIFYSTATUS`,
  `CURLOPT_TLS13_CIPHERS` and the same options for the proxy and DNS over
  HTTPS fail there with `CURLE_NOT_BUILT_IN`; `tests/curl/setopt.rs` has the list.
- `serialize()` of a handle and `curl_multi_get_handles()` (PHP 8.5) are not
  there.

## Unsafe code

This is the only crate of the workspace with `unsafe` code; every other one
forbids it. It is in `src/ffi.rs` (the calls into libcurl behind owned Rust
types) and `src/trampolines.rs` (the functions libcurl calls), and in three
calls in `easy.rs` and `multi.rs` that hand libcurl a pointer to a handle.
Each `unsafe` block is one operation with the reason why it is sound. The
module documentation says who owns the handles, lists and callbacks, how
exceptions and panics get past libcurl, and which locks a thread holds.

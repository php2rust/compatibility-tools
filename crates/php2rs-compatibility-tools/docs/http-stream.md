# PHP's http:// and https:// streams

PHP's `http://` and `https://` stream wrapper: `fopen()` with a stream
context, and the module `value`'s stream functions on the resource it returns.
For ports of PHP code that makes requests with streams (guzzlehttp/guzzle's
`StreamHandler`). Written from PHP's observed behaviour; no php-src. MIT.

It started from this organisation's own wrapper in symfony-rs
(`crates/http-client/src/internal/http_wrapper.rs`, MIT), which covers what
symfony/http-client's `NativeHttpClient` uses.

**The recordings are from PHP 8.4.27 with OpenSSL 3.0.22.** This module uses
rustls, so TLS is not the same library; see below for what that changes.

| Contract | Evidence |
|---|---|
| `fopen()` of `http://` and `https://` URLs: the request for every URL form and for the context options `method`, `header`, `user_agent`, `content`, `protocol_version`, `request_fulluri` and the URL's user and password; the ini settings `user_agent` and `from` (`set_ini()`) | `tests/http_stream/replay.rs`: the cases of `oracle/recorders/php_http_stream_cases.json`, recorded by `oracle/recorders/php_http_stream.php` |
| The answer: status, `ignore_errors`, folded and broken heads, `wrapper_data`, `auto_decode` of chunked bodies | the same cases |
| `follow_location` and `max_redirects`: which status and `Location`, the next URL, method and headers | the same cases |
| `proxy`: plain, over TLS, and the `CONNECT` tunnel. In the tunnel PHP offers TLS 1.0 to 1.2 whatever `crypto_method` says; only `min_proto_version` and `max_proto_version` bring TLS 1.3 | the same cases |
| `timeout`, `default_socket_timeout`, and the `socket` options `bindto` and `tcp_nodelay` | the same cases |
| The context parameter `notification` (`Notifier`): every call with its arguments, in order with the warnings. After an exception from it or from an error handler PHP calls neither again, goes on to the end of the function (with redirects, requests and waiting) and throws then | the same cases |
| `fread()`, `fwrite()`, `stream_get_contents()`, `stream_get_line()`, `stream_get_meta_data()`, `stream_set_timeout()`, `stream_set_blocking()`, `stream_select()`, `feof()`, `ftell()`, `fseek()`, `rewind()`, `fflush()`, `fstat()` and `fclose()` on the stream | the same cases |
| The `ssl` options `verify_peer`, `verify_peer_name`, `peer_name`, `peer_fingerprint`, `allow_self_signed`, `verify_depth`, `cafile`, `capath`, `local_cert`, `local_pk`, `passphrase`, `ciphers`, `security_level`, `SNI_enabled`, `capture_peer_cert`, `capture_peer_cert_chain`, `crypto_method`, `min_proto_version` and `max_proto_version`, with PHP's warnings, as far as "TLS" below says | the same cases; the versions that the last three leave also in `src/http_stream/tls.rs`, the file names in a `capath` in `src/http_stream/certificate.rs` |
| `enable_crypto()`: `stream_socket_enable_crypto()` on an open socket, with the same options and checks; reads, writes and `is_ready()` on it | the cases with `enable_crypto` |
| The option `ciphers`: OpenSSL's cipher lists, the suites and their order | `src/http_stream/ciphers.rs`: the lists of `oracle/recorders/php_openssl_ciphers.json` with the `ClientHello` that PHP sends for each, recorded by `oracle/recorders/php_openssl_ciphers.php` |
| `Certificate`: `parse()`, `is_valid_at()`, `authority()` (basicConstraints), `may_sign()` (keyUsage) | unit tests in `src/http_stream/certificate.rs`; no PHP function, RFC 5280 |
| `stream_context_get_options()` of the stream: the options of the context it was opened with | the cases "context of the stream" |
| `register()`: the module `value`'s `fopen()` and `fopen_with_context()` open such URLs | not tested |

## TLS

PHP uses OpenSSL. This module uses rustls with ring, as the crates of
symfony-rs do: no C library of the system is needed, and a program has one
TLS library. The price:

| | PHP's OpenSSL | Here |
|---|---|---|
| Versions | TLS 1.0 to 1.3 | 1.2 and 1.3. Options that leave only 1.0 or 1.1 are refused; with others the older versions are not offered |
| `security_level` | 0 to 5 | Every connection has what level 2 asks for, also with a lower level. Higher ones are refused |
| `ciphers` | OpenSSL's cipher lists over all its suites | The same lists over the six suites of TLS 1.2 that rustls has (ECDHE with AES-GCM or ChaCha20). Names of OpenSSL's other suites change nothing, and a name that OpenSSL does not know is passed over, as it does, also after `!`. Refused: `SUITEB…`, `@SECLEVEL` above 2, and a list that leaves none of the six but may leave OpenSSL others |
| `local_pk` with a `passphrase` | any PEM | PKCS #8; other encrypted keys are refused |
| Error texts | OpenSSL's, with codes | OpenSSL's text for the causes that were recorded: a certificate that is not trusted, expired or too deep, an authority or a certificate for clients only as the server's (recorded in symfony-rs's `tls_trust.json`), a server without TLS, no shared cipher, no shared version. For others PHP's warning has rustls's reason, without a code |
| Server name (SNI) | any `peer_name` | hosts only, not addresses |

No option may make the check of the other side weaker than PHP's. What is ours in it
(`src/http_stream/tls.rs`, `src/http_stream/certificate.rs`): the common name of a certificate without
alternative names, `verify_depth`, `allow_self_signed`, the hashed file names
of `capath`, and that an authority is valid, may sign and is for servers, which
webpki does not look at. What cannot be read counts as a failure. Stricter than
PHP: certificates of X.509 version 1, RSA keys below 2048 bits, and in a
`capath` names with other types of text than UTF-8, printable and IA5 strings.

The recordings that this module refuses are still in
`tests/http_stream/data/http_stream.json`, with the reason in `refused`. A server that PHP
trusts and this crate does not has the reason in `stricter`: the case `tls x509
v1`, whose certificate (`tests/http_stream/data/v1.crt`, made by `openssl x509 -req`) PHP
8.4.27 with OpenSSL 3.0.22 accepts.

`openssl` 0.10 was the alternative. It has the cipher strings, the security
levels, TLS 1.0 and 1.1 and the error texts as PHP has them, but needs
OpenSSL 3 with its headers on every system that builds the program.

The keys in `tests/http_stream/data` are for the tests only. ring does not make RSA keys.

## What differs from PHP

- Everything under "TLS".
- Refused with `StreamError::Unsupported`: a redirect to `ftp://`, a proxy on
  `udp://`, `unix://` or `udg://`, and a name without `://` that is a file or
  is opened for writing (PHP opens the local file).
- `cafile` is a path; PHP also takes a stream URL there.
- The callback is an argument of `fopen()`, not a context parameter.
  Streams opened through `register()` have none.
- The ini settings are those given to `set_ini()`, for the current thread.
  There is no php.ini. Without `cafile` and `capath` the authorities are the
  system's, as the crate rustls-native-certs finds them.
- `OpenSslCertificate` holds the certificate's DER; the `openssl_*()`
  functions are not here.
- `no_ticket` and `disable_compression` have no effect: there are neither
  resumed sessions nor compression. `alpn_protocols` is ignored.
- `enable_crypto()` takes a `TcpStream` and is for clients. Reading from its
  `TlsStream` is an error when the connection ends without TLS's closing
  message; PHP reads an end.
- `stream_select()` on several of these streams does not look at PHP's order
  of buffered streams first; only one stream was recorded.

## The network of the tests

Four recorded cases need the network of the recording container: packets to
10.255.255.1 are lost without an answer, the name `localhost.` has no address,
and the resolver needs 4 seconds to say that the name `u` does not exist.
Behind a proxy that answers for every address they fail. The replay tests of
the module `curl` need an environment without `no_proxy`, which libcurl writes
to its log.

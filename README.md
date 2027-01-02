<a href="https://php2rust.io"><img src="https://raw.githubusercontent.com/php2rust/.github/main/php2rust.svg" alt="php2rust — PHP to Rust" width="360" height="88"></a>

[Website](https://php2rust.io) · [All projects](https://github.com/php2rust)

_php2rust is an independent project. It is not affiliated with, or endorsed by, the authors of the original PHP software._

# php2rs-compatibility-tools

PHP's runtime behaviour in Rust, for projects that port PHP code to Rust (by
hand or with a converter): values and arrays, `preg_*`, dates, `intl`, DOM,
curl and streams, with the results and the error messages of PHP 8.4.

[Documentation](https://docs.rs/php2rs-compatibility-tools) ·
[Source](https://github.com/php2rust/compatibility-tools)

```rust
use php2rs_compatibility_tools::value::Value;
use php2rs_compatibility_tools::value::compare::loose_equals;

// `"1" == "01"` is true, and `"abc" == 0` is false.
assert!(loose_equals(&Value::string("1"), &Value::string("01")));
assert!(!loose_equals(&Value::string("abc"), &Value::Int(0)));
```

## Purpose

The main purpose of php2rust is to support the migration of applications
built on PHP's Symfony framework to Rust. The long-term goal is to replace
all non-Rust code in those applications while preserving application behavior.

Dependencies are ported as separate projects to keep the code modular,
reduce complexity, and make each component easier to develop and maintain.

**These ports are migration components, not drop-in replacements for PHP
packages.** They provide building blocks for converting applications to Rust;
they are not intended to be installed in an existing PHP application as
package substitutes. Supported behavior is limited to each project's
documented scope.

Each rule is written from PHP
8.4's observed behaviour and its manual, and tests replay answers recorded
from real PHP 8.4.27. No PHP, PCRE, libxml or ICU source code is used, with
three exceptions by the owner's decision (AGENTS.md): `intl`'s
`zend_sort.rs` (php-src's sort, Zend Engine License), `dom_html`
(derived from libxml2 2.9.14's HTML parser and serializer, MIT) and
`intl_format`'s date parser (ported from ICU 78's, Unicode License
V3).

Part of the php2rust project. `value`, `regex` and
`dom` came from [symfony-rs](https://github.com/php2rust/symfony-rs)
(`date` from its symfony-clock crate),
and `runtime` came from the php2rust converter, all with their git
history.

| Module | What it copies from PHP |
|---|---|
| [`value`](crates/php2rs-compatibility-tools/docs/value.md) | Values (`Value`, `PhpArray` with PHP's key rules, objects with identity), `==` and the string/number conversions, and built-in functions: `json_encode`/`json_decode`, `serialize`, `var_dump`, `filter_var`, `strip_tags`, `parse_str`, `parse_url`, `http_build_query`, `array_slice`, `array_merge`, `round`, `random_bytes`, `version_compare`, `html_entity_decode`, base64, `DateTime`/`DateInterval` and date parsing, BcMath |
| [`hash`](crates/php2rs-compatibility-tools/docs/hash.md) | `hash()`, `hash_hmac()`, `hash_init()` and `hash_equals()`, on existing digest crates |
| [`regex`](crates/php2rs-compatibility-tools/docs/regex.md) | `preg_*` patterns (delimiters, modifiers, PCRE2 syntax), translated to `fancy-regex`; what cannot be translated is refused, or runs with PCRE2 itself (feature `regex-pcre2`) |
| [`date`](crates/php2rs-compatibility-tools/docs/date.md) | The date extension: `DateTimeImmutable`, `DateTimeZone` (IANA zones from jiff's bundled tzdb), the parser of every date text, `modify()`, `format()`, `createFromFormat()`, the default time zone |
| [`intl`](crates/php2rs-compatibility-tools/docs/intl.md) | A part of the intl extension: `Locale::getDefault()`/`setDefault()`, `locale_parse()`, `locale_compose()`, `Collator` (`compare()`, `asort()`) on ICU4X's CLDR 48, `idn_to_ascii()` and `idn_to_utf8()` |
| [`intl_format`](crates/php2rs-compatibility-tools/docs/intl-format.md) | `IntlDateFormatter` (`format()`, `parse()`), `NumberFormatter` (`format()`, `formatCurrency()`, `parse()`) and `IntlCalendar` as they work on ICU 78.3, on ICU4X; from php2rust/twigphp--Twig-rs's `ext/intl` (BSD-3-Clause) |
| [`dom`](crates/php2rs-compatibility-tools/docs/dom.md) | A part of the DOM extension (`DOMDocument::loadXML()`, the read API, `schemaValidateSource()`, a `DOMXPath::evaluate()` subset) with libxml's diagnostics |
| [`dom_html`](crates/php2rs-compatibility-tools/docs/dom-html.md) | `DOMDocument::loadHTML()` and `saveHTML()` on libxml2 2.9.14: libxml's HTML 4 parser and its tree, the HTML serializer (`saveHTML()`, `saveHTML($node)`); from php2rust/twigphp--Twig-rs's `ext/dom` |
| [`embedded_files`](crates/php2rs-compatibility-tools/docs/embedded-files.md) | The files of PHP packages compiled into the program, with names under `vendor://`, for the code that looks for them in `vendor/` |
| [`curl`](crates/php2rs-compatibility-tools/docs/curl.md) | The curl extension: `curl_*`, `curl_multi_*` and `curl_share_*` with their callbacks, over the libcurl 8.22.0 that the crate `curl-sys` bundles; the only module with `unsafe` code |
| [`http_stream`](crates/php2rs-compatibility-tools/docs/http-stream.md) | The `http://` and `https://` stream wrapper: `fopen()` with the context options of `http`, `ssl` and `socket`, notifications, redirects, proxies and timeouts |
| [`runtime`](crates/php2rs-compatibility-tools/docs/runtime.md) | The runtime for Rust code that the php2rust converter generates: `Value` with type juggling, copy-on-write `PhpArray`, byte strings, `<=>` and number rules, a per-request `Context`, and string, array and math built-ins |
| [`test_support`](crates/php2rs-compatibility-tools/docs/test-support.md) | Not a PHP runtime crate: test helpers for the ports (recorded vectors, PHPUnit's `assertSame`/`expectException` rules, locks for process-wide state), without a dependency on the other modules |

**Scope.** The modules cover what symfony-rs and php2rust needed so far, not
all of PHP. `runtime` and `value` overlap (both have a PHP
value type); they will merge, one area at a time.
Each module's page in `docs/` has a contract table (`runtime` not yet): only what
it lists is claimed. Add
functions when a project needs them, with vectors recorded from PHP.

**One crate, optional modules.** Every module is behind the Cargo feature
of the same name (`intl_format` is `intl-format`, and so on), and no feature
is on by default. A feature turns on the modules it needs. The feature
`vectors` adds the reader of values recorded from PHP, for tests.

**Status.** Version 0.1: the APIs will change. A release on crates.io is used
with its version and the features of the modules you need:

```toml
[dependencies]
php2rs-compatibility-tools = { version = "0.1.0", features = ["value", "regex"] }
```

For the newest state, and until the first release is on crates.io, add
`git = "https://github.com/php2rust/compatibility-tools"` and
`branch = "main"`; your `Cargo.lock` records the commit.

The crates `php2rust-value`, `php2rust-regex` and so on are the old names of
the modules. They only forward to this crate, for repositories that still use
them, and they will not be published.

To work on this repository and a user of it at the same time, override the
git source in the user's (uncommitted) `.cargo/config.toml`:

```toml
[patch."https://github.com/php2rust/compatibility-tools"]
php2rs-compatibility-tools = { path = "../compatibility-tools/crates/php2rs-compatibility-tools" }
```

**NTLM in the module `curl`.** `curl-sys` compiles libcurl's NTLM sources but
does not turn NTLM on. An application that needs `CURLAUTH_NTLM` sets the
`CFLAGS` of this repository's `.cargo/config.toml` in its own build; without
them `curl_setopt()` refuses that option.

## Checks

There is no hosted CI. Run the checks locally with one command:

```sh
python scripts/port_check.py
```

It runs the script tests, `cargo +nightly fmt --all --check` (rustfmt.toml
has nightly-only options), `cargo clippy --workspace --all-targets -- -D
warnings` with and without `--all-features`, and `cargo test --workspace
--all-features`. Every check runs even after a failure; the failures are
listed at the end and the exit status is non-zero if any failed.

Some functions are also tested through symfony-rs's components (for
example `regex` through symfony-finder's 137 recorded patterns, and
`parse_str` and the IP functions through http-foundation's vectors). Run
symfony-rs's tests after a change here.

## Recording vectors

`scripts/record.sh <target>` runs a recorder in `oracle/recorders/` in the
PHP 8.4.27 Docker image (`oracle/`) and writes the module's
`tests/<module>/data/*.json`. The `dom` targets also need a symfony-rs checkout with
`upstream/` fetched and a symfony/demo checkout (see `oracle/compose.yaml`).

## Licence

MIT, see [LICENSE](LICENSE), except one module: `intl`'s
`src/zend_sort.rs` is ported from php-src's `Zend/zend_sort.c` (php-8.4.27),
so that `Collator::asort()` leaves equal values where PHP's unstable sort
does, and is under the Zend Engine License 2.00
([LICENSE-Zend](crates/php2rs-compatibility-tools/src/intl/LICENSE-Zend)). It is the only PHP
source code in this repository. `intl_format` keeps the
BSD-3-Clause licence it had in php2rust/twigphp--Twig-rs
([LICENSE](crates/php2rs-compatibility-tools/LICENSE-intl-format)); its date parser
(`date_parse.rs`, `parse_calendar.rs`, `zone_parse.rs`) is ported from ICU
78 and is under the Unicode License V3
([LICENSE-ICU](crates/php2rs-compatibility-tools/src/intl_format/LICENSE-ICU)). Not affiliated with or endorsed by the PHP
Group, Symfony or the Doctrine Project.


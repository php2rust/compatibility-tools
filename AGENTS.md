# Instructions for agents

These crates copy PHP's runtime behaviour in Rust. Rules:

- A module belongs here only when packages of more than one repository use
  it (the owner's rule, 3 Dec 2026); code one port uses stays in that
  port's repository.
- No PHP source code in this repository, under any licence (php-src
  included), and no PCRE or libxml source. PHP's behaviour is learned by
  running it (`oracle/`) and from its documentation, then written
  independently.
  One exception, by the owner's decision (4 Dec 2026):
  `crates/php2rs-compatibility-tools/src/intl/zend_sort.rs` is ported from php-src's
  `Zend/zend_sort.c` (php-8.4.27), because PHP's sort is not stable and
  only its algorithm leaves equal values where PHP does. It keeps the Zend
  Engine License 2.00 (`crates/php2rs-compatibility-tools/src/intl/LICENSE-Zend`). No other
  PHP source may be added.
  A second exception, by the owner's decision (3 Dec 2026, kept when the
  crate moved here on 4 Dec 2026): the module `dom_html` is derived
  from libxml2 2.9.14's C sources (`HTMLparser.c`, `HTMLtree.c`, `SAX2.c`,
  `entities.c`; MIT, `crates/php2rs-compatibility-tools/LICENSE-libxml2`), because
  libxml's HTML repairs are too many to learn from the oracle alone; the
  libxml2 source itself is not committed.
  A third exception, by the owner's decision (15 Dec 2026):
  the module `intl_format`'s date parsing (`src/date_parse.rs`,
  `src/parse_calendar.rs`, `src/zone_parse.rs`) is ported from ICU 78's C++
  sources (`smpdtfmt.cpp`, `smpdtfst.cpp`, `calendar.cpp`, `gregocal.cpp`, `tzfmt.cpp`;
  Unicode License V3, `crates/php2rs-compatibility-tools/src/intl_format/LICENSE-ICU`),
  because only ICU's exact rules parse every text as PHP does; the ICU
  source itself is not committed. No other crate takes code from libxml2,
  ICU or another C library.
- Copy behaviour, not style. If PHP's behaviour is surprising, keep it and
  pin it with a test. If it cannot be kept, refuse the input with an error
  rather than approximate it.
- Every new function or rule comes with vectors recorded from PHP 8.4.27
  (a recorder in `oracle/recorders/`, a target in `scripts/record.sh`) and
  a row in the crate README's contract table. Nothing outside the table is
  claimed.
- No `unsafe`, except in the module `curl`, which wraps libcurl. No
  `unwrap`/`expect` on input; return an error. Prefer fewer dependencies.
- Keep `publish = false` until the owner decides to publish.
- The old crate names (`php2rust-value` and so on) only forward to the module
  of `php2rs-compatibility-tools`. Put no code in them.
- Run `python scripts/port_check.py` before a push (see "Port check"
  below). There is no hosted CI; do not add GitHub workflows.
- Small commits; name the PHP function or area in the message.
- Keep the MIT licence and its copyright lines.

## Documentation

docs.rs builds the documentation from the comments. Write it for a reader who
knows PHP, does not know this repository, and sees only that page.

- The front page of a crate says what the crate is, shows an example that
  compiles, and tells where to start.
- A clear name needs no comment. Write one for what the name does not say: the
  unit, the range, a default, what `None` means, when an error comes, a
  difference from PHP.
- Do not write a comment that only repeats the name. The PHP name alone is
  sufficient only when the PHP manual describes it.
- For a long list of PHP constants, link to the PHP manual in the comment of
  the module.
- Keep the files of this repository (recorders, recorded data, plans) out of
  `///` and `//!`. Put them in a `// Sources:` comment.

## Port check

`python scripts/port_check.py` (any directory, Windows or Linux) runs the
script tests, `cargo +nightly fmt --all --check`, `cargo clippy --workspace
--all-targets -- -D warnings` with and without `--all-features` and `cargo
test --workspace --all-features`. It reports every failure at the end and
exits non-zero if any failed.

## Binary files

Never add or commit binary files. No exceptions.

This rule covers all tracked files, including executables, libraries, build
output, archives, databases, raster images, fonts, media, and test fixtures.
Use text SVG source for icons. Generate binary test data from source during
tests and keep the generated files ignored. Do not use Git LFS or encode a
binary file merely to bypass this rule.

The rule applies to repository contents. Local builds and tests may create
ignored binary output; never stage or commit that output.


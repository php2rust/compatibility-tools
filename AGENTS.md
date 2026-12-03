# Instructions for agents

These crates copy PHP's runtime behaviour in Rust. Rules:

- No PHP source code in this repository, under any licence (php-src
  included), and no PCRE or libxml source. PHP's behaviour is learned by
  running it (`oracle/`) and from its documentation, then written
  independently.
  One exception, by the owner's decision (3 Dec 2026): php2rust-dom-html,
  libxml's HTML parser and serializer, is derived from libxml2 2.9.14's
  sources (MIT, copyright Daniel Veillard), with `LICENSE-libxml2` kept
  next to it. The rule holds for every other crate, php2rust-dom included.
- Copy behaviour, not style. If PHP's behaviour is surprising, keep it and
  pin it with a test. If it cannot be kept, refuse the input with an error
  rather than approximate it.
- Every new function or rule comes with vectors recorded from PHP 8.4.27
  (a recorder in `oracle/recorders/`, a target in `scripts/record.sh`) and
  a row in the crate README's contract table. Nothing outside the table is
  claimed.
- No `unsafe`. No `unwrap`/`expect` on input; return an error. Prefer fewer
  dependencies.
- Keep `publish = false` until the owner decides to publish.
- Run `python scripts/port_check.py` before a push (see "Port check"
  below). There is no hosted CI; do not add GitHub workflows.
- Small commits; name the PHP function or area in the message.
- Keep the MIT licence and its copyright lines.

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


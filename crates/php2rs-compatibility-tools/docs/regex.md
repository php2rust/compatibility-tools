# php2rs_compatibility_tools::regex

Module: PHP's `preg_*` patterns translated into
`fancy-regex`, moved out of symfony-finder so that symfony-string can use
it too. Written from PHP's and PCRE2's documentation; no PHP or PCRE
source (PLAN.md decision 8). MIT.

| Contract | Evidence |
|---|---|
| `Pcre::new()`: delimiters, modifiers `imsxUnADu`, PCRE2 syntax translated or refused (`PcreError::Unsupported`) | symfony-finder `tests/regex/php.rs`: 137 patterns x 62 subjects recorded from PHP 8.4.27 |
| `Pcre::new()` keeps the patterns it compiled for the process, as PHP does (4096 patterns at most; a full cache forgets an eighth of them): the same text under the same `pcre.jit` and `pcre.backtrack_limit` is compiled once, and every clone and every thread shares the compiled pattern. No result changes; a repeated `preg_*` call costs a lookup in place of a compilation (15 to 600 microseconds for the patterns of symfony/string) | `src/regex/cache.rs`: unit tests (one compilation for two calls and for two threads, another one under another `pcre.jit`, the size limit) |
| `captures_from()` with an offset: `\G` and the `/A` modifier anchor at the offset; `^`, `\A`, `\b` and look-behinds see the whole subject | `tests/regex/offset.rs`: 30 cases recorded from PHP 8.4.27 (`oracle/recorders/php_regex_offset.php`) |
| `captures_all()` and `replace()`: after an empty match, a non-empty match at the same offset (`NOTEMPTY_ATSTART`) before moving on one character; `\K` moves the reported start of a match (`captures_not_empty_at()`); `(*LF)`, `(*CR)` and `(*ANYCRLF)` at the start of a pattern; `\Q` and `\E` in a character class; under `/A` each match is anchored where the previous one ended | `tests/regex/match_all.rs`: 566 cases recorded from PHP 8.4.27 (`oracle/recorders/php_regex_match_all.php`) |
| `replace()`, `replace_limited()` and `expand()`: `$1`, `\1` and `${1}` in a replacement, a backslash before `$` or a backslash, the limit and the count | `tests/regex/replace.rs`: 96 cases recorded from PHP 8.5.14 (`oracle/recorders/php_regex_replace.php`) |
| `ini_set()`/`ini_get()` for `pcre.backtrack_limit` (decimal digits; default 1000000) and `pcre.jit` (fixed when a pattern is compiled), per thread; `preg_last_error()`, `preg_last_error_msg()`, `MatchError::code()`. A search that has a match fails with `PREG_BACKTRACK_LIMIT_ERROR` ("Backtrack limit exhausted") without the JIT at limits 0 and 1, and with the JIT at limit 0 when the pattern has a `*`, `+` or `?` outside any group and no alternation there | `tests/regex/backtrack_limit.rs`: cases recorded from PHP 8.4.27 with and without the JIT (`oracle/recorders/php_regex_backtrack_limit.php`), with the inputs of guzzlehttp/psr7's `testParseReportsPcreFailures` and league/commonmark's `testRegexErrorIsNotTreatedAsNoMatch` |
| The backtracking limit counts for each start position on its own, as in PHP: a long subject alone does not exhaust it | `tests/regex/long_subject.rs`: 26 searches through subjects of up to a million bytes, recorded from PHP 8.4.27 with and without the JIT (`oracle/recorders/php_regex_long_subject.php`), with league/commonmark's email autolinks |
| A quantifier after a lookaround or a group without characters (`(?=a)*`, `(?:^)+`); POSIX classes, properties and scripts under `/u`, also with `/i`. The Unicode version is that of the Rust crates, which is newer than PCRE's: PHP does not know the characters that were added since | `tests/regex/groups_and_classes.rs`: 3,000 generated searches and the code points of 43 sets, recorded from PHP 8.4.27 (`oracle/recorders/php_regex_groups_and_classes.php`) |
| `captures_from()`, `replace()`, `replace_callback()`, `preg_quote()` | the same corpus, and the Finder and String tests that use them |
| `\X`, `\N{U+hh}`, `\g{name}`, `(?^)`, conditions on a group, the captures of an empty last iteration (`(a*)+`), a lookbehind without a longest match is an error; with the feature `regex-pcre2` also recursion, verbs, `\C`, branch reset, callouts, `/J`, `/r` and the messages for patterns with an error | `tests/regex/more_syntax.rs`: every group of every match in 1,994 searches, and 186 patterns with an error, recorded from PHP 8.4.27 (`oracle/recorders/php_regex_more_syntax.php`, which also makes random patterns) |

The two rules for a lowered limit are observed, not documented PCRE
behaviour: they were derived from the cases in `tests/regex/backtrack_limit.rs`
and then checked, unchanged, against 1899 other searches that match in PHP
8.4.27 (PCRE2 10.44, x86_64), recorded by
`oracle/recorders/php_regex_backtrack_limit_held_out.php`: the literal
`preg_*` patterns of psr7, commonmark, Twig and Symfony, and handwritten
and systematic ones (`tests/regex/backtrack_limit_held_out.rs`).

| Rule | Held-out searches answered | Wrong | Refused |
|---|---|---|---|
| With the JIT, limit 0 | 903 | 0 | 996 |
| Without the JIT, limit 0 | 1880 | 0 | 19 |
| Without the JIT, limit 1 | 1880 | 0 | 19 |

The 19 are patterns this crate does not translate; with `regex-pcre2` they
are answered, and right.

Any other search under a limit below 1000000 is refused with a
`MatchError` ("... is not supported by this port ..."), because PCRE's
count cannot be reproduced: PHP may return a result there. From the
default limit up, the limit is fancy-regex's, which counts other steps
than PCRE's: a pattern can exhaust one and not the other (PHP fails on
`/(?:x+x+)+(?=y)/` with 30 `x`, this port answers "no match").

## The feature `regex-pcre2`

What is not translated is recursion, the verbs, `\C`, branch reset, callouts,
conditions other than a group, references under `/J`, and `/r` with `/i`.
Without the feature `regex-pcre2` such a pattern is refused
(`PcreError::Unsupported`) rather than approximated.

With it, PCRE2 itself runs these patterns, through the crate
[`pcre2`](https://crates.io/crates/pcre2) (MIT or Unlicense). It is a C
library: the crate links the one of the system, or builds its own copy, which
needs a C compiler. `PCRE2_SYS_STATIC=1` always builds the copy. The other
patterns stay with `fancy-regex`. An application turns the feature on for all
the ports it uses with one line in its `Cargo.toml`.

`fancy-regex` alone was not enough: it writes a recursion out to a depth of
20, and keeps the captures of a call, which PCRE2 does not.

The crate has PCRE2 10.46 and PHP 8.4.27 has 10.44. Known differences between
the two are corrected here (`/i` with `\p{Lu}`, the place in some messages).
Of 36,000 random searches 12 differ, all with a recursion without an end or
with `(*SKIP)` and `(*THEN)` in repeated groups. Refused are `(*LIMIT_MATCH=…)`
and the like, `(*SKIP)` with `/A`, and a letter case in a class
(`[\p{Lu}a]`) with `/i`.

The crate `pcre2` uses the system's PCRE2 when `pkg-config` finds one. PHP
8.4 brings its own version. With a system version before 10.43 the modifier
`r` is refused and `\w` with the modifier `u` does not match a combining
mark. Set `PCRE2_SYS_STATIC=1` for the build (in the `[env]` table of
`.cargo/config.toml`), as this repository does: then the bundled version is
compiled.

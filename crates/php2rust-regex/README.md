# php2rust-regex

Private workspace crate: PHP's `preg_*` patterns translated into
`fancy-regex`, moved out of symfony-finder so that symfony-string can use
it too. Written from PHP's and PCRE2's documentation; no PHP or PCRE
source (PLAN.md decision 8). MIT.

| Contract | Evidence |
|---|---|
| `Pcre::new()`: delimiters, modifiers `imsxUnADu`, PCRE2 syntax translated or refused (`PcreError::Unsupported`) | symfony-finder `tests/php.rs`: 137 patterns x 62 subjects recorded from PHP 8.4.27 |
| `captures_from()` with an offset: `\G` and the `/A` modifier anchor at the offset; `^`, `\A`, `\b` and look-behinds see the whole subject | `tests/offset.rs`: 30 cases recorded from PHP 8.4.27 (`oracle/recorders/php_regex_offset.php`) |
| `captures_all()` and `replace()`: after an empty match, a non-empty match at the same offset (`NOTEMPTY_ATSTART`) before moving on one character; `\K` moves the reported start of a match (`captures_not_empty_at()`); under `/A` each match is anchored where the previous one ended | `tests/match_all.rs`: 22 cases recorded from PHP 8.4.27 (`oracle/recorders/php_regex_match_all.php`) |
| `ini_set()`/`ini_get()` for `pcre.backtrack_limit` (default 1000000) and `pcre.jit`, per thread; `preg_last_error()`, `preg_last_error_msg()`, `MatchError::code()` and the `PREG_*_ERROR` constants: a limit of 0 fails every search with `PREG_BACKTRACK_LIMIT_ERROR` ("Backtrack limit exhausted"), with or without the JIT; a successful call resets the error to `PREG_NO_ERROR` | `tests/backtrack_limit.rs`: 58 cases and the ini round trip recorded from PHP 8.4.27 (`oracle/recorders/php_regex_backtrack_limit.php`), with guzzlehttp/psr7's `testParseReportsPcreFailures` and league/commonmark's `testRegexErrorIsNotTreatedAsNoMatch` inputs |
| `captures_from()`, `replace()`, `replace_callback()`, `preg_quote()` | the same corpus, and the Finder and String tests that use them |

A limit above 0 is fancy-regex's backtracking limit, which counts other
steps than PCRE's: only the recorded rows above are claimed for it, and
PCRE's exact threshold for a given pattern is not.

What is not translated (recursion, conditionals, verbs, `\X`, `\C`,
branch reset, callouts, `/J`, `/r`, POSIX classes under `/u`) is refused
rather than approximated.

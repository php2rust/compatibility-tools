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
| `captures_from()`, `replace()`, `replace_callback()`, `preg_quote()` | the same corpus, and the Finder and String tests that use them |

What is not translated (recursion, conditionals, verbs, `\X`, `\C`,
branch reset, callouts, `/J`, `/r`, POSIX classes under `/u`) is refused
rather than approximated.

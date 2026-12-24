# php2rs_compatibility_tools::test_support

Test helpers for the php2rust ports, so that each repository stops copying
them into its `tests/common` or `tests/support`:

- **Recorded vectors** (`vectors`): load the JSON files that
  `oracle/recorders` and `scripts/record.sh` write into `tests/data`, once
  per test process; walk data provider rows; decode the recorders' base64,
  hex and `["throws", class, message]` encodings.
- **PHPUnit assertions** (`assert`): `assertSame`, `assertNotSame`,
  `assertEquals` (with the comparison given), `assertStringContainsString`,
  with PHPUnit's failure messages, and `check_rows` to run every data set
  of a provider and report all failing ones.
- **Expected exceptions** (`exception`): `expectException`,
  `expectExceptionMessage`, and comparing an error with an exception
  recorded from PHP, through a `Throwable` trait.
- **Process-wide state** (`lock`): `global_lock(name)` for ported statics
  and registries, and `CurrentDir`, a `chdir()` that is undone on drop.

It depends only on `serde_json`, not on the other compatibility-tools
crates. Decoding a recorded PHP value into a `php2rs_compatibility_tools::value::Value`, and
PHPUnit's `assertEquals` on such values, stay in php2rs_compatibility_tools::value
(`vectors` feature: `decode`, `outcome`, `phpunit_equals`).

## Use

A git dev-dependency on the `main` branch; nothing else to set up:

```toml
[dev-dependencies]
php2rs_compatibility_tools::test_support = { git = "https://github.com/php2rust/compatibility-tools", branch = "main" }
```

It has no dependency on php2rs_compatibility_tools::value, so a repository can use it without
the PHP value types.

```rust
use php2rs_compatibility_tools::test_support::vectors::{self, provider};
use php2rs_compatibility_tools::test_support::{Thrown, check_rows, expect_exception, global_lock};

#[test]
fn test_parse() -> Result<(), vectors::Error> {
    let data = php2rs_compatibility_tools::test_support::vectors!("php.json")?;
    let rows = provider(data, "Parser/ParserTest", "testParse")?;
    check_rows(rows, |row| row.name.clone(), |row| {
        let input = vectors::string_bytes(row.arg(0)?)?;
        // run the port on `input`, compare with row.arg(1)
        Ok::<_, vectors::Error>(())
    });
    Ok(())
}

#[test]
fn test_parse_error() {
    // The port keeps a process-wide registry, as PHP's static does.
    let _types = global_lock("my-port: type registry");
    let result = my_port::parse(b"{").map_err(|e| Thrown::new(e.class_name(), e.to_string()));
    expect_exception(result, "My\\Port\\ParseException", "Unexpected end");
}
```

## Contract

The rules below are PHPUnit 11's and PHP 8.4's, from their documentation;
the tests in `tests/test_support/` pin each one. Nothing outside the table is claimed.

| Helper | Behaviour |
|---|---|
| `expect_exception(result, class, message)` | `expectException($class)` and `expectExceptionMessage($message)`: the error is `instanceof $class`, and its message contains `$message`; an empty `$message` means the message is empty (`ExceptionMessageIsOrContains`) |
| `expect_exception_class`, `expect_exception_message` | Each expectation alone |
| `Throwable::is_instance_of`, `exception::same_class` | Class names compare ASCII case-insensitively, ignoring a leading `\`; `Thrown::extending` adds parent classes and interfaces |
| `assert_thrown_same(recorded, actual)` | Same class (as above) and exactly the same message as the exception PHP threw |
| `assert_same`, `assert_not_same` | `assertSame()`/`assertNotSame()` on Rust values: `PartialEq`; message `Failed asserting that X is identical to Y.` |
| `assert_same_bytes` | `assertSame()` on PHP strings: byte equality; the message shows the bytes escaped |
| `assert_equals_by(expected, actual, eq)` | `assertEquals()` with the comparison given (e.g. `php2rs_compatibility_tools::value::vectors::phpunit_equals`) |
| `assert_string_contains_string(needle, haystack)` | `str_contains($haystack, $needle)` |
| `check_rows(rows, name, check)` | Every data set runs; the failure lists each failing data set (`with data set "name"` / `#0`); an empty provider fails |
| `vectors::load`, `vectors!`, `data_path!` | A recorded file is read once per process; a missing file's error names `scripts/record.sh` |
| `vectors::provider(json, class, method)` | Rows at `providers > class > method > rows`, each `[name, [args]]`; an integer name `0` becomes `#0` |
| `vectors::named_rows`, `vectors::rows` | `{name: [args]}` or `[[name, [args]]]`; a plain list of argument lists is named `#0`, `#1`, ... |
| `vectors::base64`, `vectors::hex`, `vectors::string_bytes` | `base64_encode()` and `bin2hex()` output back to bytes; `["string", "<base64>"]`; invalid digits are refused |
| `vectors::thrown` | `["throws", class, message]` as a `Thrown`; any other value is `None` |
| `global_lock(name)` | One holder at a time per name in the process; a holder that panicked does not block the next |
| `CurrentDir::enter(dir)`, `CurrentDir::hold()` | `chdir($dir)` under the current-directory lock; the previous directory comes back on drop |

## Licence

MIT, see [LICENSE](../LICENSE-MIT).

# php2rs_compatibility_tools::hash

PHP's `hash()`, `hash_hmac()`, `hash_init()`/`hash_update()`/`hash_final()`
and `hash_equals()`. The digests come from the RustCrypto crates (`md-5`,
`sha1`, `sha2`, `hmac`), `twox-hash` and `crc32fast`; this crate adds PHP's
names (in any case), its order of the digest's bytes and its errors. MIT.

| Contract | Evidence |
|---|---|
| `hash()` with `md5`, `sha1`, `sha224`, `sha256`, `sha384`, `sha512`, `sha512/224`, `sha512/256`, `crc32b`, `xxh64`, `xxh3` and `xxh128`, as hex or bytes | 273 lengths from 0 to 10,000 bytes with each algorithm (`tests/hash/data/hash.json`, `oracle/recorders/php_hash.php`) |
| `hash_hmac()` with the first eight of them | 10 key lengths x 21 data lengths with each |
| `Hasher` (`hash_init()`, `hash_update()`, `hash_final()`): data in parts | 5 part sizes x 8 lengths with each |
| the `ValueError` for a name that PHP does not have, and for a checksum in `hash_hmac()` | every name of `hash_algos()` and 10 others |
| `hash_equals()` of two strings | 30 pairs |

Nothing outside the table is claimed. The other names of `hash_algos()`
throw an `Error` that says that this port does not support them, and the
`$options` argument (`seed`, `secret`) does not exist here. PHP's
`HashContext` object, which can be serialized, is in php2rs_compatibility_tools::value, for
`md5` only.

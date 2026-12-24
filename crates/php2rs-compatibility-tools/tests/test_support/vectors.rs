use std::ptr;

use php2rs_compatibility_tools::test_support;
use php2rs_compatibility_tools::test_support::vectors::{
    self, Error, base64, hex, lookup, named_rows, provider, rows, string_bytes, thrown,
};
use php2rs_compatibility_tools::test_support::{Json, Thrown, data_path};
use rstest::rstest;
use serde_json::json;

fn sample() -> Result<&'static Json, Error> {
    test_support::vectors!("sample.json")
}

#[test]
fn data_path_is_in_the_crates_tests_data() {
    assert!(data_path!("sample.json").ends_with("/tests/data/sample.json"));
}

#[test]
fn load_reads_once() -> Result<(), Error> {
    let first = sample()?;
    let second = vectors::load(data_path!("sample.json"))?;
    assert!(ptr::eq(first, second));
    Ok(())
}

#[test]
fn a_missing_file_names_the_recorder() {
    let error = vectors::load(data_path!("not-recorded.json")).unwrap_err();
    assert!(error.to_string().contains("scripts/record.sh"), "{error}");
}

#[test]
fn provider_rows_keep_their_names() -> Result<(), Error> {
    let rows = provider(sample()?, "Parser/ParserTest", "testParse")?;
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["simple", "#0"]);
    assert_eq!(string_bytes(rows[0].arg(0)?)?, b"a");
    assert_eq!(rows[1].arg(1)?, &json!(2));
    assert!(rows[1].arg(2).is_err());
    Ok(())
}

#[test]
fn a_missing_provider_names_the_path() {
    let data = json!({"providers": {}});
    let error = provider(&data, "FooTest", "testBar").unwrap_err();
    assert_eq!(
        error.to_string(),
        "no recorded value at providers > FooTest"
    );
}

#[test]
fn named_rows_from_an_object() -> Result<(), Error> {
    let rows = named_rows(lookup(sample()?, &["named"])?)?;
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].name.as_str(), rows[0].args.len()), ("first", 2));
    Ok(())
}

#[test]
fn plain_rows_are_numbered() -> Result<(), Error> {
    let rows = rows(lookup(sample()?, &["plain"])?)?;
    assert_eq!(rows[1].name, "#1");
    assert_eq!(hex(rows[1].arg(0)?)?, [0x00, 0xff]);
    Ok(())
}

#[test]
fn lookup_indexes_arrays() -> Result<(), Error> {
    assert_eq!(lookup(sample()?, &["plain", "0", "0"])?, "616263");
    assert!(lookup(sample()?, &["plain", "x"]).is_err());
    Ok(())
}

#[rstest]
#[case::empty("", b"")]
#[case::one_byte("YQ==", b"a")]
#[case::unpadded("YWI", b"ab")]
#[case::three_bytes("YWJj", b"abc")]
#[case::high_bytes("AP8=", b"\x00\xff")]
#[case::plus_and_slash("+/8=", b"\xfb\xff")]
fn base64_decodes(#[case] encoded: &str, #[case] bytes: &[u8]) {
    assert_eq!(base64(&json!(encoded)).unwrap(), bytes);
}

#[rstest]
#[case::bad_digit(json!("YQ*="))]
#[case::not_a_string(json!(1))]
fn base64_refuses(#[case] encoded: Json) {
    assert!(base64(&encoded).is_err());
}

#[rstest]
#[case::empty("", b"")]
#[case::lower("00ff7a", b"\x00\xff\x7a")]
#[case::upper("ABCD", b"\xab\xcd")]
fn hex_decodes(#[case] encoded: &str, #[case] bytes: &[u8]) {
    assert_eq!(hex(&json!(encoded)).unwrap(), bytes);
}

#[rstest]
#[case::odd_length("abc")]
#[case::bad_digit("0g")]
#[case::sign("+f")]
#[case::multibyte("é")]
fn hex_refuses(#[case] encoded: &str) {
    assert!(hex(&json!(encoded)).is_err());
}

#[test]
fn string_bytes_needs_the_string_tag() {
    assert!(string_bytes(&json!(["int", 1])).is_err());
}

#[test]
fn thrown_reads_recorded_exceptions() -> Result<(), Error> {
    assert_eq!(
        thrown(lookup(sample()?, &["outcomes", "0"])?)?,
        Some(Thrown::new("InvalidArgumentException", "Bad value"))
    );
    assert_eq!(thrown(lookup(sample()?, &["outcomes", "1"])?)?, None);
    assert!(thrown(&json!(["throws", 1, "x"])).is_err());
    Ok(())
}

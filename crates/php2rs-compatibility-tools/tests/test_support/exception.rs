use std::borrow::Cow;

use php2rs_compatibility_tools::test_support::exception::same_class;
use php2rs_compatibility_tools::test_support::{
    Throwable, Thrown, assert_thrown_same, expect_exception, expect_exception_class,
    expect_exception_message,
};
use rstest::rstest;

const INVALID: &str = "Symfony\\Component\\Config\\Exception\\InvalidArgumentException";

fn fails() -> Result<(), Thrown> {
    Err(Thrown::new(INVALID, "The path \"foo\" is invalid.").extending("InvalidArgumentException"))
}

#[rstest]
#[case::same("Foo\\Bar", "Foo\\Bar", true)]
#[case::case_insensitive("Foo\\Bar", "foo\\BAR", true)]
#[case::fully_qualified("\\Foo\\Bar", "Foo\\Bar", true)]
#[case::other("Foo\\Bar", "Foo\\Baz", false)]
fn class_names_compare_as_php(#[case] a: &str, #[case] b: &str, #[case] same: bool) {
    assert_eq!(same_class(a, b), same);
}

#[rstest]
#[case::class_and_contained_message(INVALID, "\"foo\"")]
#[case::parent_class("\\InvalidArgumentException", "is invalid")]
fn expect_exception_accepts(#[case] class: &str, #[case] message: &str) {
    let error = expect_exception(fails(), class, message);
    assert_eq!(error.message, "The path \"foo\" is invalid.");
}

#[test]
#[should_panic(expected = "matches expected exception \"LogicException\"")]
fn expect_exception_checks_the_class() {
    expect_exception_class(fails(), "LogicException");
}

#[test]
#[should_panic(expected = "contains \"bar\"")]
fn expect_exception_checks_the_message() {
    expect_exception(fails(), INVALID, "bar");
}

#[test]
#[should_panic(expected = "exception message is empty")]
fn an_empty_expected_message_means_empty() {
    expect_exception_message(fails(), "");
}

#[test]
#[should_panic(expected = "exception of type \"LogicException\" is thrown (got Ok(1))")]
fn expect_exception_fails_on_ok() {
    expect_exception::<_, Thrown>(Ok(1), "LogicException", "");
}

/// A test's own error type, through a newtype.
struct Error(&'static str);

impl Throwable for Error {
    fn class_name(&self) -> Cow<'_, str> {
        Cow::Borrowed("RuntimeException")
    }

    fn message(&self) -> Cow<'_, str> {
        Cow::Borrowed(self.0)
    }
}

#[test]
fn a_newtype_implements_throwable() {
    let result: Result<(), Error> = Err(Error("Boom"));
    expect_exception(result, "runtimeexception", "Boom");
    assert_thrown_same(&Thrown::new("RuntimeException", "Boom"), &Error("Boom"));
}

#[test]
#[should_panic(expected = "is the recorded RuntimeException: \"Boom!\"")]
fn assert_thrown_same_compares_the_whole_message() {
    assert_thrown_same(&Thrown::new("RuntimeException", "Boom!"), &Error("Boom"));
}

//! PHPUnit's exception expectations for code that returns `Result`:
//! `expectException()`, `expectExceptionMessage()`, and comparing an error
//! with an exception recorded from PHP.
//!
//! A ported test's error type describes itself through [`Throwable`]. The
//! trait and the error type are both foreign to an integration test crate,
//! so a test implements it on a newtype, or converts the error into a
//! [`Thrown`] (which implements it) with `map_err`.
//!
//! Upstream: none (PHPUnit 11: `Constraint\Exception`,
//! `Constraint\ExceptionMessageIsOrContains`)

use std::borrow::Cow;
use std::fmt;

/// An exception as PHPUnit sees it: a class and a message.
pub trait Throwable {
    /// The exception's class name, e.g. `Symfony\Component\Yaml\Exception\ParseException`.
    fn class_name(&self) -> Cow<'_, str>;

    /// `getMessage()`.
    fn message(&self) -> Cow<'_, str>;

    /// `$this instanceof $class`. The default compares the class name
    /// only; implement it to accept parent classes and interfaces too.
    fn is_instance_of(&self, class: &str) -> bool {
        same_class(&self.class_name(), class)
    }
}

impl<T: Throwable + ?Sized> Throwable for &T {
    fn class_name(&self) -> Cow<'_, str> {
        (**self).class_name()
    }

    fn message(&self) -> Cow<'_, str> {
        (**self).message()
    }

    fn is_instance_of(&self, class: &str) -> bool {
        (**self).is_instance_of(class)
    }
}

/// PHP's class name comparison: ASCII case-insensitive, and a leading `\`
/// (a fully qualified name) does not count.
pub fn same_class(a: &str, b: &str) -> bool {
    a.trim_start_matches('\\')
        .eq_ignore_ascii_case(b.trim_start_matches('\\'))
}

/// An exception's class and message as plain data: a recorded
/// `["throws", class, message]`, or a test error converted with `map_err`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thrown {
    pub class: String,
    pub message: String,
    /// The parent classes and interfaces that `instanceof` also accepts.
    pub ancestors: Vec<String>,
}

impl Thrown {
    pub fn new(class: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            class: class.into(),
            message: message.into(),
            ancestors: Vec::new(),
        }
    }

    /// The same exception, also an instance of `class`.
    #[must_use]
    pub fn extending(mut self, class: impl Into<String>) -> Self {
        self.ancestors.push(class.into());
        self
    }
}

impl Throwable for Thrown {
    fn class_name(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.class)
    }

    fn message(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.message)
    }

    fn is_instance_of(&self, class: &str) -> bool {
        same_class(&self.class, class) || self.ancestors.iter().any(|a| same_class(a, class))
    }
}

impl fmt::Display for Thrown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.class, self.message)
    }
}

#[track_caller]
fn unwrap_err<T: fmt::Debug, E>(result: Result<T, E>, class: Option<&str>) -> E {
    match result {
        Ok(value) => match class {
            Some(class) => {
                panic!(
                    "Failed asserting that exception of type \"{class}\" is thrown (got Ok({value:?}))."
                )
            }
            None => panic!("Failed asserting that an exception is thrown (got Ok({value:?}))."),
        },
        Err(error) => error,
    }
}

#[track_caller]
fn check_class(error: &impl Throwable, class: &str) {
    assert!(
        error.is_instance_of(class),
        "Failed asserting that exception of type \"{}\" matches expected exception \"{class}\". Message was: \"{}\".",
        error.class_name(),
        error.message(),
    );
}

/// PHPUnit's `ExceptionMessageIsOrContains`: an empty expected message
/// means the message is empty, otherwise the message contains it.
#[track_caller]
fn check_message(error: &impl Throwable, message: &str) {
    let actual = error.message();
    if message.is_empty() {
        assert!(
            actual.is_empty(),
            "Failed asserting that exception message is empty but is \"{actual}\"."
        );
    } else {
        assert!(
            actual.contains(message),
            "Failed asserting that exception message \"{actual}\" contains \"{message}\"."
        );
    }
}

/// `$this->expectException($class); $this->expectExceptionMessage($message);`
/// around the call that produced `result`. Returns the error for further
/// checks.
///
/// # Panics
///
/// When `result` is `Ok`, the error is not an instance of `class`, or its
/// message does not contain `message` (is not empty, for `""`).
#[track_caller]
pub fn expect_exception<T: fmt::Debug, E: Throwable>(
    result: Result<T, E>,
    class: &str,
    message: &str,
) -> E {
    let error = unwrap_err(result, Some(class));
    check_class(&error, class);
    check_message(&error, message);
    error
}

/// `$this->expectException($class);` alone.
///
/// # Panics
///
/// When `result` is `Ok` or the error is not an instance of `class`.
#[track_caller]
pub fn expect_exception_class<T: fmt::Debug, E: Throwable>(result: Result<T, E>, class: &str) -> E {
    let error = unwrap_err(result, Some(class));
    check_class(&error, class);
    error
}

/// `$this->expectExceptionMessage($message);` alone.
///
/// # Panics
///
/// When `result` is `Ok` or the message does not contain `message` (is
/// not empty, for `""`).
#[track_caller]
pub fn expect_exception_message<T: fmt::Debug, E: Throwable>(
    result: Result<T, E>,
    message: &str,
) -> E {
    let error = unwrap_err(result, None);
    check_message(&error, message);
    error
}

/// The error is the exception PHP threw: the same class (PHP's
/// case-insensitive comparison) and exactly the same message.
///
/// # Panics
///
/// When the class or the message differ.
#[track_caller]
pub fn assert_thrown_same(expected: &impl Throwable, actual: &impl Throwable) {
    let (expected_class, actual_class) = (expected.class_name(), actual.class_name());
    let (expected_message, actual_message) = (expected.message(), actual.message());
    assert!(
        same_class(&expected_class, &actual_class) && expected_message == actual_message,
        "Failed asserting that {actual_class}: \"{actual_message}\" is the recorded {expected_class}: \"{expected_message}\"."
    );
}

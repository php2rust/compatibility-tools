//! PHP constants and enums, as `defined()`, `constant()` and
//! `enum_exists()` see them. PHP keeps these in global state; here a
//! `Registry` is passed to whatever resolves them (Yaml's `!php/const` and
//! `!php/enum`), and the application registers its own.
//!
//! Upstream: none

use std::collections::HashMap;
use std::f64::consts;

use crate::value::object::EnumCase;
use crate::value::value::{Object, Value};

/// `PHP_EOL`: the end of line of the platform PHP runs on, `"\r\n"` on
/// Windows and `"\n"` elsewhere (PHP's manual; the Linux oracle gives
/// `"\n"`).
pub const PHP_EOL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// Constants and enums visible to a resolver.
#[derive(Debug, Clone, Default)]
pub struct Registry {
    constants: HashMap<String, Value>,
    enums: HashMap<String, Vec<Object>>,
}

impl Registry {
    /// No constants at all.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Whether there are no constants and no enums.
    pub fn is_empty(&self) -> bool {
        self.constants.is_empty() && self.enums.is_empty()
    }

    /// PHP's core constants (all fixed but `PHP_EOL`): `PHP_INT_MAX`,
    /// `PHP_INT_MIN`, `PHP_INT_SIZE`, `PHP_FLOAT_*`, `PHP_EOL`, `M_PI`,
    /// `NAN`, `INF`, and `NULL` / `TRUE` / `FALSE`.
    pub fn with_core() -> Self {
        let mut registry = Self::default();
        for (name, value) in [
            ("PHP_INT_MAX", Value::Int(i64::MAX)),
            ("PHP_INT_MIN", Value::Int(i64::MIN)),
            ("PHP_INT_SIZE", Value::Int(8)),
            ("PHP_FLOAT_EPSILON", Value::Float(f64::EPSILON)),
            ("PHP_FLOAT_MAX", Value::Float(f64::MAX)),
            ("PHP_FLOAT_MIN", Value::Float(f64::MIN_POSITIVE)),
            ("PHP_FLOAT_DIG", Value::Int(15)),
            ("PHP_EOL", Value::from(PHP_EOL)),
            ("M_PI", Value::Float(consts::PI)),
            ("NAN", Value::Float(f64::NAN)),
            ("INF", Value::Float(f64::INFINITY)),
            ("NULL", Value::Null),
            ("TRUE", Value::Bool(true)),
            ("FALSE", Value::Bool(false)),
        ] {
            registry.define(name, value);
        }
        registry
    }

    /// `define()`, or a class constant as `Class::NAME`.
    pub fn define(&mut self, name: impl Into<String>, value: Value) {
        self.constants.insert(name.into(), value);
    }

    /// Registers an enum and its cases, in declaration order; each case is
    /// also defined as the constant `Class::CASE`. The cases learn their
    /// enum's cases ([`EnumCase::declare`]).
    pub fn define_enum(&mut self, class: &str, cases: Vec<EnumCase>) {
        let declaration: Vec<(String, Option<Value>)> = cases
            .into_iter()
            .map(|c| (c.name().to_owned(), c.value().cloned()))
            .collect();
        let objects: Vec<Object> = EnumCase::declare(class, &declaration)
            .into_iter()
            .map(EnumCase::object)
            .collect();
        for (case, (name, _)) in objects.iter().zip(&declaration) {
            self.define(format!("{class}::{name}"), Value::Object(case.clone()));
        }
        self.enums.insert(class.to_owned(), objects);
    }

    /// `constant($name)` when `defined($name)`. `null`, `true` and `false`
    /// are case-insensitive, as in PHP.
    pub fn constant(&self, name: &str) -> Option<&Value> {
        self.constants.get(name).or_else(|| {
            let constant = ["NULL", "TRUE", "FALSE"]
                .into_iter()
                .find(|constant| name.eq_ignore_ascii_case(constant))?;
            self.constants.get(constant)
        })
    }

    /// `enum_exists($class)`. Class names are case-insensitive, as in PHP.
    pub fn enum_exists(&self, class: &str) -> bool {
        self.cases(class).is_some()
    }

    /// `$class::cases()` (case-insensitive class name).
    pub fn cases(&self, class: &str) -> Option<&[Object]> {
        let class = class.trim_start_matches('\\');
        self.enums
            .get(class)
            .or_else(|| {
                self.enums
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(class))
                    .map(|(_, cases)| cases)
            })
            .map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{PHP_EOL, Registry};
    use crate::value::value::Value;

    #[test]
    fn php_eol_is_the_platform_end_of_line() {
        let expected = if cfg!(windows) { "\r\n" } else { "\n" };
        assert_eq!(PHP_EOL, expected);
        assert_eq!(
            Registry::with_core().constant("PHP_EOL"),
            Some(&Value::from(expected))
        );
    }

    /// `defined($name)` of PHP: only `null`, `true` and `false` have no case.
    #[rstest]
    #[case::null("Null", Some(Value::Null))]
    #[case::upper("TRUE", Some(Value::Bool(true)))]
    #[case::lower("false", Some(Value::Bool(false)))]
    #[case::other("php_eol", None)]
    #[case::missing("App\\Post::class", None)]
    fn only_three_constants_have_no_case(#[case] name: &str, #[case] expected: Option<Value>) {
        assert_eq!(Registry::with_core().constant(name), expected.as_ref());
    }
}

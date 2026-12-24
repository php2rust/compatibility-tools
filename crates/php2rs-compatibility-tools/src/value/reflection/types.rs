//! Declared types (`int`, `?string`, `int|string`, `A&B`, `(A&B)|null`):
//! their canonical string form, as `(string) $reflectionType` and the
//! engine's messages give it, and the coercive-mode check that a
//! parameter, a return value or a typed property makes of a value.
//!
//! Upstream: none

use std::{error, fmt};

use crate::value::error_handler::{self, ErrorLevel};
use crate::value::numeric::{self, Number};
use crate::value::object::is_instance;
use crate::value::string::PhpString;
use crate::value::value::{Thrown, Value};

/// A declared type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    /// A built-in type (`int`, `mixed`, `null`, ...; lowercase) or a class
    /// name (as written, without a leading `\`), or `self`, `parent`,
    /// `static`.
    Named(String),
    /// `A&B`: class names only.
    Intersection(Vec<Self>),
    /// `A|B|null`: named types and intersections. `?T` is the union of `T`
    /// and `null`.
    Union(Vec<Self>),
}

/// A type string that is not a PHP type declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidType(pub String);

impl fmt::Display for InvalidType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a PHP type declaration: {:?}", self.0)
    }
}

impl error::Error for InvalidType {}

/// The built-in type names, in the order PHP writes them in a union
/// (after the class names).
const BUILTIN_ORDER: [&str; 15] = [
    "static", "object", "array", "string", "int", "float", "iterable", "callable", "bool", "false",
    "true", "void", "never", "mixed", "null",
];

fn is_builtin(name: &str) -> bool {
    BUILTIN_ORDER.contains(&name) || name == "self" || name == "parent"
}

impl Type {
    /// A named type: built-in names are matched without case and kept
    /// lowercase, class names keep their case.
    pub fn named(name: &str) -> Self {
        let name = name.trim_start_matches('\\');
        let lower = name.to_ascii_lowercase();
        if is_builtin(&lower) {
            Self::Named(lower)
        } else {
            Self::Named(name.to_owned())
        }
    }

    /// Parses a type declaration as written in PHP source: `int`,
    /// `?Foo`, `int|string|null`, `A&B`, `(A&B)|null`.
    pub fn parse(source: &str) -> Result<Self, InvalidType> {
        let invalid = || InvalidType(source.to_owned());
        let text = source.trim();
        if let Some(rest) = text.strip_prefix('?') {
            let inner = Self::parse_atom(rest.trim()).ok_or_else(invalid)?;
            return Ok(Self::Union(vec![inner, Self::Named("null".to_owned())]));
        }
        let parts: Vec<&str> = text.split('|').map(str::trim).collect();
        if parts.len() == 1 {
            return Self::parse_member(text).ok_or_else(invalid);
        }
        let members = parts
            .iter()
            .map(|part| {
                let part = part
                    .strip_prefix('(')
                    .and_then(|p| p.strip_suffix(')'))
                    .unwrap_or(part);
                Self::parse_member(part)
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid)?;
        Ok(Self::Union(members))
    }

    fn parse_member(text: &str) -> Option<Self> {
        if text.contains('&') {
            let members = text
                .split('&')
                .map(|part| Self::parse_atom(part.trim()))
                .collect::<Option<Vec<_>>>()?;
            return Some(Self::Intersection(members));
        }
        Self::parse_atom(text)
    }

    fn parse_atom(text: &str) -> Option<Self> {
        let name = text.trim_start_matches('\\');
        let valid = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'\\' || b >= 0x80);
        valid.then(|| Self::named(name))
    }

    /// The named members of the type (an intersection counts as one
    /// member, not listed here).
    fn members(&self) -> Vec<&Self> {
        match self {
            Self::Union(members) => members.iter().collect(),
            other => vec![other],
        }
    }

    fn has_builtin(&self, name: &str) -> bool {
        self.members()
            .iter()
            .any(|m| matches!(m, Self::Named(n) if n == name))
    }

    /// Whether `null` is accepted (`?T`, `T|null`, `mixed`, `null`).
    pub fn allows_null(&self) -> bool {
        self.has_builtin("null") || self.has_builtin("mixed")
    }

    /// `ReflectionNamedType::isBuiltin()` for a single named type
    /// (`static` is not: it names a class).
    pub fn is_builtin(&self) -> bool {
        matches!(self, Self::Named(name) if name != "static" && BUILTIN_ORDER.contains(&name.as_str()))
    }

    /// The single named type, without `null`: `Some("int")` for `int` and
    /// `?int` (a `ReflectionNamedType`), `None` for a union or an
    /// intersection.
    pub fn name(&self) -> Option<&str> {
        let members: Vec<_> = self
            .members()
            .into_iter()
            .filter(|m| !matches!(m, Self::Named(n) if n == "null"))
            .collect();
        match members.as_slice() {
            [Self::Named(name)] => Some(name),
            [] => Some("null"),
            _ => None,
        }
    }

    /// The type as the engine's messages write it: `iterable` stands for
    /// `Traversable|array` (PHP 8.2+) and `self` and `parent` for the
    /// class names, while `(string) $reflectionType` keeps them.
    #[must_use]
    pub fn for_messages(&self, scope: Scope<'_>) -> Self {
        let mut members = Vec::new();
        for member in self.members() {
            match member {
                Self::Named(name) if name == "iterable" => {
                    members.push(Self::Named("Traversable".to_owned()));
                    members.push(Self::Named("array".to_owned()));
                }
                Self::Named(name) if name == "self" => {
                    members.push(Self::Named(scope.declaring_class.to_owned()));
                }
                Self::Named(name) if name == "parent" && scope.parent_class.is_some() => {
                    members.push(Self::Named(
                        scope.parent_class.unwrap_or_default().to_owned(),
                    ));
                }
                other => members.push(other.clone()),
            }
        }
        match members.len() {
            1 => members.remove(0),
            _ => Self::Union(members),
        }
    }

    /// The type's members, unions flattened (an intersection is one
    /// member).
    pub fn union_members(&self) -> Vec<&Self> {
        self.members()
    }
}

/// The canonical string, as `(string) $reflectionType`: class names first
/// (as declared), then built-in types in PHP's order, and `?T` for one
/// type and `null`.
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => f.write_str(name),
            Self::Intersection(members) => {
                for (i, member) in members.iter().enumerate() {
                    if i > 0 {
                        f.write_str("&")?;
                    }
                    write!(f, "{member}")?;
                }
                Ok(())
            }
            Self::Union(members) => {
                let mut classes = Vec::new();
                let mut builtins = Vec::new();
                for member in members {
                    match member {
                        Self::Named(name) if BUILTIN_ORDER.contains(&name.as_str()) => {
                            builtins.push(name.as_str());
                        }
                        other => classes.push(other),
                    }
                }
                builtins.sort_by_key(|name| BUILTIN_ORDER.iter().position(|b| b == name));
                builtins.dedup();
                let nullable = builtins.last() == Some(&"null");
                let others = classes.len() + builtins.len() - usize::from(nullable);
                if nullable
                    && others == 1
                    && !matches!(classes.first(), Some(Self::Intersection(_)))
                {
                    let single = match classes.first() {
                        Some(class) => class.to_string(),
                        None => builtins[0].to_owned(),
                    };
                    return write!(f, "?{single}");
                }
                let mut first = true;
                for class in classes {
                    if !first {
                        f.write_str("|")?;
                    }
                    first = false;
                    match class {
                        Self::Intersection(_) => write!(f, "({class})")?,
                        other => write!(f, "{other}")?,
                    }
                }
                for name in builtins {
                    if !first {
                        f.write_str("|")?;
                    }
                    first = false;
                    f.write_str(name)?;
                }
                Ok(())
            }
        }
    }
}

/// Where a type is checked: the class names `self`, `parent` and `static`
/// stand for.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::struct_field_names,
    reason = "the three classes PHP resolves self, parent and static to"
)]
pub struct Scope<'a> {
    /// The class that declares the parameter, return type or property.
    pub declaring_class: &'a str,
    /// The declaring class's parent, if any.
    pub parent_class: Option<&'a str>,
    /// The class of the object the method runs on (`static`).
    pub called_class: &'a str,
}

/// A value that does not fit a declared type: the caller writes PHP's
/// message around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch;

/// `$value` as the engine passes it through a declaration of type `ty` in
/// coercive mode (no `strict_types`): the value itself when its type is
/// allowed, a scalar converted to the first allowed type in the order
/// int, float, string, bool, or [`Mismatch`]. A lossy float to int
/// conversion raises PHP's deprecation through
/// [`crate::value::error_handler`]; what a handler throws is returned as
/// `Err(Ok(thrown))`.
pub fn coerce(
    ty: &Type,
    value: &Value,
    scope: Scope<'_>,
) -> Result<Value, Result<Thrown, Mismatch>> {
    if accepts_exactly(ty, value, scope) {
        return Ok(value.clone());
    }
    let members = ty.members();
    let has = |name: &str| {
        members
            .iter()
            .any(|m| matches!(m, Type::Named(n) if n == name))
    };
    if has("mixed") {
        return Ok(value.clone());
    }
    // int to float is a widening every mode allows.
    if let Value::Int(i) = value
        && has("float")
    {
        return Ok(Value::Float(int_to_float(*i)));
    }
    let scalar = matches!(
        value,
        Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_)
    );
    if scalar {
        if has("int")
            && let Some(int) = to_int(value, has("float"))
        {
            return int.map(Value::Int).map_err(Ok);
        }
        if has("float")
            && let Some(float) = to_float(value)
        {
            return Ok(Value::Float(float));
        }
        if has("string")
            && let Some(string) = to_string(value)
        {
            return Ok(Value::String(string));
        }
        if has("bool") && !matches!(value, Value::Bool(_)) {
            return Ok(Value::Bool(value.is_truthy()));
        }
    }
    if has("string")
        && let Value::Object(object) = value
        && let Some(string) = object.to_php_string()
    {
        return Ok(Value::String(string));
    }
    Err(Err(Mismatch))
}

/// `$value` as the engine passes it through a declaration of type `ty` in
/// strict mode (`declare(strict_types=1)` in the calling file): the value
/// itself when its type is allowed, an int widened to float when `float`
/// is allowed, or [`Mismatch`].
pub fn check_strict(ty: &Type, value: &Value, scope: Scope<'_>) -> Result<Value, Mismatch> {
    if accepts_exactly(ty, value, scope) {
        return Ok(value.clone());
    }
    let has_float = ty
        .members()
        .iter()
        .any(|m| matches!(m, Type::Named(n) if n == "float"));
    match value {
        Value::Int(i) if has_float => Ok(Value::Float(int_to_float(*i))),
        _ => Err(Mismatch),
    }
}

#[expect(clippy::cast_precision_loss, reason = "PHP's int to float conversion")]
const fn int_to_float(i: i64) -> f64 {
    i as f64
}

/// Whether `value` is of one of the allowed types, without conversion.
fn accepts_exactly(ty: &Type, value: &Value, scope: Scope<'_>) -> bool {
    ty.members().into_iter().any(|member| match member {
        Type::Intersection(classes) => classes
            .iter()
            .all(|class| matches!(class, Type::Named(name) if is_class(value, name, scope))),
        Type::Named(name) => match name.as_str() {
            "mixed" => true,
            "null" => value.is_null(),
            "bool" => matches!(value, Value::Bool(_)),
            "false" => matches!(value, Value::Bool(false)),
            "true" => matches!(value, Value::Bool(true)),
            "int" => matches!(value, Value::Int(_)),
            "float" => matches!(value, Value::Float(_)),
            "string" => matches!(value, Value::String(_)),
            "array" => matches!(value, Value::Array(_)),
            "iterable" => matches!(value, Value::Array(_)) || is_class(value, "Traversable", scope),
            "object" => matches!(value, Value::Object(_)),
            "callable" => match value {
                Value::Object(object) => {
                    object.class() == "Closure"
                        || object
                            .methods()
                            .iter()
                            .any(|m| m.eq_ignore_ascii_case("__invoke"))
                }
                _ => false,
            },
            "void" | "never" => false,
            _ => is_class(value, name, scope),
        },
        Type::Union(_) => false,
    })
}

fn is_class(value: &Value, name: &str, scope: Scope<'_>) -> bool {
    let Value::Object(object) = value else {
        return false;
    };
    let class = match name {
        "self" => scope.declaring_class,
        "static" => scope.called_class,
        "parent" => match scope.parent_class {
            Some(parent) => parent,
            None => return false,
        },
        other => other,
    };
    is_instance(object.as_ref(), class)
}

/// The int a scalar converts to: `None` when it cannot, `Some(Err(_))`
/// when the deprecation handler threw. A string holding a float is left
/// to `float` when `float` is also allowed.
fn to_int(value: &Value, float_allowed: bool) -> Option<Result<i64, Thrown>> {
    match value {
        Value::Bool(b) => Some(Ok(i64::from(*b))),
        Value::Int(i) => Some(Ok(*i)),
        Value::Float(f) => float_to_int(*f, || {
            format!(
                "Implicit conversion from float {} to int loses precision",
                numeric::float_to_string(*f)
            )
        }),
        Value::String(s) => match numeric::numeric_value(s.as_bytes())? {
            Number::Int(i) => Some(Ok(i)),
            Number::Float(_) if float_allowed => None,
            Number::Float(f) => float_to_int(f, || {
                format!(
                    "Implicit conversion from float-string \"{}\" to int loses precision",
                    s.to_string_lossy()
                )
            }),
        },
        _ => None,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "range checked first; PHP truncates a fractional float toward zero"
)]
fn float_to_int(f: f64, message: impl FnOnce() -> String) -> Option<Result<i64, Thrown>> {
    // The range an int can hold: [-2^63, 2^63).
    if !f.is_finite() || f < i64::MIN as f64 || f >= -(i64::MIN as f64) {
        return None;
    }
    if f.fract() != 0.0
        && let Err(thrown) = error_handler::trigger(ErrorLevel::Deprecated, message())
    {
        return Some(Err(thrown));
    }
    Some(Ok(f.trunc() as i64))
}

fn to_float(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Int(i) => Some(int_to_float(*i)),
        Value::Float(f) => Some(*f),
        Value::String(s) => numeric::numeric_value(s.as_bytes()).map(Number::as_f64),
        _ => None,
    }
}

fn to_string(value: &Value) -> Option<PhpString> {
    match value {
        Value::Bool(true) => Some(PhpString::from("1")),
        Value::Bool(false) => Some(PhpString::from("")),
        Value::Int(i) => Some(PhpString::from(i.to_string())),
        Value::Float(f) => Some(PhpString::from(numeric::float_to_string(*f))),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

use crate::runtime::array::PhpArray;
use crate::runtime::format;
use crate::runtime::numeric::{self, Number, Numericity};
use crate::runtime::string::PhpString;

/// A PHP value (the equivalent of a Zend `zval`).
///
/// Cloning is cheap: strings and arrays are reference-counted and copied only
/// when a shared copy is written to, which is how PHP's value semantics work.
#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A 64-bit integer.
    Int(i64),
    /// A double-precision float.
    Float(f64),
    /// A byte string.
    Str(PhpString),
    /// An ordered map.
    Array(PhpArray),
}

impl Value {
    /// A string value holding `bytes`.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self::Str(PhpString::from(bytes))
    }

    /// Whether this is `null`.
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// The type name PHP uses in error messages.
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Str(_) => "string",
            Self::Array(_) => "array",
        }
    }

    /// The type name `gettype()` reports.
    pub const fn gettype(&self) -> &'static str {
        match self {
            Self::Null => "NULL",
            Self::Bool(_) => "boolean",
            Self::Int(_) => "integer",
            Self::Float(_) => "double",
            Self::Str(_) => "string",
            Self::Array(_) => "array",
        }
    }

    /// `(bool)` conversion.
    pub fn to_bool(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Int(i) => *i != 0,
            Self::Float(f) => *f != 0.0,
            Self::Str(s) => !(s.is_empty() || s.as_bytes() == b"0"),
            Self::Array(a) => !a.is_empty(),
        }
    }

    /// `(int)` conversion. Never warns.
    pub fn to_int(&self) -> i64 {
        match self {
            Self::Null => 0,
            Self::Bool(b) => i64::from(*b),
            Self::Int(i) => *i,
            Self::Float(f) => numeric::float_to_int(*f),
            Self::Str(s) => match numeric::classify(s.as_bytes()) {
                Numericity::Numeric(Number::Int(i)) | Numericity::Leading(Number::Int(i)) => i,
                // Strings saturate rather than wrap.
                Numericity::Numeric(Number::Float(f)) | Numericity::Leading(Number::Float(f)) => {
                    numeric::float_to_int_saturating(f)
                }
                Numericity::NonNumeric => 0,
            },
            Self::Array(a) => i64::from(!a.is_empty()),
        }
    }

    /// `(float)` conversion. Never warns.
    pub fn to_float(&self) -> f64 {
        match self {
            Self::Float(f) => *f,
            Self::Str(s) => match numeric::classify(s.as_bytes()) {
                Numericity::Numeric(n) | Numericity::Leading(n) => n.as_f64(),
                Numericity::NonNumeric => 0.0,
            },
            other => numeric::int_to_float(other.to_int()),
        }
    }

    /// `(string)` conversion. Arrays become `"Array"`; use [`crate::runtime::rt::to_str`]
    /// where PHP would also emit the "Array to string conversion" warning.
    pub fn to_php_string(&self) -> PhpString {
        match self {
            Self::Str(s) => s.clone(),
            other => PhpString::from(other.to_string_bytes()),
        }
    }

    pub(crate) fn to_string_bytes(&self) -> Vec<u8> {
        match self {
            Self::Null | Self::Bool(false) => Vec::new(),
            Self::Bool(true) => b"1".to_vec(),
            Self::Int(i) => i.to_string().into_bytes(),
            Self::Float(f) => format::float_to_string(*f).into_bytes(),
            Self::Str(s) => s.as_bytes().to_vec(),
            Self::Array(_) => b"Array".to_vec(),
        }
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}

impl From<i64> for Value {
    fn from(i: i64) -> Self {
        Self::Int(i)
    }
}

impl From<usize> for Value {
    fn from(i: usize) -> Self {
        Self::Int(numeric::len_to_int(i))
    }
}

impl From<f64> for Value {
    fn from(f: f64) -> Self {
        Self::Float(f)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Self::Str(PhpString::from(s))
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Self::Str(PhpString::from(s))
    }
}

impl From<Vec<u8>> for Value {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Str(PhpString::from(bytes))
    }
}

impl From<PhpString> for Value {
    fn from(s: PhpString) -> Self {
        Self::Str(s)
    }
}

impl From<PhpArray> for Value {
    fn from(a: PhpArray) -> Self {
        Self::Array(a)
    }
}

impl From<Number> for Value {
    fn from(n: Number) -> Self {
        match n {
            Number::Int(i) => Self::Int(i),
            Number::Float(f) => Self::Float(f),
        }
    }
}

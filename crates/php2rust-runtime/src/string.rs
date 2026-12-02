#![allow(
    clippy::disallowed_types,
    reason = "PHP strings have value semantics: copies share storage through Rc and copy on write (Google guide: avoid Rc and Arc, unless the alternative is unreasonably complex)"
)]

use std::fmt;
use std::rc::Rc;

/// A PHP string: an immutable-by-default byte string with value semantics.
///
/// PHP strings are bytes, not UTF-8, so this wraps `Vec<u8>`. The `Rc` makes
/// copies cheap; [`PhpString::make_mut`] copies on write, which keeps `.=` in
/// a loop linear instead of quadratic.
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PhpString(Rc<Vec<u8>>);

impl PhpString {
    /// A string holding `bytes`.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Rc::new(bytes))
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The length in bytes, as `strlen()` counts.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the string is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Mutable access to the bytes, cloning them first if they are shared.
    pub fn make_mut(&mut self) -> &mut Vec<u8> {
        Rc::make_mut(&mut self.0)
    }

    /// The bytes as UTF-8, with invalid sequences replaced, for messages.
    pub fn to_string_lossy(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }
}

impl fmt::Debug for PhpString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", String::from_utf8_lossy(&self.0))
    }
}

impl From<Vec<u8>> for PhpString {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
    }
}

impl From<&[u8]> for PhpString {
    fn from(bytes: &[u8]) -> Self {
        Self::new(bytes.to_vec())
    }
}

impl From<&str> for PhpString {
    fn from(s: &str) -> Self {
        Self::new(s.as_bytes().to_vec())
    }
}

impl From<String> for PhpString {
    fn from(s: String) -> Self {
        Self::new(s.into_bytes())
    }
}

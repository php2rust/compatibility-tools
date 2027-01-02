//! When a native lazy ghost object of PHP counts as initialized.
//!
//! This tracks property names, leaving property storage and initialization
//! callbacks to the owning object. Only declared non-static properties are
//! supplied by the caller.

// Sources: the answers of PHP 8.4.27.

use std::collections::HashSet;

/// The properties still marked lazy on one native ghost.
#[derive(Debug, Default)]
pub struct LazyProperties {
    lazy: HashSet<String>,
    active: bool,
}

impl LazyProperties {
    /// Create a ghost with the given properties initially lazy.
    pub fn new(properties: impl IntoIterator<Item = String>) -> Self {
        let lazy: HashSet<_> = properties.into_iter().collect();
        let active = !lazy.is_empty();
        Self { lazy, active }
    }

    /// Whether the object is still an uninitialized lazy ghost.
    pub const fn is_uninitialized(&self) -> bool {
        self.active
    }

    /// Whether a declared property is still lazy.
    pub fn is_lazy(&self, name: &str) -> bool {
        self.active && self.lazy.contains(name)
    }

    /// Skip initialization of, or write a raw value to, a declared property.
    pub fn complete_property(&mut self, name: &str) {
        if self.active && self.lazy.remove(name) && self.lazy.is_empty() {
            self.active = false;
        }
    }

    /// `markLazyObjectAsInitialized()`.
    pub fn mark_initialized(&mut self) {
        self.active = false;
        self.lazy.clear();
    }
}

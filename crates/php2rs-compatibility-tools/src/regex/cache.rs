//! The compiled patterns of the process. PHP compiles a pattern once and
//! keeps the result for the process (4096 patterns at most), so a `preg_*`
//! call with a pattern it has seen costs a lookup. [`Pcre::new`] does the
//! same here: ported code that calls `preg_match()` with a literal pattern
//! on each call compiles that pattern once.
//!
//! Every thread reads the same patterns. `pcre.jit` and
//! `pcre.backtrack_limit` are settings of a thread, so a pattern is kept
//! with the settings it was compiled under and compiled again under others.
//!
//! Upstream: none

use std::collections::HashMap;
use std::sync::{LazyLock, PoisonError, RwLock};

use super::Pcre;

/// How many patterns PHP keeps for a process.
const CAPACITY: usize = 4096;

static PATTERNS: LazyLock<RwLock<Patterns>> =
    LazyLock::new(|| RwLock::new(Patterns::with_capacity(CAPACITY)));

/// Compiled patterns by their text, delimiters and modifiers included.
struct Patterns {
    compiled: HashMap<Box<[u8]>, Pcre>,
    capacity: usize,
}

impl Patterns {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            compiled: HashMap::new(),
            capacity,
        }
    }

    fn get(&self, pattern: &[u8], jit: bool, limit: u64) -> Option<Pcre> {
        self.compiled
            .get(pattern)
            .filter(|compiled| compiled.is_compiled_with(jit, limit))
            .cloned()
    }

    /// Keeps a pattern, in place of the same text compiled under other
    /// settings. A full cache first forgets an eighth of its patterns, so
    /// that a program that builds patterns from data does not pay for a
    /// removal on each call.
    fn insert(&mut self, pattern: &[u8], compiled: Pcre) {
        if self.compiled.len() >= self.capacity && !self.compiled.contains_key(pattern) {
            let mut excess = (self.capacity / 8).max(1);
            self.compiled.retain(|_, _| {
                let keep = excess == 0;
                excess = excess.saturating_sub(1);
                keep
            });
        }
        self.compiled.insert(pattern.into(), compiled);
    }
}

/// The pattern as it was compiled before under the same settings.
#[expect(
    clippy::disallowed_methods,
    reason = "a writer adds or removes whole compiled patterns, so a panic cannot leave one half-written"
)]
pub(super) fn get(pattern: &[u8], jit: bool, limit: u64) -> Option<Pcre> {
    PATTERNS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(pattern, jit, limit)
}

/// Keeps a compiled pattern for the next [`Pcre::new`] of the same text.
#[expect(
    clippy::disallowed_methods,
    reason = "a writer adds or removes whole compiled patterns, so a panic cannot leave one half-written"
)]
pub(super) fn insert(pattern: &[u8], compiled: &Pcre) {
    PATTERNS
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(pattern, compiled.clone());
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::disallowed_types,
        reason = "the tests compare the shared compiled patterns"
    )]

    use std::sync::Arc;
    use std::thread;

    use super::super::{Compiled, DEFAULT_BACKTRACK_LIMIT, Engine, ini_set};
    use super::*;

    impl Pcre {
        /// The shared pattern of the translator.
        fn compiled(&self) -> &Arc<Compiled> {
            match &self.0 {
                Engine::Translated(translated) => &translated.0,
                #[cfg(feature = "regex-pcre2")]
                Engine::Native(_) => panic!("the pattern is not translated"),
            }
        }
    }

    fn compile(pattern: &str) -> Pcre {
        Pcre::compile(pattern.as_bytes(), true, DEFAULT_BACKTRACK_LIMIT).unwrap()
    }

    #[test]
    fn a_pattern_is_compiled_once() {
        let first = Pcre::new(b"/^a pattern that is compiled once$/").unwrap();
        let second = Pcre::new(b"/^a pattern that is compiled once$/").unwrap();
        assert!(Arc::ptr_eq(first.compiled(), second.compiled()));
    }

    #[test]
    fn another_thread_gets_the_same_compiled_pattern() {
        let first = Pcre::new(b"/^a pattern of two threads$/").unwrap();
        let second = thread::spawn(|| Pcre::new(b"/^a pattern of two threads$/").unwrap())
            .join()
            .unwrap();
        assert!(Arc::ptr_eq(first.compiled(), second.compiled()));
    }

    #[test]
    fn a_pattern_is_compiled_again_under_another_jit_setting() {
        let with_jit = Pcre::new(b"/^a pattern under two settings$/").unwrap();
        assert_eq!(ini_set("pcre.jit", "0").as_deref(), Some("1"));
        let without_jit = Pcre::new(b"/^a pattern under two settings$/").unwrap();
        assert_eq!(ini_set("pcre.jit", "1").as_deref(), Some("0"));
        assert!(!Arc::ptr_eq(with_jit.compiled(), without_jit.compiled()));
        assert_eq!(
            (
                with_jit.compiled().exhausts,
                without_jit.compiled().exhausts
            ),
            (None, Some(1))
        );
    }

    #[test]
    fn a_failed_compilation_is_not_kept() {
        assert!(Pcre::new(b"/(unclosed/").is_err());
        assert!(Pcre::new(b"/(unclosed/").is_err());
    }

    #[test]
    fn a_full_cache_forgets_an_eighth_of_its_patterns() {
        let mut patterns = Patterns::with_capacity(16);
        for number in 0..16 {
            patterns.insert(format!("/{number}/").as_bytes(), compile("/x/"));
        }
        assert_eq!(patterns.compiled.len(), 16);
        patterns.insert(b"/16/", compile("/x/"));
        assert_eq!(patterns.compiled.len(), 15);
        assert!(
            patterns
                .get(b"/16/", true, DEFAULT_BACKTRACK_LIMIT)
                .is_some()
        );
    }

    #[test]
    fn a_full_cache_replaces_a_pattern_it_holds() {
        let mut patterns = Patterns::with_capacity(2);
        patterns.insert(b"/a/", compile("/a/"));
        patterns.insert(b"/b/", compile("/b/"));
        patterns.insert(b"/a/", compile("/a/"));
        assert_eq!(patterns.compiled.len(), 2);
    }

    #[test]
    fn other_settings_do_not_get_the_kept_pattern() {
        let mut patterns = Patterns::with_capacity(2);
        patterns.insert(b"/a/", compile("/a/"));
        assert!(
            patterns
                .get(b"/a/", true, DEFAULT_BACKTRACK_LIMIT)
                .is_some()
        );
        assert!(
            patterns
                .get(b"/a/", false, DEFAULT_BACKTRACK_LIMIT)
                .is_none()
        );
        assert!(
            patterns
                .get(b"/a/", true, DEFAULT_BACKTRACK_LIMIT + 1)
                .is_none()
        );
    }
}

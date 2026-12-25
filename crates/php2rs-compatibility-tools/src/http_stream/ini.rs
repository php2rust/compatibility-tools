//! The php.ini settings that the wrapper reads.

use std::cell::RefCell;

/// `user_agent`, `from`, `default_socket_timeout`, `openssl.cafile` and
/// `openssl.capath`, with PHP's defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Ini {
    /// `user_agent`, for a context without the option.
    pub user_agent: Option<Vec<u8>>,
    /// `from`: the header `From`.
    pub from: Option<Vec<u8>>,
    /// `default_socket_timeout` in seconds; negative for no limit.
    pub default_socket_timeout: f64,
    /// `openssl.cafile`, for a context without the option `cafile`.
    pub cafile: Option<Vec<u8>>,
    /// `openssl.capath`, for a context without the option `capath`.
    pub capath: Option<Vec<u8>>,
}

impl Default for Ini {
    fn default() -> Self {
        Self {
            user_agent: None,
            from: None,
            default_socket_timeout: 60.0,
            cafile: None,
            capath: None,
        }
    }
}

thread_local! {
    static INI: RefCell<Ini> = RefCell::new(Ini::default());
}

/// This thread's settings (`ini_get()`).
pub fn ini() -> Ini {
    INI.with_borrow(Clone::clone)
}

/// Sets this thread's settings (`ini_set()`) and gives the earlier ones.
pub fn set_ini(ini: Ini) -> Ini {
    INI.replace(ini)
}

//! `curl_setopt()` and `curl_setopt_array()`.
//!
//! Upstream: none

use std::ffi::{CStr, CString};
use std::mem;

use curl_sys::CURLcode;

use crate::curl::constants::{
    CURLE_OK, CURLINFO_HEADER_OUT, CURLOPT_BINARYTRANSFER, CURLOPT_DEBUGFUNCTION,
    CURLOPT_DNS_USE_GLOBAL_CACHE, CURLOPT_FILE, CURLOPT_FOLLOWLOCATION, CURLOPT_HEADERFUNCTION,
    CURLOPT_INFILE, CURLOPT_INTERFACE, CURLOPT_POSTFIELDS, CURLOPT_POSTREDIR,
    CURLOPT_PREREQFUNCTION, CURLOPT_PRIVATE, CURLOPT_PROGRESSFUNCTION, CURLOPT_PROTOCOLS_STR,
    CURLOPT_READFUNCTION, CURLOPT_REDIR_PROTOCOLS_STR, CURLOPT_RETURNTRANSFER, CURLOPT_SAFE_UPLOAD,
    CURLOPT_SHARE, CURLOPT_SSL_VERIFYHOST, CURLOPT_SSLENGINE_DEFAULT, CURLOPT_STDERR,
    CURLOPT_TRANSFER_ENCODING, CURLOPT_URL, CURLOPT_VERBOSE, CURLOPT_WRITEFUNCTION,
    CURLOPT_WRITEHEADER, CURLOPT_XFERINFOFUNCTION,
};
use crate::curl::easy::{CurlHandle, Debug, EasyCells, File, Output};
use crate::curl::share::CurlShareHandle;
use crate::curl::{callable, frames, int_value, options};
use crate::value::error_handler::{self, ErrorLevel};
use crate::value::stream::{self, Resource};
use crate::value::{Key, PhpArray, PhpString, Thrown, Value, ops};

/// The function that sets an option, for its messages.
#[derive(Clone, Copy)]
enum Caller {
    SetOpt,
    SetOptArray,
    Init,
}

impl Caller {
    fn error(self, class: &str, message: &str) -> Thrown {
        Thrown::new(class, self.message(message), 0)
    }

    fn message(self, message: &str) -> String {
        let function = match self {
            Self::SetOpt => "curl_setopt",
            Self::SetOptArray => "curl_setopt_array",
            Self::Init => "curl_init",
        };
        format!("{function}(): {message}")
    }

    /// The argument with the option's value.
    const fn value(self) -> &'static str {
        match self {
            Self::SetOpt => "Argument #3 ($value)",
            Self::SetOptArray | Self::Init => "Argument #2 ($options)",
        }
    }
}

/// A string option's value for libcurl.
fn c_string(text: &PhpString, caller: Caller) -> Result<CString, Thrown> {
    let message = "cURL option must not contain any null bytes";
    CString::new(text.as_bytes()).map_err(|_| caller.error("ValueError", message))
}

/// `CURLOPT_URL` of `curl_init()`.
pub fn set_url(cells: &EasyCells, url: &PhpString) -> Result<(), Thrown> {
    let url = c_string(url, Caller::Init)?;
    let code = cells.easy.set_string(CURLOPT_URL, Some(&url));
    cells.errno.set(i64::from(code));
    Ok(())
}

/// `curl_setopt($handle, $option, $value)`.
pub fn curl_setopt(handle: &CurlHandle, option: i64, value: &Value) -> Result<bool, Thrown> {
    if !is_option(option) {
        set_unknown(handle);
        let message = "Argument #2 ($option) is not a valid cURL option";
        return Err(Caller::SetOpt.error("ValueError", message));
    }
    set(handle, option, value, Caller::SetOpt)
}

/// `curl_setopt_array($handle, $options)`: stops at the first option that
/// fails.
pub fn curl_setopt_array(handle: &CurlHandle, options: &PhpArray) -> Result<bool, Thrown> {
    let caller = Caller::SetOptArray;
    for (key, value) in options.iter() {
        let Key::Int(option) = key else {
            let message = "Argument #2 ($options) contains an invalid cURL option";
            return Err(caller.error("ValueError", message));
        };
        if !is_option(*option) {
            set_unknown(handle);
            let message = "Argument #2 ($options) must contain only valid cURL options";
            return Err(caller.error("ValueError", message));
        }
        if !set(handle, *option, value, caller)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn is_option(option: i64) -> bool {
    option == CURLINFO_HEADER_OUT || options::name(option).is_some()
}

/// `curl_errno()` after an option that does not exist.
fn set_unknown(handle: &CurlHandle) {
    let code = i64::from(curl_sys::CURLE_UNKNOWN_OPTION);
    handle.with(|cells| cells.errno.set(code));
}

fn set(handle: &CurlHandle, option: i64, value: &Value, caller: Caller) -> Result<bool, Thrown> {
    if option == CURLOPT_SHARE {
        return Ok(set_share(handle, value));
    }
    handle.with(|cells| {
        let code = frames::run(|| set_locked(handle, cells, option, value, caller))??;
        Ok(code.is_none_or(|code| {
            cells.errno.set(code);
            code == CURLE_OK
        }))
    })
}

/// `CURLOPT_SHARE`; PHP ignores anything that is not a share handle.
fn set_share(handle: &CurlHandle, value: &Value) -> bool {
    let share = CurlShareHandle::from_value(value);
    handle.with(|cells| {
        let code = share.map_or(0, |share| {
            let _locked = share.lock();
            cells.easy.set_share(&share)
        });
        cells.errno.set(i64::from(code));
        code == 0
    })
}

/// Sets an option of a locked handle: a `CURLE_*` code. `None`, as an
/// exception, leaves `curl_errno()` as it was.
fn set_locked(
    handle: &CurlHandle,
    cells: &EasyCells,
    option: i64,
    value: &Value,
    caller: Caller,
) -> Result<Option<i64>, Thrown> {
    let easy = &cells.easy;
    let code = match option {
        CURLOPT_SAFE_UPLOAD if !value.is_truthy() => {
            let message = "Disabling safe uploads is no longer supported";
            return Err(caller.error("ValueError", message));
        }
        CURLOPT_SAFE_UPLOAD | CURLOPT_DNS_USE_GLOBAL_CACHE | CURLOPT_BINARYTRANSFER => 0,
        CURLOPT_PRIVATE => {
            drop(cells.private.replace(Some(value.clone())));
            return Ok(None);
        }
        CURLOPT_RETURNTRANSFER => {
            let is_returned = value.is_truthy();
            let body = if is_returned {
                Output::Return
            } else {
                Output::Stdout
            };
            cells.set_body(body, File::Keep);
            0
        }
        CURLINFO_HEADER_OUT => keep_request_header(handle, cells, value)?,
        CURLOPT_FOLLOWLOCATION => easy.set_int(option, i64::from(value.is_truthy())),
        CURLOPT_SSL_VERIFYHOST => {
            let level = int_value(value)?;
            if level == 1 {
                let message = "CURLOPT_SSL_VERIFYHOST no longer accepts the value 1, \
                    value 2 will be used instead";
                error_handler::trigger(ErrorLevel::Notice, caller.message(message))?;
            }
            easy.set_int(option, if level == 1 { 2 } else { level })
        }
        CURLOPT_POSTREDIR => easy.set_int(option, int_value(value)? & 7),
        CURLOPT_SSLENGINE_DEFAULT | CURLOPT_TRANSFER_ENCODING => {
            // PHP gives libcurl the address of the string as the number
            let text = text(cells, value, || easy.set_int(option, 1))?;
            c_string(&text, caller)?;
            easy.set_int(option, 1)
        }
        CURLOPT_POSTFIELDS => set_post_fields(cells, value)?,
        CURLOPT_FILE | CURLOPT_WRITEHEADER | CURLOPT_STDERR | CURLOPT_INFILE => {
            let file = file(option, value, caller)?;
            set_file(handle, cells, option, file);
            0
        }
        _ if options::is_list(option) => easy.set_list(option, &list(option, value, caller)?),
        _ if options::is_nullable(option) && value.is_null() => easy.set_string(option, None),
        CURLOPT_INTERFACE | CURLOPT_PROTOCOLS_STR | CURLOPT_REDIR_PROTOCOLS_STR => {
            let text = c_string(&ops::to_string(value)?, caller)?;
            easy.set_string(option, Some(&text))
        }
        _ if options::is_string(option) => {
            let text = text(cells, value, || easy.set_string(option, Some(c"")))?;
            easy.set_string(option, Some(&c_string(&text, caller)?))
        }
        20_000..30_000 => {
            let function = function(option, value, caller)?;
            let keeps_errno = function.is_none()
                && matches!(
                    option,
                    CURLOPT_WRITEFUNCTION | CURLOPT_HEADERFUNCTION | CURLOPT_READFUNCTION
                );
            set_function(handle, cells, option, function);
            if keeps_errno {
                return Ok(None);
            }
            0
        }
        40_000..50_000 => easy.set_blob(option, ops::to_string(value)?.as_bytes()),
        _ => easy.set_int(option, int_value(value)?),
    };
    Ok(Some(i64::from(code)))
}

/// The text of an option. When its conversion throws, PHP first gives
/// libcurl an empty one with `set_empty`.
fn text(
    cells: &EasyCells,
    value: &Value,
    set_empty: impl FnOnce() -> CURLcode,
) -> Result<PhpString, Thrown> {
    ops::to_string(value).inspect_err(|_| cells.errno.set(i64::from(set_empty())))
}

fn keep_request_header(
    handle: &CurlHandle,
    cells: &EasyCells,
    value: &Value,
) -> Result<CURLcode, Thrown> {
    if matches!(cells.handlers.borrow().debug, Debug::User(_)) {
        let message = "CURLINFO_HEADER_OUT option must not be set when the \
            CURLOPT_DEBUGFUNCTION option is set";
        return Err(Thrown::new("ValueError", message, 0));
    }
    let keeps = value.is_truthy();
    cells.handlers.borrow_mut().keeps_request_header = keeps;
    handle.refresh_debug(cells);
    Ok(cells.easy.set_int(CURLOPT_VERBOSE, i64::from(keeps)))
}

fn set_post_fields(cells: &EasyCells, value: &Value) -> Result<CURLcode, Thrown> {
    match value {
        Value::Array(fields) if fields.is_empty() => Ok(cells.easy.set_post_fields(b"")),
        Value::Array(_) => {
            let message = "php2rs-compatibility-tools does not send CURLOPT_POSTFIELDS arrays \
                (multipart/form-data)";
            Err(Thrown::new("LogicException", message, 0))
        }
        _ => {
            let body = text(cells, value, || cells.easy.set_post_fields(b""))?;
            Ok(cells.easy.set_post_fields(body.as_bytes()))
        }
    }
}

/// The stream of `CURLOPT_FILE` and the options like it; null is none.
fn file(option: i64, value: &Value, caller: Caller) -> Result<Option<Resource>, Thrown> {
    if value.is_null() {
        return Ok(None);
    }
    let Value::Resource(file) = value else {
        let message = "supplied argument is not a valid File-Handle resource";
        return Err(caller.error("TypeError", message));
    };
    if !file.is_open() || file.resource_type() != "stream" {
        let message = "supplied resource is not a valid File-Handle resource";
        return Err(caller.error("TypeError", message));
    }
    if option != CURLOPT_INFILE {
        let data = stream::stream_get_meta_data(file)?;
        let mode = data.get(&Key::from("mode")).and_then(Value::as_string);
        let is_writable = mode.is_some_and(|mode| {
            let mut letters = mode.as_bytes().iter();
            letters.any(|letter| b"wxac+".contains(letter))
        });
        if !is_writable {
            let message = "The provided file handle must be writable";
            return Err(caller.error("ValueError", message));
        }
    }
    Ok(Some(file.clone()))
}

fn set_file(handle: &CurlHandle, cells: &EasyCells, option: i64, file: Option<Resource>) {
    match option {
        CURLOPT_FILE => {
            let body = file.as_ref().map_or(Output::Stdout, |_| Output::File);
            cells.set_body(body, File::Set(file));
        }
        CURLOPT_WRITEHEADER => {
            let headers = file.as_ref().map_or(Output::Ignore, |_| Output::File);
            cells.set_headers(headers, File::Set(file));
        }
        CURLOPT_INFILE => cells.handlers.borrow_mut().input.file = file,
        _ => {
            cells.handlers.borrow_mut().stderr = file;
            handle.refresh_debug(cells);
        }
    }
}

/// The strings of an option like `CURLOPT_HTTPHEADER`. libcurl reads each
/// up to its first null byte.
fn list(option: i64, value: &Value, caller: Caller) -> Result<Vec<CString>, Thrown> {
    let Value::Array(items) = value else {
        let name = options::name(option).unwrap_or_default();
        let message = format!("The {name} option must have an array value");
        return Err(caller.error("TypeError", &message));
    };
    let strings = items.values().map(|item| {
        let mut bytes = ops::to_string(item)?.as_bytes().to_vec();
        bytes.push(0);
        let text = CStr::from_bytes_until_nul(&bytes).unwrap_or_default();
        Ok(text.to_owned())
    });
    strings.collect()
}

/// The callback of an option; null is none.
fn function(option: i64, value: &Value, caller: Caller) -> Result<Option<Value>, Thrown> {
    if value.is_null() {
        return Ok(None);
    }
    callable::check(value).map_err(|reason| {
        let name = options::name(option).unwrap_or_default();
        let argument = caller.value();
        let message = format!("{argument} must be a valid callback for option {name}, {reason}");
        caller.error("TypeError", &message)
    })?;
    Ok(Some(value.clone()))
}

fn set_function(handle: &CurlHandle, cells: &EasyCells, option: i64, function: Option<Value>) {
    match option {
        CURLOPT_WRITEFUNCTION => {
            cells.set_body(function.map_or(Output::Stdout, Output::User), File::Keep);
        }
        CURLOPT_HEADERFUNCTION => {
            cells.set_headers(function.map_or(Output::Ignore, Output::User), File::Keep);
        }
        CURLOPT_READFUNCTION => {
            let mut handlers = cells.handlers.borrow_mut();
            let replaced = mem::replace(&mut handlers.input.callback, function);
            drop(handlers);
            drop(replaced);
        }
        CURLOPT_DEBUGFUNCTION => {
            let debug = function.map_or(Debug::Silent, Debug::User);
            let replaced = mem::replace(&mut cells.handlers.borrow_mut().debug, debug);
            drop(replaced);
            handle.refresh_debug(cells);
        }
        CURLOPT_PROGRESSFUNCTION | CURLOPT_XFERINFOFUNCTION | CURLOPT_PREREQFUNCTION => {
            handle.set_hook(cells, option, function);
        }
        // CURLOPT_FNMATCH_FUNCTION and CURLOPT_SSH_HOSTKEYFUNCTION are for FTP
        // and SSH, which this libcurl does not have: never called
        _ => {}
    }
}

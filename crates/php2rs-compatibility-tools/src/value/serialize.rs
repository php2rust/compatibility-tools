//! `serialize()` and `unserialize()`, written from PHP 8.4.27's recorded
//! behaviour (`tests/data/php.json`, `tests/data/serialize_refs.json`).
//!
//! An object written a second time is PHP's back-reference `r:N;`, N the
//! slot of its first occurrence: each value written takes the next slot.
//! Objects are the same by identity (the `Arc`), enum cases by name.
//!
//! Unserializing is limited to an allow-list, exactly as PHP's
//! `['allowed_classes' => [...]]` option limits it: an object of a class
//! that is not listed becomes `__PHP_Incomplete_Class` (its class name in
//! `__PHP_Incomplete_Class_Name`, then its properties). Enums are not
//! subject to the list: a case resolves if the enum is defined (in the
//! constants registry), else the call fails. Class names compare
//! case-insensitively. Object property names serialize as strings, even
//! numeric ones (`s:1:"0"`). Failure is `None` (PHP's `false`); data after the
//! first complete value is ignored, as PHP ignores it (with a warning).
//! [`Unserializer`] adds PHP's other settings (`allowed_classes` true,
//! `max_depth`, `unserialize_callback_func`, an autoloader), constructors
//! that throw, and PHP's warnings (`tests/data/unserialize_options.json`).
//! A `C:` payload is never unserialized: no class here implements
//! `Serializable`, and PHP makes such an object without its payload.
//!
//! Upstream: none

use std::collections::HashMap;
#[expect(
    clippy::disallowed_types,
    reason = "a constructor is registered once and shared by every copy of the class table"
)]
use std::sync::Arc;
use std::sync::{LazyLock, PoisonError, RwLock};
use std::{fmt, ptr, str};

use crate::value::array::{Key, PhpArray};
use crate::value::constants::Registry;
use crate::value::error_handler::{self, ErrorLevel};
use crate::value::numeric;
use crate::value::numeric::serialize_float;
use crate::value::object::{EnumCase, GenericObject, StdClass};
use crate::value::string::PhpString;
use crate::value::value::{Object, PhpObject, Thrown, Value};

/// Builds an object of an allowed class from its unserialized properties.
#[expect(
    clippy::disallowed_types,
    reason = "a constructor is registered once and shared by every copy of the class table"
)]
pub type Constructor = Arc<dyn Fn(PhpArray) -> Object + Send + Sync>;

/// Builds an object of an allowed class, or throws as PHP does when a
/// typed property refuses a value or `__wakeup()` throws.
#[expect(
    clippy::disallowed_types,
    reason = "a constructor is registered once and shared by every copy of the class table"
)]
pub type TryConstructor = Arc<dyn Fn(PhpArray) -> Result<Object, Thrown> + Send + Sync>;

/// The classes `unserialize()` may create, and the enums it may resolve.
#[derive(Clone, Default)]
pub struct Classes {
    allowed: HashMap<String, (String, Build)>,
}

#[derive(Clone)]
enum Build {
    /// Declared properties with their defaults, which the unserialized
    /// ones override (declared first, then any others in stream order).
    Defaults(PhpArray),
    Constructor(TryConstructor),
}

impl Classes {
    pub fn new() -> Self {
        Self::default()
    }

    /// Allows a class without declared properties (`stdClass` becomes a
    /// `StdClass`).
    pub fn allow(&mut self, class: &str) -> &mut Self {
        self.allow_with_defaults(class, PhpArray::new())
    }

    /// Allows a class whose declared properties have these defaults, as
    /// PHP fills them before applying the unserialized ones.
    pub fn allow_with_defaults(&mut self, class: &str, defaults: PhpArray) -> &mut Self {
        self.allowed.insert(
            class.to_ascii_lowercase(),
            (class.to_owned(), Build::Defaults(defaults)),
        );
        self
    }

    /// Allows a class with its own constructor.
    pub fn allow_with(&mut self, class: &str, constructor: Constructor) -> &mut Self {
        #[expect(
            clippy::disallowed_types,
            reason = "a constructor is registered once and shared by every copy of the class table"
        )]
        let constructor: TryConstructor = Arc::new(move |properties| Ok(constructor(properties)));
        self.allow_with_try(class, constructor)
    }

    /// Allows a class with its own constructor, which can throw.
    pub fn allow_with_try(&mut self, class: &str, constructor: TryConstructor) -> &mut Self {
        self.allowed.insert(
            class.to_ascii_lowercase(),
            (class.to_owned(), Build::Constructor(constructor)),
        );
        self
    }

    fn get(&self, class: &[u8]) -> Option<&(String, Build)> {
        let lower = String::from_utf8_lossy(class).to_ascii_lowercase();
        self.allowed.get(&lower)
    }
}

/// The classes that each crate of the program declares.
static DECLARED: LazyLock<RwLock<Classes>> = LazyLock::new(RwLock::default);

/// Defines a class for the whole program, as a class that PHP's autoloader
/// can find. Only [`Unserializer::allow_all`] uses it: a list of allowed
/// classes stays the limit where there is one.
///
/// A component that stores its objects through an interface of another one
/// (a rate limiter in a cache pool) declares them here, because it cannot
/// add them to the classes of that component.
#[expect(
    clippy::disallowed_methods,
    reason = "each edit adds one whole entry, so a poisoned lock holds a usable table"
)]
pub fn declare_class(class: &str, constructor: TryConstructor) {
    let mut declared = DECLARED.write().unwrap_or_else(PoisonError::into_inner);
    declared.allow_with_try(class, constructor);
}

#[expect(
    clippy::disallowed_methods,
    reason = "each edit adds one whole entry, so a poisoned lock holds a usable table"
)]
fn declared(class: &[u8]) -> Option<(String, Build)> {
    let declared = DECLARED.read().unwrap_or_else(PoisonError::into_inner);
    declared.get(class).cloned()
}

impl fmt::Debug for Classes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set()
            .entries(self.allowed.values().map(|(c, _)| c))
            .finish()
    }
}

fn string(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(format!("s:{}:\"", bytes.len()).as_bytes());
    out.extend_from_slice(bytes);
    out.extend_from_slice(b"\";");
}

fn key(out: &mut Vec<u8>, key: &Key) {
    match key {
        Key::Int(i) => out.extend_from_slice(format!("i:{i};").as_bytes()),
        Key::Str(s) => string(out, s),
    }
}

/// `serialize()`'s state: the output, and the slot number of each object
/// written so far (by its address; an enum case, a singleton in PHP, by
/// its name), for the `r:N;` back-reference PHP writes when the same object
/// comes again. Every value written takes the next slot (from 1),
/// back-references included; array keys and property names do not.
#[derive(Default)]
struct Writer {
    out: Vec<u8>,
    slot: usize,
    objects: HashMap<*const (), usize>,
    cases: HashMap<String, usize>,
    /// Whether objects of the classes that refuse `serialize()` stop it
    /// ([`try_serialize`]).
    check: bool,
    /// What `serialize()` threw: the writing stops there.
    thrown: Option<Thrown>,
}

/// The built-in classes (and their subclasses) whose objects `serialize()`
/// refuses, with `Serialization of '%s' is not allowed`.
pub const NOT_SERIALIZABLE: &[&str] = &[
    "Closure",
    "Generator",
    "Fiber",
    "WeakMap",
    "WeakReference",
    "SensitiveParameterValue",
    "SplFileInfo",
    "ReflectionClass",
    "ReflectionClassConstant",
    "ReflectionAttribute",
    "ReflectionEnumUnitCase",
    "ReflectionExtension",
    "ReflectionFunctionAbstract",
    "ReflectionParameter",
    "ReflectionProperty",
    "ReflectionType",
    "ReflectionZendExtension",
    "SimpleXMLElement",
    "PDO",
    "PDOStatement",
    "SQLite3",
    "SQLite3Stmt",
    "SQLite3Result",
    "CURLFile",
    "CurlHandle",
    "XMLParser",
    "DOMXPath",
    "Dom\\Implementation",
    "Dom\\NamespaceInfo",
    "finfo",
    "PharFileInfo",
];

/// The DOM classes whose objects `serialize()` refuses, unless a subclass
/// implements `__serialize()` (or `Serializable`).
pub const NOT_SERIALIZABLE_UNLESS_METHODS: &[&str] = &["DOMNode", "DOMNameSpaceNode", "Dom\\Node"];

/// What `serialize()` throws for `object` itself (not its properties), if
/// its class refuses it: PHP's own refusal, or what the class's
/// `__serialize()` throws.
pub fn refusal(object: &dyn PhpObject) -> Option<Thrown> {
    let class = object.class();
    let is = |classes: &[&str]| {
        classes
            .iter()
            .any(|c| class.eq_ignore_ascii_case(c) || object.instance_of(c))
    };
    let message = if is(NOT_SERIALIZABLE) {
        format!("Serialization of '{class}' is not allowed")
    } else if is(NOT_SERIALIZABLE_UNLESS_METHODS)
        && object.magic_serialize().is_none()
        && object.serializable().is_none()
    {
        format!(
            "Serialization of '{class}' is not allowed, unless serialization methods are implemented in a subclass"
        )
    } else {
        return object.serialize_exception();
    };
    Some(Thrown::new("Exception", message, 0))
}

impl Writer {
    fn pairs(&mut self, array: &PhpArray, property_names: bool) {
        if self.thrown.is_some() {
            return;
        }
        self.out
            .extend_from_slice(format!("{}:{{", array.len()).as_bytes());
        for (k, v) in array.iter() {
            match k {
                // Property tables are keyed by strings.
                Key::Int(i) if property_names => string(&mut self.out, i.to_string().as_bytes()),
                k => key(&mut self.out, k),
            }
            self.write(v);
        }
        self.out.push(b'}');
    }

    fn write(&mut self, value: &Value) {
        self.slot += 1;
        let out = &mut self.out;
        match value {
            Value::Null => out.extend_from_slice(b"N;"),
            Value::Bool(b) => out.extend_from_slice(if *b { b"b:1;" } else { b"b:0;" }),
            Value::Int(i) => out.extend_from_slice(format!("i:{i};").as_bytes()),
            Value::Float(f) => {
                out.extend_from_slice(format!("d:{};", serialize_float(*f)).as_bytes());
            }
            Value::String(s) => string(out, s),
            // PHP serializes a resource as `i:0;`.
            Value::Resource(_) => out.extend_from_slice(b"i:0;"),
            Value::Array(a) => {
                out.extend_from_slice(b"a:");
                self.pairs(a, false);
            }
            Value::Object(o) => {
                if let Some(case) = o.downcast_ref::<EnumCase>() {
                    let name = format!("{}:{}", case.class(), case.name());
                    if let Some(slot) = self.cases.get(&name) {
                        out.extend_from_slice(format!("r:{slot};").as_bytes());
                    } else {
                        out.extend_from_slice(format!("E:{}:\"{name}\";", name.len()).as_bytes());
                        self.cases.insert(name, self.slot);
                    }
                    return;
                }
                let address = ptr::from_ref::<dyn PhpObject>(&**o).cast::<()>();
                if let Some(slot) = self.objects.get(&address) {
                    out.extend_from_slice(format!("r:{slot};").as_bytes());
                    return;
                }
                if self.check
                    && let Some(thrown) = refusal(&**o)
                {
                    self.thrown = Some(thrown);
                    return;
                }
                self.objects.insert(address, self.slot);
                let class = o.class();
                if let Some(payload) = o.serializable() {
                    out.extend_from_slice(
                        format!("C:{}:\"{class}\":{}:{{", class.len(), payload.len()).as_bytes(),
                    );
                    out.extend_from_slice(payload.as_bytes());
                    out.push(b'}');
                    return;
                }
                if class == INCOMPLETE_CLASS
                    && let Some((name, properties)) = incomplete_parts(o.properties())
                {
                    out.extend_from_slice(format!("O:{}:\"", name.len()).as_bytes());
                    out.extend_from_slice(name.as_bytes());
                    out.extend_from_slice(b"\":");
                    self.pairs(&properties, true);
                    return;
                }
                out.extend_from_slice(format!("O:{}:\"{class}\":", class.len()).as_bytes());
                match o.magic_serialize() {
                    Some(data) => self.pairs(&data, false),
                    None => self.pairs(&o.properties(), true),
                }
            }
        }
    }
}

/// The class of the objects whose class `unserialize()` does not find or
/// does not allow.
const INCOMPLETE_CLASS: &str = "__PHP_Incomplete_Class";

/// The property that keeps such an object's class name.
const INCOMPLETE_CLASS_NAME: &str = "__PHP_Incomplete_Class_Name";

/// The class name an incomplete object was written with, and its own
/// properties; `None` without a name.
fn incomplete_parts(mut properties: PhpArray) -> Option<(PhpString, PhpArray)> {
    match properties.remove(&Key::from(INCOMPLETE_CLASS_NAME)) {
        Some(Value::String(name)) => Some((name, properties)),
        _ => None,
    }
}

/// `serialize($value)`. An object of `__PHP_Incomplete_Class` is written
/// with the class name it was read with.
pub fn serialize(value: &Value) -> PhpString {
    let mut writer = Writer::default();
    writer.write(value);
    PhpString::from(writer.out)
}

/// `serialize($value)`, with the exception PHP throws for an object of a
/// class that refuses it ([`NOT_SERIALIZABLE`],
/// [`NOT_SERIALIZABLE_UNLESS_METHODS`]), wherever it is in the value.
/// [`serialize`] writes such objects as any other.
///
/// # Errors
///
/// The `Exception` `Serialization of '%s' is not allowed`.
pub fn try_serialize(value: &Value) -> Result<PhpString, Thrown> {
    let mut writer = Writer {
        check: true,
        ..Writer::default()
    };
    writer.write(value);
    match writer.thrown {
        Some(thrown) => Err(thrown),
        None => Ok(PhpString::from(writer.out)),
    }
}

/// A class lookup that `unserialize()` makes: the autoloader, or the
/// `unserialize_callback_func`. It can only throw: no Rust hook defines a
/// class while `unserialize()` runs.
pub type ClassHook<'a> = &'a dyn Fn(&str) -> Result<(), Thrown>;

/// `unserialize($data, $options)` with the settings that change it:
/// `allowed_classes` (a list, or `true`), `max_depth`, the
/// `unserialize_callback_func` ini setting and the autoloader.
///
/// The classes of [`Classes`] are the defined classes. With a list (the
/// default), they are also the allowed ones: an object of another class
/// becomes `__PHP_Incomplete_Class` and no hook runs. With
/// [`Unserializer::allow_all`], any class is allowed and `stdClass` is
/// always defined, as are the classes of [`declare_class`]: for a class
/// that is not defined the autoloader runs,
/// then the callback, then the autoloader again, and the object is
/// incomplete (with the warning PHP gives when the callback did not define
/// the class). Enum cases are looked up in the constants registry; the
/// autoloader runs for an enum that is not defined, whatever the list.
///
/// Warnings go to [`crate::value::error_handler`] with PHP's texts; what a
/// handler, a hook or a constructor throws ends the call
/// (`Err`). PHP's `__wakeup()` runs once the whole value is read; a
/// constructor here runs when its object is complete.
#[derive(Clone, Copy)]
pub struct Unserializer<'a> {
    classes: &'a Classes,
    constants: &'a Registry,
    allow_all: bool,
    max_depth: usize,
    callback: Option<(&'a str, ClassHook<'a>)>,
    autoload: Option<ClassHook<'a>>,
}

impl fmt::Debug for Unserializer<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Unserializer")
            .field("classes", self.classes)
            .field("allow_all", &self.allow_all)
            .field("max_depth", &self.max_depth)
            .field("callback", &self.callback.map(|(name, _)| name))
            .field("autoload", &self.autoload.is_some())
            .finish_non_exhaustive()
    }
}

/// PHP's `unserialize_max_depth` default.
pub const DEFAULT_MAX_DEPTH: usize = 4096;

impl<'a> Unserializer<'a> {
    /// `['allowed_classes' => $classes]`, the default depth limit (4096),
    /// no callback and no autoloader.
    pub const fn new(classes: &'a Classes, constants: &'a Registry) -> Self {
        Self {
            classes,
            constants,
            allow_all: false,
            max_depth: DEFAULT_MAX_DEPTH,
            callback: None,
            autoload: None,
        }
    }

    /// `['allowed_classes' => true]`.
    #[must_use]
    pub const fn allow_all(mut self) -> Self {
        self.allow_all = true;
        self
    }

    /// `['max_depth' => $depth]`; 0 is no limit. Objects count, and arrays
    /// that hold at least one element; the outer value is depth 1.
    #[must_use]
    pub const fn max_depth(mut self, depth: usize) -> Self {
        self.max_depth = depth;
        self
    }

    /// `ini_set('unserialize_callback_func', $name)`: `name` is how the
    /// warning names the function.
    #[must_use]
    pub const fn callback(mut self, name: &'a str, callback: ClassHook<'a>) -> Self {
        self.callback = Some((name, callback));
        self
    }

    /// An autoloader (`spl_autoload_register()`).
    #[must_use]
    pub const fn autoload(mut self, autoload: ClassHook<'a>) -> Self {
        self.autoload = Some(autoload);
        self
    }

    /// `unserialize($data, $options)`: `Ok(None)` where PHP returns
    /// `false`, `Err` with what was thrown.
    ///
    /// # Errors
    ///
    /// What a hook, a constructor or an error handler threw.
    pub fn unserialize(&self, data: &[u8]) -> Result<Option<Value>, Thrown> {
        if data.is_empty() {
            return Ok(None);
        }
        let mut reader = Reader {
            data,
            pos: 0,
            options: self,
            slots: Vec::new(),
            stack: Vec::new(),
            depth: 0,
        };
        match reader.run() {
            Ok(value) => {
                if reader.pos < data.len() {
                    warn(&format!(
                        "Extra data starting at offset {} of {} bytes",
                        reader.pos,
                        data.len()
                    ))?;
                }
                Ok(Some(value))
            }
            Err(Failure::Thrown(thrown)) => Err(thrown),
            Err(Failure::At(offset)) => {
                warn(&format!("Error at offset {offset} of {} bytes", data.len()))?;
                Ok(None)
            }
        }
    }
}

/// Why reading stopped: bad data at an offset (PHP's "Error at offset"),
/// or an exception.
enum Failure {
    At(usize),
    Thrown(Thrown),
}

impl From<Thrown> for Failure {
    fn from(thrown: Thrown) -> Self {
        Self::Thrown(thrown)
    }
}

type Step<T> = Result<T, Failure>;

/// An `unserialize()` warning, with PHP's `unserialize(): ` prefix.
fn warn(message: &str) -> Result<(), Thrown> {
    error_handler::warning(format!("unserialize(): {message}"))
}

/// A warning PHP raises without the prefix.
fn warn_bare(message: String) -> Result<(), Thrown> {
    error_handler::warning(message)
}

/// The class of an object being read.
#[derive(Clone)]
enum ClassOf {
    Defined(String, Build),
    StdClass,
    /// `__PHP_Incomplete_Class`, with the name it was written with.
    Incomplete(Vec<u8>),
}

impl ClassOf {
    /// The class of the object, as `get_class()` will give it.
    fn name(&self) -> String {
        match self {
            Self::Defined(canonical, _) => canonical.clone(),
            Self::StdClass => StdClass::CLASS.to_owned(),
            Self::Incomplete(_) => INCOMPLETE_CLASS.to_owned(),
        }
    }
}

/// What an `r:N;` or `R:N;` to an object gives while that object's own
/// properties are still being read (`O:...:{...r:1;}`): PHP gives the
/// object itself, a cycle that a value here cannot hold, as the object is
/// made once its properties are known. This stand-in has the object's
/// class and no properties, so that the class can still be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfinished {
    class: String,
}

impl PhpObject for Unfinished {
    fn class(&self) -> &str {
        &self.class
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }
}

/// An array or object being read.
struct Frame {
    /// Its `r:`/`R:` number, less one.
    slot: usize,
    /// Members still to read.
    remaining: usize,
    members: PhpArray,
    key: Option<Key>,
    /// Whether it counts for the depth limit.
    counted: bool,
    /// `None` for an array.
    class: Option<ClassOf>,
}

/// The reader: iterative, so that the depth of the data never deepens the
/// Rust stack.
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    options: &'a Unserializer<'a>,
    /// Every value parsed so far, by `r:`/`R:` number (from 1).
    slots: Vec<Value>,
    stack: Vec<Frame>,
    depth: usize,
}

/// A class name byte as PHP accepts it in `O:` and `C:`.
const fn class_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'\\' || b >= 0x80
}

impl Reader<'_> {
    fn run(&mut self) -> Step<Value> {
        let mut done = self.value()?;
        loop {
            if let Some(value) = done.take() {
                let Some(frame) = self.stack.last_mut() else {
                    return Ok(value);
                };
                if let Some(key) = frame.key.take() {
                    frame.members.insert(key, value);
                }
                frame.remaining -= 1;
            }
            let Some(frame) = self.stack.last() else {
                return Err(Failure::At(self.pos));
            };
            if frame.remaining == 0 {
                done = Some(self.close()?);
            } else {
                let key = self.key()?;
                if let Some(frame) = self.stack.last_mut() {
                    frame.key = Some(key);
                }
                done = self.value()?;
            }
        }
    }

    fn at(&self, offset: usize) -> Option<u8> {
        self.data.get(offset).copied()
    }

    /// `bytes` at the cursor, or a failure there.
    fn expect(&mut self, bytes: &[u8], fail_at: usize) -> Step<()> {
        if self.data[self.pos..].starts_with(bytes) {
            self.pos += bytes.len();
            Ok(())
        } else {
            Err(Failure::At(fail_at))
        }
    }

    /// Digits (no sign) up to `end`, which is consumed.
    fn length(&mut self, end: u8, fail_at: usize) -> Step<usize> {
        let digits = self.data[self.pos..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits == 0 || self.at(self.pos + digits) != Some(end) {
            return Err(Failure::At(fail_at));
        }
        let text = str::from_utf8(&self.data[self.pos..self.pos + digits])
            .map_err(|_| Failure::At(fail_at))?;
        let n = text.parse().map_err(|_| Failure::At(fail_at))?;
        self.pos += digits + 1;
        Ok(n)
    }

    /// `i:N;` (the tag at the cursor), saturated with PHP's warning.
    fn int(&mut self) -> Step<i64> {
        let start = self.pos;
        self.expect(b"i:", start)?;
        let mut i = self.pos;
        let negative = self.at(i) == Some(b'-');
        if matches!(self.at(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let digits = &self.data[i..];
        let count = digits.iter().take_while(|b| b.is_ascii_digit()).count();
        if count == 0 || self.at(i + count) != Some(b';') {
            return Err(Failure::At(start));
        }
        let mut value: Option<i64> = Some(0);
        for &d in &digits[..count] {
            let d = i64::from(d - b'0');
            value = value.and_then(|v| v.checked_mul(10)).and_then(|v| {
                if negative {
                    v.checked_sub(d)
                } else {
                    v.checked_add(d)
                }
            });
        }
        self.pos = i + count + 1;
        if let Some(v) = value {
            return Ok(v);
        }
        warn("Numerical result out of range")?;
        Ok(if negative { i64::MIN } else { i64::MAX })
    }

    /// `N;`, `b:0;`/`b:1;` or `d:F;` at the cursor.
    fn simple_scalar(&mut self, tag: u8) -> Step<Value> {
        let start = self.pos;
        match tag {
            b'N' => {
                self.expect(b"N;", start)?;
                Ok(Value::Null)
            }
            b'b' => match self.data.get(start..start + 4) {
                Some(b"b:0;") => {
                    self.pos += 4;
                    Ok(Value::Bool(false))
                }
                Some(b"b:1;") => {
                    self.pos += 4;
                    Ok(Value::Bool(true))
                }
                _ => Err(Failure::At(start)),
            },
            _ => {
                self.expect(b"d:", start)?;
                let end = self.data[self.pos..]
                    .iter()
                    .position(|&b| b == b';')
                    .ok_or(Failure::At(start))?;
                let text = &self.data[self.pos..self.pos + end];
                let f = match text {
                    b"INF" => f64::INFINITY,
                    b"-INF" => f64::NEG_INFINITY,
                    b"NAN" => f64::NAN,
                    _ if numeric::is_numeric(text)
                        && !text.first().is_some_and(u8::is_ascii_whitespace)
                        && !text.last().is_some_and(u8::is_ascii_whitespace) =>
                    {
                        numeric::string_to_float(text)
                    }
                    _ => return Err(Failure::At(start)),
                };
                self.pos += end + 1;
                Ok(Value::Float(f))
            }
        }
    }

    /// `X:N:"` at the cursor, then N bytes and the closing quote: the
    /// bytes. Too few bytes left fails two bytes in, as PHP reports it.
    fn quoted(&mut self, tag: u8) -> Step<&[u8]> {
        let start = self.pos;
        self.expect(&[tag, b':'], start)?;
        let len = self.length(b':', start)?;
        self.expect(b"\"", start)?;
        if self.data.len() - self.pos < len {
            return Err(Failure::At(start + 2));
        }
        let from = self.pos;
        self.pos += len;
        self.expect(b"\"", self.pos)?;
        Ok(&self.data[from..from + len])
    }

    /// `s:N:"...";` or `S:N:"...";` at the cursor.
    fn string(&mut self, tag: u8) -> Step<Vec<u8>> {
        let start = self.pos;
        let bytes = if tag == b's' {
            self.quoted(b's')?.to_vec()
        } else {
            self.escaped(start)?
        };
        self.expect(b";", self.pos)?;
        if tag == b'S' {
            error_handler::trigger(
                ErrorLevel::Deprecated,
                "unserialize(): Unserializing the 'S' format is deprecated",
            )?;
        }
        Ok(bytes)
    }

    /// `S:N:"..."`: N bytes, each a byte or `\` and two hex digits.
    fn escaped(&mut self, start: usize) -> Step<Vec<u8>> {
        self.expect(b"S:", start)?;
        let len = self.length(b':', start)?;
        self.expect(b"\"", start)?;
        if self.data.len() - self.pos < len {
            return Err(Failure::At(start + 2));
        }
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let b = self.at(self.pos).ok_or(Failure::At(start))?;
            if b == b'\\' {
                let hex = self
                    .data
                    .get(self.pos + 1..self.pos + 3)
                    .ok_or(Failure::At(start))?;
                let byte = str::from_utf8(hex)
                    .ok()
                    .and_then(|text| u8::from_str_radix(text, 16).ok())
                    .ok_or(Failure::At(start))?;
                out.push(byte);
                self.pos += 3;
            } else {
                out.push(b);
                self.pos += 1;
            }
        }
        self.expect(b"\"", self.pos)?;
        Ok(out)
    }

    /// An array key or property name: an int or a string. Another scalar
    /// fails after it, and `}` is PHP's "Unexpected end".
    fn key(&mut self) -> Step<Key> {
        let start = self.pos;
        match self.at(start) {
            Some(b'}') => {
                warn("Unexpected end of serialized data")?;
                Err(Failure::At(start))
            }
            Some(b'i') => Ok(Key::Int(self.int()?)),
            Some(tag @ (b's' | b'S')) => Ok(Key::from_bytes(&self.string(tag)?)),
            Some(tag @ (b'N' | b'b' | b'd')) => {
                self.simple_scalar(tag)?;
                Err(Failure::At(self.pos))
            }
            _ => Err(Failure::At(start)),
        }
    }

    /// One value from the cursor: `Some` when it is complete, `None` when
    /// an array or object was opened.
    fn value(&mut self) -> Step<Option<Value>> {
        let start = self.pos;
        let slot = self.slots.len();
        self.slots.push(Value::Null);
        let tag = self.at(start).ok_or(Failure::At(start))?;
        let value = match tag {
            b'}' => {
                warn("Unexpected end of serialized data")?;
                return Err(Failure::At(start));
            }
            b'N' | b'b' | b'd' => self.simple_scalar(tag)?,
            b'i' => Value::Int(self.int()?),
            b's' | b'S' => Value::String(PhpString::from(self.string(tag)?)),
            b'a' => {
                self.expect(b"a:", start)?;
                let count = self.length(b':', start)?;
                self.expect(b"{", start)?;
                // PHP refuses, without a warning, more elements than the
                // rest of the data could hold (two bytes each at least).
                if count.saturating_mul(2) > self.data.len() - self.pos {
                    return Err(Failure::At(self.pos));
                }
                self.open(slot, count, count > 0, None)?;
                return Ok(None);
            }
            b'O' => {
                let class = self.class_name(b'O', start)?;
                let count = self.length(b':', self.pos)?;
                self.expect(b"{", self.pos)?;
                // A reference to the object while its properties are read
                // stands for it (see [`Unfinished`]).
                self.slots[slot] = Value::new_object(Unfinished {
                    class: class.name(),
                });
                self.open(slot, count, true, Some(class))?;
                return Ok(None);
            }
            b'C' => self.custom(start)?,
            b'E' => self.enum_case(start)?,
            b'r' | b'R' => {
                self.expect(&[tag, b':'], start)?;
                let digits = self.data[self.pos..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                if digits == 0 || self.at(self.pos + digits) != Some(b';') {
                    return Err(Failure::At(start));
                }
                let n = str::from_utf8(&self.data[self.pos..self.pos + digits])
                    .ok()
                    .and_then(|text| text.parse::<usize>().ok());
                self.pos += digits + 1;
                // A reference (`R:`) takes no number; a back-reference to
                // an object (`r:`) takes one, as it does when written.
                if tag == b'R' {
                    self.slots.pop();
                }
                let target = n
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|i| self.slots.get(i))
                    .cloned()
                    .ok_or(Failure::At(self.pos))?;
                if tag == b'r' && !matches!(target, Value::Object(_)) {
                    return Err(Failure::At(self.pos));
                }
                if tag == b'r' {
                    self.slots[slot] = target.clone();
                }
                return Ok(Some(target));
            }
            _ => return Err(Failure::At(start)),
        };
        self.slots[slot] = value.clone();
        Ok(Some(value))
    }

    /// Opens an array (`class` `None`) or object, checking the depth.
    fn open(
        &mut self,
        slot: usize,
        count: usize,
        counted: bool,
        class: Option<ClassOf>,
    ) -> Step<()> {
        if counted {
            self.depth += 1;
            let max = self.options.max_depth;
            if max > 0 && self.depth > max {
                warn(&format!(
                    "Maximum depth of {max} exceeded. The depth limit can be changed using the max_depth unserialize() option or the unserialize_max_depth ini setting"
                ))?;
                return Err(Failure::At(self.pos));
            }
        }
        self.stack.push(Frame {
            slot,
            remaining: count,
            members: PhpArray::new(),
            key: None,
            counted,
            class,
        });
        Ok(())
    }

    /// The `}` of the innermost array or object, then its value.
    fn close(&mut self) -> Step<Value> {
        self.expect(b"}", self.pos)?;
        let frame = self.stack.pop().ok_or(Failure::At(self.pos))?;
        if frame.counted {
            self.depth -= 1;
        }
        let value = match frame.class {
            None => Value::Array(frame.members),
            Some(class) => build(class, frame.members)?,
        };
        if let Some(slot) = self.slots.get_mut(frame.slot) {
            *slot = value.clone();
        }
        Ok(value)
    }

    /// `O:N:"Class":` or `C:N:"Class":` at the cursor: the class, looked
    /// up.
    fn class_name(&mut self, tag: u8, start: usize) -> Step<ClassOf> {
        let name = self.quoted(tag)?.to_vec();
        self.expect(b":", self.pos)?;
        if name.is_empty() || !name.iter().all(|&b| class_name_byte(b)) {
            return Err(Failure::At(start));
        }
        self.lookup(name)
    }

    fn lookup(&self, name: Vec<u8>) -> Step<ClassOf> {
        let options = self.options;
        if let Some((canonical, build)) = options.classes.get(&name) {
            if canonical.eq_ignore_ascii_case(StdClass::CLASS) {
                return Ok(ClassOf::StdClass);
            }
            return Ok(ClassOf::Defined(canonical.clone(), build.clone()));
        }
        if !options.allow_all {
            return Ok(ClassOf::Incomplete(name));
        }
        if name.eq_ignore_ascii_case(StdClass::CLASS.as_bytes()) {
            return Ok(ClassOf::StdClass);
        }
        if let Some((canonical, build)) = declared(&name) {
            return Ok(ClassOf::Defined(canonical, build));
        }
        let text = String::from_utf8_lossy(&name);
        if let Some(autoload) = options.autoload {
            autoload(&text)?;
        }
        if let Some((function, callback)) = options.callback {
            callback(&text)?;
            if let Some(autoload) = options.autoload {
                autoload(&text)?;
            }
            warn(&format!(
                "Function {function}() hasn't defined the class it was called for"
            ))?;
        }
        Ok(ClassOf::Incomplete(name))
    }

    /// `C:N:"Class":L:{payload}`: no class here unserializes a payload, so
    /// the object is made without it, with PHP's warning.
    fn custom(&mut self, start: usize) -> Step<Value> {
        let class = self.class_name(b'C', start)?;
        let len = self.length(b':', self.pos)?;
        self.expect(b"{", self.pos)?;
        let present = self.data.len() - self.pos;
        if present <= len {
            warn_bare(format!(
                "Insufficient data for unserializing - {len} required, {present} present"
            ))?;
            return Err(Failure::At(self.pos));
        }
        self.pos += len;
        self.expect(b"}", self.pos)?;
        warn_bare(format!("Class {} has no unserializer", class.name()))?;
        Ok(build(class, PhpArray::new())?)
    }

    /// `E:N:"Enum:Case";`.
    fn enum_case(&mut self, start: usize) -> Step<Value> {
        let name = self.quoted(b'E')?.to_vec();
        self.expect(b";", self.pos)?;
        let text = String::from_utf8_lossy(&name);
        let Some((class, case)) = text.split_once(':') else {
            warn(&format!("Invalid enum name '{text}' (missing colon)"))?;
            return Err(Failure::At(start));
        };
        let constants = self.options.constants;
        if !constants.enum_exists(class) {
            if self.options.classes.get(class.as_bytes()).is_some() {
                warn(&format!("Class '{class}' is not an enum"))?;
            } else {
                if let Some(autoload) = self.options.autoload {
                    autoload(class)?;
                }
                warn(&format!("Class '{class}' not found"))?;
            }
            return Err(Failure::At(start));
        }
        match constants.constant(&format!("{class}::{case}")) {
            Some(Value::Object(o)) if o.downcast_ref::<EnumCase>().is_some() => {
                Ok(Value::Object(o.clone()))
            }
            _ => {
                warn(&format!("Undefined constant {class}::{case}"))?;
                Err(Failure::At(self.pos))
            }
        }
    }
}

/// The object of `class` with these properties.
fn build(class: ClassOf, properties: PhpArray) -> Result<Value, Thrown> {
    Ok(match class {
        ClassOf::Defined(_, Build::Constructor(constructor)) => {
            Value::Object(constructor(properties)?)
        }
        ClassOf::StdClass => StdClass::object(properties),
        ClassOf::Defined(canonical, Build::Defaults(defaults)) => {
            let mut object = defaults;
            for (k, v) in properties.iter() {
                object.insert(k.clone(), v.clone());
            }
            Value::new_object(GenericObject::new(canonical, object))
        }
        ClassOf::Incomplete(name) => {
            let mut incomplete = PhpArray::new();
            incomplete.insert(INCOMPLETE_CLASS_NAME, Value::String(PhpString::from(name)));
            for (k, v) in properties.iter() {
                incomplete.insert(k.clone(), v.clone());
            }
            Value::new_object(GenericObject::new(INCOMPLETE_CLASS, incomplete))
        }
    })
}

/// `unserialize($data, ['allowed_classes' => $classes])`; `None` where
/// PHP returns `false`, and where an error handler threw on one of its
/// warnings ([`Unserializer`] gives what was thrown). Allowed enums are
/// looked up in `constants`.
pub fn unserialize(data: &[u8], classes: &Classes, constants: &Registry) -> Option<Value> {
    Unserializer::new(classes, constants)
        .unserialize(data)
        .ok()
        .flatten()
}

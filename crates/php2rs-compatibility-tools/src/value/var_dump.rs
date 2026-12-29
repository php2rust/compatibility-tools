//! `var_dump()`, as text (what PHP prints, without output buffering).
//!
//! Written from PHP 8.4.27's observed output (`tests/data/var_dump.json`,
//! `oracle/recorders/php_value_var_dump.php`, `scripts/record.sh
//! value-var-dump`). No PHP source code is used.
//!
//! An object shows its number ([`spl_object_id()`]) and
//! [`PhpObject::debug_info()`]. Two things PHP shows are not here, because a
//! [`Value`] does not have them: `uninitialized(int)` for a typed property
//! without a value, and the `&` before a reference. A closure is refused
//! ([`Unsupported`]): PHP shows the file and the line that made it.
//!
//! Upstream: none

use std::{error, fmt};

use crate::value::array::{Key, PhpArray};
use crate::value::numeric::var_dump_float;
use crate::value::object::EnumCase;
use crate::value::object_id::spl_object_id;
use crate::value::value::{Object, PhpObject, Value};

/// A value `var_dump()` cannot print here: an object, with its class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported {
    /// The object's class.
    pub class: String,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "var_dump() of an object of class {} is not supported",
            self.class
        )
    }
}

impl error::Error for Unsupported {}

/// `var_dump(...$values)`: each value in turn.
pub fn var_dump(values: &[Value]) -> Result<Vec<u8>, Unsupported> {
    let mut dumper = Dumper::default();
    for value in values {
        dumper.value(value, 0)?;
    }
    Ok(dumper.out)
}

#[derive(Default)]
struct Dumper {
    out: Vec<u8>,
    /// The numbers of the objects that are being printed.
    open: Vec<i64>,
}

impl Dumper {
    fn indent(&mut self, depth: usize) {
        self.out.resize(self.out.len() + depth, b' ');
    }

    fn text(&mut self, text: impl AsRef<[u8]>) {
        self.out.extend_from_slice(text.as_ref());
    }

    fn value(&mut self, value: &Value, depth: usize) -> Result<(), Unsupported> {
        self.indent(depth);
        match value {
            Value::Null => self.text("NULL\n"),
            Value::Bool(b) => self.text(format!("bool({b})\n")),
            Value::Int(i) => self.text(format!("int({i})\n")),
            Value::Float(f) => self.text(format!("float({})\n", var_dump_float(*f))),
            Value::String(s) => {
                self.text(format!("string({}) \"", s.len()));
                self.text(s.as_bytes());
                self.text("\"\n");
            }
            Value::Array(array) => {
                self.text(format!("array({}) {{\n", array.len()));
                for (key, item) in array.iter() {
                    self.indent(depth + 2);
                    self.key(key);
                    self.value(item, depth + 2)?;
                }
                self.indent(depth);
                self.text("}\n");
            }
            Value::Resource(r) => {
                let kind = r.resource_type();
                self.text(format!("resource({}) of type ({kind})\n", r.id()));
            }
            Value::Object(object) => self.object(object, depth)?,
        }
        Ok(())
    }

    fn key(&mut self, key: &Key) {
        match key {
            Key::Int(i) => self.text(format!("[{i}]=>\n")),
            Key::Str(s) => {
                self.text("[\"");
                self.text(s.as_bytes());
                self.text("\"]=>\n");
            }
        }
    }

    /// The name of a property: one that is not public is written
    /// `"\0Class\0name"` (private) or `"\0*\0name"` (protected) in an array.
    fn property_name(&mut self, name: &[u8]) {
        let hidden = name.strip_prefix(b"\0").and_then(|rest| {
            let end = rest.iter().position(|&c| c == 0)?;
            Some((&rest[..end], &rest[end + 1..]))
        });
        self.text("[\"");
        match hidden {
            None => {
                self.text(name);
                self.text("\"");
            }
            Some((b"*", name)) => {
                self.text(name);
                self.text("\":protected");
            }
            Some((class, name)) => {
                self.text(name);
                self.text("\":\"");
                self.text(class);
                self.text("\":private");
            }
        }
        self.text("]=>\n");
    }

    fn object(&mut self, object: &Object, depth: usize) -> Result<(), Unsupported> {
        let class = object.class();
        if let Some(case) = object.downcast_ref::<EnumCase>() {
            self.text(format!("enum({class}::{})\n", case.name()));
            return Ok(());
        }
        let number = spl_object_id(object);
        if self.open.contains(&number) {
            self.text("*RECURSION*\n");
            return Ok(());
        }
        let Some(shown) = Shown::of(&**object) else {
            return Err(Unsupported {
                class: class.to_owned(),
            });
        };
        self.open.push(number);
        let (Shown::Properties(array) | Shown::DebugInfo(array)) = &shown;
        self.text(format!("object({class})#{number} ({}) {{\n", array.len()));
        for (key, item) in array.iter() {
            self.indent(depth + 2);
            match (key, &shown) {
                (Key::Str(name), _) => self.property_name(name.as_bytes()),
                // The name of a property is always text.
                (Key::Int(i), Shown::Properties(_)) => {
                    self.property_name(i.to_string().as_bytes());
                }
                (Key::Int(_), Shown::DebugInfo(_)) => self.key(key),
            }
            self.value(item, depth + 2)?;
        }
        self.indent(depth);
        self.text("}\n");
        self.open.pop();
        Ok(())
    }
}

/// What `var_dump()` shows of an object.
enum Shown {
    Properties(PhpArray),
    DebugInfo(PhpArray),
}

impl Shown {
    /// `None` for an object that shows something that is not known here.
    fn of(object: &dyn PhpObject) -> Option<Self> {
        if let Some(info) = object.debug_info() {
            return Some(Self::DebugInfo(info));
        }
        let is_known = !matches!(object.class(), "Closure" | "Generator");
        is_known.then(|| Self::Properties(object.properties()))
    }
}

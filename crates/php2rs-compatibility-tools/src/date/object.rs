//! The date classes as [`crate::value`] objects (`Value::Object`):
//! `DateTimeImmutable`, a mutable `DateTime` handle and `DateTimeZone`.
//! Each has its class, `instanceof` (`DateTimeInterface`), the properties
//! `var_dump()` and `(array)` show, and PHP's comparison by instant (`==`,
//! `<`, `<=>` between any two dates, whatever their class or zone).
//!
//! Methods through [`PhpObject::call_method`] are those of
//! `date::methods::METHODS`. `DateTime` changes in place and gives an object
//! with the same date, so a later change is a change of both; only `===` can
//! see that it is not the same object. `DateTimeZone` has `getName()` and
//! `getLocation()`.
//!
//! Upstream: none

use std::cmp::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use crate::date::methods::{self, Answer, METHODS};
use crate::date::{DateError, DateTimeImmutable, DateTimeZone};
use crate::value::deep_clone::{DeepCloner, NotInstantiable};
use crate::value::value::{Object, new_object};
use crate::value::{PhpArray, PhpObject, Thrown, Value, datetime};

/// A [`DateError`] as the exception PHP throws.
pub fn thrown(error: &DateError) -> Thrown {
    Thrown::new(error.class(), error.message().as_bytes().to_vec(), 0)
}

/// The date a value holds, for a `DateTimeImmutable` or `DateTime` object
/// (or an object of a class that extends one). The date objects of
/// [`crate::value::datetime`], which Doctrine DBAL reads from a database,
/// are dates of the same PHP classes.
pub fn date_of(value: &Value) -> Option<DateTimeImmutable> {
    match value {
        Value::Object(o) => date_of_object(&**o),
        _ => None,
    }
}

pub(crate) fn date_of_object(object: &dyn PhpObject) -> Option<DateTimeImmutable> {
    object
        .downcast_ref::<DateTimeImmutable>()
        .cloned()
        .or_else(|| object.downcast_ref::<DateTime>().map(DateTime::get))
        .or_else(|| {
            object
                .downcast_ref::<datetime::DateTimeImmutable>()
                .map(DateTimeImmutable::from)
        })
        .or_else(|| {
            object
                .downcast_ref::<datetime::DateTime>()
                .map(|date| DateTimeImmutable::from(&date.get()))
        })
        .or_else(|| object.internal_parent().and_then(date_of_object))
}

/// The zone a value holds, for a `DateTimeZone` object.
pub fn zone_of(value: &Value) -> Option<DateTimeZone> {
    match value {
        Value::Object(o) => o.downcast_ref::<DateTimeZone>().cloned(),
        _ => None,
    }
}

/// What `var_dump()` and `(array)` show for a date: `date`,
/// `timezone_type`, `timezone`.
fn date_properties(date: &DateTimeImmutable) -> PhpArray {
    let mut properties = PhpArray::new();
    properties.insert("date", date.format("Y-m-d H:i:s.u").into());
    let zone = date.get_timezone();
    properties.insert("timezone_type", i64::from(zone.timezone_type()).into());
    properties.insert("timezone", zone.get_name().into());
    properties
}

impl PhpObject for DateTimeImmutable {
    /// A copy, as `DeepCloner` copies the date classes.
    fn deep_clone(&self, _: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(self.clone()))
    }

    fn class(&self) -> &'static str {
        "DateTimeImmutable"
    }

    fn properties(&self) -> PhpArray {
        date_properties(self)
    }

    fn instance_of(&self, class: &str) -> bool {
        ["DateTimeImmutable", "DateTimeInterface"]
            .iter()
            .any(|c| c.eq_ignore_ascii_case(class.trim_start_matches('\\')))
    }

    fn methods(&self) -> Vec<String> {
        METHODS.map(str::to_owned).to_vec()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let answer = methods::call(self.class(), self, name, arguments)?;
        Some(answer.map(|answer| match answer {
            Answer::Value(value) => value,
            Answer::Changed(date) => Value::new_object(date),
        }))
    }

    fn compare_to(&self, other: &dyn PhpObject) -> Option<Ordering> {
        let other = date_of_object(other)?;
        self.partial_cmp(&other)
    }
}

/// A mutable `DateTime`: one object whose instant and zone
/// [`DateTime::set_timezone`] and [`DateTime::modify`] change in place
/// (PHP's `clone` is [`DateTime::deep_clone`]). A Rust clone is another
/// handle of the same date.
#[derive(Debug, Clone)]
#[expect(
    clippy::disallowed_types,
    reason = "a method that changes the date gives an object with the same date"
)]
pub struct DateTime(Arc<Mutex<DateTimeImmutable>>);

impl DateTime {
    #[expect(clippy::disallowed_types, reason = "see the type")]
    pub fn new(date: DateTimeImmutable) -> Self {
        Self(Arc::new(Mutex::new(date)))
    }

    /// A new `DateTime` object holding `date`.
    pub fn object(date: DateTimeImmutable) -> Value {
        Value::new_object(Self::new(date))
    }

    /// The current instant and zone.
    #[expect(
        clippy::disallowed_methods,
        reason = "the lock only guards a Copy value that is replaced whole, so a panic cannot leave it half-written"
    )]
    pub fn get(&self) -> DateTimeImmutable {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the lock only guards a Copy value that is replaced whole, so a panic cannot leave it half-written"
    )]
    fn replace(&self, date: DateTimeImmutable) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = date;
    }

    /// `$date->setTimezone($zone)`, in place.
    pub fn set_timezone(&self, zone: &DateTimeZone) {
        self.replace(self.get().set_timezone(zone));
    }

    /// `$date->modify($modifier)`, in place. On an error the date is
    /// unchanged.
    pub fn modify(&self, modifier: &str) -> Result<(), DateError> {
        let date = self.get().modify(modifier)?;
        self.replace(date);
        Ok(())
    }

    /// `clone $date`: a new object with the same instant and zone.
    #[must_use]
    pub fn deep_clone(&self) -> Self {
        Self::new(self.get())
    }
}

impl PhpObject for DateTime {
    /// A copy, as `DeepCloner` copies the date classes.
    fn deep_clone(&self, _: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(Self::deep_clone(self)))
    }

    fn class(&self) -> &'static str {
        "DateTime"
    }

    fn properties(&self) -> PhpArray {
        date_properties(&self.get())
    }

    fn instance_of(&self, class: &str) -> bool {
        ["DateTime", "DateTimeInterface"]
            .iter()
            .any(|c| c.eq_ignore_ascii_case(class.trim_start_matches('\\')))
    }

    fn methods(&self) -> Vec<String> {
        METHODS.map(str::to_owned).to_vec()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let answer = methods::call(self.class(), &self.get(), name, arguments)?;
        Some(answer.map(|answer| match answer {
            Answer::Value(value) => value,
            Answer::Changed(date) => {
                self.replace(date);
                Value::new_object(self.clone())
            }
        }))
    }

    fn compare_to(&self, other: &dyn PhpObject) -> Option<Ordering> {
        let other = date_of_object(other)?;
        self.get().partial_cmp(&other)
    }
}

impl PhpObject for DateTimeZone {
    /// A copy, as `DeepCloner` copies the date classes.
    fn deep_clone(&self, _: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(self.clone()))
    }

    fn class(&self) -> &'static str {
        "DateTimeZone"
    }

    fn properties(&self) -> PhpArray {
        let mut properties = PhpArray::new();
        properties.insert("timezone_type", i64::from(self.timezone_type()).into());
        properties.insert("timezone", self.get_name().into());
        properties
    }

    fn methods(&self) -> Vec<String> {
        vec!["getName".to_owned(), "getLocation".to_owned()]
    }

    fn call_method(&self, name: &str, _arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        if name.eq_ignore_ascii_case("getLocation") {
            return Some(self.get_location().map_err(|e| thrown(&e)).map(|location| {
                location.map_or(Value::Bool(false), |l| {
                    let mut array = PhpArray::new();
                    array.insert("country_code", l.country_code.into());
                    array.insert("latitude", Value::Float(l.latitude));
                    array.insert("longitude", Value::Float(l.longitude));
                    array.insert("comments", l.comments.into());
                    Value::Array(array)
                })
            }));
        }
        name.eq_ignore_ascii_case("getName")
            .then(|| Ok(self.get_name().into()))
    }
}

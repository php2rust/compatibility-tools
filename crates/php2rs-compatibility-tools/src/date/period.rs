//! `DatePeriod`: `new DatePeriod($start, $interval, $end or $recurrences,
//! $options)`, its properties, getters and `foreach` over its dates.
//!
//! The rules:
//!
//! - Each date after the first applies the interval to the one before it
//!   ([`DateTimeImmutable::period_step_iso`],
//!   [`DateTimeImmutable::period_step`]); the dates have the class of the
//!   start date (so has `getEndDate()`), and the keys count from 0 even when the start date is
//!   left out.
//! - With an end date, the dates run while they are before it (or equal
//!   to it, with `INCLUDE_END_DATE`). With a number of recurrences `N`,
//!   there are `N` dates after the start date, plus the start date
//!   (unless `EXCLUDE_START_DATE`) and one more with `INCLUDE_END_DATE`.
//! - The `recurrences` property is that number of dates: `N` (0 with an
//!   end date), plus 1 for the start date and 1 for `INCLUDE_END_DATE`;
//!   `getRecurrences()` is `N`, or `null` with an end date.
//! - A number of recurrences below 1 is
//!   `\DateMalformedPeriodStringException`.
//!
//! An interval that does not move the date (`PT0S`, or one that goes
//! back in time) never reaches the end date: `foreach` does not end, as
//! in PHP.

// Sources: the PHP manual and the answers of PHP 8.4.27
// (`oracle/recorders/php_date_period.php`, `tests/date/data/period.json`).

use crate::date::object::{DateTime, date_of, thrown};
use crate::date::{DateDiff, DateError, DateTimeImmutable, RelativeInterval};
use crate::value::date_interval::DateInterval;
use crate::value::deep_clone::{DeepCloner, NotInstantiable};
use crate::value::iteration::PhpIterator;
use crate::value::value::{Object, new_object};
use crate::value::{PhpArray, PhpObject, Thrown, Value};

/// The interval of a period: an ISO 8601 duration (`new DateInterval()`)
/// or a text (`DateInterval::createFromDateString()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeriodInterval {
    /// From `new DateInterval()`, such as `P1D`.
    Iso(DateInterval),
    /// From `DateInterval::createFromDateString()`, such as `first monday of
    /// next month`.
    Relative(RelativeInterval),
}

impl PeriodInterval {
    /// The interval of a `DateInterval` object.
    pub fn of(value: &Value) -> Option<Self> {
        let Value::Object(object) = value else {
            return None;
        };
        object
            .downcast_ref::<DateInterval>()
            .map(|i| Self::Iso(*i))
            .or_else(|| {
                object
                    .downcast_ref::<DateDiff>()
                    .map(|d| Self::Iso(d.interval))
            })
            .or_else(|| {
                object
                    .downcast_ref::<RelativeInterval>()
                    .map(|i| Self::Relative(i.clone()))
            })
    }

    /// The `DateInterval` object.
    pub fn to_value(&self) -> Value {
        match self {
            Self::Iso(i) => Value::new_object(*i),
            Self::Relative(i) => Value::new_object(i.clone()),
        }
    }

    fn step(&self, date: &DateTimeImmutable) -> Result<DateTimeImmutable, DateError> {
        match self {
            Self::Iso(i) => date.period_step_iso(i),
            Self::Relative(i) => date.period_step(i),
        }
    }
}

/// The third argument of the constructor.
#[derive(Debug, Clone)]
pub enum PeriodEnd {
    /// A `DateTimeInterface` object.
    Date(Value),
    /// The number of recurrences.
    Recurrences(i64),
}

/// A date and whether its class is the mutable `DateTime`.
#[derive(Debug, Clone, PartialEq)]
struct Date {
    date: DateTimeImmutable,
    mutable: bool,
}

impl Date {
    fn of(value: &Value) -> Option<Self> {
        let date = date_of(value)?;
        let mutable = value
            .as_object()
            .is_some_and(|o| o.class() == "DateTime" || o.instance_of("DateTime"));
        Some(Self { date, mutable })
    }

    /// A new object of the same class holding `date`.
    fn object(&self, date: DateTimeImmutable) -> Value {
        if self.mutable {
            DateTime::object(date)
        } else {
            Value::new_object(date)
        }
    }

    fn to_value(&self) -> Value {
        self.object(self.date.clone())
    }
}

/// A `DatePeriod` object.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "PHP's include_start_date and include_end_date properties"
)]
pub struct DatePeriod {
    start: Date,
    interval: PeriodInterval,
    end: Option<Date>,
    recurrences: Option<i64>,
    include_start_date: bool,
    include_end_date: bool,
    /// The `days` of an interval that `diff()` made, which PHP keeps.
    interval_days: Option<i64>,
}

const RECURRENCES_LIMIT: i64 = 2_147_483_640;

impl DatePeriod {
    pub const CLASS: &'static str = "DatePeriod";
    /// The option that leaves the start date out of the period.
    pub const EXCLUDE_START_DATE: i64 = 1;
    /// The option that puts the end date into the period.
    pub const INCLUDE_END_DATE: i64 = 2;

    /// `new DatePeriod($start, $interval, $end, $options)`; `None` when
    /// `start` (or an end `Date`) is not a `DateTimeInterface` object.
    pub fn new(
        start: &Value,
        interval: PeriodInterval,
        end: &PeriodEnd,
        options: i64,
    ) -> Option<Result<Self, DateError>> {
        let start = Date::of(start)?;
        let (end, recurrences) = match end {
            PeriodEnd::Date(end) => (Some(Date::of(end)?), None),
            PeriodEnd::Recurrences(n) => {
                if !(1..RECURRENCES_LIMIT).contains(n) {
                    return Some(Err(DateError::MalformedPeriodString(format!(
                        "DatePeriod::__construct(): Recurrence count must be greater or equal to 1 and lower than {RECURRENCES_LIMIT}"
                    ))));
                }
                (None, Some(*n))
            }
        };
        Some(Ok(Self {
            start,
            interval,
            end,
            recurrences,
            include_start_date: options & Self::EXCLUDE_START_DATE == 0,
            include_end_date: options & Self::INCLUDE_END_DATE != 0,
            interval_days: None,
        }))
    }

    /// `new DatePeriod($start, $interval, $end, $options)` with the
    /// `DateInterval` object: `None` when `start` (or an end `Date`) is not
    /// a `DateTimeInterface` object or `interval` not a `DateInterval`. The
    /// period keeps the `days` of an interval that `diff()` made.
    pub fn from_values(
        start: &Value,
        interval: &Value,
        end: &PeriodEnd,
        options: i64,
    ) -> Option<Result<Self, DateError>> {
        let days = match interval {
            Value::Object(o) => o.downcast_ref::<DateDiff>().map(|d| d.days),
            _ => None,
        };
        let period = Self::new(start, PeriodInterval::of(interval)?, end, options)?;
        Some(period.map(|period| Self {
            interval_days: days,
            ..period
        }))
    }

    /// `getStartDate()`: an object of the start date's class.
    pub fn get_start_date(&self) -> Value {
        self.start.to_value()
    }

    /// `getEndDate()`: an object of the start date's class; `None`
    /// (PHP's `null`) for a number of recurrences.
    pub fn get_end_date(&self) -> Option<Value> {
        self.end
            .as_ref()
            .map(|end| self.start.object(end.date.clone()))
    }

    /// `getDateInterval()`.
    pub fn get_date_interval(&self) -> Value {
        match (&self.interval, self.interval_days) {
            (PeriodInterval::Iso(interval), Some(days)) => Value::new_object(DateDiff {
                interval: *interval,
                days,
            }),
            _ => self.interval.to_value(),
        }
    }

    /// The interval.
    pub const fn interval(&self) -> &PeriodInterval {
        &self.interval
    }

    /// `getRecurrences()`: `None` (PHP's `null`) with an end date.
    pub const fn get_recurrences(&self) -> Option<i64> {
        self.recurrences
    }

    /// The `recurrences` property.
    pub fn recurrences(&self) -> i64 {
        self.recurrences.unwrap_or(0)
            + i64::from(self.include_start_date)
            + i64::from(self.include_end_date)
    }

    /// The `include_start_date` property.
    pub const fn include_start_date(&self) -> bool {
        self.include_start_date
    }

    /// The `include_end_date` property.
    pub const fn include_end_date(&self) -> bool {
        self.include_end_date
    }

    /// The dates `foreach` gives, in order (keys count from 0); an error
    /// when a step leaves the supported range.
    pub const fn dates(&self) -> Dates<'_> {
        Dates {
            period: self,
            current: None,
            index: 0,
            done: false,
        }
    }

    fn property_value(&self, name: &[u8]) -> Option<Value> {
        Some(match name {
            b"start" => self.get_start_date(),
            b"current" => Value::Null,
            b"end" => self.get_end_date().unwrap_or(Value::Null),
            b"interval" => self.get_date_interval(),
            b"recurrences" => Value::Int(self.recurrences()),
            b"include_start_date" => Value::Bool(self.include_start_date),
            b"include_end_date" => Value::Bool(self.include_end_date),
            _ => return None,
        })
    }
}

/// The dates of a [`DatePeriod`], as `foreach` gives them.
#[derive(Debug)]
pub struct Dates<'a> {
    period: &'a DatePeriod,
    current: Option<DateTimeImmutable>,
    index: i64,
    done: bool,
}

impl Iterator for Dates<'_> {
    type Item = Result<(i64, DateTimeImmutable), DateError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let period = self.period;
        let next = match &self.current {
            Some(current) => period.interval.step(current),
            None if period.include_start_date => Ok(period.start.date.clone()),
            None => period.interval.step(&period.start.date),
        };
        let date = match next {
            Ok(date) => date,
            Err(error) => {
                self.done = true;
                return Some(Err(error));
            }
        };
        let valid = match &period.end {
            Some(end) if period.include_end_date => date <= end.date,
            Some(end) => date < end.date,
            None => self.index < period.recurrences(),
        };
        if !valid {
            self.done = true;
            return None;
        }
        self.current = Some(date.clone());
        let index = self.index;
        self.index += 1;
        Some(Ok((index, date)))
    }
}

/// `foreach ($period as $key => $date)`, one step at a time.
#[derive(Debug)]
struct PeriodIterator {
    period: DatePeriod,
    current: Option<(i64, DateTimeImmutable)>,
    /// The date the next step starts from, and the next key.
    state: Option<(DateTimeImmutable, i64)>,
}

impl PeriodIterator {
    fn load(
        &mut self,
        item: Option<Result<(i64, DateTimeImmutable), DateError>>,
    ) -> Result<(), Thrown> {
        match item {
            Some(Ok((key, date))) => {
                self.state = Some((date.clone(), key + 1));
                self.current = Some((key, date));
                Ok(())
            }
            Some(Err(error)) => {
                self.current = None;
                Err(thrown(&error))
            }
            None => {
                self.current = None;
                Ok(())
            }
        }
    }
}

impl PhpIterator for PeriodIterator {
    fn rewind(&mut self) -> Result<(), Thrown> {
        let first = self.period.dates().next();
        self.load(first)
    }

    fn valid(&mut self) -> Result<bool, Thrown> {
        Ok(self.current.is_some())
    }

    fn current(&mut self) -> Result<Value, Thrown> {
        Ok(self.current.as_ref().map_or(Value::Null, |(_, date)| {
            self.period.start.object(date.clone())
        }))
    }

    fn key(&mut self) -> Result<Value, Thrown> {
        Ok(self
            .current
            .as_ref()
            .map_or(Value::Null, |(key, _)| Value::Int(*key)))
    }

    fn next(&mut self) -> Result<(), Thrown> {
        let Some((date, index)) = self.state.take() else {
            self.current = None;
            return Ok(());
        };
        let mut dates = Dates {
            period: &self.period,
            current: Some(date),
            index,
            done: false,
        };
        let item = dates.next();
        self.load(item)
    }
}

const METHODS: [&str; 4] = [
    "getStartDate",
    "getEndDate",
    "getDateInterval",
    "getRecurrences",
];

impl PhpObject for DatePeriod {
    fn deep_clone(&self, _: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(self.clone()))
    }

    fn class(&self) -> &str {
        Self::CLASS
    }

    fn properties(&self) -> PhpArray {
        let mut properties = PhpArray::new();
        for name in [
            "start",
            "current",
            "end",
            "interval",
            "recurrences",
            "include_start_date",
            "include_end_date",
        ] {
            if let Some(value) = self.property_value(name.as_bytes()) {
                properties.insert(name, value);
            }
        }
        properties
    }

    fn property(&self, name: &[u8]) -> Option<Value> {
        self.property_value(name).filter(|v| !v.is_null())
    }

    fn instance_of(&self, class: &str) -> bool {
        ["IteratorAggregate", "Traversable"]
            .iter()
            .any(|c| c.eq_ignore_ascii_case(class.trim_start_matches('\\')))
    }

    fn methods(&self) -> Vec<String> {
        METHODS
            .iter()
            .chain(&["getIterator"])
            .map(|m| (*m).to_owned())
            .collect()
    }

    fn call_method(&self, name: &str, _arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        Some(Ok(match name.to_ascii_lowercase().as_str() {
            "getstartdate" => self.get_start_date(),
            "getenddate" => self.get_end_date().unwrap_or(Value::Null),
            "getdateinterval" => self.get_date_interval(),
            "getrecurrences" => self.recurrences.map_or(Value::Null, Value::Int),
            _ => return None,
        }))
    }

    fn iterator(&self) -> Option<Result<Box<dyn PhpIterator>, Thrown>> {
        Some(Ok(Box::new(PeriodIterator {
            period: self.clone(),
            current: None,
            state: None,
        })))
    }
}

impl PhpObject for RelativeInterval {
    fn deep_clone(&self, _: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(self.clone()))
    }

    fn class(&self) -> &str {
        DateInterval::CLASS
    }

    /// What `var_dump()` and `(array)` show: `from_string` and
    /// `date_string`.
    fn properties(&self) -> PhpArray {
        let mut properties = PhpArray::new();
        properties.insert("from_string", Value::Bool(true));
        properties.insert("date_string", Value::from(self.date_string()));
        properties
    }

    /// `y`... `f`, `invert` and `days` read as for any interval.
    fn property(&self, name: &[u8]) -> Option<Value> {
        let fields = self.fields();
        Some(match name {
            b"y" => Value::Int(fields.y),
            b"m" => Value::Int(fields.m),
            b"d" => Value::Int(fields.d),
            b"h" => Value::Int(fields.h),
            b"i" => Value::Int(fields.i),
            b"s" => Value::Int(fields.s),
            #[expect(clippy::cast_precision_loss, reason = "microseconds below 10^6")]
            b"f" => Value::Float(fields.f as f64 / 1_000_000.0),
            b"invert" => Value::Int(0),
            b"from_string" => Value::Bool(true),
            b"date_string" => Value::from(self.date_string()),
            _ => return None,
        })
    }
}

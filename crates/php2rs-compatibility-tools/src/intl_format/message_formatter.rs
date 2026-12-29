//! `MessageFormatter`: `new MessageFormatter($locale, $pattern)`,
//! `format($values)`, `getPattern()`, `getErrorCode()` and
//! `getErrorMessage()`, as PHP 8.4 does them on ICU 78.
//!
//! PHP first gives each argument of the pattern a type (no type: string;
//! `number`: float, `integer` style: 32-bit int; `date` and `time`: a
//! date; `choice`, `plural` and `selectordinal`: float; `select`:
//! string), converts each value of the array to it (a key the pattern
//! does not name keeps the value's own type), and then formats with
//! ICU's `MessageFormat`. Sub-formats are this crate's `NumberFormatter`
//! and `IntlDateFormatter`; plural forms come from ICU4X's plural rules
//! (CLDR 48, as ICU 78).
//!
//! Not written (`MessageError::Unsupported`): number and date skeletons
//! (`::`), `spellout`, `ordinal` and `duration`, the number patterns
//! `NumberFormatter` does not read, and `MessageFormatter::parse()`.
//!
//! Upstream: none (PHP's ext/intl)

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::error;
use std::fmt::{self, Display, Formatter, Write as _};

use icu_plurals::PluralCategory;

use crate::intl_format::message_pattern::{ArgType, MessagePattern, Part, PartType, Status};
use crate::intl_format::number_pattern::{self, PatternError};
use crate::intl_format::plural_rules::PluralRules;
use crate::intl_format::{Error, IntlDateFormatter, Number, NumberFormatter};
use crate::value::datetime::{DateTime, DateTimeImmutable};
use crate::value::numeric::{self, float_cast, int_cast};
use crate::value::{Key, PhpArray, Value};
use crate::{intl, value};

/// Why `new MessageFormatter()` or `format()` failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageError {
    /// The constructor's `IntlException`: `intl_get_error_code()` and
    /// its message, which is also `intl_get_error_message()`.
    Intl { code: i32, message: String },
    /// PHP's `Error`, from `format()` (an object without `__toString()`
    /// for a string argument).
    Error(String),
    /// Something this port does not do (see the module documentation).
    Unsupported(String),
}

impl Display for MessageError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Intl { message, .. } | Self::Error(message) => f.write_str(message),
            Self::Unsupported(what) => write!(f, "Not supported by this port: {what}"),
        }
    }
}

impl error::Error for MessageError {}

impl From<Error> for MessageError {
    fn from(error: Error) -> Self {
        match error {
            Error::Unsupported(what) => Self::Unsupported(what),
            other => Self::Unsupported(other.to_string()),
        }
    }
}

/// An ICU `Formattable`: what an argument is when ICU formats it.
#[derive(Debug, Clone, PartialEq)]
enum Fmt {
    Double(f64),
    Long(i32),
    Int64(i64),
    Str(String),
    /// Milliseconds since the epoch.
    Date(f64),
}

impl Fmt {
    #[expect(clippy::cast_precision_loss, reason = "ICU's getDouble()")]
    fn double(&self) -> Option<f64> {
        match self {
            Self::Double(d) => Some(*d),
            Self::Long(l) => Some(f64::from(*l)),
            Self::Int64(i) => Some(*i as f64),
            Self::Str(_) | Self::Date(_) => None,
        }
    }

    fn number(&self) -> Option<Number> {
        match self {
            Self::Double(d) => Some(Number::Float(*d)),
            Self::Long(l) => Some(Number::Int(i64::from(*l))),
            Self::Int64(i) => Some(Number::Int(*i)),
            Self::Str(_) | Self::Date(_) => None,
        }
    }
}

/// The type PHP converts a value to (`Formattable::Type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhpType {
    Str,
    Double,
    Long,
    Date,
}

/// An argument's name: a number or a name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ArgKey {
    Number(i32),
    Name(String),
}

/// A sub-format of a simple argument.
#[derive(Debug)]
enum SubFormat {
    Number(Box<NumberFormatter>),
    Date(Box<IntlDateFormatter>),
}

/// `MessageFormatter`.
#[derive(Debug)]
pub struct MessageFormatter {
    locale: String,
    pattern: String,
    msg: MessagePattern,
    formats: HashMap<usize, SubFormat>,
    /// PHP's argument types, or `None` when one argument has two
    /// (`format()` then fails).
    php_types: Option<HashMap<ArgKey, PhpType>>,
    decimal: OnceCell<Result<NumberFormatter, Error>>,
    cardinal: OnceCell<Result<PluralRules, String>>,
    ordinal: OnceCell<Result<PluralRules, String>>,
    error: RefCell<(i32, String)>,
}

/// What the last `format()` failed with: ICU's status and PHP's message.
struct Failure {
    status: Status,
    message: String,
}

/// What the constructor throws when ICU does not make the formatter. The
/// parse error of a number pattern has no offset.
fn creation_failure(status: Status) -> MessageError {
    MessageError::Intl {
        code: status.code,
        message: if status == Status::PATTERN_SYNTAX {
            format!(
                "pattern syntax error (parse error at offset 0): {}",
                status.name
            )
        } else {
            format!(
                "msgfmt_create: message formatter creation failed: {}",
                status.name
            )
        },
    }
}

/// The state of a plural argument while its sub-message is formatted
/// (ICU's `PluralSelectorContext`).
struct PluralContext<'a> {
    start: usize,
    name: &'a [u16],
    number: Fmt,
    offset: f64,
    number_arg: Option<usize>,
    number_string: String,
    for_replace_number: bool,
    /// The formatter `select()` chose: a simple argument's, or `None` for
    /// the default decimal one.
    formatter: Option<usize>,
}

const ZERO_ERROR: &str = "U_ZERO_ERROR";

impl MessageFormatter {
    /// `new MessageFormatter($locale, $pattern)`: `None` or `""` is
    /// `Locale::getDefault()`.
    ///
    /// # Errors
    ///
    /// `MessageError::Intl` where PHP throws `IntlException`;
    /// `MessageError::Unsupported` for a sub-format this port does not
    /// write.
    pub fn new(locale: Option<&str>, pattern: &str) -> Result<Self, MessageError> {
        let locale = match locale {
            Some(l) if !l.is_empty() => l.to_owned(),
            _ => intl::Locale::get_default(),
        };
        let failed = creation_failure;
        if pattern.is_empty() {
            return Err(failed(Status::ILLEGAL_ARGUMENT));
        }
        let msg = MessagePattern::parse(pattern).map_err(|e| {
            if e.status == Status::PATTERN_SYNTAX {
                let mut text = format!("parse error at offset {}", e.offset);
                if !e.pre_context.is_empty() {
                    let _ = write!(text, ", after \"{}\"", e.pre_context);
                }
                if !e.post_context.is_empty() {
                    let _ = write!(text, ", before or at \"{}\"", e.post_context);
                }
                MessageError::Intl {
                    code: e.status.code,
                    message: format!("pattern syntax error ({text}): {}", e.status.name),
                }
            } else {
                failed(e.status)
            }
        })?;
        let mut formatter = Self {
            locale,
            pattern: pattern.to_owned(),
            msg,
            formats: HashMap::new(),
            php_types: None,
            decimal: OnceCell::new(),
            cardinal: OnceCell::new(),
            ordinal: OnceCell::new(),
            error: RefCell::new((0, ZERO_ERROR.to_owned())),
        };
        formatter.cache_formats(failed)?;
        formatter.php_types = formatter.argument_types();
        Ok(formatter)
    }

    /// ICU's `cacheExplicitFormats()`: the simple arguments' formats, and
    /// a numbered argument with two types is `U_ARGUMENT_TYPE_MISMATCH`
    /// (`umsg_open()`).
    fn cache_formats(&mut self, failed: fn(Status) -> MessageError) -> Result<(), MessageError> {
        let mut types: HashMap<i32, PhpType> = HashMap::new();
        let mut conflict = false;
        let parts = self.msg.parts.clone();
        for (i, part) in parts.iter().enumerate() {
            if part.ty != PartType::ArgStart {
                continue;
            }
            let ty = match part.arg_type {
                ArgType::None | ArgType::Select => PhpType::Str,
                ArgType::Choice | ArgType::Plural | ArgType::SelectOrdinal => PhpType::Double,
                ArgType::Simple => {
                    let kind = self.msg.substring(&parts[i + 2]);
                    let style = parts
                        .get(i + 3)
                        .filter(|p| p.ty == PartType::ArgStyle)
                        .map_or_else(String::new, |p| self.msg.substring(p));
                    let (format, ty) = self
                        .create_format(&kind, &style)
                        .ok_or_else(|| failed(Status::ILLEGAL_ARGUMENT))??;
                    self.formats.insert(i, format);
                    ty
                }
            };
            if parts[i + 1].ty == PartType::ArgNumber
                && let Some(old) = types.insert(parts[i + 1].value, ty)
                && old != ty
            {
                conflict = true;
            }
        }
        if conflict {
            return Err(failed(Status::ARGUMENT_TYPE_MISMATCH));
        }
        Ok(())
    }

    /// ICU's `createAppropriateFormat()`: `None` for an unknown type.
    fn create_format(
        &self,
        kind: &str,
        style: &str,
    ) -> Option<Result<(SubFormat, PhpType), MessageError>> {
        let keyword = trim(style).to_lowercase();
        let locale = Some(self.locale.as_str());
        let number = |style: i32| NumberFormatter::new(locale, style).map_err(MessageError::from);
        Some((|| match trim(kind).to_lowercase().as_str() {
            "number" => {
                let (formatter, ty) = match keyword.as_str() {
                    "" => (number(NumberFormatter::DECIMAL)?, PhpType::Double),
                    "currency" => (number(NumberFormatter::CURRENCY)?, PhpType::Double),
                    "percent" => (number(NumberFormatter::PERCENT)?, PhpType::Double),
                    "integer" => {
                        let mut formatter = number(NumberFormatter::DECIMAL)?;
                        formatter
                            .set_attribute(NumberFormatter::MAX_FRACTION_DIGITS, Number::Int(0))?;
                        (formatter, PhpType::Long)
                    }
                    _ if trim(style).starts_with("::") => {
                        return Err(MessageError::Unsupported("number skeletons".to_owned()));
                    }
                    _ => {
                        let pattern = number_pattern::parse(style).map_err(|e| match e {
                            PatternError::Icu(status) => creation_failure(status),
                            PatternError::Unsupported(what) => MessageError::Unsupported(what),
                        })?;
                        (
                            NumberFormatter::with_pattern(locale, pattern)?,
                            PhpType::Double,
                        )
                    }
                };
                Ok((SubFormat::Number(Box::new(formatter)), ty))
            }
            kind @ ("date" | "time") => {
                let style_id = match keyword.as_str() {
                    "" | "medium" => Some(IntlDateFormatter::MEDIUM),
                    "short" => Some(IntlDateFormatter::SHORT),
                    "long" => Some(IntlDateFormatter::LONG),
                    "full" => Some(IntlDateFormatter::FULL),
                    _ => None,
                };
                let formatter = match style_id {
                    Some(s) if kind == "date" => {
                        IntlDateFormatter::new(locale, s, IntlDateFormatter::NONE, None, None, None)
                    }
                    Some(s) => {
                        IntlDateFormatter::new(locale, IntlDateFormatter::NONE, s, None, None, None)
                    }
                    None if trim(style).starts_with("::") => {
                        return Err(MessageError::Unsupported("date skeletons".to_owned()));
                    }
                    None => IntlDateFormatter::new(
                        locale,
                        IntlDateFormatter::MEDIUM,
                        IntlDateFormatter::NONE,
                        None,
                        None,
                        Some(style),
                    ),
                }?;
                Ok((SubFormat::Date(Box::new(formatter)), PhpType::Date))
            }
            "spellout" | "ordinal" | "duration" => Err(MessageError::Unsupported(
                "the spellout, ordinal and duration types".to_owned(),
            )),
            _ => Err(MessageError::Intl {
                code: 0,
                message: String::new(),
            }),
        })())
        .and_then(|r| match r {
            Err(MessageError::Intl { code: 0, .. }) => None,
            other => Some(other),
        })
    }

    /// PHP's argument types (`umsg_get_arg_types()`).
    fn argument_types(&self) -> Option<HashMap<ArgKey, PhpType>> {
        let parts = &self.msg.parts;
        let mut types = HashMap::new();
        for (i, part) in parts.iter().enumerate() {
            if part.ty != PartType::ArgStart {
                continue;
            }
            let name = &parts[i + 1];
            let key = if name.ty == PartType::ArgNumber {
                ArgKey::Number(name.value)
            } else {
                ArgKey::Name(self.msg.substring(name))
            };
            let ty = match part.arg_type {
                ArgType::None | ArgType::Select => Some(PhpType::Str),
                ArgType::Choice | ArgType::Plural | ArgType::SelectOrdinal => Some(PhpType::Double),
                ArgType::Simple => {
                    let kind = self.msg.substring(&parts[i + 2]).to_lowercase();
                    let style = parts
                        .get(i + 3)
                        .filter(|p| p.ty == PartType::ArgStyle)
                        .map(|p| trim(&self.msg.substring(p)).to_lowercase());
                    match kind.as_str() {
                        "number" if style.as_deref() == Some("integer") => Some(PhpType::Long),
                        "number" | "spellout" | "ordinal" | "duration" => Some(PhpType::Double),
                        "date" | "time" => Some(PhpType::Date),
                        _ => None,
                    }
                }
            };
            let Some(ty) = ty else { continue };
            if let Some(old) = types.insert(key, ty)
                && old != ty
            {
                return None;
            }
        }
        Some(types)
    }

    /// `getPattern()`.
    pub fn get_pattern(&self) -> &str {
        &self.pattern
    }

    /// The locale the formatter was made with.
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// `getErrorCode()`.
    pub fn get_error_code(&self) -> i32 {
        self.error.borrow().0
    }

    /// `getErrorMessage()`.
    pub fn get_error_message(&self) -> String {
        self.error.borrow().1.clone()
    }

    /// `format($values)`: `Ok(None)` is PHP's `false` (see
    /// `get_error_code()` and `get_error_message()`).
    ///
    /// # Errors
    ///
    /// `MessageError::Error` where PHP throws `Error`;
    /// `MessageError::Unsupported` for what this port does not format.
    pub fn format(&self, values: &PhpArray) -> Result<Option<String>, MessageError> {
        *self.error.borrow_mut() = (0, ZERO_ERROR.to_owned());
        let failure = match self.convert(values)? {
            Ok(args) => {
                let mut out = Vec::new();
                match self.format_message(0, None, &args, &mut out)? {
                    Ok(()) => return Ok(Some(String::from_utf16_lossy(&out))),
                    Err(status) => Failure {
                        status,
                        message: "Call to ICU MessageFormat::format() has failed".to_owned(),
                    },
                }
            }
            Err(failure) => failure,
        };
        *self.error.borrow_mut() = (
            failure.status.code,
            format!("{}: {}", failure.message, failure.status.name),
        );
        Ok(None)
    }

    /// PHP's conversion of the values to `Formattable`s, by name.
    #[expect(clippy::type_complexity, reason = "PHP's failure inside the port's")]
    fn convert(
        &self,
        values: &PhpArray,
    ) -> Result<Result<Vec<(Vec<u16>, Fmt)>, Failure>, MessageError> {
        let Some(types) = &self.php_types else {
            return Ok(Err(Failure {
                status: Status::ARGUMENT_TYPE_MISMATCH,
                message: "Inconsistent types declared for an argument".to_owned(),
            }));
        };
        let illegal = |message: String| {
            Ok(Err(Failure {
                status: Status::ILLEGAL_ARGUMENT,
                message,
            }))
        };
        let mut args = Vec::with_capacity(values.len());
        for (key, value) in values.iter() {
            let (name, ty) = match key {
                Key::Int(i) => {
                    let Ok(n) = i32::try_from(*i) else {
                        return illegal("Found negative or too large array key".to_owned());
                    };
                    if n < 0 {
                        return illegal("Found negative or too large array key".to_owned());
                    }
                    (n.to_string(), types.get(&ArgKey::Number(n)))
                }
                Key::Str(s) => {
                    let name = s.to_string_lossy().into_owned();
                    let ty = types.get(&ArgKey::Name(name.clone()));
                    (name, ty)
                }
            };
            let fmt = match ty {
                Some(PhpType::Str) => Fmt::Str(php_string(value)?),
                Some(PhpType::Double) => Fmt::Double(float_cast(value)),
                Some(PhpType::Long) => match value {
                    Value::Float(f) if *f > f64::from(i32::MAX) || *f < f64::from(i32::MIN) => {
                        return illegal(
                            "Found PHP float with absolute value too large for 32 bit integer argument"
                                .to_owned(),
                        );
                    }
                    // C's (int32_t) of NaN on x86.
                    Value::Float(f) if f.is_nan() => Fmt::Long(i32::MIN),
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "checked to be in range above"
                    )]
                    Value::Float(f) => Fmt::Long(*f as i32),
                    Value::Int(i) => match i32::try_from(*i) {
                        Ok(l) => Fmt::Long(l),
                        Err(_) => {
                            return illegal(
                                "Found PHP integer with absolute value too large for 32 bit integer argument"
                                    .to_owned(),
                            );
                        }
                    },
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "C's (int32_t) of a zend_long"
                    )]
                    other => Fmt::Long(int_cast(other) as i32),
                },
                Some(PhpType::Date) => match millis(value) {
                    Some(ms) => Fmt::Date(ms),
                    None => {
                        return illegal(format!(
                            "The argument for key '{name}' cannot be used as a date or time"
                        ));
                    }
                },
                None => match value {
                    Value::Float(f) => Fmt::Double(*f),
                    Value::Int(i) => Fmt::Int64(*i),
                    Value::Null | Value::Bool(false) => Fmt::Int64(0),
                    Value::Bool(true) => Fmt::Int64(1),
                    Value::String(_) | Value::Object(_) => Fmt::Str(php_string(value)?),
                    Value::Array(_) | Value::Resource(_) => {
                        return illegal(format!(
                            "No strategy to convert the value given for the argument with key '{name}' is available"
                        ));
                    }
                },
            };
            args.push((name.encode_utf16().collect(), fmt));
        }
        Ok(Ok(args))
    }

    fn decimal(&self) -> Result<&NumberFormatter, MessageError> {
        self.decimal
            .get_or_init(|| NumberFormatter::new(Some(&self.locale), NumberFormatter::DECIMAL))
            .as_ref()
            .map_err(|e| MessageError::from(e.clone()))
    }

    fn rules(&self, ordinal: bool) -> Result<&PluralRules, MessageError> {
        let cell = if ordinal {
            &self.ordinal
        } else {
            &self.cardinal
        };
        cell.get_or_init(|| PluralRules::new(&self.locale, ordinal))
            .as_ref()
            .map_err(|e| MessageError::Unsupported(e.clone()))
    }

    /// Formats a number or date with a sub-format; ICU fails on a type
    /// the format does not take.
    fn sub_format(format: &SubFormat, arg: &Fmt) -> Result<Result<String, Status>, MessageError> {
        match format {
            SubFormat::Number(formatter) => number_text(formatter, arg),
            SubFormat::Date(formatter) => {
                let ms = match arg {
                    Fmt::Date(d) | Fmt::Double(d) => *d,
                    Fmt::Long(l) => f64::from(*l),
                    _ => return Ok(Err(Status::ILLEGAL_ARGUMENT)),
                };
                Ok(Ok(formatter.format_timestamp(ms / 1000.0)?))
            }
        }
    }

    /// ICU's `MessageFormat::format()` of the message starting at part
    /// `start`.
    fn format_message(
        &self,
        start: usize,
        plural: Option<&PluralContext<'_>>,
        args: &[(Vec<u16>, Fmt)],
        out: &mut Vec<u16>,
    ) -> Result<Result<(), Status>, MessageError> {
        let msg = &self.msg.msg;
        let parts = &self.msg.parts;
        let mut prev = parts[start].limit();
        let mut i = start + 1;
        loop {
            let part = parts[i];
            out.extend_from_slice(&msg[prev..part.index]);
            if part.ty == PartType::MsgLimit {
                return Ok(Ok(()));
            }
            prev = part.limit();
            if part.ty == PartType::ReplaceNumber {
                if let Some(context) = plural {
                    if context.for_replace_number {
                        out.extend(context.number_string.encode_utf16());
                    } else {
                        match number_text(self.decimal()?, &context.number)? {
                            Ok(text) => out.extend(text.encode_utf16()),
                            Err(status) => return Ok(Err(status)),
                        }
                    }
                }
                i += 1;
                continue;
            }
            if part.ty != PartType::ArgStart {
                i += 1;
                continue;
            }
            let arg_limit = part.limit_index;
            let name = &msg[parts[i + 1].index..parts[i + 1].limit()];
            let style = i + 2;
            let arg = args
                .iter()
                .find(|(n, _)| n.as_slice() == name)
                .map(|(_, a)| a);
            let result = match arg {
                None => {
                    out.push(u16::from(b'{'));
                    out.extend_from_slice(name);
                    out.push(u16::from(b'}'));
                    Ok(())
                }
                Some(arg) => self.format_arg(i, &part, style, name, arg, plural, args, out)?,
            };
            if let Err(status) = result {
                return Ok(Err(status));
            }
            prev = parts[arg_limit].limit();
            i = arg_limit + 1;
        }
    }

    #[expect(clippy::too_many_arguments, reason = "ICU's format loop state")]
    fn format_arg(
        &self,
        i: usize,
        part: &Part,
        style: usize,
        name: &[u16],
        arg: &Fmt,
        plural: Option<&PluralContext<'_>>,
        args: &[(Vec<u16>, Fmt)],
        out: &mut Vec<u16>,
    ) -> Result<Result<(), Status>, MessageError> {
        let text =
            |out: &mut Vec<u16>, r: Result<String, Status>| r.map(|t| out.extend(t.encode_utf16()));
        if let Some(context) = plural.filter(|c| c.number_arg == Some(i)) {
            if context.offset == 0.0 {
                out.extend(context.number_string.encode_utf16());
                return Ok(Ok(()));
            }
            let r = match context.formatter.and_then(|f| self.formats.get(&f)) {
                Some(format) => Self::sub_format(format, arg)?,
                None => number_text(self.decimal()?, arg)?,
            };
            return Ok(text(out, r));
        }
        if let Some(format) = self.formats.get(&i) {
            let r = Self::sub_format(format, arg)?;
            return Ok(text(out, r));
        }
        match part.arg_type {
            ArgType::None | ArgType::Simple => match arg {
                Fmt::Str(s) => {
                    out.extend(s.encode_utf16());
                    Ok(Ok(()))
                }
                Fmt::Date(_) => Err(MessageError::Unsupported(
                    "a date in an argument without a type".to_owned(),
                )),
                number => {
                    let r = number_text(self.decimal()?, number)?;
                    Ok(text(out, r))
                }
            },
            ArgType::Choice => {
                let Some(number) = arg.double() else {
                    return Ok(Err(Status::ILLEGAL_ARGUMENT));
                };
                let sub = self.choice_sub_message(style, number);
                self.format_message(sub, None, args, out)
            }
            ArgType::Plural | ArgType::SelectOrdinal => {
                let Some(number) = arg.double() else {
                    return Ok(Err(Status::ILLEGAL_ARGUMENT));
                };
                let offset = self.msg.plural_offset(style);
                let mut context = PluralContext {
                    start: style,
                    name,
                    number: if offset == 0.0 {
                        arg.clone()
                    } else {
                        Fmt::Double(number - offset)
                    },
                    offset,
                    number_arg: None,
                    number_string: String::new(),
                    for_replace_number: false,
                    formatter: None,
                };
                let ordinal = part.arg_type == ArgType::SelectOrdinal;
                let sub = match self.plural_sub_message(style, ordinal, &mut context, number)? {
                    Ok(sub) => sub,
                    Err(status) => return Ok(Err(status)),
                };
                self.format_message(sub, Some(&context), args, out)
            }
            ArgType::Select => {
                let Fmt::Str(keyword) = arg else {
                    return Ok(Err(Status::ILLEGAL_ARGUMENT));
                };
                let sub = self.select_sub_message(style, keyword);
                self.format_message(sub, None, args, out)
            }
        }
    }

    /// ICU's `ChoiceFormat::findSubMessage()`.
    #[expect(
        clippy::neg_cmp_op_on_partial_ord,
        reason = "ICU's comparisons, which catch NaN"
    )]
    fn choice_sub_message(&self, mut index: usize, number: f64) -> usize {
        let parts = &self.msg.parts;
        index += 2;
        loop {
            let start = index;
            index = self.msg.limit_index_index(index);
            index += 1;
            if index >= parts.len() {
                return start;
            }
            let part = parts[index];
            index += 1;
            if part.ty == PartType::ArgLimit {
                return start;
            }
            let boundary = part.numeric_value();
            let selector = self.msg.msg[parts[index].index];
            index += 1;
            let below = if selector == u16::from(b'<') {
                !(number > boundary)
            } else {
                !(number >= boundary)
            };
            if below {
                return start;
            }
        }
    }

    /// ICU's `SelectFormat::findSubMessage()`.
    fn select_sub_message(&self, mut index: usize, keyword: &str) -> usize {
        let parts = &self.msg.parts;
        let mut start = 0;
        while index < parts.len() {
            let part = parts[index];
            index += 1;
            if part.ty == PartType::ArgLimit {
                break;
            }
            if self.msg.part_matches(&part, keyword) {
                return index;
            }
            if start == 0 && self.msg.part_matches(&part, "other") {
                start = index;
            }
            index = self.msg.limit_index_index(index) + 1;
        }
        start
    }

    /// ICU's `PluralFormat::findSubMessage()`.
    #[expect(clippy::float_cmp, reason = "ICU compares the explicit values exactly")]
    fn plural_sub_message(
        &self,
        mut index: usize,
        ordinal: bool,
        context: &mut PluralContext<'_>,
        number: f64,
    ) -> Result<Result<usize, Status>, MessageError> {
        let parts = &self.msg.parts;
        let offset = if parts[index].has_numeric_value() {
            index += 1;
            parts[index - 1].numeric_value()
        } else {
            0.0
        };
        let mut keyword: Option<&'static str> = None;
        let mut have_match = false;
        let mut start = 0;
        while index < parts.len() {
            let part = parts[index];
            index += 1;
            if part.ty == PartType::ArgLimit {
                break;
            }
            if parts[index].has_numeric_value() {
                let value = parts[index].numeric_value();
                index += 1;
                if number == value {
                    return Ok(Ok(index));
                }
            } else if !have_match {
                if self.msg.part_matches(&part, "other") {
                    if start == 0 {
                        start = index;
                        if keyword == Some("other") {
                            have_match = true;
                        }
                    }
                } else {
                    if keyword.is_none() {
                        let selected = match self.select(ordinal, context, number - offset)? {
                            Ok(k) => k,
                            Err(status) => return Ok(Err(status)),
                        };
                        keyword = Some(selected);
                        if start != 0 && selected == "other" {
                            have_match = true;
                        }
                    }
                    if !have_match && keyword.is_some_and(|k| self.msg.part_matches(&part, k)) {
                        start = index;
                        have_match = true;
                    }
                }
            }
            index = self.msg.limit_index_index(index) + 1;
        }
        Ok(Ok(start))
    }

    /// ICU's `PluralSelectorProvider::select()`.
    #[expect(clippy::float_cmp, reason = "ICU's exact check of the number")]
    fn select(
        &self,
        ordinal: bool,
        context: &mut PluralContext<'_>,
        number: f64,
    ) -> Result<Result<&'static str, Status>, MessageError> {
        let other = self.other_sub_message(context.start);
        context.number_arg = self.first_plural_number_arg(other, context.name);
        context.formatter = context
            .number_arg
            .filter(|&i| i > 0 && self.formats.contains_key(&i));
        let formatter = match context.formatter.and_then(|i| self.formats.get(&i)) {
            Some(SubFormat::Number(f)) => f,
            Some(SubFormat::Date(_)) => {
                return Err(MessageError::Unsupported(
                    "a plural number formatted as a date".to_owned(),
                ));
            }
            None => {
                context.for_replace_number = true;
                self.decimal()?
            }
        };
        // NaN is not equal to itself, as in ICU.
        if context.number.double().is_none_or(|d| d != number) {
            return Ok(Err(Status::INTERNAL_PROGRAM));
        }
        context.number_string = match number_text(formatter, &context.number)? {
            Ok(text) => text,
            Err(status) => return Ok(Err(status)),
        };
        let Some(n) = context.number.number() else {
            return Ok(Err(Status::ILLEGAL_ARGUMENT));
        };
        let category = match formatter.plural_number(n)? {
            Some(number) => self.rules(ordinal)?.category_for(&number),
            None => PluralCategory::Other,
        };
        Ok(Ok(match category {
            PluralCategory::Zero => "zero",
            PluralCategory::One => "one",
            PluralCategory::Two => "two",
            PluralCategory::Few => "few",
            PluralCategory::Many => "many",
            PluralCategory::Other => "other",
        }))
    }

    /// ICU's `findOtherSubMessage()`.
    fn other_sub_message(&self, mut index: usize) -> usize {
        let parts = &self.msg.parts;
        if parts[index].has_numeric_value() {
            index += 1;
        }
        while index < parts.len() {
            let part = parts[index];
            index += 1;
            if part.ty == PartType::ArgLimit {
                break;
            }
            if self.msg.part_matches(&part, "other") {
                return index;
            }
            if parts[index].has_numeric_value() {
                index += 1;
            }
            index = self.msg.limit_index_index(index) + 1;
        }
        0
    }

    /// ICU's `findFirstPluralNumberArg()`: the first argument named
    /// `name` without a type or with a simple one at the top level of the
    /// message; `None` past a `#`.
    fn first_plural_number_arg(&self, start: usize, name: &[u16]) -> Option<usize> {
        let parts = &self.msg.parts;
        let mut i = start + 1;
        loop {
            let part = parts.get(i)?;
            match part.ty {
                PartType::MsgLimit | PartType::ReplaceNumber => return None,
                PartType::ArgStart => {
                    let named = &self.msg.msg[parts[i + 1].index..parts[i + 1].limit()];
                    if !name.is_empty()
                        && matches!(part.arg_type, ArgType::None | ArgType::Simple)
                        && named == name
                    {
                        return Some(i);
                    }
                    i = part.limit_index;
                }
                _ => {}
            }
            i += 1;
        }
    }
}

/// A number formatted; ICU fails on a string or a date.
fn number_text(
    formatter: &NumberFormatter,
    arg: &Fmt,
) -> Result<Result<String, Status>, MessageError> {
    let Some(number) = arg.number() else {
        return Ok(Err(Status::ILLEGAL_ARGUMENT));
    };
    formatter
        .format(number, NumberFormatter::TYPE_DEFAULT)?
        .map(Ok)
        .ok_or_else(|| {
            MessageError::Unsupported("a number NumberFormatter does not format".to_owned())
        })
}

/// PHP's `zval_get_string()`: an array is "Array" (PHP warns); an object
/// without `__toString()` throws.
fn php_string(value: &Value) -> Result<String, MessageError> {
    match value {
        Value::Array(_) => Ok("Array".to_owned()),
        Value::Object(o) => o
            .to_php_string()
            .map(|s| s.to_string_lossy().into_owned())
            .ok_or_else(|| {
                MessageError::Error(format!(
                    "Object of class {} could not be converted to string",
                    o.class()
                ))
            }),
        other => {
            let s = other.to_php_string().unwrap_or_default();
            String::from_utf8(s.as_bytes().to_vec()).map_err(|_| {
                MessageError::Unsupported("a string argument that is not UTF-8".to_owned())
            })
        }
    }
}

/// PHP's `intl_zval_to_millis()`: a number or numeric string of seconds,
/// or a `DateTimeInterface`.
#[expect(clippy::cast_precision_loss, reason = "PHP's (double) of the seconds")]
fn millis(value: &Value) -> Option<f64> {
    match value {
        Value::Int(i) => Some(*i as f64 * 1000.0),
        Value::Float(f) => Some(f * 1000.0),
        Value::String(s) => match numeric::numeric_value(s.as_bytes())? {
            value::Number::Int(i) => Some(1000.0 * i as f64),
            value::Number::Float(f) => Some(f * 1000.0),
        },
        Value::Object(o) => {
            let date = o
                .downcast_ref::<DateTimeImmutable>()
                .cloned()
                .or_else(|| o.downcast_ref::<DateTime>().map(DateTime::get))?;
            Some(date.timestamp() as f64 * 1000.0 + f64::from(date.microsecond() / 1000))
        }
        _ => None,
    }
}

/// ICU's `PatternProps::trimWhiteSpace()` for the type and style names.
fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| {
        matches!(
            c,
            '\t'..='\r' | ' ' | '\u{85}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}'
        )
    })
}

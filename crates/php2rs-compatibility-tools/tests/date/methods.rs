//! Replays `tests/data/methods.json`, what PHP answered
//! (`scripts/record.sh date-methods`, `oracle/recorders/php_date_methods.php`):
//! calls of the methods of the date classes and of `DateInterval`, with the
//! date objects of both modules.
//!
//! Upstream: none

use std::sync::LazyLock;

use php2rs_compatibility_tools::date::object::{DateTime, date_of};
use php2rs_compatibility_tools::date::{DateTimeImmutable, DateTimeZone, RelativeInterval};
use php2rs_compatibility_tools::value::date_interval::DateInterval;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, datetime};
use rstest::rstest;
use serde_json::{Value as Json, json};

static CASES: LazyLock<Vec<Json>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/methods.json")).expect("tests/data/methods.json")
});

/// The two modules with date objects.
#[derive(Clone, Copy, Debug)]
enum Module {
    Date,
    Value,
}

fn date(module: Module, class: &str) -> Value {
    let zone = DateTimeZone::new("UTC").expect("zone");
    let date = DateTimeImmutable::new("2023-01-31 10:20:30.5", Some(&zone)).expect("date");
    match (module, class) {
        (Module::Date, "DateTime") => DateTime::object(date),
        (Module::Date, _) => Value::new_object(date),
        (Module::Value, "DateTime") => datetime::DateTime::object((&date).into()),
        (Module::Value, _) => datetime::DateTimeImmutable::from(&date).object(),
    }
}

fn argument(json: &Json) -> Value {
    let text = |name: &str| json.get(name).and_then(Json::as_str);
    if let Some(duration) = text("interval") {
        let interval = DateInterval::new(duration.as_bytes()).expect("a known duration");
        return Value::new_object(interval.expect("interval"));
    }
    if let Some(duration) = text("text") {
        let interval = RelativeInterval::create_from_date_string(duration);
        return Value::new_object(interval.expect("interval"));
    }
    if let Some(text) = text("date") {
        let zone = DateTimeZone::new("UTC").expect("zone");
        return Value::new_object(DateTimeImmutable::new(text, Some(&zone)).expect("date"));
    }
    if let Some(name) = text("zone") {
        return Value::new_object(DateTimeZone::new(name).expect("zone"));
    }
    match json {
        Json::Number(number) => Value::Int(number.as_i64().expect("an int")),
        Json::Bool(is_on) => Value::Bool(*is_on),
        Json::String(text) => text.as_str().into(),
        _ => PhpArray::new().into(),
    }
}

fn call(object: &Value, name: &str, arguments: &[Value]) -> Result<Value, Thrown> {
    let object = object.as_object().expect("an object");
    object.call_method(name, arguments).expect("a method")
}

fn text(value: &Value) -> String {
    let text = value.to_php_string().expect("a text");
    text.to_string_lossy().into_owned()
}

fn shown(value: &Value) -> Json {
    let Some(object) = value.as_object() else {
        return json!(text(value));
    };
    let format = if date_of(value).is_some() {
        "Y-m-d H:i:s.u e"
    } else {
        "%R %y %m %d %h %i %s %f %a"
    };
    let shown = call(value, "format", &[format.into()]).expect("a text");
    json!([object.class(), text(&shown)])
}

fn answer(date: &Value, calls: &Json) -> Result<Value, Thrown> {
    let mut value = date.clone();
    for step in calls.as_array().expect("calls") {
        let step = step.as_array().expect("a call");
        let arguments: Vec<Value> = step[1..].iter().map(argument).collect();
        value = call(&value, step[0].as_str().expect("a name"), &arguments)?;
    }
    Ok(value)
}

#[rstest]
#[case::settimezone("setTimezone")]
#[case::settimezone_of_a_text("setTimezone of a text")]
#[case::modify("modify")]
#[case::modify_and_format("modify and format")]
#[case::modify_wrong("modify, wrong")]
#[case::modify_of_a_number("modify of a number")]
#[case::settimestamp("setTimestamp")]
#[case::settimestamp_of_a_text("setTimestamp of a text")]
#[case::setdate("setDate")]
#[case::setdate_without_a_day("setDate without a day")]
#[case::setisodate("setISODate")]
#[case::setisodate_with_a_day("setISODate with a day")]
#[case::settime("setTime")]
#[case::settime_with_all_parts("setTime with all parts")]
#[case::settime_of_a_text("setTime of a text")]
#[case::setmicrosecond("setMicrosecond")]
#[case::setmicrosecond_wrong("setMicrosecond, wrong")]
#[case::add("add")]
#[case::add_twice("add twice")]
#[case::add_of_a_text("add of a text")]
#[case::add_of_a_relative_interval("add of a relative interval")]
#[case::add_of_a_weekday("add of a weekday")]
#[case::sub("sub")]
#[case::sub_of_a_relative_interval("sub of a relative interval")]
#[case::diff("diff")]
#[case::diff_of_an_earlier_date("diff of an earlier date")]
#[case::absolute_diff("absolute diff")]
#[case::diff_and_format("diff and format")]
#[case::diff_of_a_text("diff of a text")]
fn the_methods_answer_as_in_php(
    #[case] name: &str,
    #[values("DateTime", "DateTimeImmutable")] class: &str,
    #[values(Module::Date, Module::Value)] module: Module,
) {
    let mut cases = CASES.iter();
    let case = cases
        .find(|case| case["name"] == name && case["class"] == class)
        .expect("a recorded case");
    let date = date(module, class);
    let answer = match answer(&date, &case["calls"]) {
        Ok(value) => json!({"result": shown(&value)}),
        Err(thrown) => json!({"error": [thrown.class, thrown.message.to_string_lossy()]}),
    };
    let expected = case.get("error").map_or_else(
        || json!({"result": case["result"]}),
        |error| json!({"error": error}),
    );
    assert_eq!((&expected, &case["date"]), (&answer, &shown(&date)));
}

#[rstest]
#[case::date_time("DateTime")]
#[case::immutable("DateTimeImmutable")]
fn both_modules_have_the_same_methods(#[case] class: &str) {
    let methods = |module| {
        let date = date(module, class);
        date.as_object().expect("an object").methods()
    };
    assert_eq!(methods(Module::Date), methods(Module::Value));
    assert_eq!(15, methods(Module::Value).len());
}

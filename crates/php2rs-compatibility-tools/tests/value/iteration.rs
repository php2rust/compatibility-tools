//! `foreach` one step at a time (`php2rs_compatibility_tools::value::iteration`), against
//! the calls PHP 8.4.27 makes (`data/iteration.json`, recorded by
//! `oracle/recorders/php_value_iteration.php`).
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]
#![expect(
    clippy::disallowed_types,
    reason = "the iterator and the test share the call log"
)]

use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::iteration::{Generator, Keys, PhpIterator, foreach};
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Thrown, Value};
use serde_json::Value as Json;

type Log = Arc<Mutex<Vec<String>>>;

fn log(log: &Log, entry: String) {
    log.lock().unwrap().push(entry);
}

/// The recorder's `LogIterator`: three items, a log of its calls, and
/// an exception from one method at one position.
#[derive(Debug, Clone)]
struct LogIterator {
    log: Log,
    position: usize,
    throw_in: Option<String>,
    throw_at: usize,
}

const ITEMS: [(&str, &str); 3] = [("a", "x"), ("b", "y"), ("c", "z")];

impl LogIterator {
    fn call(&self, method: &str) -> Result<(), Thrown> {
        log(&self.log, format!("{method} {}", self.position));
        if self.throw_in.as_deref() == Some(method) && self.throw_at == self.position {
            return Err(Thrown::new(
                "RuntimeException",
                format!("{method} failed at {}", self.position),
                0,
            ));
        }
        Ok(())
    }

    const fn item(&self) -> (&'static str, &'static str) {
        ITEMS[self.position]
    }
}

impl PhpIterator for LogIterator {
    fn rewind(&mut self) -> Result<(), Thrown> {
        self.position = 0;
        self.call("rewind")
    }

    fn valid(&mut self) -> Result<bool, Thrown> {
        self.call("valid")?;
        Ok(self.position < ITEMS.len())
    }

    fn current(&mut self) -> Result<Value, Thrown> {
        self.call("current")?;
        Ok(Value::from(self.item().1))
    }

    fn key(&mut self) -> Result<Value, Thrown> {
        self.call("key")?;
        Ok(Value::from(self.item().0))
    }

    fn next(&mut self) -> Result<(), Thrown> {
        self.call("next")?;
        self.position += 1;
        Ok(())
    }
}

impl PhpObject for LogIterator {
    fn class(&self) -> &'static str {
        "LogIterator"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn iterator(&self) -> Option<Result<Box<dyn PhpIterator>, Thrown>> {
        Some(Ok(Box::new(self.clone())))
    }
}

/// The recorder's `LogAggregate`.
#[derive(Debug)]
struct LogAggregate {
    inner: Box<dyn PhpObject>,
    log: Log,
    throws: bool,
}

impl PhpObject for LogAggregate {
    fn class(&self) -> &'static str {
        "LogAggregate"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn iterator(&self) -> Option<Result<Box<dyn PhpIterator>, Thrown>> {
        log(&self.log, "getIterator".to_owned());
        if self.throws {
            return Some(Err(Thrown::new("LogicException", "getIterator failed", 0)));
        }
        self.inner.iterator()
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.to_string_lossy().into_owned(),
        Value::Int(i) => i.to_string(),
        other => panic!("unexpected {other:?}"),
    }
}

fn caught(thrown: &Thrown) -> String {
    format!(
        "caught {}: {}",
        thrown.class,
        thrown.message.to_string_lossy()
    )
}

fn cases() -> Vec<Json> {
    serde_json::from_str(include_str!("data/iteration.json")).unwrap()
}

#[test]
fn foreach_calls_the_iterator_methods_in_php_order() {
    let mut checked = 0;
    for case in cases().iter().filter(|c| c.get("log").is_some()) {
        let name = case["name"].as_str().unwrap();
        let calls: Log = Arc::default();
        let mut object: Box<dyn PhpObject> = Box::new(LogIterator {
            log: Arc::clone(&calls),
            position: 0,
            throw_in: case["throw_in"].as_str().map(str::to_owned),
            throw_at: usize::try_from(case["throw_at"].as_u64().unwrap()).unwrap(),
        });
        let depth = case["depth"].as_u64().unwrap();
        for i in 0..depth {
            object = Box::new(LogAggregate {
                inner: object,
                log: Arc::clone(&calls),
                throws: case["aggregate_throws"].as_bool().unwrap() && i + 1 == depth,
            });
        }
        let keys = if case["with_key"].as_bool().unwrap() {
            Keys::With
        } else {
            Keys::Without
        };
        let break_after = case["break_after"].as_u64();
        let mut bodies = 0;
        match foreach(object.as_ref(), keys).unwrap() {
            Err(thrown) => log(&calls, caught(&thrown)),
            Ok(turns) => {
                for turn in turns {
                    match turn {
                        Ok((k, v)) => {
                            let body = match keys {
                                Keys::With => format!("body {}=>{}", text(&k), text(&v)),
                                Keys::Without => format!("body {}", text(&v)),
                            };
                            log(&calls, body);
                            bodies += 1;
                            if Some(bodies) == break_after {
                                break;
                            }
                        }
                        Err(thrown) => log(&calls, caught(&thrown)),
                    }
                }
            }
        }
        let expected: Vec<String> = case["log"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(*calls.lock().unwrap(), expected, "{name}");
        checked += 1;
    }
    assert_eq!(checked, 12);
}

#[test]
fn an_infinite_generator_computes_only_what_the_loop_takes() {
    let case = cases()
        .into_iter()
        .find(|c| c["name"] == "infinite_generator")
        .unwrap();
    let computed: Log = Arc::default();
    let counter = Arc::clone(&computed);
    let naturals = Generator::object((0_i64..).map(move |i| {
        log(&counter, i.to_string());
        Ok((Value::Int(i), Value::Int(i)))
    }));
    let Value::Object(object) = &naturals else {
        unreachable!()
    };
    let mut seen = Vec::new();
    for turn in foreach(object.as_ref(), Keys::Without).unwrap().unwrap() {
        seen.push(text(&turn.unwrap().1));
        if seen.len() == 3 {
            break;
        }
    }
    let as_strings = |key: &str| -> Vec<String> {
        case[key]
            .as_array()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    assert_eq!(seen, as_strings("seen"));
    assert_eq!(*computed.lock().unwrap(), as_strings("computed"));
}

#[test]
fn a_generator_runs_once() {
    let mut checked = 0;
    for case in cases().iter().filter(|c| c["name"] == "generator_again") {
        let first_break = case["first_break"].as_u64();
        let generator = Generator::object(
            [("a", 1), ("b", 2)]
                .into_iter()
                .map(|(k, v)| Ok((Value::from(k), Value::Int(v)))),
        );
        let Value::Object(object) = &generator else {
            unreachable!()
        };
        let mut runs = Vec::new();
        for break_after in [first_break, None] {
            let mut run = Vec::new();
            match foreach(object.as_ref(), Keys::With).unwrap() {
                Err(thrown) => run.push(caught(&thrown)),
                Ok(turns) => {
                    for turn in turns {
                        match turn {
                            Ok((k, v)) => run.push(format!("{}=>{}", text(&k), text(&v))),
                            Err(thrown) => run.push(caught(&thrown)),
                        }
                        if Some(run.len() as u64) == break_after {
                            break;
                        }
                    }
                }
            }
            runs.push(Json::from(run));
        }
        assert_eq!(
            Json::from(runs),
            case["runs"],
            "first break {first_break:?}"
        );
        checked += 1;
    }
    assert_eq!(checked, 3);
}

#[test]
fn traverse_collects_a_lazy_iterator() {
    let calls: Log = Arc::default();
    let object = LogIterator {
        log: Arc::clone(&calls),
        position: 0,
        throw_in: None,
        throw_at: 0,
    };
    let pairs = object.traverse().unwrap().unwrap();
    assert_eq!(pairs.len(), 3);
    assert_eq!(text(&pairs[2].0), "c");
    assert_eq!(text(&pairs[2].1), "z");
}

/// `function g() { yield 1; yield 2; } $g = g(); $g->next();`
#[test]
fn next_on_a_new_generator_goes_to_the_second_value() {
    let items = [1, 2].map(|i| Ok((Value::from(i - 1), Value::from(i))));
    let mut generator = Generator::new(items.into_iter());

    generator.next().unwrap();
    assert_eq!(Value::from(2), generator.current().unwrap());
    generator.next().unwrap();
    assert!(!generator.valid().unwrap());
    generator.next().unwrap();

    // The first value is the last one.
    let mut generator = Generator::new([Ok((Value::from(0), Value::from(1)))].into_iter());
    generator.next().unwrap();
    assert!(!generator.valid().unwrap());
}

//! The scripts of `oracle/recorders/php_curl_cases.json`: every step gives what
//! PHP gave.

#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::collections::BTreeMap;
use std::io::{self, Write as _};
use std::process::Command;
use std::sync::LazyLock;
use std::{env, str};

use serde::Deserialize;
use serde_json::Value as Json;

use crate::{script, server};

type Scripts = BTreeMap<String, Vec<Json>>;

/// What PHP gave (`oracle/recorders/php_curl.php`).
#[derive(Deserialize)]
struct Recorded {
    /// The outcome of each step.
    cases: Scripts,
    /// What a script wrote to the standard output.
    stdout: BTreeMap<String, String>,
}

static SCRIPTS: LazyLock<Scripts> = LazyLock::new(|| {
    let json = include_str!("../../../oracle/recorders/php_curl_cases.json");
    serde_json::from_str(json).unwrap()
});

static RECORDED: LazyLock<Recorded> =
    LazyLock::new(|| serde_json::from_str(include_str!("data/replay.json")).unwrap());

#[test]
fn scripts() {
    let port = server::start();
    let mut wrong = Vec::new();
    for (name, steps) in SCRIPTS.iter() {
        let outcomes = script::run(port, steps);
        let recorded = &RECORDED.cases[name];
        assert_eq!(recorded.len(), steps.len());
        let outcomes = steps.iter().zip(outcomes).zip(recorded);
        for ((step, is), should) in outcomes.filter(|((_, is), should)| is != *should) {
            wrong.push(format!("{name}: {step}\n  Rust {is}\n  PHP  {should}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Names the process that [`standard_output`] starts.
const CHILD: &str = "PHP2RUST_CURL_STDOUT";

/// The scripts whose response goes to the standard output, in a process
/// whose output can be read.
#[test]
fn standard_output() {
    let child = Command::new(env::current_exe().unwrap())
        .args(["--exact", "replay::standard_output_child", "--nocapture"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let output = str::from_utf8(&child.stdout).unwrap();
    for (name, should) in &RECORDED.stdout {
        let (_, rest) = output.split_once(&format!("<{name}>")).unwrap();
        let (is, _) = rest.split_once("</>").unwrap();
        assert_eq!(is, should, "{name}");
    }
}

#[test]
fn standard_output_child() {
    if env::var_os(CHILD).is_none() {
        return;
    }
    let port = server::start();
    for name in RECORDED.stdout.keys() {
        write!(io::stdout(), "<{name}>").unwrap();
        script::run(port, &SCRIPTS[name]);
        write!(io::stdout(), "</>").unwrap();
    }
}

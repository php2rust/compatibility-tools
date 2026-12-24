//! Exception chaining during finally, recorded from PHP 8.4.27.
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]
use php2rs_compatibility_tools::value::Thrown;

type ExceptionInfo = (String, String, i64);

#[test]
fn finally_appends_prior_exception() {
    let cases: Vec<(bool, Vec<ExceptionInfo>)> =
        serde_json::from_str(include_str!("data/exception_chain.json")).unwrap();
    for (has_previous, expected) in cases {
        let mut rollback = Thrown::new("Exception", "rollback", 31);
        if has_previous {
            rollback = rollback.append_previous(Thrown::new("LogicException", "existing", 23));
        }
        let rollback = rollback.append_previous(Thrown::new("RuntimeException", "original", 17));
        let mut actual = Vec::new();
        let mut next = Some(&rollback);
        while let Some(error) = next {
            actual.push((
                error.class.clone(),
                error.message.to_string_lossy().into_owned(),
                error.code,
            ));
            next = error.previous.as_deref();
        }
        assert_eq!(actual, expected);
    }
}

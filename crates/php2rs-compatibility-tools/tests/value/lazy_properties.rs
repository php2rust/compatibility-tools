//! Native lazy ghost property transitions recorded from PHP 8.4.27.
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]
use php2rs_compatibility_tools::value::lazy_properties::LazyProperties;

#[test]
fn property_transitions_match_php() {
    let cases: Vec<(String, bool, Vec<bool>)> =
        serde_json::from_str(include_str!("data/lazy_properties.json")).unwrap();
    let names = ["id", "name", "other"];
    let mut ghost = LazyProperties::new(names.iter().map(|s| (*s).to_owned()));
    for (step, active, lazy) in cases {
        match step.as_str() {
            "new" => {}
            "skip-id" | "write-id" => ghost.complete_property("id"),
            "write-name" => ghost.complete_property("name"),
            "write-other" => ghost.complete_property("other"),
            "new-again" => ghost = LazyProperties::new(names.iter().map(|s| (*s).to_owned())),
            "mark-initialized" => ghost.mark_initialized(),
            "empty" => ghost = LazyProperties::new(Vec::new()),
            other => panic!("unknown oracle step {other}"),
        }
        assert_eq!(ghost.is_uninitialized(), active, "{step}");
        let actual = if step == "empty" {
            Vec::new()
        } else {
            names
                .iter()
                .map(|name| ghost.is_lazy(name))
                .collect::<Vec<_>>()
        };
        assert_eq!(actual, lazy, "{step}");
    }
}

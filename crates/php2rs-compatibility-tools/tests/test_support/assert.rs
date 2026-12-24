use php2rs_compatibility_tools::test_support::{
    assert_equals_by, assert_not_same, assert_same, assert_same_bytes,
    assert_string_contains_string, check_rows,
};

#[test]
fn passing_assertions() {
    assert_same(&1, &1);
    assert_same("a", "a");
    assert_not_same(&1, &2);
    assert_same_bytes(b"\xff", b"\xff");
    assert_equals_by(&1.0_f64, &1.0, |a, b| (a - b).abs() < f64::EPSILON);
    assert_string_contains_string("ell", "Hello");
}

#[test]
#[should_panic(expected = "Failed asserting that 2 is identical to 1.")]
fn assert_same_fails() {
    assert_same(&1, &2);
}

#[test]
#[should_panic(expected = r"-'a\xff'")]
fn assert_same_bytes_shows_bytes() {
    assert_same_bytes(b"a\xff", b"a");
}

#[test]
#[should_panic(expected = "Failed asserting that two values are equal.")]
fn assert_equals_by_fails() {
    assert_equals_by("1", "01", |a, b| a == b);
}

#[test]
fn check_rows_runs_every_row() {
    let mut seen = Vec::new();
    check_rows(
        [("one", 1), ("two", 2)],
        |row| row.0,
        |(_, n)| {
            seen.push(n);
            Ok::<_, String>(())
        },
    );
    assert_eq!(seen, [1, 2]);
}

#[test]
#[should_panic(
    expected = "2 of 3 data sets failed:\nwith data set #0: zero\nwith data set #2: two"
)]
fn check_rows_reports_every_failure() {
    check_rows(
        0..3,
        |n| format!("#{n}"),
        |n| match n {
            1 => Ok(()),
            0 => Err("zero"),
            _ => Err("two"),
        },
    );
}

#[test]
#[should_panic(expected = "The data provider has no rows.")]
fn check_rows_refuses_an_empty_provider() {
    check_rows(Vec::<u8>::new(), u8::to_string, |_| Ok::<_, String>(()));
}

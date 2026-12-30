//! `PhpArray::get_bytes()` is `PhpArray::get()` with the key that PHP makes
//! of the name, in arrays of all three kinds.
//!
//! Upstream: none

use php2rs_compatibility_tools::value::{Key, PhpArray, PhpObject, Value};

#[test]
fn a_name_finds_what_its_key_finds() {
    let names = [
        "a",
        "b",
        "",
        "0",
        "7",
        "-7",
        "07",
        "-0",
        "1.5",
        " 7",
        "9223372036854775808",
    ];
    let few: PhpArray = (0..)
        .zip(names)
        .map(|(n, name)| (name, Value::Int(n)))
        .collect();
    let mut many = few.clone();
    for n in 100..200 {
        many.insert(format!("name{n}").as_str(), Value::Int(n));
    }
    let list = PhpArray::list((0..9).map(Value::Int));
    for array in [&few, &many, &list, &PhpArray::new()] {
        for name in names.into_iter().chain(["name150", "8", "9", "none", "A"]) {
            let key = Key::from_bytes(name.as_bytes());
            assert_eq!(array.get_bytes(name.as_bytes()), array.get(&key), "{name}");
        }
    }
    assert_eq!(few.get_bytes(b"07"), Some(&Value::Int(6)));
    assert_eq!(few.get_bytes(b"7"), Some(&Value::Int(4)));
}

#[test]
fn an_object_has_the_properties_that_it_gives() {
    #[derive(Debug)]
    struct Post;
    impl PhpObject for Post {
        fn class(&self) -> &'static str {
            "Post"
        }

        fn properties(&self) -> PhpArray {
            PhpArray::from_iter([("title", Value::Int(1)), ("text", Value::Null)])
        }
    }
    assert!(Post.has_property(b"title") && Post.has_property(b"text"));
    assert!(!Post.has_property(b"Title"));
    assert!(!Post.methods_are_of_class());
}

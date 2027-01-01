//! The files that are compiled into the program.
//!
//! Upstream: none

use php2rs_compatibility_tools::embedded_files::{
    embed, files_below, is_dir, is_file, read, read_dir, resolve,
};
use rstest::{fixture, rstest};

/// The files `vendor://acme/shop/config/orm/User.xml`, `.../orm/a/B.xml`
/// and `.../orm-old.xml`.
#[fixture]
#[once]
fn shop() -> [String; 3] {
    [
        ("acme/shop/config/orm/User.xml", "user"),
        ("acme/shop/config/orm/a/B.xml", "b"),
        ("/acme/shop/config/orm-old.xml", "old"),
    ]
    .map(|(path, text)| embed(path, text.as_bytes()))
}

fn texts(names: Option<Vec<Vec<u8>>>) -> Option<Vec<String>> {
    let text = |name: Vec<u8>| String::from_utf8_lossy(&name).into_owned();
    names.map(|names| names.into_iter().map(text).collect())
}

#[rstest]
fn a_file_has_a_name_with_the_scheme(shop: &[String; 3]) {
    assert_eq!("vendor://acme/shop/config/orm-old.xml", shop[2]);
}

#[rstest]
#[case::file("vendor://acme/shop/config/orm/User.xml", true, false)]
#[case::scheme_in_capitals("VENDOR://acme/shop/config/orm/User.xml", true, false)]
#[case::dots("vendor://acme/shop/src/../config/./orm/User.xml", true, false)]
#[case::directory("vendor://acme/shop/config/orm", false, true)]
#[case::directory_with_slash("vendor://acme/shop/config/orm/", false, true)]
#[case::root("vendor://", false, true)]
#[case::start_of_a_name("vendor://acme/shop/config/or", false, false)]
#[case::other_scheme("phar://acme/shop/config/orm/User.xml", false, false)]
#[case::no_scheme("acme/shop/config/orm/User.xml", false, false)]
#[case::empty("", false, false)]
fn a_name_is_a_file_or_a_directory(
    #[expect(unused_variables, reason = "the files")] shop: &[String; 3],
    #[case] name: &str,
    #[case] file: bool,
    #[case] directory: bool,
) {
    let name = name.as_bytes();
    assert_eq!((file, directory), (is_file(name), is_dir(name)));
}

#[rstest]
fn a_file_gives_its_contents(shop: &[String; 3]) {
    assert_eq!(Some(&b"user"[..]), read(shop[0].as_bytes()).as_deref());
}

#[rstest]
#[case::config("vendor://acme/shop/config", Some(vec!["orm", "orm-old.xml"]))]
#[case::orm("vendor://acme/shop/config/orm/", Some(vec!["User.xml", "a"]))]
#[case::file("vendor://acme/shop/config/orm-old.xml", None)]
#[case::missing("vendor://acme/none", None)]
fn a_directory_gives_its_names(
    #[expect(unused_variables, reason = "the files")] shop: &[String; 3],
    #[case] name: &str,
    #[case] expected: Option<Vec<&str>>,
) {
    let expected = expected.map(|names| names.into_iter().map(str::to_owned).collect());
    assert_eq!(expected, texts(read_dir(name.as_bytes())));
}

#[rstest]
#[case::config(
    "vendor://acme/shop/config",
    Some(vec!["orm-old.xml", "orm/User.xml", "orm/a/B.xml"])
)]
#[case::file("vendor://acme/shop/config/orm/User.xml", None)]
fn a_directory_gives_all_files_below_it(
    #[expect(unused_variables, reason = "the files")] shop: &[String; 3],
    #[case] name: &str,
    #[case] expected: Option<Vec<&str>>,
) {
    let expected = expected.map(|names| names.into_iter().map(str::to_owned).collect());
    assert_eq!(expected, texts(files_below(name.as_bytes())));
}

#[test]
fn the_same_path_replaces_the_contents() {
    let name = embed("acme/replaced.txt", b"first");
    embed("acme/replaced.txt", b"second");
    assert_eq!(Some(&b"second"[..]), read(name.as_bytes()).as_deref());
}

#[rstest]
#[case::dots("vendor://a/src/../config/x.php", "vendor://a/config/x.php")]
#[case::above_the_root("vendor://../a", "vendor://a")]
#[case::slash("vendor://a/b/", "vendor://a/b")]
#[case::local("/srv/a/../b.php", "/srv/a/../b.php")]
fn a_name_resolves(#[case] name: &str, #[case] expected: &str) {
    assert_eq!(expected, resolve(name));
}

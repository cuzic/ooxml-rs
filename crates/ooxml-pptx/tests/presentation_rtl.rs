//! `Presentation::rtl` / `set_rtl` (ADR-0012 post-acceptance note
//! "presentation `rtl`", #702): the whole presentation's right-to-left
//! direction (`p:presentation@rtl`).

use std::collections::BTreeSet;
use std::path::Path;

use ooxml_core::{Package, QName, XmlDocument};
use ooxml_pptx::Presentation;

const FIXTURE: &str = "poi/sample.pptx";
const MAIN: &str = "ppt/presentation.xml";

fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../reference/fixtures/pptx")
            .join(name),
    )
    .unwrap()
}

fn package_of(bytes: &[u8]) -> Package {
    Package::from_bytes(bytes.to_vec()).unwrap()
}

fn main_xml(bytes: &[u8]) -> String {
    let pkg = package_of(bytes);
    String::from_utf8(pkg.read_part(MAIN).unwrap()).unwrap()
}

fn root_rtl_attr(main: &str) -> Option<String> {
    let doc = XmlDocument::parse(main.as_bytes()).unwrap();
    doc.root().attr(QName::new("", "rtl")).map(str::to_owned)
}

/// The input with `rtl="{value}"` spliced into the `p:presentation`
/// start tag (first attribute, so the spelling is exactly ours).
fn with_root_attr(input: &[u8], value: &str) -> Vec<u8> {
    let mut pkg = package_of(input);
    let main = String::from_utf8(pkg.read_part(MAIN).unwrap()).unwrap();
    assert!(main.contains("<p:presentation"), "unexpected presentation root");
    assert_eq!(root_rtl_attr(&main), None);
    let edited = main.replacen(
        "<p:presentation",
        &format!("<p:presentation rtl=\"{value}\""),
        1,
    );
    pkg.set_part(MAIN, edited.into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

/// Only `ppt/presentation.xml` changed, and only by the added `rtl="1"`.
fn assert_only_rtl_added(before: &[u8], after: &[u8]) {
    let before_pkg = package_of(before);
    let after_pkg = package_of(after);
    let before_names: BTreeSet<String> =
        before_pkg.part_names().map(str::to_owned).collect();
    assert_eq!(
        before_names,
        after_pkg.part_names().map(str::to_owned).collect::<BTreeSet<_>>()
    );
    for part in before_names.iter().filter(|p| p.as_str() != MAIN) {
        assert_eq!(
            before_pkg.read_part(part).unwrap(),
            after_pkg.read_part(part).unwrap(),
            "{part}"
        );
    }
    let before_main = main_xml(before);
    assert_eq!(root_rtl_attr(&before_main), None);
    assert_eq!(
        main_xml(after).replacen(" rtl=\"1\"", "", 1),
        before_main
    );
}

#[test]
fn fixture_set_true_round_trips_with_only_rtl_added() {
    let input = fixture_bytes(FIXTURE);
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    assert!(!pres.rtl());
    pres.set_rtl(true).unwrap();
    assert!(pres.rtl());
    let saved = pres.to_bytes().unwrap();
    assert_only_rtl_added(&input, &saved);
    let reopened = Presentation::from_bytes(saved).unwrap();
    assert!(reopened.rtl());
}

#[test]
fn new_deck_set_true_round_trips_with_only_rtl_added() {
    let mut pres = Presentation::new().unwrap();
    assert!(!pres.rtl());
    let input = pres.to_bytes().unwrap();
    pres.set_rtl(true).unwrap();
    assert!(pres.rtl());
    let saved = pres.to_bytes().unwrap();
    assert_only_rtl_added(&input, &saved);
    let reopened = Presentation::from_bytes(saved).unwrap();
    assert!(reopened.rtl());
}

#[test]
fn set_false_removes_the_attribute() {
    let input = fixture_bytes(FIXTURE);
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    pres.set_rtl(true).unwrap();
    let mut pres = Presentation::from_bytes(pres.to_bytes().unwrap()).unwrap();
    assert!(pres.rtl());
    pres.set_rtl(false).unwrap();
    assert!(!pres.rtl());
    let saved = pres.to_bytes().unwrap();
    assert_eq!(root_rtl_attr(&main_xml(&saved)), None);
    assert_eq!(main_xml(&saved), main_xml(&input));
}

#[test]
fn setting_the_current_value_changes_nothing() {
    let input = fixture_bytes(FIXTURE);
    let mut pres = Presentation::from_bytes(input).unwrap();
    let before = pres.to_bytes().unwrap();
    pres.set_rtl(false).unwrap();
    assert_eq!(pres.to_bytes().unwrap(), before);
    pres.set_rtl(true).unwrap();
    let with_rtl = pres.to_bytes().unwrap();
    pres.set_rtl(true).unwrap();
    assert_eq!(pres.to_bytes().unwrap(), with_rtl);
    pres.set_rtl(false).unwrap();
    let without_rtl = pres.to_bytes().unwrap();
    pres.set_rtl(false).unwrap();
    assert_eq!(pres.to_bytes().unwrap(), without_rtl);
}

#[test]
fn true_spelling_reads_true_and_survives_a_same_value_set() {
    let with_true = with_root_attr(&fixture_bytes(FIXTURE), "true");
    let mut pres = Presentation::from_bytes(with_true).unwrap();
    assert!(pres.rtl());
    // `set_rtl(true)` must not rewrite this to `rtl="1"`: without the
    // early return this byte comparison fails (mutation check).
    let before = pres.to_bytes().unwrap();
    assert_eq!(root_rtl_attr(&main_xml(&before)), Some("true".to_owned()));
    pres.set_rtl(true).unwrap();
    assert_eq!(pres.to_bytes().unwrap(), before);
    pres.set_rtl(false).unwrap();
    assert!(!pres.rtl());
    assert_eq!(root_rtl_attr(&main_xml(&pres.to_bytes().unwrap())), None);
}

#[test]
fn zero_false_and_unreadable_values_read_false() {
    for value in ["0", "false", "yes", ""] {
        let input = with_root_attr(&fixture_bytes(FIXTURE), value);
        let pres = Presentation::from_bytes(input).unwrap();
        assert!(!pres.rtl(), "rtl={value:?}");
    }
    for value in ["1", "true"] {
        let input = with_root_attr(&fixture_bytes(FIXTURE), value);
        let pres = Presentation::from_bytes(input).unwrap();
        assert!(pres.rtl(), "rtl={value:?}");
    }
}

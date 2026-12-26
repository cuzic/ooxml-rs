//! Document properties (ADR-0012 note "document properties"): title, subject,
//! creator, revision and Company round-trip on a fixture and on
//! `Presentation::new()`; part creation when `app.xml`/`core.xml` is absent;
//! `Slides`/`Notes`/`HiddenSlides` preservation; `Err ⇒ byte-identical`;
//! locality outside `docProps/`; and no-duplicate-element checks (the mutant
//! killer for the shared `ooxml_core::doc_props` find-or-insert logic).

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use ooxml_pptx::Presentation;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");
const APP_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
const APP_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";
const APP_TYPE: &str = "application/vnd.openxmlformats-officedocument.extended-properties+xml";
const CORE_REL: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
const CORE_TYPE: &str = "application/vnd.openxmlformats-package.core-properties+xml";
const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const CP_NS: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{FIX}/{rel}")).unwrap()
}

/// `name -> (compression method, crc32, compressed bytes)`.
type RawEntry = (zip::CompressionMethod, u32, Vec<u8>);

fn raw_entries(b: &[u8]) -> BTreeMap<String, RawEntry> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index_raw(i).unwrap();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        out.insert(
            f.name().unwrap().into_owned(),
            (f.compression(), f.crc32(), v),
        );
    }
    out
}

fn part_text(b: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

fn child_text(part_xml: &str, ns: &'static str, local: &'static str) -> Option<String> {
    let doc = ooxml_core::XmlDocument::parse(part_xml.as_bytes()).unwrap();
    let tag = ooxml_core::QName::new(ns, local);
    doc.root()
        .elements()
        .find(|node| node.is(tag))
        .map(|node| node.text().into_owned())
}

fn child_count(part_xml: &str, ns: &'static str, local: &'static str) -> usize {
    let doc = ooxml_core::XmlDocument::parse(part_xml.as_bytes()).unwrap();
    let tag = ooxml_core::QName::new(ns, local);
    doc.root().elements().filter(|node| node.is(tag)).count()
}

fn without_part(b: &[u8], name: &str, rel: &str) -> Vec<u8> {
    let mut pkg = ooxml_core::Package::from_bytes(b.to_vec()).unwrap();
    pkg.remove_part(name, &[rel]).unwrap();
    pkg.to_bytes().unwrap()
}

fn set_all(pres: &mut Presentation) {
    pres.set_core_text_property("title", "Quarterly Review")
        .unwrap();
    pres.set_core_text_property("subject", "Q4 results")
        .unwrap();
    pres.set_core_text_property("creator", "Ada Lovelace")
        .unwrap();
    pres.set_core_text_property("revision", "7").unwrap();
    pres.set_app_text_property("company", "Analytical Engines Ltd")
        .unwrap();
}

fn assert_all(pres: &Presentation) {
    assert_eq!(
        pres.core_text_property("title").unwrap().as_deref(),
        Some("Quarterly Review")
    );
    assert_eq!(
        pres.core_text_property("subject").unwrap().as_deref(),
        Some("Q4 results")
    );
    assert_eq!(
        pres.core_text_property("creator").unwrap().as_deref(),
        Some("Ada Lovelace")
    );
    assert_eq!(
        pres.core_text_property("revision").unwrap().as_deref(),
        Some("7")
    );
    assert_eq!(
        pres.app_text_property("company").unwrap().as_deref(),
        Some("Analytical Engines Ltd")
    );
}

#[test]
fn fixture_round_trip() {
    let mut pres = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    // Empty in the fixture; present after the write.
    assert_eq!(
        pres.core_text_property("title").unwrap().as_deref(),
        Some("")
    );
    set_all(&mut pres);
    let saved = pres.to_bytes().unwrap();
    let reopened = Presentation::from_bytes(saved).unwrap();
    assert_all(&reopened);
}

#[test]
fn new_presentation_round_trip() {
    let mut pres = Presentation::new().unwrap();
    assert_eq!(pres.core_text_property("title").unwrap(), None);
    assert_eq!(pres.app_text_property("company").unwrap(), None);
    set_all(&mut pres);
    let saved = pres.to_bytes().unwrap();
    let reopened = Presentation::from_bytes(saved.clone()).unwrap();
    assert_all(&reopened);
    // The template's zero counts survive the Company write.
    let app = part_text(&saved, "docProps/app.xml");
    assert_eq!(child_text(&app, APP_NS, "Slides").as_deref(), Some("0"));
    assert_eq!(child_text(&app, APP_NS, "Notes").as_deref(), Some("0"));
    assert_eq!(
        child_text(&app, APP_NS, "HiddenSlides").as_deref(),
        Some("0")
    );
}

#[test]
fn missing_app_xml_is_created() {
    let bytes = without_part(&fixture("poi/sample.pptx"), "docProps/app.xml", APP_REL);
    let mut pres = Presentation::from_bytes(bytes).unwrap();
    assert_eq!(pres.app_text_property("company").unwrap(), None);
    pres.set_app_text_property("company", "Fresh Part Co")
        .unwrap();
    let saved = pres.to_bytes().unwrap();
    let reopened = Presentation::from_bytes(saved.clone()).unwrap();
    assert_eq!(
        reopened.app_text_property("company").unwrap().as_deref(),
        Some("Fresh Part Co")
    );
    let app = part_text(&saved, "docProps/app.xml");
    assert_eq!(child_count(&app, APP_NS, "Company"), 1);
    // Registered as a first-class part.
    let pkg = ooxml_core::Package::from_bytes(saved).unwrap();
    assert_eq!(pkg.content_type("docProps/app.xml"), Some(APP_TYPE));
    assert!(
        pkg.package_relationships()
            .by_type(APP_REL)
            .next()
            .is_some()
    );
}

#[test]
fn missing_core_xml_is_created() {
    let bytes = without_part(&fixture("poi/sample.pptx"), "docProps/core.xml", CORE_REL);
    let mut pres = Presentation::from_bytes(bytes).unwrap();
    assert_eq!(pres.core_text_property("title").unwrap(), None);
    pres.set_core_text_property("title", "Reborn Title")
        .unwrap();
    let saved = pres.to_bytes().unwrap();
    let reopened = Presentation::from_bytes(saved.clone()).unwrap();
    assert_eq!(
        reopened.core_text_property("title").unwrap().as_deref(),
        Some("Reborn Title")
    );
    let pkg = ooxml_core::Package::from_bytes(saved).unwrap();
    assert_eq!(pkg.content_type("docProps/core.xml"), Some(CORE_TYPE));
    assert!(
        pkg.package_relationships()
            .by_type(CORE_REL)
            .next()
            .is_some()
    );
}

#[test]
fn app_counts_are_preserved() {
    let input = fixture("poi/sample.pptx");
    let before = part_text(&input, "docProps/app.xml");
    assert_eq!(child_text(&before, APP_NS, "Slides").as_deref(), Some("2"));
    let mut pres = Presentation::from_bytes(input).unwrap();
    pres.set_app_text_property("company", "Counter Keeper")
        .unwrap();
    pres.set_app_text_property("manager", "M. Precise").unwrap();
    let saved = pres.to_bytes().unwrap();
    let after = part_text(&saved, "docProps/app.xml");
    for local in [
        "Slides",
        "Notes",
        "HiddenSlides",
        "TotalTime",
        "Words",
        "Application",
    ] {
        assert_eq!(
            child_text(&after, APP_NS, local),
            child_text(&before, APP_NS, local),
            "{local}"
        );
    }
    assert_eq!(
        child_text(&after, APP_NS, "Company").as_deref(),
        Some("Counter Keeper")
    );
}

#[test]
fn refusals_leave_the_package_byte_identical() {
    let mut pres = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let before = pres.to_bytes().unwrap();
    assert!(matches!(
        pres.core_text_property("author").unwrap_err(),
        ooxml_pptx::Error::UnsupportedContent(_)
    ));
    assert!(matches!(
        pres.app_text_property("slides").unwrap_err(),
        ooxml_pptx::Error::UnsupportedContent(_)
    ));
    assert!(matches!(
        pres.set_core_text_property("author", "x").unwrap_err(),
        ooxml_pptx::Error::UnsupportedContent(_)
    ));
    assert!(matches!(
        pres.set_app_text_property("slides", "x").unwrap_err(),
        ooxml_pptx::Error::UnsupportedContent(_)
    ));
    assert!(matches!(
        pres.set_core_text_property("title", "bad\x01value")
            .unwrap_err(),
        ooxml_pptx::Error::Core(ooxml_core::Error::InvalidXmlChar { .. })
    ));
    assert!(matches!(
        pres.set_app_text_property("company", "bad\x01value")
            .unwrap_err(),
        ooxml_pptx::Error::Core(ooxml_core::Error::InvalidXmlChar { .. })
    ));
    assert_eq!(pres.to_bytes().unwrap(), before);
}

#[test]
fn other_parts_stay_byte_identical() {
    let input = fixture("poi/sample.pptx");
    let mut pres = Presentation::from_bytes(input.clone()).unwrap();
    pres.set_core_text_property("title", "Local Edit").unwrap();
    pres.set_app_text_property("company", "Local Edit Co")
        .unwrap();
    let saved = pres.to_bytes().unwrap();
    let (before, after) = (raw_entries(&input), raw_entries(&saved));
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    for (name, entry) in &before {
        if name == "docProps/core.xml" || name == "docProps/app.xml" {
            continue;
        }
        assert_eq!(after.get(name), Some(entry), "{name}");
    }
}

#[test]
fn setting_twice_writes_one_element() {
    let mut pres = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    pres.set_core_text_property("title", "first").unwrap();
    pres.set_core_text_property("title", "second").unwrap();
    pres.set_app_text_property("company", "first").unwrap();
    pres.set_app_text_property("company", "second").unwrap();
    assert_eq!(
        pres.core_text_property("title").unwrap().as_deref(),
        Some("second")
    );
    assert_eq!(
        pres.app_text_property("company").unwrap().as_deref(),
        Some("second")
    );
    let saved = pres.to_bytes().unwrap();
    assert_eq!(
        child_count(&part_text(&saved, "docProps/core.xml"), DC_NS, "title"),
        1
    );
    assert_eq!(
        child_count(&part_text(&saved, "docProps/app.xml"), APP_NS, "Company"),
        1
    );
    // Same on a fresh part, where the element is inserted rather than found.
    let mut pres =
        Presentation::from_bytes(without_part(&saved, "docProps/core.xml", CORE_REL)).unwrap();
    pres.set_core_text_property("revision", "1").unwrap();
    pres.set_core_text_property("revision", "2").unwrap();
    let saved = pres.to_bytes().unwrap();
    assert_eq!(
        child_count(&part_text(&saved, "docProps/core.xml"), CP_NS, "revision"),
        1
    );
}

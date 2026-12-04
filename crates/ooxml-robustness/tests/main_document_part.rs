//! Package-level OPC part-name equivalence through all three public open APIs.

use ooxml_core::Package;
use ooxml_docx::Document;
use ooxml_pptx::Presentation;
use ooxml_xlsx::Workbook;

/// Changes only the spelling of the package relationship target.
fn uppercase_main_target(input: &[u8], main: &str) -> Vec<u8> {
    let mut package = Package::from_bytes(input).unwrap();
    assert_eq!(package.main_document_part().as_deref(), Some(main));
    let rels = String::from_utf8(package.read_part("_rels/.rels").unwrap()).unwrap();
    let changed = rels.replacen(main, &main.to_ascii_uppercase(), 1);
    assert_ne!(rels, changed);
    package.set_part("_rels/.rels", changed.into_bytes()).unwrap();
    package.to_bytes().unwrap()
}

#[test]
fn powerpoint_opens_an_equivalent_main_document_target() {
    let bytes = uppercase_main_target(
        include_bytes!("../../../reference/fixtures/pptx/poi/bar-chart.pptx"),
        "ppt/presentation.xml",
    );
    let deck = Presentation::from_bytes(bytes.clone()).unwrap();
    assert_eq!(deck.slide_count(), 1);
    let saved = deck.to_bytes().unwrap();
    assert!(saved == bytes, "PowerPoint changed the unedited package");
    Presentation::from_bytes(saved).unwrap();
}

#[test]
fn word_opens_an_equivalent_main_document_target() {
    let bytes = uppercase_main_target(
        include_bytes!("../../../reference/fixtures/docx/sdk-HelloO14.docx"),
        "word/document.xml",
    );
    let document = Document::from_bytes(bytes.clone()).unwrap();
    let saved = document.to_bytes().unwrap();
    assert!(saved == bytes, "Word changed the unedited package");
    Document::from_bytes(saved).unwrap();
}

#[test]
fn excel_opens_an_equivalent_main_document_target() {
    let bytes = uppercase_main_target(
        include_bytes!("../../../reference/round_trip_corpus/fixture_minimal.xlsx"),
        "xl/workbook.xml",
    );
    let workbook = Workbook::from_bytes(bytes.clone()).unwrap();
    let saved = workbook.to_bytes().unwrap();
    assert!(saved == bytes, "Excel changed the unedited package");
    Workbook::from_bytes(saved).unwrap();
}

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

fn pad_relationship_target(input: &[u8], rels_part: &str, target: &str) -> Vec<u8> {
    let mut package = Package::from_bytes(input).unwrap();
    let rels = String::from_utf8(package.read_part(rels_part).unwrap()).unwrap();
    let changed = rels.replacen(target, &format!("&#x9;{target}&#xA;"), 1);
    assert_ne!(rels, changed);
    package.set_part(rels_part, changed.into_bytes()).unwrap();
    package.to_bytes().unwrap()
}

#[test]
fn padded_package_targets_resolve_through_all_three_public_opens() {
    for (kind, input, main) in [
        ("PowerPoint", &include_bytes!("../../../reference/fixtures/pptx/poi/bar-chart.pptx")[..], "ppt/presentation.xml"),
        ("Word", &include_bytes!("../../../reference/fixtures/docx/sdk-HelloO14.docx")[..], "word/document.xml"),
        ("Excel", &include_bytes!("../../../reference/round_trip_corpus/fixture_minimal.xlsx")[..], "xl/workbook.xml"),
    ] {
        let bytes = pad_relationship_target(input, "_rels/.rels", main);
        let package = Package::from_bytes(bytes.clone()).unwrap();
        assert_eq!(package.main_document_part().as_deref(), Some(main), "{kind}");
        let rel = package.package_relationships().by_type(ooxml_core::opc::REL_OFFICE_DOCUMENT).next().unwrap();
        assert!(rel.target.contains(&format!("\t{main}\n")), "{kind}");
        let inbound = package.incoming_relationships(main).unwrap();
        assert!(inbound.iter().any(|r| r.source.is_none() && r.rel_type == ooxml_core::opc::REL_OFFICE_DOCUMENT), "{kind}");

        let saved = match kind {
            "PowerPoint" => Presentation::from_bytes(bytes.clone()).unwrap().to_bytes().unwrap(),
            "Word" => Document::from_bytes(bytes.clone()).unwrap().to_bytes().unwrap(),
            "Excel" => Workbook::from_bytes(bytes.clone()).unwrap().to_bytes().unwrap(),
            _ => unreachable!(),
        };
        assert!(saved == bytes, "the unedited {kind} package changed");
    }
}

#[test]
fn excel_reaches_a_sheet_through_a_padded_child_target() {
    let bytes = pad_relationship_target(
        include_bytes!("../../../reference/round_trip_corpus/fixture_minimal.xlsx"),
        "xl/_rels/workbook.xml.rels",
        "worksheets/sheet1.xml",
    );
    let mut workbook = Workbook::from_bytes(bytes.clone()).unwrap();
    let sheet = workbook.worksheet_by_index(0).unwrap();
    assert_eq!(sheet.part_name(), "xl/worksheets/sheet1.xml");
    assert!(workbook.to_bytes().unwrap() == bytes, "reading the sheet changed its package");
}

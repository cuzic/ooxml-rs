//! Equivalent OPC Override names through the three public editing APIs.

use std::io::{Cursor, Read, Write};

use ooxml_core::{Package, RegistryPlan, opc::rels_part_name};
use ooxml_docx::{Document, ImageSize, ParaRef, RunPosition, StoryIndex};
use ooxml_pptx::Presentation;
use ooxml_xlsx::{Anchor, CellIndex, Image, Size, Workbook};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const CONTENT_TYPES: &str = "[Content_Types].xml";
const BLUE: &[u8] = include_bytes!("../../ooxml-xlsx/tests/images/blue.png");
const ORANGE: &[u8] = include_bytes!("../../ooxml-xlsx/tests/images/orange.png");

/// Renames one entry and its own .rels, updates its incoming relationship
/// to the stored spelling, and registers the other spelling as an Override.
fn with_equivalent_override(
    input: &[u8],
    incoming_rels: &str,
    old_part: &str,
    stored: &str,
    registered: &str,
    content_type: &str,
) -> Vec<u8> {
    let old_file = old_part.rsplit('/').next().unwrap();
    let stored_file = stored.rsplit('/').next().unwrap();
    let old_rels = rels_part_name(Some(old_part));
    let stored_rels = rels_part_name(Some(stored));
    let mut input = ZipArchive::new(Cursor::new(input)).unwrap();
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        let name = entry.name().unwrap();
        let dst: &str = if name == old_part {
            stored
        } else if name == old_rels.as_str() {
            &stored_rels
        } else {
            &name
        };
        if name == CONTENT_TYPES {
            let xml = String::from_utf8(bytes).unwrap();
            let old = format!(r#"PartName="/{old_part}""#);
            let xml = if xml.contains(&old) {
                xml.replacen(&old, &format!(r#"PartName="/{registered}""#), 1)
            } else {
                assert!(xml.contains("</Types>"));
                let addition = format!(
                    r#"<Override PartName="/{registered}" ContentType="{content_type}"/></Types>"#
                );
                xml.replacen("</Types>", &addition, 1)
            };
            bytes = xml.into_bytes();
        } else if name == incoming_rels {
            let xml = String::from_utf8(bytes).unwrap();
            assert!(xml.contains(old_file));
            bytes = xml.replacen(old_file, stored_file, 1).into_bytes();
        }
        output.start_file(dst, SimpleFileOptions::default()).unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap().into_inner()
}

fn notes_count(pkg: &Package) -> i64 {
    let xml = String::from_utf8(pkg.read_part("docProps/app.xml").unwrap()).unwrap();
    xml.split("<Notes>").nth(1).unwrap().split('<').next().unwrap().parse().unwrap()
}

#[test]
fn powerpoint_deletion_updates_notes_count_for_equivalent_override_names() {
    const NOTES: &str = "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml";
    let fixture = include_bytes!("../../../reference/fixtures/pptx/python-pptx/sld-notes.pptx");
    let names = ["ppt/notesSlides/注.xml", "ppt/notesSlides/%E6%B3%A8.xml"];
    for (stored, registered) in [(names[0], names[1]), (names[1], names[0])] {
        let input = with_equivalent_override(
            fixture,
            "ppt/slides/_rels/slide1.xml.rels",
            "ppt/notesSlides/notesSlide1.xml",
            stored,
            registered,
            NOTES,
        );
        let mut ppt = Presentation::from_bytes(input).unwrap();
        let pkg = ppt.package();
        let count = notes_count(pkg);
        assert!(count > 0);
        let plan = RegistryPlan::new(pkg);
        assert_eq!(plan.content_type(pkg, stored), Some(NOTES));
        let loaded_type = pkg.content_type(stored).map(str::to_owned);

        ppt.delete_slide(0).unwrap();
        let saved = Presentation::from_bytes(ppt.to_bytes().unwrap()).unwrap();
        assert!(!saved.package().contains(stored));
        assert_eq!(notes_count(saved.package()), count - 1, "initial lookup: {loaded_type:?}");
        assert_eq!(loaded_type.as_deref(), Some(NOTES));
    }
}

#[test]
fn excel_replaces_an_image_typed_by_an_equivalent_override() {
    const PART: &str = "xl/media/図.png";
    let mut workbook = Workbook::new().unwrap();
    workbook.worksheet().unwrap().insert_image(
        Anchor::one_cell(CellIndex::new(1, 2).unwrap(), Size::Natural),
        &Image::from_bytes(BLUE).unwrap(),
    ).unwrap();
    let input = with_equivalent_override(
        &workbook.to_bytes().unwrap(),
        "xl/drawings/_rels/drawing1.xml.rels",
        "xl/media/image1.png",
        PART,
        "xl/media/%E5%9B%B3.png",
        "image/png",
    );
    // Remove the matching Default to make the Override the sole image registration.
    let mut pkg = Package::from_bytes(input).unwrap();
    let xml = String::from_utf8(pkg.read_part(CONTENT_TYPES).unwrap()).unwrap();
    let default = r#"<Default Extension="png" ContentType="image/png"/>"#;
    assert!(xml.contains(default));
    let xml = xml.replacen(default, "", 1);
    pkg.set_part(CONTENT_TYPES, xml.as_bytes().to_vec()).unwrap();
    let mut workbook = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();

    workbook.replace_image_part(PART, ORANGE.to_vec()).unwrap();
    let saved = Workbook::from_bytes(workbook.to_bytes().unwrap()).unwrap();
    assert_eq!(saved.package().read_part(PART).unwrap(), ORANGE);
    assert_eq!(saved.package().read_part(CONTENT_TYPES).unwrap(), xml.as_bytes());
}

#[test]
fn word_reuses_an_image_typed_by_an_equivalent_override() {
    const PART: &str = "word/media/図.png";
    let position = RunPosition::EndOf(ParaRef::new(StoryIndex::MAIN, 0));
    let fixture = include_bytes!("../../../reference/fixtures/docx/sdk-HelloO14.docx");
    let mut document = Document::from_bytes(fixture.to_vec()).unwrap();
    document.insert_image(position, BLUE, ImageSize::Auto, "").unwrap();
    let input = with_equivalent_override(
        &document.to_bytes().unwrap(),
        "word/_rels/document.xml.rels",
        "word/media/image1.png",
        PART,
        "word/media/%E5%9B%B3.png",
        "image/png",
    );
    let mut document = Document::from_bytes(input).unwrap();
    let before = document.package().read_part(CONTENT_TYPES).unwrap();
    document.insert_image(position, BLUE, ImageSize::Auto, "").unwrap();
    let saved = Document::from_bytes(document.to_bytes().unwrap()).unwrap();
    let media: Vec<_> = saved.package().part_names().filter(|n| n.starts_with("word/media/")).collect();
    assert_eq!(media, [PART]);
    assert_eq!(saved.package().read_part(CONTENT_TYPES).unwrap(), before);
}

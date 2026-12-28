//! ADR-0038 G5. Registry, section locality and story read-back.
mod common;

use common::*;
use ooxml_docx::{Document, Error, HeaderFooterType, ParaRef, ParagraphSpec, Place};
use HeaderFooterType::{Default, Even, First};

const MAIN: &str = "word/document.xml";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn build(input: &[u8], section: usize) -> Vec<u8> {
    let mut doc = Document::from_bytes(input.to_vec()).unwrap();
    for (n, kind) in [Default, First, Even].into_iter().enumerate() {
        for local in ["header", "footer"] {
            let len = doc.stories().count();
            let index = if local == "header" {
                doc.add_header(section, kind)
            } else {
                doc.add_footer(section, kind)
            }.unwrap();
            assert_eq!(index.get(), len);
            let story = doc.story_at(index).unwrap();
            assert_eq!(story.paragraph_count(), 1);
            assert_eq!(story.paragraph(0).unwrap().text(), "");
            let name = story.id().part().to_owned();
            if len <= 6 {
                let suffix = ["", "1", "2"][n];
                assert_eq!(name, format!("word/{local}{suffix}.xml"));
            }
            let ct = format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{local}+xml");
            assert_eq!(doc.package().content_type(&name), Some(ct.as_str()));
            let rels = doc.package().relationships(MAIN).unwrap();
            assert!(rels.by_type(&format!("{REL}/{local}")).any(|r| rels.resolve(r).as_ref() == Some(&name)));
            for (i, usage) in story.sections().iter().enumerate() {
                assert_eq!(usage.section, section + i);
                assert_eq!(usage.kind, kind);
                assert_eq!(usage.displayed, kind == Default);
            }
            assert_eq!(story.sections().len(), doc.section_count() - section);
            doc.insert_paragraph(Place::After(ParaRef::new(index, 0)), &name, &ParagraphSpec::Plain).unwrap();
        }
    }
    let bytes = doc.to_bytes().unwrap();
    let reopened = Document::from_bytes(bytes.clone()).unwrap();
    let types = String::from_utf8(part(&bytes, "[Content_Types].xml")).unwrap();
    let mut count = 0;
    for story in reopened.stories().skip(1).filter(|s| !s.sections().is_empty()) {
        let name = story.id().part();
        assert!(types.contains(&format!("PartName=\"/{name}\"")));
        assert_eq!(story.paragraph(1).unwrap().text(), name);
        assert_eq!(story.sections().len(), reopened.section_count() - section);
        count += 1;
    }
    assert_eq!(count, 6);
    bytes
}

#[test]
fn fresh_and_replaced() {
    let input = package(&document_xml("<w:p/><w:sectPr/>"), &[]);
    let first = build(&input, 0);
    assert_eq!(build(&input, 0), first);
    let replaced = build(&first, 0);
    let doc = Document::from_bytes(replaced.clone()).unwrap();
    assert_eq!(doc.stories().count(), 13);
    for story in doc.stories().skip(1).filter(|s| s.sections().is_empty()) {
        let name = story.id().part();
        assert_eq!(part(&first, name), part(&replaced, name));
    }
    let xml = String::from_utf8(part(&replaced, MAIN)).unwrap();
    assert_eq!(xml.matches("w:headerReference ").count(), 3);
    assert_eq!(xml.matches("w:footerReference ").count(), 3);
}

#[test]
fn inherited_and_local() {
    let xml = document_xml(concat!(
        "<w:p><w:pPr><w:sectPr/></w:pPr></w:p>",
        "<w:p><w:pPr><w:sectPr><w:pgSz w:w='9000'/></w:sectPr></w:pPr></w:p>",
        "<w:p/><w:sectPr/>",
    )).replace(&format!(" xmlns:r=\"{REL}\""), "");
    let output = build(&package(&xml, &[]), 1);
    let main = part(&output, MAIN);
    let (start, end, _) = diff_range(xml.as_bytes(), &main).unwrap();
    assert!(start >= xml.find("<w:sectPr>").unwrap());
    assert!(end <= xml.find("</w:sectPr>").unwrap());
    assert_eq!(String::from_utf8(main).unwrap().matches("xmlns:r=").count(), 6);
}

#[track_caller]
fn reject(input: Vec<u8>, i: usize) -> Error {
    let mut doc = Document::from_bytes(input.clone()).unwrap();
    let err = doc.add_header(i, Default).unwrap_err();
    assert_eq!(doc.to_bytes().unwrap(), input);
    err
}

#[test]
fn refusals() {
    let check = |body, i| reject(package(&document_xml(body), &[]), i);
    std::assert_matches!(check("<w:sectPr/>", 1), Error::NoSuchSection(1));
    std::assert_matches!(check("<w:p/>", 0), Error::NoSectionProperties);
    std::assert_matches!(check("<w:sectPr><w:sectPrChange/></w:sectPr>", 0), Error::TrackedPropertyChange { .. });
    std::assert_matches!(check("<w:sectPr><w:headerReference/><w:headerReference w:type='default'/></w:sectPr>", 0),
        Error::DuplicateProperty { .. });
    std::assert_matches!(check("<w:sectPr><w:headerReference r:id='missing'/></w:sectPr>", 0), Error::RelIdReferenced { .. });
    let input = package(&document_xml("<w:p r:embed='RID1'/><w:sectPr/>"), &[]);
    let mut doc = Document::from_bytes(input).unwrap();
    doc.add_header(0, Default).unwrap();
    assert!(doc.package().relationships(MAIN).unwrap().by_id("rId2").is_some());
    std::assert_matches!(check("<w:p><w:fldSimple w:instr='SEQ x'/></w:p><w:sectPr/>", 0), Error::StaleFieldRisk { .. });
    let input = package(&document_xml("<w:sectPr/>"), &[("header", "header.xml", &story_xml("hdr", "<w:p/>"))]);
    let path = "word/_rels/document.xml.rels";
    let rels = String::from_utf8(part(&input, path)).unwrap().replace("rIdX0", "rId18446744073709551615");
    std::assert_matches!(reject(with_part(&input, path, rels.as_bytes()), 0),
        Error::Core(ooxml_core::Error::RegistryRefused { .. }));
}

#[test]
fn replacing_shared_header_only_redirects_one_section() {
    let reference = r#"<w:headerReference w:type="default" r:id="rIdX0"/>"#;
    let xml = document_xml(&format!(
        "<w:p><w:pPr><w:sectPr>{reference}</w:sectPr></w:pPr></w:p><w:sectPr>{reference}</w:sectPr>"
    ));
    let input = package(&xml, &[("header", "header.xml", &story_xml("hdr", "<w:p/>"))]);
    let mut doc = Document::from_bytes(input).unwrap();
    let old = doc.stories().nth(1).unwrap().index();
    assert_eq!(doc.story_at(old).unwrap().sections().len(), 2);
    let new = doc.add_header(0, Default).unwrap();
    for (i, index) in [new, old].into_iter().enumerate() {
        let uses = doc.story_at(index).unwrap().sections();
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].section, i);
    }
    let output = doc.to_bytes().unwrap();
    assert_eq!(part(&output, MAIN), xml.replacen("rIdX0", "rId1", 1).as_bytes());
}

#[test]
fn existing_display_settings_are_respected() {
    let settings = story_xml("settings", "<w:evenAndOddHeaders/>");
    let xml = document_xml("<w:sectPr><w:titlePg/></w:sectPr>");
    let input = package(&xml, &[("settings", "settings.xml", &settings)]);
    let mut doc = Document::from_bytes(input).unwrap();
    for kind in [First, Even] {
        let index = doc.add_footer(0, kind).unwrap();
        assert!(doc.story_at(index).unwrap().sections()[0].displayed);
    }
    assert_eq!(part(&doc.to_bytes().unwrap(), "word/settings.xml"), settings.as_bytes());
}

#[test]
fn section_reference_changes_invalidate_only_the_owning_paragraph() {
    let opts = ooxml_docx::ReplaceOptions::default();
    for add in [Document::add_header, Document::add_footer] {
        let xml = document_xml(concat!(
            "<w:p><w:r><w:t>other</w:t></w:r></w:p>",
            "<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>owner</w:t></w:r></w:p>",
            "<w:sectPr/>",
        ));
        let mut doc = Document::from_bytes(package(&xml, &[])).unwrap();
        let other = doc.find("other", &opts).unwrap().remove(0);
        for _ in 0..2 {
            let owner = doc.find("owner", &opts).unwrap().remove(0);
            add(&mut doc, 0, Default).unwrap();
            std::assert_matches!(doc.replace_at(&owner, "changed", &opts), Err(Error::StaleMatch));
        }
        doc.replace_at(&other, "changed", &opts).unwrap();

        let xml = xml.replace("<w:sectPr/>", "<w:sectPr><w:sectPrChange/></w:sectPr>");
        let input = package(&xml, &[]);
        let mut doc = Document::from_bytes(input.clone()).unwrap();
        let owner = doc.find("owner", &opts).unwrap().remove(0);
        std::assert_matches!(add(&mut doc, 0, Default), Err(Error::TrackedPropertyChange { .. }));
        assert_eq!(doc.to_bytes().unwrap(), input);
        assert_eq!(doc.generation(owner.para), owner.generation);
    }
}

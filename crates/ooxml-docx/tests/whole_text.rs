//! ADR-0007 §3: whole paragraphs, empty mark inheritance, and simple cells.

mod common;

use std::assert_matches;
use std::path::PathBuf;

use common::{diff_range, document_xml, entries, package};
use ooxml_docx::{CellMerge, CellRef, Container, Document, Error, ParaRef, RunFormatting, StoryIndex, TextOptions};

fn open(body: &str) -> Document {
    Document::from_bytes(package(&document_xml(body), &[])).unwrap()
}

fn para(index: usize) -> ParaRef {
    ParaRef::new(StoryIndex::MAIN, index)
}

fn cell(table: usize, row: usize, cell: usize) -> CellRef {
    CellRef::new(StoryIndex::MAIN, table, row, cell)
}

fn main_xml(doc: &Document) -> String {
    String::from_utf8(doc.package().read_part("word/document.xml").unwrap()).unwrap()
}

fn refuses(doc: &mut Document, edit: impl FnOnce(&mut Document) -> ooxml_docx::Result<()>) -> Error {
    let before = doc.to_bytes().unwrap();
    let generations = doc.paragraphs().map(|p| p.generation()).collect::<Vec<_>>();
    let error = edit(doc).unwrap_err();
    assert_eq!(doc.to_bytes().unwrap(), before);
    assert_eq!(doc.paragraphs().map(|p| p.generation()).collect::<Vec<_>>(), generations);
    error
}

#[test]
fn whole_text_uses_existing_matches_and_is_child_local() {
    let heading = r#"<w:p w:rsidR="abcdef"><w:r><w:rPr><w:b/></w:rPr><w:t>old</w:t><w:lastRenderedPageBreak/></w:r><w:r><w:rPr><w:b/></w:rPr><w:t> text</w:t></w:r></w:p>"#;
    let mut doc = open(&format!("{heading}<w:p><w:r><w:t>untouched</w:t></w:r></w:p>"));
    let before = doc.to_bytes().unwrap();
    let xml_before = main_xml(&doc);
    let old = doc.find("old text", &Default::default()).unwrap();
    doc.set_paragraph_text(para(0), "line\n space\ttab ", &Default::default())
        .unwrap();
    let xml_after = main_xml(&doc);
    assert!(xml_after.contains(r#"<w:rPr><w:b/></w:rPr><w:t>line</w:t><w:br/><w:t xml:space="preserve"> space</w:t><w:tab/><w:t xml:space="preserve">tab </w:t>"#));
    let (start, end, _) = diff_range(xml_before.as_bytes(), xml_after.as_bytes()).unwrap();
    assert!(start >= xml_before.find("<w:t>old").unwrap());
    assert!(end <= xml_before.find("</w:p>").unwrap());
    let bytes = doc.to_bytes().unwrap();
    let unrelated = |bytes: &[u8]| {
        entries(bytes)
            .into_iter()
            .filter(|entry| entry.0 != "word/document.xml")
            .collect::<Vec<_>>()
    };
    assert_eq!(unrelated(&before), unrelated(&bytes));
    assert_eq!(
        Document::from_bytes(bytes.clone()).unwrap().paragraph(0).unwrap().text(),
        "line\n space\ttab "
    );
    let generation = doc.generation(para(0));
    doc.set_paragraph_text(para(0), "line\n space\ttab ", &Default::default())
        .unwrap();
    assert_eq!(doc.to_bytes().unwrap(), bytes);
    assert_eq!(doc.generation(para(0)), generation);
    assert_matches!(doc.replace_at(&old[0], "X", &Default::default()), Err(Error::StaleMatch));
}

#[test]
fn whole_paragraph_keeps_groups_anchors_and_formatting_rules() {
    let mut doc = open(
        r#"<w:p><w:r><w:t>prefix</w:t></w:r><w:hyperlink w:anchor="ref"><w:r><w:t>link</w:t></w:r></w:hyperlink></w:p><w:p><w:hyperlink w:anchor="ref"><w:r><w:t>link</w:t></w:r></w:hyperlink></w:p><w:p><w:r><w:t>A</w:t></w:r><w:bookmarkStart w:id="7" w:name="ref"/><w:r><w:t>B</w:t></w:r><w:bookmarkEnd w:id="7"/></w:p><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>B</w:t></w:r><w:r><w:t>C</w:t></w:r></w:p>"#,
    );
    for (index, reason) in [(0, "MatchCrossesBoundary"), (2, "MarkerInsideMatch"), (3, "MixedFormatting")] {
        assert_matches!(refuses(&mut doc, |d| d.set_paragraph_text(para(index), "new", &Default::default())), Error::ReplaceRefused { refused } if refused[0].reason.kind() == reason);
    }
    doc.set_paragraph_text(para(1), "new", &Default::default()).unwrap();
    assert!(main_xml(&doc).contains(r#"<w:hyperlink w:anchor="ref"><w:r><w:t>new</w:t></w:r></w:hyperlink>"#));
    doc.set_paragraph_text(
        para(3),
        "bold",
        &TextOptions {
            formatting: RunFormatting::FirstRun,
        },
    )
    .unwrap();
    assert!(main_xml(&doc).contains("<w:rPr><w:b/></w:rPr><w:t>bold</w:t>"));
}

#[test]
fn empty_paragraph_copies_and_keeps_the_mark() {
    let prefix = r#"<w:p><w:pPr><w:rPr><w:b/><w:sz w:val="18"/><w:oMath/></w:rPr></w:pPr><w:bookmarkStart w:id="10" w:name="spot"/><w:bookmarkEnd w:id="10"/>"#;
    let mut doc = open(&format!("{prefix}</w:p><w:p/>"));
    let before = doc.to_bytes().unwrap();
    doc.set_paragraph_text(para(0), "", &Default::default()).unwrap();
    assert_eq!(doc.to_bytes().unwrap(), before);
    assert_eq!(doc.generation(para(0)), 0);
    doc.set_paragraph_text(para(0), "new", &Default::default()).unwrap();
    assert!(main_xml(&doc).contains(&format!(
        r#"{prefix}<w:r><w:rPr><w:b/><w:sz w:val="18"/></w:rPr><w:t>new</w:t></w:r></w:p>"#
    )));
    assert_eq!(doc.paragraph(0).unwrap().run(0).unwrap().text(), "new");
    assert_eq!(doc.paragraph(1).unwrap().run_count(), 0);
    assert_ne!(doc.generation(para(0)), 0);
    doc.set_run_text(0, 0, "reindexed").unwrap();
    assert_eq!(doc.paragraph(0).unwrap().text(), "reindexed");
}

#[test]
fn empty_flow_reuses_first_settable_run_and_preserves_zero_width_content() {
    let mut doc = open(r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:lastRenderedPageBreak/></w:r><w:r/></w:p>"#);
    doc.set_paragraph_text(para(0), "new", &Default::default()).unwrap();
    assert_eq!(doc.paragraph(0).unwrap().run_count(), 2);
    assert!(main_xml(&doc).contains("<w:rPr><w:b/></w:rPr><w:lastRenderedPageBreak/><w:t>new</w:t>"));
}

#[test]
fn mark_and_non_text_refusals_are_byte_identical() {
    let mark = |properties: &str| open(&format!("<w:p><w:pPr><w:rPr>{properties}</w:rPr></w:pPr></w:p>"));
    let cases = [
        ("<w:ins/>", "InsideRevision"),
        ("<w:rPrChange/>", "InsideRevision"),
        (
            r#"<q:conflictDel xmlns:q="http://schemas.microsoft.com/office/word/2010/wordml"/>"#,
            "InsideRevision",
        ),
        ("<w:vanish/>", "MarkHidden"),
        ("<w:specVanish/>", "MarkHidden"),
        ("<w:webHidden/>", "MarkHidden"),
        ("<w:fitText/>", "UnsupportedMarkProperties"),
        ("<w:eastAsianLayout/>", "UnsupportedMarkProperties"),
        (r#"<n:foreign xmlns:n="urn:extension"/>"#, "UnsupportedMarkProperties"),
        ("<w:sz/><w:b/>", "UnresolvedSibling"),
        ("<w:oMath/><w:b/>", "UnresolvedSibling"),
        ("<w:sz/><w:sz/>", "DuplicateProperty"),
    ];
    for (property, kind) in cases {
        let err = refuses(&mut mark(property), |d| {
            d.set_paragraph_text(para(0), "new", &Default::default())
        });
        if kind == "UnresolvedSibling" {
            assert_matches!(err, Error::Core(ooxml_core::Error::UnresolvedSibling(_)));
        } else {
            assert_eq!(err.kind(), kind, "{property}: {err:?}");
        }
    }
    for xml in [
        "<w:p><w:hyperlink/></w:p>",
        r#"<w:p><w:fldSimple w:instr="PAGE"/></w:p>"#,
        r#"<w:p><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"/></w:p>"#,
        "<w:p><w:sdt/></w:p>",
        r#"<w:p><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"/></w:p>"#,
        "<w:p><w:r><w:t>old</w:t></w:r><w:r><w:drawing/></w:r></w:p>",
        "<w:p><w:r><w:drawing/></w:r><w:r/></w:p>",
    ] {
        for new in ["", "new"] {
            assert_matches!(
                refuses(&mut open(xml), |d| d.set_paragraph_text(para(0), new, &Default::default())),
                Error::ParagraphNotSimple { .. }
            );
        }
    }
}

#[test]
fn cell_addressing_counts_wrapped_nodes_nested_tables_and_merge_axes() {
    let body = r#"<w:tbl>
        <w:sdt><w:sdtContent><w:tr><w:tc><w:p/></w:tc></w:tr></w:sdtContent></w:sdt>
        <w:tr><w:trPr><w:gridBefore w:val="2"/></w:trPr>
            <w:customXml><w:tc><w:tcPr><w:gridSpan w:val="3"/></w:tcPr><w:p/></w:tc></w:customXml>
            <w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:bookmarkStart w:id="3" w:name="edge"/><w:p/><w:bookmarkEnd w:id="3"/></w:tc>
            <w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>
            <w:tc><w:tcPr><w:hMerge w:val="continue"/></w:tcPr><w:p/></w:tc>
            <w:tc><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/></w:tc>
        </w:tr>
        </w:tbl><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>"#;
    let mut doc = open(body);
    let c = doc.cell_at(cell(0, 1, 0)).unwrap();
    assert_eq!((c.grid_column(), c.grid_span()), (2, 3));
    let c = doc.cell_at(cell(0, 1, 1)).unwrap();
    assert_eq!(
        (c.grid_column(), c.grid_span(), c.vertical_merge()),
        (5, 1, Some(CellMerge::Restart))
    );
    assert_eq!(
        doc.cell_at(cell(0, 1, 3)).unwrap().horizontal_merge(),
        Some(CellMerge::Continue)
    );
    assert_eq!(
        doc.stories()
            .next()
            .unwrap()
            .tables()
            .map(|t| t.row_count())
            .collect::<Vec<_>>(),
        [2, 1, 2]
    );
    assert_eq!(doc.table_row_count(cell(1, 0, 0).table()), Some(1));
    assert_eq!(doc.table_row_count(cell(2, 0, 0).table()), Some(2));
    for (target, kind) in [
        (cell(0, 0, 0), "UnsupportedContext"),
        (cell(0, 1, 0), "UnsupportedContext"),
        (cell(0, 1, 2), "MergedContinuation"),
        (cell(0, 1, 3), "MergedContinuation"),
        (cell(0, 1, 4), "CellNotSimple"),
        (cell(0, 2, 0), "NoSuchCell"),
        (cell(3, 0, 0), "NoSuchTable"),
    ] {
        assert_eq!(
            refuses(&mut doc, |d| d.set_cell_text(target, "new", &Default::default())).kind(),
            kind
        );
    }
    doc.set_cell_text(cell(0, 1, 1), "restart", &Default::default()).unwrap();
    doc.set_cell_text(cell(1, 0, 0), "inside", &Default::default()).unwrap();
    doc.set_cell_text(cell(2, 0, 0), "next", &Default::default()).unwrap();
    let reopened = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    let nested = reopened.paragraphs().find(|paragraph| paragraph.text() == "inside").unwrap();
    assert_eq!(nested.container(), Container::Cell(cell(1, 0, 0)));
    assert!(main_xml(&reopened).contains(
        r#"<w:bookmarkStart w:id="3" w:name="edge"/><w:p><w:r><w:t>restart</w:t></w:r></w:p><w:bookmarkEnd w:id="3"/>"#
    ));
    assert!(
        main_xml(&reopened)
            .contains("<w:tbl><w:tr><w:tc><w:p><w:r><w:t>inside</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>")
    );
    assert!(
        main_xml(&reopened).ends_with(
            "<w:tbl><w:tr><w:tc><w:p><w:r><w:t>next</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl></w:body></w:document>"
        )
    );
}

#[test]
fn fixture_cells_round_trip_or_refuse_unchanged() {
    let mut counts = std::collections::BTreeMap::new();
    for stem in common::ALL {
        let path = PathBuf::from(common::DIR).join(format!("{stem}.docx"));
        let Ok(mut doc) = Document::open(path) else { continue };
        if doc.write_gate_for(ooxml_docx::Operation::Text).is_err() {
            continue;
        }
        let targets: Vec<_> = doc
            .stories()
            .flat_map(|story| {
                let index = story.index();
                story.tables().flat_map(move |table| {
                    (0..table.row_count()).flat_map(move |row| {
                        (0..table.cell_count(row).unwrap())
                            .map(move |cell| CellRef::new(index, table.table_ref().index(), row, cell))
                    })
                })
            })
            .collect();
        let bytes = doc.to_bytes().unwrap();
        let opts = TextOptions::default();
        let mut edited = std::collections::HashSet::new();
        for target in targets {
            let outcome = match doc.set_cell_text(target, "Fixture cell text", &opts) {
                Ok(()) => {
                    edited.insert(target);
                    "Settable"
                }
                Err(e) => {
                    // Isolate every refusal on the original fixture so changes
                    // to other cells cannot mask modifications by this call.
                    let mut original = Document::from_bytes(bytes.clone()).unwrap();
                    let same_error = original.set_cell_text(target, "Fixture cell text", &opts).unwrap_err();
                    assert_eq!(same_error.kind(), e.kind(), "{stem} {target:?}");
                    assert_eq!(original.to_bytes().unwrap(), bytes, "{stem} {target:?}");
                    e.kind()
                }
            };
            *counts.entry(outcome).or_insert(0) += 1;
        }
        if !edited.is_empty() {
            let reopened = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
            for p in reopened.stories().flat_map(|story| story.paragraphs()) {
                if let Some(target) = p.cell_ref()
                    && edited.remove(&target)
                {
                    assert_eq!(p.text(), "Fixture cell text", "{stem} {target:?}");
                }
            }
            assert!(edited.is_empty(), "{stem}: missing cells {edited:?}");
        }
    }
    eprintln!("fixture cell outcomes: {counts:?}");
    assert_eq!(counts.values().sum::<usize>(), 667);
    assert_eq!(counts.get("Settable"), Some(&633));
}

#[test]
fn whole_text_checks_document_and_story_context_before_writing() {
    let mut gated = Document::from_bytes(common::docx("<w:p/>", Some("<w:trackRevisions/>"), None)).unwrap();
    assert_eq!(
        refuses(&mut gated, |d| d.set_paragraph_text(para(0), "no", &Default::default())).kind(),
        "TrackRevisionsOn"
    );

    let body = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p><w:p/><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let mut doc = Document::from_bytes(common::docx(body, None, Some("<w:p/>"))).unwrap();
    assert_matches!(
        refuses(&mut doc, |d| d.set_paragraph_text(para(1), "no", &Default::default())),
        Error::InsideField
    );
    let header = doc
        .stories()
        .find(|s| s.id().kind() == ooxml_docx::StoryKind::Header)
        .unwrap()
        .index();
    let previous_main = main_xml(&doc);
    doc.set_paragraph_text(ParaRef::new(header, 0), "in header", &Default::default())
        .unwrap();
    assert_eq!(main_xml(&doc), previous_main);
    let reopened = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    assert_eq!(reopened.paragraph_at(ParaRef::new(header, 0)).unwrap().text(), "in header");
}

#[test]
fn empty_paragraph_insert_checks_active_revision_ranges() {
    let mut doc = open(
        r#"<w:p><w:moveFromRangeStart w:id="3" w:name="move"/></w:p><w:p><w:moveFromRangeEnd w:id="3"/></w:p><w:p><w:moveFromRangeStart w:id="4" w:name="point"/><w:moveFromRangeEnd w:id="4"/></w:p>"#,
    );
    assert_matches!(
        refuses(&mut doc, |d| d.set_paragraph_text(para(0), "no", &Default::default())),
        Error::InsideRevision { .. }
    );
    doc.set_paragraph_text(para(2), "after the range", &Default::default())
        .unwrap();
    assert_eq!(doc.paragraph(2).unwrap().text(), "after the range");
}

#[test]
fn cell_text_uses_structural_addressing_when_geometry_is_malformed() {
    let mut doc = open(r#"<w:tbl><w:tr><w:trPr><w:gridBefore w:val="unknown"/></w:trPr><w:tc><w:p/></w:tc></w:tr></w:tbl>"#);
    let reference = cell(0, 0, 0);
    assert_matches!(doc.cell_at(reference), Err(Error::InconsistentGrid));
    doc.set_cell_text(reference, "still addressable", &Default::default())
        .unwrap();
    assert_eq!(doc.paragraph(0).unwrap().text(), "still addressable");
}

#[test]
fn empty_cell_mark_and_value_read_back_through_docx_rs() {
    let mut doc = open(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:p><w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:pPr></w:p></w:tc></w:tr></w:tbl>"#,
    );
    doc.set_cell_text(cell(0, 0, 0), "Mark inheritance", &Default::default())
        .unwrap();
    let json = docx_rs::read_docx(&doc.to_bytes().unwrap()).unwrap().json();
    assert!(json.contains("Mark inheritance"));
}

#[test]
fn a_footnote_table_paragraph_exposes_note_identity_and_cell_address() {
    let body = r#"<w:p><w:r><w:footnoteReference w:id="1"/></w:r></w:p>"#;
    let note = format!(
        r#"<w:footnotes xmlns:w="{}"><w:footnote w:id="1"><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl></w:footnote></w:footnotes>"#,
        common::W_NS
    );
    let mut doc = Document::from_bytes(package(&document_xml(body), &[("footnotes", "footnotes.xml", &note)])).unwrap();
    let story = doc
        .stories()
        .find(|story| story.id().kind() == ooxml_docx::StoryKind::Footnotes)
        .unwrap();
    let paragraph = story.paragraph(0).unwrap();
    let address = CellRef::new(story.index(), 0, 0, 0);
    assert_matches!(paragraph.container(), Container::Note { id: Some(id), separator: false, .. } if id == "1");
    assert_eq!(paragraph.cell_ref(), Some(address));
    let reference = paragraph.para_ref();
    doc.set_cell_text(address, "Note table value", &Default::default()).unwrap();
    assert_eq!(doc.paragraph_at(reference).unwrap().text(), "Note table value");
}

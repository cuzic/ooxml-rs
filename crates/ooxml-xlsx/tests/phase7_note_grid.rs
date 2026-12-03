//! ADR-0018 L39–L41: direct legacy notes move with the edited grid.

mod common;

use common::{assert_l1_except, p1, text};
use ooxml_core::{Package, PartNameRequest, Target};
use ooxml_xlsx::{CellIndex, Error, Workbook};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const OTHER: &str = "xl/worksheets/sheet2.xml";
const NOTES: &str = "xl/comments1.xml";
const VML: &str = "xl/drawings/vmlDrawing1.vml";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SML: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const ANCHOR: &str = " 1, 21, 1, 31,\r\n    5, 22, 5, 32 ";

fn comments(reference: &str, duplicate: bool) -> String {
    let note = |value| {
        format!("<comment ref='{reference}' authorId='0'><text><t>{value}</t></text></comment>")
    };
    format!(
        "<comments xmlns='{SML}'>\r\n<authors><author>A</author></authors><commentList>{}{}</commentList>\r\n</comments>",
        note("Preserve &amp; text"),
        if duplicate {
            note("Second")
        } else {
            String::new()
        }
    )
}

fn shape(row: u32, col: u32, anchor: &str, object: &str, id: u32) -> String {
    format!(
        "<v:shape id='_x0000_s{id}'>\r\n <x:ClientData ObjectType='{object}'><x:MoveWithCells/><x:SizeWithCells>False</x:SizeWithCells><x:Anchor>{anchor}</x:Anchor><x:Row> {row} </x:Row><x:Column> {col} </x:Column></x:ClientData></v:shape>"
    )
}

fn book(comments: &str, shapes: &str, shared: bool) -> Vec<u8> {
    let mut pkg = Package::from_bytes(p1::book(&[("Data", ""), ("Other", "")], "", "")).unwrap();
    let vml = format!(
        "<xml xmlns:v='urn:schemas-microsoft-com:vml' xmlns:x='urn:schemas-microsoft-com:office:excel'>\r\n<!-- keep -->{shapes}</xml>"
    );
    for (name, ct, bytes) in [
        (
            NOTES,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml",
            comments.as_bytes(),
        ),
        (
            VML,
            "application/vnd.openxmlformats-officedocument.vmlDrawing",
            vml.as_bytes(),
        ),
    ] {
        pkg.add_part(PartNameRequest::Exact(name.into()), ct, bytes.to_vec())
            .unwrap();
    }
    pkg.add_relationship(
        Some(SHEET),
        &format!("{REL}/comments"),
        Target::Part(NOTES.into()),
    )
    .unwrap();
    let drawing = format!("{REL}/vmlDrawing");
    let rel = pkg
        .add_relationship(Some(SHEET), &drawing, Target::Part(VML.into()))
        .unwrap();
    let sheet = String::from_utf8(pkg.read_part(SHEET).unwrap()).unwrap();
    let sheet = sheet.replace(
        "</worksheet>",
        &format!("<legacyDrawing xmlns:r='{REL}' r:id='{rel}'/></worksheet>"),
    );
    pkg.set_part(SHEET, sheet.into_bytes()).unwrap();
    if shared {
        pkg.add_relationship(Some(OTHER), &drawing, Target::Part(VML.into()))
            .unwrap();
    }
    pkg.to_bytes().unwrap()
}

#[test]
fn row_insert_and_column_delete_keep_note_markup_and_offset_fields() {
    let input = book(
        &comments("C3", true),
        &shape(2, 2, ANCHOR, "Note", 1025),
        false,
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    assert_eq!(
        sheet
            .insert_rows(2, 2)
            .unwrap()
            .rewritten
            .iter()
            .filter(|item| item.part == NOTES)
            .count(),
        2
    );
    sheet.delete_cols(0, 1).unwrap();
    let changed = wb.to_bytes().unwrap();
    assert_l1_except(&input, &changed, &[SHEET, NOTES, VML]);
    assert_eq!(
        text(&changed, NOTES),
        text(&input, NOTES).replace("ref='C3'", "ref='B5'")
    );
    let expected = text(&input, VML)
        .replace(
            " 1, 21, 1, 31,\r\n    5, 22, 5, 32 ",
            " 0, 21, 1, 31,\r\n    4, 22, 7, 32 ",
        )
        .replace("<x:Row> 2 ", "<x:Row> 4 ")
        .replace("<x:Column> 2 ", "<x:Column> 1 ");
    assert_eq!(text(&changed, VML), expected);
    let mut reopened = Workbook::from_bytes(changed).unwrap();
    let notes = reopened
        .worksheet_mut("Data")
        .unwrap()
        .note_positions()
        .unwrap();
    assert_eq!(notes, vec![CellIndex::parse("B5").unwrap(); 2]);
}

#[test]
fn insert_then_delete_restore_original_note_and_box_bytes() {
    let input = book(
        &comments("C3", false),
        &shape(2, 2, ANCHOR, "Note", 1025),
        false,
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    sheet.insert_rows(0, 2).unwrap();
    sheet.delete_rows(0, 2).unwrap();
    let out = wb.to_bytes().unwrap();
    assert_eq!(text(&out, NOTES), text(&input, NOTES));
    assert_eq!(text(&out, VML), text(&input, VML));
    let mut other = wb.worksheet_mut("Other").unwrap();
    other.insert_cols(0, 1).unwrap();
    assert_eq!(text(&wb.to_bytes().unwrap(), VML), text(&input, VML));
}

#[test]
fn affected_unsupported_shapes_and_ambiguous_ownership_refuse_atomically() {
    let note = shape(2, 2, ANCHOR, "Note", 1025);
    let cases = [
        (
            shape(2, 2, ANCHOR, "Pict", 1026),
            "missing or ambiguous VML note shape",
        ),
        (
            note.clone() + &shape(2, 2, ANCHOR, "Note", 1026),
            "missing or ambiguous VML note shape",
        ),
        (note.clone() + &shape(8, 8, ANCHOR, "Pict", 1026), "anchor"),
        (note.clone() + &shape(8, 8, ANCHOR, "Note", 1026), "anchor"),
        (
            format!("<v:group>{note}</v:group>"),
            "missing or ambiguous VML note shape",
        ),
        (
            format!(
                "<mc:AlternateContent xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'><mc:Fallback>{note}</mc:Fallback></mc:AlternateContent>"
            ),
            "missing or ambiguous VML note shape",
        ),
    ];
    for (vml, expected) in cases {
        let input = book(&comments("C3", false), &vml, false);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(wb.worksheet_mut("Data").unwrap().insert_rows(0, 1),
            Err(Error::StructureBlocked { part, place }) if part == VML && place == expected);
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
    let shared_vml = book(&comments("C3", false), &note, true);
    let mut pkg = Package::from_bytes(book(&comments("C3", false), &note, false)).unwrap();
    pkg.add_relationship(
        Some(OTHER),
        &format!("{REL}/comments"),
        Target::Part(NOTES.into()),
    )
    .unwrap();
    let shared_notes = pkg.to_bytes().unwrap();
    for (input, shared) in [(shared_vml, VML), (shared_notes, NOTES)] {
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(wb.worksheet_mut("Data").unwrap().insert_rows(0, 1),
            Err(Error::PartNotEditable { part, reason }) if part == shared && reason == "part ownership is ambiguous");
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
}

#[test]
fn deleting_note_or_either_corner_and_pushing_a_corner_off_sheet_are_atomic() {
    let input = book(
        &comments("C3", false),
        &shape(2, 2, ANCHOR, "Note", 1025),
        false,
    );
    for row in [1, 2, 5] {
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(
            wb.worksheet_mut("Data").unwrap().delete_rows(row, 1),
            Err(Error::StructureBlocked { .. })
        );
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
    let anchor = ANCHOR.replace("5, 32", "1048575, 32");
    let input = book(
        &comments("C3", false),
        &shape(2, 2, &anchor, "Note", 1025),
        false,
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    std::assert_matches!(
        wb.worksheet_mut("Data").unwrap().insert_rows(0, 1),
        Err(Error::ShiftOffSheet { .. })
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn note_added_in_the_same_session_moves_and_removes_after_reopen() {
    let start = CellIndex::parse("D5").unwrap();
    let end = CellIndex::parse("F7").unwrap();
    let mut book = Workbook::new().unwrap();
    let mut sheet = book.worksheet().unwrap();
    sheet
        .add_note(start, ooxml_xlsx::Note::new("text"))
        .unwrap();
    sheet.insert_rows(0, 2).unwrap();
    sheet.insert_cols(0, 2).unwrap();
    let mut reopened = Workbook::from_bytes(book.to_bytes().unwrap()).unwrap();
    let mut sheet = reopened.worksheet().unwrap();
    assert_eq!(sheet.note_text(end).unwrap().as_deref(), Some("text"));
    assert!(!sheet.note_box_fields(end).unwrap().is_empty());
    sheet.remove_note(end).unwrap();
    assert!(sheet.note_box_fields(end).unwrap().is_empty());
}

#[test]
fn existing_note_fixtures_keep_refusing_unsupported_edits() {
    for (source, index, kind, expected_place) in [
        (
            "poi/51850.xlsx",
            1,
            "UnrewritableReference",
            "dataValidation",
        ),
        ("poi/bug66827.xlsx", 0, "StructureBlocked", "anchor"),
        (
            "poi/64759.xlsx",
            0,
            "StructureBlocked",
            "threaded comment fallback",
        ),
    ] {
        // Normalize pre-existing ZIP envelope differences before testing refusal.
        let input = Workbook::from_bytes(common::read(source))
            .unwrap()
            .to_bytes()
            .unwrap();
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        let mut sheet = wb.worksheet_by_index(index).unwrap();
        assert!(!sheet.note_positions().unwrap().is_empty(), "{source}");
        let error = sheet.insert_rows(0, 1).unwrap_err();
        assert_eq!(error.kind(), kind, "{source}");
        let place = match error {
            Error::UnrewritableReference { location, .. } => location,
            Error::StructureBlocked { place, .. } => place,
            error => panic!("{source}: {error:?}"),
        };
        assert_eq!(place, expected_place, "{source}");
        assert!(wb.to_bytes().unwrap() == input, "{source}");
    }
}

#[cfg(feature = "fault-injection")]
#[test]
fn failing_after_note_parts_are_applied_poisons_the_workbook() {
    use ooxml_xlsx::ApplyStep;
    let input = book(
        &comments("C3", false),
        &shape(2, 2, ANCHOR, "Note", 1025),
        false,
    );
    let mut wb = Workbook::from_bytes(input).unwrap();
    wb.inject_apply_failure(ApplyStep::Target);
    std::assert_matches!(
        wb.worksheet_mut("Data").unwrap().insert_rows(0, 1),
        Err(Error::Poisoned(_))
    );
    std::assert_matches!(wb.to_bytes(), Err(Error::Poisoned(_)));
}

#[test]
fn inserting_between_note_and_box_moves_only_the_box() {
    let anchor = " 3, 21, 3, 31, 5, 22, 5, 32 ";
    let input = book(
        &comments("C3", false),
        &shape(2, 2, anchor, "Note", 1025),
        false,
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let mut sheet = wb.worksheet_mut("Data").unwrap();
    sheet.insert_rows(3, 2).unwrap();
    sheet.delete_rows(10, 1).unwrap();
    let after = wb.to_bytes().unwrap();
    assert_eq!(text(&after, NOTES), text(&input, NOTES));
    assert_eq!(
        text(&after, VML),
        text(&input, VML).replace(anchor, " 3, 21, 5, 31, 5, 22, 7, 32 ")
    );
}

#[test]
fn unusual_unaffected_anchor_leaves_prior_grid_behavior_intact() {
    let anchors = [
        "1, 15.5, 0, 2, 3, 15, 4, 4",
        "1, 15, 0, 2, <!-- keep -->3, 15, 4, 4",
    ];
    for anchor in anchors {
        let input = book(
            &comments("A1", false),
            &shape(0, 0, anchor, "Note", 1025),
            false,
        );
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        wb.worksheet_mut("Data")
            .unwrap()
            .insert_rows(100, 1)
            .unwrap();
        let after = wb.to_bytes().unwrap();
        assert_l1_except(&input, &after, &[SHEET]);
    }
}

#[test]
fn a_thread_position_is_enough_to_block_a_box_only_move() {
    let thread_id = "{157E3577-FE2A-405F-AE72-F7B42253EF31}";
    for uid in [
        None,
        Some(thread_id),
        Some("{BB755AF2-0493-4CF0-836D-7F7B65C04CC9}"),
    ] {
        let mut notes = comments("C3", false);
        if let Some(uid) = uid {
            notes = notes.replace("<comment ref=", &format!("<comment xmlns:xr='http://schemas.microsoft.com/office/spreadsheetml/2014/revision' xr:uid='{uid}' ref="));
        }
        let anchor = "3, 21, 3, 31, 5, 22, 5, 32";
        let mut pkg =
            Package::from_bytes(book(&notes, &shape(2, 2, anchor, "Note", 1025), false)).unwrap();
        let part = "xl/threadedComments/threadedComment1.xml";
        pkg.add_part(
            PartNameRequest::Exact(part.into()),
            "application/vnd.ms-excel.threadedcomments+xml",
            format!("<ThreadedComments xmlns='http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments'><threadedComment ref='C3' id='{thread_id}'/></ThreadedComments>").into_bytes(),
        ).unwrap();
        pkg.add_relationship(
            Some(SHEET),
            "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment",
            Target::Part(part.into()),
        )
        .unwrap();
        let input = pkg.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(wb.worksheet_mut("Data").unwrap().insert_rows(3, 1),
            Err(Error::StructureBlocked { part, place }) if part == NOTES && place == "threaded comment fallback");
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
}

#[test]
fn column_refusals_keep_the_archive_identical() {
    let input = book(
        &comments("C3", false),
        &shape(2, 2, ANCHOR, "Note", 1025),
        false,
    );
    for col in [1, 2, 5] {
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(
            wb.worksheet_mut("Data").unwrap().delete_cols(col, 1),
            Err(Error::StructureBlocked { .. })
        );
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
    let input = book(
        &comments("C3", false),
        &shape(2, 2, &ANCHOR.replace("5, 22", "16383, 22"), "Note", 1025),
        false,
    );
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    std::assert_matches!(
        wb.worksheet_mut("Data").unwrap().insert_cols(0, 1),
        Err(Error::ShiftOffSheet { .. })
    );
    assert_eq!(wb.to_bytes().unwrap(), input);
}

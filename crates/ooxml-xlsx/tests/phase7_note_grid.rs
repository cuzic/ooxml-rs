//! ADR-0018 L39–L43: direct legacy notes and threaded-comment insertions.

mod common;

use common::{assert_l1_except, p1, text};
use ooxml_core::{Package, PartNameRequest, Target};
use ooxml_xlsx::{CellIndex, Error, SheetRef, Workbook};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const OTHER: &str = "xl/worksheets/sheet2.xml";
const NOTES: &str = "xl/comments1.xml";
const THREADS: &str = "xl/threadedComments/threadedComment1.xml";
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

const ROOT_ID: &str = "{157E3577-FE2A-405F-AE72-F7B42253EF31}";
const REPLY_ID: &str = "{BB755AF2-0493-4CF0-836D-7F7B65C04CC9}";

fn threaded_book() -> Vec<u8> {
    let notes = comments("C3", false)
        .replace("<author>A", &format!("<author>tc={ROOT_ID}"))
        .replace(
            "<comment ref=",
            &format!("<comment xmlns:xr='http://schemas.microsoft.com/office/spreadsheetml/2014/revision' xr:uid='{ROOT_ID}' ref="),
        );
    let mut pkg =
        Package::from_bytes(book(&notes, &shape(2, 2, ANCHOR, "Note", 1025), false)).unwrap();
    pkg.add_part(
        PartNameRequest::Exact(THREADS.into()),
        "application/vnd.ms-excel.threadedcomments+xml",
        format!("<ThreadedComments xmlns='http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments'>\r\n<threadedComment ref='C3' id='{ROOT_ID}'><text>Keep &amp; root</text></threadedComment>\r\n<threadedComment ref='C3' id='{REPLY_ID}' parentId='{ROOT_ID}'><text>Keep reply</text></threadedComment>\r\n</ThreadedComments>").into_bytes(),
    )
    .unwrap();
    pkg.add_relationship(
        Some(SHEET),
        "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment",
        Target::Part(THREADS.into()),
    )
    .unwrap();
    pkg.to_bytes().unwrap()
}

#[test]
fn both_insertions_move_thread_replies_fallback_and_vml_with_only_local_byte_changes() {
    let input = threaded_book();
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let mut ws = wb.worksheet_mut("Data").unwrap();
    let row = ws.insert_rows(2, 2).unwrap();
    let col = ws.insert_cols(0, 1).unwrap();
    for (report, before, after) in [(row, "C3", "C5"), (col, "C5", "D5")] {
        let thread_edits: Vec<_> = report
            .rewritten
            .iter()
            .filter(|edit| edit.part == THREADS)
            .collect();
        assert_eq!(thread_edits.len(), 2);
        assert!(
            thread_edits
                .iter()
                .all(|edit| edit.location == "threadedComment@ref"
                    && edit.before == before
                    && edit.after == after)
        );
    }
    let after = wb.to_bytes().unwrap();
    assert_l1_except(&input, &after, &[SHEET, NOTES, THREADS, VML]);
    for part in [NOTES, THREADS] {
        assert_eq!(
            text(&after, part),
            text(&input, part).replace("ref='C3'", "ref='D5'")
        );
    }
    assert_eq!(
        text(&after, VML),
        text(&input, VML)
            .replace(ANCHOR, " 2, 21, 1, 31,\r\n    6, 22, 7, 32 ")
            .replace("<x:Row> 2 ", "<x:Row> 4 ")
            .replace("<x:Column> 2 ", "<x:Column> 3 ")
    );
    let reopened = Workbook::from_bytes(after.clone()).unwrap();
    assert_eq!(reopened.to_bytes().unwrap(), after);
}

#[test]
fn real_mixed_note_and_thread_fixture_moves_both_representations() {
    let input = common::read("poi/64759.xlsx");
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    wb.worksheet_by_index(0).unwrap().insert_rows(0, 1).unwrap();
    let after = wb.to_bytes().unwrap();
    assert_l1_except(&input, &after, &[SHEET, NOTES, THREADS, VML]);
    assert_eq!(
        text(&after, THREADS),
        text(&input, THREADS).replace(r#"ref="C2""#, r#"ref="C3""#)
    );
    assert_eq!(
        text(&after, NOTES),
        text(&input, NOTES)
            .replace(r#"ref="C2""#, r#"ref="C3""#)
            .replace(r#"ref="B3""#, r#"ref="B4""#)
    );
}

#[test]
fn inconsistent_thread_and_fallback_identity_refuse_atomically() {
    let input = threaded_book();
    for (part, old, new, place) in [
        (
            THREADS,
            format!("parentId='{ROOT_ID}'"),
            format!("parentId='{REPLY_ID}'"),
            "threaded comment parent",
        ),
        (
            THREADS,
            format!("id='{REPLY_ID}'"),
            format!("id='{ROOT_ID}'"),
            "duplicate threaded comment id",
        ),
        (
            THREADS,
            format!("ref='C3' id='{REPLY_ID}'"),
            format!("ref='C4' id='{REPLY_ID}'"),
            "threaded comment parent",
        ),
        (
            THREADS,
            format!(" parentId='{ROOT_ID}'"),
            String::new(),
            "multiple threads match the cell",
        ),
        (
            NOTES,
            format!("xr:uid='{ROOT_ID}'"),
            format!("xr:uid='{REPLY_ID}'"),
            "threaded comment fallback identity",
        ),
        (
            NOTES,
            format!("tc={ROOT_ID}"),
            format!("tc={REPLY_ID}"),
            "threaded comment fallback identity",
        ),
    ] {
        let mut pkg = Package::from_bytes(input.clone()).unwrap();
        let xml = text(&input, part);
        assert!(xml.contains(&old));
        pkg.set_part(part, xml.replace(&old, &new).into_bytes())
            .unwrap();
        let input = pkg.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        let error = wb
            .worksheet_mut("Data")
            .unwrap()
            .insert_rows(0, 1)
            .unwrap_err();
        match error {
            Error::StructureBlocked {
                part: found,
                place: detail,
            }
            | Error::PartNotEditable {
                part: found,
                reason: detail,
            } => {
                assert_eq!((found.as_str(), detail.as_str()), (part, place));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
}

#[test]
fn deleting_before_or_at_a_threaded_comment_refuses_atomically() {
    let input = threaded_book();
    for row in [0, 2] {
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(
            wb.worksheet_mut("Data").unwrap().delete_rows(row, 1),
            Err(Error::StructureBlocked { .. })
        );
        assert_eq!(wb.to_bytes().unwrap(), input);
    }
}

#[test]
fn public_thread_writer_can_reply_at_the_moved_cell_after_reopen() {
    use ooxml_xlsx::{Comment, PersonId};

    let old = CellIndex::parse("E5").unwrap();
    let new = CellIndex::parse("F6").unwrap();
    let mut wb = Workbook::new().unwrap();
    let person = wb.person("Author", PersonId::None).unwrap();
    let mut ws = wb.worksheet().unwrap();
    ws.add_comment(old, Comment::new("Root").by(&person))
        .unwrap();
    ws.reply(old, Comment::new("Reply").by(&person)).unwrap();
    let before = wb.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(before.clone()).unwrap();
    let mut ws = wb.worksheet().unwrap();
    ws.insert_rows(0, 1).unwrap();
    ws.insert_cols(0, 1).unwrap();
    let moved = wb.to_bytes().unwrap();
    assert_l1_except(&before, &moved, &[SHEET, NOTES, THREADS, VML]);
    assert_eq!(
        text(&moved, THREADS),
        text(&before, THREADS).replace(r#"ref="E5""#, r#"ref="F6""#)
    );
    let mut reopened = Workbook::from_bytes(moved).unwrap();
    let author = reopened.person("Author", PersonId::None).unwrap();
    reopened
        .worksheet()
        .unwrap()
        .reply(new, Comment::new("Reply after move").by(&author))
        .unwrap();
}

#[test]
fn ambiguous_thread_part_ownership_or_compatibility_markup_refuses_atomically() {
    let input = threaded_book();
    for owner in [SHEET, OTHER] {
        let mut pkg = Package::from_bytes(input.clone()).unwrap();
        let relationship = if owner == SHEET {
            "http://schemas.microsoft.com/office/2017/10/relationships/ambiguousThread"
        } else {
            "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment"
        };
        pkg.add_relationship(Some(owner), relationship, Target::Part(THREADS.into()))
            .unwrap();
        let input = pkg.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        std::assert_matches!(wb.worksheet_mut("Data").unwrap().insert_cols(0, 1),
            Err(Error::PartNotEditable { part, .. }) if part == THREADS);
        assert_eq!(wb.to_bytes().unwrap(), input);
    }

    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    let wrapped = text(&input, THREADS).replace(
        "<text>Keep reply</text>",
        "<mc:AlternateContent xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'><mc:Fallback><text>Keep reply</text></mc:Fallback></mc:AlternateContent>",
    );
    pkg.set_part(THREADS, wrapped.into_bytes()).unwrap();
    let input = pkg.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    std::assert_matches!(wb.worksheet_mut("Data").unwrap().insert_cols(0, 1),
        Err(Error::StructureBlocked { part, place }) if part == THREADS && place == "wrapped threaded comment");
    assert_eq!(wb.to_bytes().unwrap(), input);
}

#[test]
fn orphan_fallback_marker_refuses_insertion_but_keeps_legacy_deletion_behavior() {
    let notes = comments("C3", false).replace("<author>A", &format!("<author>tc={ROOT_ID}"));
    let input = book(&notes, &shape(2, 2, ANCHOR, "Note", 1025), false);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    std::assert_matches!(wb.worksheet_mut("Data").unwrap().insert_rows(0, 1),
        Err(Error::StructureBlocked { part, place })
            if part == NOTES && place == "threaded comment fallback has no thread");
    assert_eq!(wb.to_bytes().unwrap(), input);

    // The note and both corners survive deletion before them.
    wb.worksheet_mut("Data").unwrap().delete_rows(0, 1).unwrap();
    let after = wb.to_bytes().unwrap();
    assert_eq!(text(&after, NOTES), notes.replace("ref='C3'", "ref='C2'"));
    assert_eq!(
        text(&after, VML),
        text(&input, VML)
            .replace(ANCHOR, " 1, 21, 0, 31,\r\n    5, 22, 4, 32 ")
            .replace("<x:Row> 2 ", "<x:Row> 1 ")
    );
}

/// #867 (`features.rs`, an unparsable VML part): a VML part of another sheet that is not XML is
/// passed over, so a grid edit of a sheet that does not own it goes ahead and leaves it alone.
#[test]
fn an_unparsable_vml_of_another_sheet_does_not_block_a_grid_edit() {
    let input = book(&comments("B2", false), "<v:shape id='_x0000_s1025'>", false);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    wb.worksheet_mut("Other").unwrap().insert_rows(0, 1).unwrap();
    let out = wb.to_bytes().unwrap();
    assert_eq!(text(&out, VML), text(&input, VML));
    assert_l1_except(&input, &out, &[OTHER]);
}

/// #921 (`Identities::prepare`): copying a sheet that has no VML does not read the VML of other
/// sheets, so an unparsable one (no `o:idmap` to recover) does not block the copy.
#[test]
fn copying_a_sheet_without_vml_ignores_another_sheets_unparsable_vml() {
    let input = book(&comments("B2", false), "<v:shape id='_x0000_s1025'>", false);
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    wb.copy_sheet(SheetRef::Name("Other"), "Copy", 2).unwrap();
    assert_eq!(text(&wb.to_bytes().unwrap(), VML), text(&input, VML));
}

/// #958 m2: a grid edit beside a note added since the last save gives what it gives after a save.
#[test]
fn a_row_and_column_delete_outside_a_session_note_do_not_depend_on_a_save() {
    let run = |saved: bool| {
        let mut book = Workbook::new().unwrap();
        book.worksheet()
            .unwrap()
            .add_note(CellIndex::parse("F9").unwrap(), ooxml_xlsx::Note::new("text"))
            .unwrap();
        if saved {
            book = Workbook::from_bytes(book.to_bytes().unwrap()).unwrap();
        }
        let mut sheet = book.worksheet().unwrap();
        sheet.delete_rows(0, 2).unwrap();
        sheet.delete_cols(0, 2).unwrap();
        let mut reopened = Workbook::from_bytes(book.to_bytes().unwrap()).unwrap();
        reopened.worksheet().unwrap().note_positions().unwrap()
    };
    assert_eq!(run(false), vec![CellIndex::parse("D7").unwrap()]);
    assert_eq!(run(false), run(true));
}

/// #958 m1/m4: a new note replaces the sheet's VML. An edit that would rewrite a control's `FmlaLink`
/// in it is refused (`StructureBlocked`), changes nothing, and is refused the same way after a save.
#[test]
fn a_fmlalink_edit_is_refused_the_same_with_or_without_a_session_note_save() {
    let control = "<v:shape id='_x0000_s1030'><x:ClientData ObjectType='Checkbox'><x:FmlaLink>Data!$A$5</x:FmlaLink></x:ClientData></v:shape>";
    let input = book(&comments("C3", false), &(shape(2, 2, ANCHOR, "Note", 1025) + control), false);
    let run = |saved: bool, moving: bool| {
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        wb.worksheet_mut("Data")
            .unwrap()
            .add_note(CellIndex::parse("H9").unwrap(), ooxml_xlsx::Note::new("new"))
            .unwrap();
        if saved {
            wb = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
        }
        let before = wb.to_bytes().unwrap();
        let mut sheet = wb.worksheet_mut("Data").unwrap();
        let r = if moving {
            sheet.move_range(ooxml_xlsx::CellRange::parse("A5").unwrap(), 2, 0, false).map(drop)
        } else {
            sheet.insert_rows(0, 1).map(drop)
        };
        let err = r.expect_err("refused");
        assert_eq!(wb.to_bytes().unwrap(), before, "Err => byte-identical");
        format!("{err:?}")
    };
    for moving in [false, true] {
        let (fresh, saved) = (run(false, moving), run(true, moving));
        assert_eq!(fresh, saved);
        assert!(fresh.contains("FmlaLink"), "{fresh}");
        assert!(fresh.contains("StructureBlocked"), "{fresh}");
    }
}

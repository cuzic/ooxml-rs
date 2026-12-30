//! Barrier ops, part 2 (ADR-0024 §4.1, J1c2): sparklines, notes, threaded
//! comments, images, tables, page breaks, panes, sheet view/state/protection,
//! workbook protection. Fixed cases with oracle 1's pre-save assertions
//! ([`Pair`]), `Err` => byte-identical, replay, and a `save()` round trip
//! compared with the sequential output in P.

use crate::lib_journal::BarrierMutant;
use super::barrier::{assert_replays, barrier, barrier_seqs, refuse};
use super::fixtures::oracle_workbook;
use super::*;
use crate::lib_journal::op::{BarrierCall, UNSUPPORTED};
use crate::{
    Anchor, CellRange, Col, Image, Note, SheetProtection, SheetState, SparklineGroup, SparklineType,
    Table, TableStyle, Total, WorkbookProtection,
};

fn base() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

/// A 1x1 PNG header (the crate reads only the size).
pub(crate) fn png() -> Vec<u8> {
    let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
    b.extend_from_slice(b"IHDR");
    b.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0, 0, 0, 0]);
    b.extend_from_slice(&[0, 0, 0, 0]);
    b.extend_from_slice(b"IEND");
    b.extend_from_slice(&[0, 0, 0, 0]);
    b
}

/// The shape ids of a sheet's first two images.
pub(crate) const IMAGE_IDS: [u32; 2] = [2, 3];

pub(crate) fn on(sheet: usize, call: BarrierCall) -> OpInput {
    barrier(sheet, None, call)
}

pub(crate) fn cell_call(a1: &str, call: BarrierCall) -> OpInput {
    barrier(0, Some(a1), call)
}

pub(crate) fn spark(entries: &[(&str, &str)]) -> OpInput {
    let mut g = SparklineGroup::new(SparklineType::Column);
    for (d, s) in entries {
        g = g.add(*d, *s);
    }
    on(0, BarrierCall::AddSparklines(g))
}

pub(crate) fn table(range: &str, f: impl FnOnce(Table) -> Table) -> OpInput {
    table_on(0, range, f)
}

pub(crate) fn table_on(sheet: usize, range: &str, f: impl FnOnce(Table) -> Table) -> OpInput {
    on(sheet, BarrierCall::AddTable(f(Table::new(CellRange::parse(range).unwrap()))))
}

pub(crate) fn image(at: &str) -> OpInput {
    let anchor = Anchor::one_cell(at_marker(at), crate::Size::Natural);
    on(0, BarrierCall::InsertImage(anchor, Image::from_bytes(png()).unwrap()))
}

fn at_marker(a1: &str) -> crate::Marker {
    let c = at(a1);
    crate::Marker::from(c)
}

/// The Journal's output of `ops` and the sequential one agree in P.
fn save_matches(base: &[u8], ops: &[OpInput]) {
    let mut seq = Workbook::from_bytes(base.to_vec()).unwrap();
    let mut j = Journal::open(base.to_vec()).unwrap();
    for op in ops {
        crate::lib_journal::op::apply_seq(&mut seq, op).unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
        j.append(Api::Native, op.clone()).unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    }
    let out = j.save().expect("a save");
    let (a, b) = (project(&seq.to_bytes().unwrap()), project(&out));
    if let Some(d) = first_diff(&a, &b) {
        panic!("the saved bytes differ from the sequential ones in P at {d}\nops: {ops:#?}");
    }
}

#[test]
fn c01_sparklines() {
    let mut p = Pair::new(&base());
    p.step(spark(&[("D1", "Sheet1!A1:C1"), ("D2", "Sheet1!A2:C2")])).unwrap();
    p.step(spark(&[("E1", "Sheet2!A1:A1")])).unwrap();
    assert!(matches!(refuse(&mut p, spark(&[])), Error::InvalidSparklineGroup));
    assert!(matches!(
        refuse(&mut p, spark(&[("D3", "A1:C1")])),
        Error::InvalidFormula { .. }
    ));
    p.finish();
    assert_eq!(barrier_seqs(&p.j), vec![1, 2]);
    assert_eq!(p.j.open_snapshots(), 0, "a sparkline writes no cell");
    assert_replays(&mut p);
}

#[test]
fn c02_notes_add_set_text_remove_and_their_refusals() {
    let mut p = Pair::new(&base());
    let note = |t: &str| Note::new(t).author("Ana");
    p.step(cell_call("C3", BarrierCall::AddNote(note("hello")))).unwrap();
    p.step(cell_call("D10", BarrierCall::AddNote(note("far")))).unwrap();
    p.step(cell_call("C3", BarrierCall::SetNoteText("changed".into()))).unwrap();
    // a second note on a cell, a text for a missing note, a bad cell
    let e = refuse(&mut p, cell_call("C3", BarrierCall::AddNote(note("again"))));
    assert!(matches!(e, Error::NoteExists), "{e:?}");
    assert!(matches!(
        refuse(&mut p, cell_call("A1", BarrierCall::SetNoteText("x".into()))),
        Error::NoSuchNote
    ));
    assert!(matches!(refuse(&mut p, cell_call("A1", BarrierCall::RemoveNote)), Error::NoSuchNote));
    p.step(cell_call("D10", BarrierCall::RemoveNote)).unwrap();
    p.finish();
    assert_eq!(barrier_seqs(&p.j), vec![1, 2, 3, 4]);
    // a note writes no cell, and the anchor cell is not a target
    assert_eq!(p.j.open_snapshots(), 0);
    assert_replays(&mut p);
}

/// Threaded comments: `remove_comment_thread` is a barrier op (refused here:
/// there is no thread); `add_comment` and `reply` draw a random id and the
/// clock, so a replay could not rebuild them: Unsupported.
#[test]
fn c03_comment_thread_removal_and_the_unsupported_adds() {
    let mut p = Pair::new(&base());
    assert!(matches!(
        refuse(&mut p, cell_call("C3", BarrierCall::RemoveCommentThread)),
        Error::NoSuchNote
    ));
    for op in ["add_comment", "reply"] {
        unsupported(&mut p, on(0, BarrierCall::Unsupported(op)), op);
    }
    p.finish();
}

/// `Err` => byte-identical for an Unsupported call; no seq is consumed.
fn unsupported(p: &mut Pair, input: OpInput, op: &str) {
    let before = state_of_journal(&p.j);
    let e = p.j.append(Api::Native, input.clone()).expect_err("an Unsupported call");
    let JournalError::Unsupported { op: got, reason } = e else {
        panic!("{input:?}: {e:?}")
    };
    assert!(op == got || got.ends_with("_salted_by_os"), "{op} vs {got}");
    assert!(!reason.is_empty());
    assert_eq!(state_of_journal(&p.j), before, "{input:?}: an Unsupported call changed the Journal");
}

#[test]
fn c04_images_insert_remove_and_refusals() {
    // the shape ids `insert_image` hands out, read from a scratch workbook
    let mut scratch = Workbook::from_bytes(base()).unwrap();
    let mut ids = Vec::new();
    for _ in 0..2 {
        let anchor = Anchor::one_cell(at_marker("E2"), crate::Size::Natural);
        let img = Image::from_bytes(png()).unwrap();
        ids.push(scratch.worksheet_by_index(0).unwrap().insert_image(anchor, &img).unwrap());
    }
    assert_eq!(ids, [IMAGE_IDS[0], IMAGE_IDS[1]]);
    let mut p = Pair::new(&base());
    p.step(image("E2")).unwrap();
    p.step(image("A8")).unwrap();
    p.step(on(0, BarrierCall::RemoveImage(IMAGE_IDS[0]))).unwrap();
    assert!(matches!(refuse(&mut p, on(0, BarrierCall::RemoveImage(99))), Error::NoSuchImage { .. }));
    p.finish();
    assert_eq!(barrier_seqs(&p.j), vec![1, 2, 3]);
    assert_eq!(p.j.open_snapshots(), 0);
    assert_replays(&mut p);
}

/// A table writes its header, totals and calculated cells: those are targets.
#[test]
fn c05_table_targets_and_content() {
    let mut p = Pair::new(&base());
    // E1:E4 with a totals row: header E1, totals E4 (a SUBTOTAL formula)
    p.step(table("E1:E4", |t| {
        t.columns([Col::new("Amount").total(Total::Sum)]).totals_row(true)
    }))
    .unwrap();
    p.finish();
    let (e1, e4) = (p.j.cell_key(0, at("E1")), p.j.cell_key(0, at("E4")));
    assert_eq!(p.j.open_snapshots(), 2, "the header and the totals cell");
    let mut changed = p.j.changed_cells();
    changed.sort();
    assert_eq!(changed, vec![e1, e4]);
    assert!(matches!(p.j.snapshot_node(&e1), Some(None)), "E1 was missing");
    assert_replays(&mut p);
}

/// A header that already holds its text is skipped by the call; its snapshot
/// is taken (a superset target) and is not changed.
#[test]
fn c06_table_over_an_existing_header_text() {
    let mut p = Pair::new(&base());
    // B1 is the shared string "x"; B2 is empty, B3 absent
    p.step(table("B1:B3", |t| t)).unwrap();
    p.finish();
    assert_eq!(p.j.open_snapshots(), 1);
    assert!(p.j.changed_cells().is_empty(), "the text B1 held is the text the call wanted");
    assert_replays(&mut p);
}

#[test]
fn c07_table_refusals_remove_style_and_filter_button() {
    let mut p = Pair::new(&base());
    // A1 is a number: not a header text
    assert!(matches!(
        refuse(&mut p, table("A1:A3", |t| t)),
        Error::HeaderNotText(_)
    ));
    // the merge B4:C4
    assert!(matches!(refuse(&mut p, table("B4:C5", |t| t.header_row(false))), Error::TableRange { .. }));
    p.step(table("E1:F4", |t| t.name("Sales"))).unwrap();
    assert!(matches!(
        refuse(&mut p, table("F2:G4", |t| t.header_row(false))),
        Error::TableRange { .. }
    ));
    assert!(matches!(
        refuse(&mut p, table("H1:H3", |t| t.name("sales"))),
        Error::NameInUse { .. }
    ));
    p.step(on(0, BarrierCall::SetTableStyle("Sales".into(), Some(TableStyle::Medium(2)), [true, false, true, false])))
        .unwrap();
    p.step(on(0, BarrierCall::SetTableFilterButton("Sales".into(), 1, false))).unwrap();
    assert!(matches!(
        refuse(&mut p, on(0, BarrierCall::SetTableFilterButton("Sales".into(), 9, false))),
        Error::NoSuchTable(_)
    ));
    assert!(matches!(
        refuse(&mut p, on(0, BarrierCall::SetTableStyle("Nope".into(), None, [false; 4]))),
        Error::NoSuchTable(_)
    ));
    p.step(on(0, BarrierCall::RemoveTable("Sales".into()))).unwrap();
    assert!(matches!(
        refuse(&mut p, on(0, BarrierCall::RemoveTable("Sales".into()))),
        Error::NoSuchTable(_)
    ));
    p.finish();
    // the header cells of Sales stay (remove_table leaves cells intact)
    assert_eq!(p.j.changed_cells().len(), 2);
    assert_replays(&mut p);
}

#[test]
fn c08_page_breaks() {
    let mut p = Pair::new(&base());
    p.step(on(0, BarrierCall::AddRowBreak(3))).unwrap();
    p.step(on(0, BarrierCall::AddRowBreak(3))).unwrap(); // already there: Ok(false)
    p.step(on(0, BarrierCall::AddColBreak(2))).unwrap();
    p.step(on(0, BarrierCall::AddRowBreakSpan(8, 1, 4))).unwrap();
    assert!(matches!(refuse(&mut p, on(0, BarrierCall::AddRowBreak(0))), Error::InvalidSetting { .. }));
    assert!(matches!(refuse(&mut p, on(0, BarrierCall::AddColBreak(0))), Error::InvalidSetting { .. }));
    assert!(matches!(
        refuse(&mut p, on(0, BarrierCall::AddRowBreakSpan(5, 4, 1))),
        Error::InvalidSetting { .. }
    ));
    p.finish();
    assert_eq!(barrier_seqs(&p.j), vec![1, 2, 3, 4]);
    assert_replays(&mut p);
}

#[test]
fn c09_panes_and_the_sheet_view() {
    let mut p = Pair::new(&base());
    assert!(matches!(refuse(&mut p, on(0, BarrierCall::FreezePanes(0, 0))), Error::NothingToFreeze));
    p.step(on(0, BarrierCall::FreezePanes(1, 2))).unwrap();
    p.step(on(0, BarrierCall::Unfreeze)).unwrap();
    p.step(on(0, BarrierCall::Unfreeze)).unwrap(); // no pane: Ok(false)
    p.step(on(0, BarrierCall::SplitPanes(1800.0, 0.0))).unwrap();
    assert!(matches!(refuse(&mut p, on(0, BarrierCall::SplitPanes(-1.0, 0.0))), Error::InvalidSetting { .. }));
    p.step(on(
        0,
        BarrierCall::ViewSelection(Some("A1".into()), Some("B2".into()), Some("topRight".into())),
    ))
    .unwrap();
    assert!(matches!(
        refuse(&mut p, on(0, BarrierCall::ViewSelection(None, None, Some("middle".into())))),
        Error::InvalidSetting { .. }
    ));
    assert!(matches!(refuse(&mut p, on(0, BarrierCall::Zoom(5))), Error::InvalidSetting { .. }));
    p.step(on(0, BarrierCall::Zoom(150))).unwrap();
    p.step(on(
        1,
        BarrierCall::ViewDisplay(Some(120), Some(false), Some(false), Some(true), Some("pageBreakPreview".into())),
    ))
    .unwrap();
    p.step(on(0, BarrierCall::ShowGridlines(false))).unwrap();
    p.step(on(1, BarrierCall::RightToLeft(true))).unwrap();
    p.finish();
    assert_eq!(p.j.open_snapshots(), 0);
    assert_replays(&mut p);
}

#[test]
fn c10_sheet_state() {
    let mut p = Pair::new(&base());
    p.step(on(1, BarrierCall::SetSheetState(SheetState::Hidden))).unwrap();
    // the last visible sheet cannot be hidden
    assert!(matches!(
        refuse(&mut p, on(0, BarrierCall::SetSheetState(SheetState::VeryHidden))),
        Error::LastVisibleSheet
    ));
    p.step(on(1, BarrierCall::SetSheetState(SheetState::VeryHidden))).unwrap();
    p.step(on(1, BarrierCall::SetSheetState(SheetState::Visible))).unwrap();
    p.step(on(0, BarrierCall::SetSheetState(SheetState::Hidden))).unwrap();
    p.finish();
    assert_replays(&mut p);
    // a sheet out of range is refused before anything is touched
    let before = state_of_journal(&p.j);
    let e = p.j.append(Api::Native, on(9, BarrierCall::SetSheetState(SheetState::Hidden)));
    assert!(matches!(e, Err(JournalError::Op(_))), "{e:?}");
    assert_eq!(state_of_journal(&p.j), before);
}

#[test]
fn c11_sheet_and_workbook_protection() {
    let mut p = Pair::new(&base());
    p.step(on(0, BarrierCall::ProtectSheet(SheetProtection::new()))).unwrap();
    p.step(on(
        1,
        BarrierCall::ProtectSheet(SheetProtection::new().password("pw").with_salt([7; 16])),
    ))
    .unwrap();
    p.step(on(0, BarrierCall::UnprotectSheet)).unwrap();
    p.step(on(0, BarrierCall::UnprotectSheet)).unwrap(); // none: Ok(false)
    p.step(on(0, BarrierCall::ProtectWorkbook(WorkbookProtection::default()))).unwrap();
    p.step(on(
        0,
        BarrierCall::ProtectWorkbook(WorkbookProtection::default().password("pw").with_salt([1; 16])),
    ))
    .unwrap();
    // workbook scope: the sheet index is ignored, as add_differential_format's
    let mut far = on(0, BarrierCall::UnprotectWorkbook);
    *far.ts_sheet_mut() = 99;
    p.step(far).unwrap();
    p.step(on(0, BarrierCall::UnprotectWorkbook)).unwrap();
    p.finish();
    let log = p.j.log();
    assert!(matches!(
        log.last().unwrap().ts_op(),
        crate::lib_journal::op::Op::Barrier { sheet: None, .. }
    ));
    assert_replays(&mut p);
}

/// A SHA-512 password with no salt draws an OS salt: a replay would differ.
#[test]
fn c12_unsalted_passwords_and_the_listed_calls_are_unsupported() {
    let mut p = Pair::new(&base());
    unsupported(
        &mut p,
        on(0, BarrierCall::ProtectSheet(SheetProtection::new().password("pw"))),
        "protect_sheet_salted_by_os",
    );
    unsupported(
        &mut p,
        on(0, BarrierCall::ProtectWorkbook(WorkbookProtection::default().password("pw"))),
        "protect_workbook_salted_by_os",
    );
    // the workbook's empty password is not `None` (it still draws a salt): M1
    unsupported(
        &mut p,
        on(0, BarrierCall::ProtectWorkbook(WorkbookProtection::default().password(""))),
        "protect_workbook_salted_by_os",
    );
    p.step(on(0, BarrierCall::ProtectWorkbook(WorkbookProtection::default().password("").with_salt([5; 16]))))
        .unwrap();
    // the legacy hash and the sheet's empty password (`None`) are deterministic
    p.step(on(0, BarrierCall::ProtectSheet(SheetProtection::new().password("pw").legacy_hash())))
        .unwrap();
    p.step(on(0, BarrierCall::ProtectSheet(SheetProtection::new().password(""))))
        .unwrap();
    for (op, _) in UNSUPPORTED {
        unsupported(&mut p, on(0, BarrierCall::Unsupported(op)), op);
    }
    // no seq was consumed: the next op is the next after the accepted ones
    let n = p.j.next_seq();
    p.step(on(0, BarrierCall::AddRowBreak(2))).unwrap();
    assert_eq!(p.j.next_seq(), n + 1);
    p.finish();
    assert_replays(&mut p);
}

/// The brief's `save()` round trip: everything, then P(save) = P(sequential).
#[test]
fn c13_save_round_trip_matches_the_sequential_output() {
    let ops = vec![
        spark(&[("D1", "Sheet1!A1:C1")]),
        cell_call("C3", BarrierCall::AddNote(Note::new("n").author("Ana"))),
        image("E2"),
        table("G1:G4", |t| t.columns([Col::new("Amount").total(Total::Sum)]).totals_row(true)),
        on(0, BarrierCall::SetTableStyle("Table1".into(), Some(TableStyle::Medium(2)), [true; 4])),
        on(0, BarrierCall::AddRowBreak(3)),
        on(0, BarrierCall::FreezePanes(1, 1)),
        on(0, BarrierCall::Zoom(120)),
        on(1, BarrierCall::SetSheetState(SheetState::Hidden)),
        on(0, BarrierCall::ProtectSheet(SheetProtection::new())),
        on(0, BarrierCall::ProtectWorkbook(WorkbookProtection::default())),
        num("G2", 4.0),
    ];
    save_matches(&base(), &ops);
    // and each op alone, so a failure names it
    for op in ops.iter().filter(|o| !matches!(&o.ts_kind(), OpKind::Barrier { call: BarrierCall::SetTableStyle(..), .. })) {
        save_matches(&base(), std::slice::from_ref(op));
    }
}

fn scenario(m: Option<BarrierMutant>) {
    let mut p = Pair::new(&base());
    *p.j.ts_barrier_mutant_mut() = m;
    p.step(table("E1:E4", |t| t.columns([Col::new("A").total(Total::Sum)]).totals_row(true)))
        .unwrap();
    assert_eq!(p.j.open_snapshots(), 2, "header and totals are targets");
    assert_eq!(p.j.changed_cells().len(), 2);
    p.step(on(0, BarrierCall::AddRowBreak(3))).unwrap();
    p.step(on(0, BarrierCall::ProtectWorkbook(WorkbookProtection::default()))).unwrap();
    assert_eq!(barrier_seqs(&p.j), vec![1, 2, 3]);
    let e = p
        .j
        .append(Api::Native, on(0, BarrierCall::ProtectSheet(SheetProtection::new().password("pw"))));
    assert!(matches!(e, Err(JournalError::Unsupported { .. })), "{e:?}");
    p.finish();
    assert_replays(&mut p);
}

#[test]
fn the_part_two_scenario_passes_without_a_mutant() {
    scenario(None);
}

fn killed(m: BarrierMutant) {
    let r = std::panic::catch_unwind(|| scenario(Some(m)));
    assert!(r.is_err(), "{m:?} survived");
}

#[test]
fn mutant_table_no_targets_is_killed() {
    killed(BarrierMutant::TableNoTargets);
}

#[test]
fn mutant_unsalted_password_accepted_is_killed() {
    killed(BarrierMutant::AllowUnsalted);
}

#[test]
fn mutant_no_barrier_key_is_killed_by_part_two() {
    killed(BarrierMutant::NoKey);
}

/// m1: a Base with a threaded comment, so `remove_comment_thread` is accepted.
pub(crate) fn thread_base() -> Vec<u8> {
    let mut wb = Workbook::from_bytes(base()).unwrap();
    let who = wb.person("Ana", crate::PersonId::None).unwrap();
    wb.worksheet_by_index(0)
        .unwrap()
        .add_comment(at("B2"), crate::Comment::new("hi").by(&who))
        .unwrap();
    wb.to_bytes().unwrap()
}

#[test]
fn c14_remove_comment_thread_is_accepted_replayed_and_saved() {
    let thread = thread_base();
    let mut p = Pair::new(&thread);
    // a thread's note cannot be edited as a legacy note
    assert!(matches!(
        refuse(&mut p, cell_call("B2", BarrierCall::SetNoteText("x".into()))),
        Error::ThreadedComment
    ));
    p.step(cell_call("B2", BarrierCall::RemoveCommentThread)).unwrap();
    p.step(cell_call("B2", BarrierCall::AddNote(Note::new("n").author("Ana")))).unwrap();
    p.finish();
    assert_eq!(p.j.open_snapshots(), 0);
    assert_replays(&mut p);
    save_matches(
        &thread,
        &[
            cell_call("B2", BarrierCall::RemoveCommentThread),
            cell_call("B2", BarrierCall::AddNote(Note::new("n").author("Ana"))),
        ],
    );
}

#[test]
fn supplying_a_formula_result_is_unsupported() {
    let mut p = Pair::new(&base());
    assert!(UNSUPPORTED.iter().any(|(op, _)| *op == "with_result"));
    unsupported(&mut p, on(0, BarrierCall::Unsupported("with_result")), "with_result");
}

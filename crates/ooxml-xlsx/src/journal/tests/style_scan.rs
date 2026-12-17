//! The style scan memo (ADR-0024, "the save's style refresh reads only re-rendered parts"):
//! a save's `refresh_styles_registry` takes the scan of every part whose text is still the
//! Base's from what the last save read, and reads the rest. Every activation that used the
//! memo is compared with a whole scan in tests (`VERIFY_SCAN_MEMO`); the mutants below turn
//! that comparison off and check the kept registry against a whole scan here.

use super::fixtures::{custom_styles, package, plain};
use super::*;
use crate::journal::SavePolicy;
use crate::journal::commit::SaveMutant;
use crate::registry::styles::{SCAN_DELTA_HITS, SCAN_MEMO_HITS, Styles, VERIFY_SCAN_MEMO};

fn base() -> Vec<u8> {
    let sheet = |v: u32| format!(r#"<sheetData><row r="1"><c r="A1"><v>{v}</v></c><c r="B1" s="1"><v>2</v></c></row></sheetData>"#);
    package(&[("Sheet1", sheet(1)), ("Sheet2", sheet(5))], &[plain("x")], None, &custom_styles(false))
}

fn on(sheet: usize, row: u32, col: u32, call: CellCall) -> OpInput {
    OpInput { sheet, kind: OpKind::Cell { at: CellIndex { row, col }, call } }
}

fn put(j: &mut Journal, op: OpInput) {
    j.append(Api::Native, op).unwrap_or_else(|e| panic!("{e:?}"));
}

/// The shadow's style registry against a whole scan of the shadow (under `Rebase` the registry
/// the save refreshed is kept).
fn registry_is_a_whole_scan(j: &mut Journal) -> bool {
    let kept = j.shadow.registries.styles.as_ref().map(Styles::dump);
    let fresh = Styles::activate(&mut j.shadow).ok().map(|s| s.dump());
    kept == fresh
}

/// A session of saves in both policies: with the memo on (the default verification compares
/// each activation that used it with a whole scan), the bytes equal a session without the memo,
/// and the memo is taken for the parts the session left alone.
#[test]
fn saves_with_the_scan_memo_equal_saves_without_it() {
    for policy in [SavePolicy::Rebase, SavePolicy::Reopen] {
        let run = |memo: bool| {
            let mut j = Journal::open(base()).unwrap();
            j.set_save_policy(policy);
            let mut out = Vec::new();
            let hits = SCAN_MEMO_HITS.get();
            // the open's memo too
            if !memo {
                j.style_scan = None;
            }
            put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
            out.push(j.save().unwrap());
            for (sheet, call) in [
                (0, CellCall::Fill(red())),
                (1, CellCall::Number(9.0)),
                (1, CellCall::String("numFmtId=\"900\" dxfId=\"7\"".into())),
                (0, CellCall::Font(italic())),
            ] {
                if !memo {
                    j.style_scan = None;
                }
                put(&mut j, on(sheet, 2, 1, call));
                out.push(j.save().unwrap());
                assert!(registry_is_a_whole_scan(&mut j) || policy == SavePolicy::Reopen, "{policy:?}");
            }
            (out, SCAN_MEMO_HITS.get() - hits)
        };
        let (with, hits) = run(true);
        let (without, none) = run(false);
        assert!(with == without, "{policy:?}: the memo changes the output");
        assert_eq!(none, 0, "{policy:?}");
        assert!(hits > 0, "{policy:?}: the memo was never taken");
    }
}

/// A failed save leaves no memo: the next save reads every part.
#[test]
#[cfg(feature = "fault-injection")]
fn a_failed_save_leaves_no_scan_memo() {
    use crate::journal::commit::SaveStep;
    let mut j = Journal::open(base()).unwrap();
    put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
    j.save().unwrap();
    assert!(j.style_scan.is_some());
    put(&mut j, on(0, 1, 0, CellCall::Fill(red())));
    let before = j.base().clone();
    j.save_fault = Some((SaveStep::Serialize, false));
    assert!(j.save().is_err());
    assert!(j.base() == &before, "Err => byte-identical");
    assert!(j.style_scan.is_none());
}

/// The session the mutants are run in (`Rebase`): a styled `Sheet1` saved, then `mid` (which
/// may fail a save and leave `Sheet1` as the Base has it), then a last save; whether every
/// registry the saves kept equals a whole scan.
fn kept_registries_are_whole_scans(mutant: Option<SaveMutant>, fail_one: bool) -> bool {
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let mut j = Journal::open(base()).unwrap();
    j.mutant = mutant;
    let mut ok = true;
    put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
    j.save().unwrap();
    ok &= registry_is_a_whole_scan(&mut j);
    // a new `xf` on `Sheet1`: its largest `s` goes up
    put(&mut j, on(0, 1, 0, CellCall::Fill(red())));
    if fail_one {
        #[cfg(feature = "fault-injection")]
        {
            j.save_fault = Some((crate::journal::commit::SaveStep::Serialize, false));
            assert!(j.save().is_err());
            // back to the Base: `Sheet1` reads the Base's text again
            let mark = j.commit_mark;
            j.truncate(mark).unwrap();
        }
        put(&mut j, on(1, 3, 0, CellCall::Number(3.0)));
    }
    j.save().unwrap();
    ok &= registry_is_a_whole_scan(&mut j);
    VERIFY_SCAN_MEMO.set(verify);
    ok
}

#[test]
fn the_session_keeps_whole_scans() {
    assert!(kept_registries_are_whole_scans(None, false));
    #[cfg(feature = "fault-injection")]
    assert!(kept_registries_are_whole_scans(None, true));
}

/// Mutant: the memo is taken for an edited part (the restyled `Sheet1`).
#[test]
fn mutant_scan_memo_for_an_edited_part_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleScanReusesEdited);
    assert!(!kept_registries_are_whole_scans(None, false));
}

/// Mutant: a failed save leaves the memo of the output it did not publish; after a truncate
/// `Sheet1` reads the Base's text, which the memo does not describe.
#[test]
#[cfg(feature = "fault-injection")]
fn mutant_scan_memo_kept_after_a_failed_save_is_killed() {
    assert!(!kept_registries_are_whole_scans(Some(SaveMutant::KeepScanMemoOnError), true));
}

/// A Base for the style delta: `Sheet1` has its largest `s` (3) on `B1` and a smaller one on `C2`.
fn delta_base() -> Vec<u8> {
    let s1 = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="3"><v>2</v></c></row><row r="2"><c r="C2" s="1"><v>3</v></c></row><row r="3"><c r="A3"><v>4</v></c></row></sheetData>"#;
    let s2 = r#"<sheetData><row r="1"><c r="A1" s="2"><v>5</v></c></row></sheetData>"#;
    package(&[("Sheet1", s1.into()), ("Sheet2", s2.into())], &[plain("x")], None, &custom_styles(false))
}

fn rows(kind: crate::journal::ids::StepKind, at: u32) -> OpInput {
    OpInput { sheet: 0, kind: OpKind::Structural { axis: crate::journal::ids::Axis::Row, kind, at, count: 1 } }
}

/// Edits of the sheet the memo describes, one per save, in both policies. Every activation that
/// used the memo (and the edits) is compared with a whole scan (`VERIFY_SCAN_MEMO`); the output
/// equals a session without the memo, and the delta was taken.
#[test]
fn edited_sheet_saves_with_the_style_delta_equal_saves_without_the_memo() {
    use crate::journal::ids::StepKind;
    let ops = || {
        vec![
            on(0, 2, 0, CellCall::Number(9.0)),
            // a new largest `s` (a session `xf`)
            on(0, 2, 1, CellCall::Fill(red())),
            on(0, 4, 0, CellCall::String("<c s=\"99\"/> numFmtId=\"900\"".into())),
            rows(StepKind::Insert, 1),
            on(0, 0, 2, CellCall::StyleIndex(1)),
            // the cell that holds the largest `s` loses it: a whole read
            on(0, 0, 1, CellCall::StyleIndex(0)),
            rows(StepKind::Delete, 0),
            on(0, 6, 3, CellCall::Formula("1+1".into())),
            // every row re-rendered: the largest `s` removed and added back (the delta)
            rows(StepKind::Insert, 0),
        ]
    };
    for policy in [SavePolicy::Rebase, SavePolicy::Reopen] {
        let run = |memo: bool| {
            let mut j = Journal::open(delta_base()).unwrap();
            j.set_save_policy(policy);
            let hits = SCAN_DELTA_HITS.get();
            let mut out = vec![j.save().unwrap()];
            for op in ops() {
                if !memo {
                    j.style_scan = None;
                }
                put(&mut j, op);
                out.push(j.save().unwrap());
                assert!(registry_is_a_whole_scan(&mut j) || policy == SavePolicy::Reopen, "{policy:?}");
            }
            (out, SCAN_DELTA_HITS.get() - hits)
        };
        let (with, hits) = run(true);
        let (without, none) = run(false);
        assert!(with == without, "{policy:?}: the style delta changes the output");
        assert_eq!(none, 0, "{policy:?}");
        assert!(hits >= 3, "{policy:?}: the style delta was taken {hits} times");
    }
}

/// `Rebase`, verification off: a first save (the memo), `op` on `Sheet1`, a save; whether the
/// kept registry equals a whole scan, and how often the delta was taken.
fn kept_after(op: OpInput) -> (bool, usize) {
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let mut j = Journal::open(delta_base()).unwrap();
    put(&mut j, on(1, 3, 0, CellCall::Number(1.0)));
    j.save().unwrap();
    let hits = SCAN_DELTA_HITS.get();
    put(&mut j, op);
    j.save().unwrap();
    let ok = registry_is_a_whole_scan(&mut j);
    VERIFY_SCAN_MEMO.set(verify);
    (ok, SCAN_DELTA_HITS.get() - hits)
}

/// The cases the mutants below break: the row that holds the largest `s` deleted (a gap of the
/// source), and the cell that holds it restyled to `s="0"` (its source tag). Both fall back to a
/// whole read; a write that removes nothing at the maximum takes the delta.
#[test]
fn the_style_delta_falls_back_when_the_maximum_is_removed() {
    use crate::journal::ids::StepKind;
    assert_eq!(kept_after(rows(StepKind::Delete, 0)), (true, 0));
    assert_eq!(kept_after(on(0, 0, 1, CellCall::StyleIndex(0))), (true, 0));
    assert_eq!(kept_after(on(0, 1, 2, CellCall::StyleIndex(0))), (true, 1));
    assert_eq!(kept_after(on(0, 0, 1, CellCall::Number(7.0))), (true, 1));
}

/// Mutant: a removed `s` equal to the memo's maximum passes.
#[test]
fn mutant_style_delta_removed_at_the_maximum_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleDeltaRemovedAtMax);
    assert!(!kept_after(on(0, 0, 1, CellCall::StyleIndex(0))).0);
}

/// PR #609 open question 1: an edit that re-renders the cell holding the largest `s` (`B1`, 3)
/// removes it and writes it back; `added` reaches the memo's maximum, so the delta is exact.
/// A restyle of that cell below the maximum (removed 3, added 2) still reads the whole sheet.
#[test]
fn the_style_delta_is_taken_when_added_reaches_the_maximum() {
    use crate::journal::ids::StepKind;
    assert_eq!(kept_after(rows(StepKind::Insert, 0)), (true, 1));
    assert_eq!(kept_after(on(0, 0, 1, CellCall::String("y".into()))), (true, 1));
    assert_eq!(kept_after(on(0, 0, 1, CellCall::StyleIndex(2))), (true, 0));
}

/// Mutant: `added` one below the maximum counts as reaching it (the restyle to `s="2"`).
#[test]
fn mutant_style_delta_added_below_the_maximum_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleDeltaAddedBelowMax);
    assert!(!kept_after(on(0, 0, 1, CellCall::StyleIndex(2))).0);
}

/// Mutant: only `added` above the maximum reaches it; correct, but the insert reads the whole sheet.
#[test]
fn mutant_style_delta_added_above_the_maximum_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleDeltaAddedAboveMax);
    assert_ne!(kept_after(rows(crate::journal::ids::StepKind::Insert, 0)).1, 1);
}

/// A source without SML `s` (memo maximum `None`): a deleted row holds a foreign `c s="9"`, which
/// the lexical reader counts as removed and the census does not; the result is `added` (none).
#[test]
fn the_style_delta_without_a_source_maximum_is_added() {
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let s1 = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><x:c xmlns:x="urn:x" s="9"/><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData>"#;
    let base = package(&[("Sheet1", s1.into())], &[plain("x")], None, &custom_styles(false));
    let mut wb = crate::workbook::Workbook::from_bytes(base).unwrap();
    let (_, memo) = Styles::activate_with(&mut wb, None).unwrap();
    wb.worksheet_by_index(0).unwrap().delete_rows(1, 1).unwrap();
    let hits = SCAN_DELTA_HITS.get();
    let (with, with_scan) = Styles::activate_with(&mut wb, Some(&memo)).unwrap();
    let hits = SCAN_DELTA_HITS.get() - hits;
    let (whole, whole_scan) = Styles::activate_with(&mut wb, None).unwrap();
    VERIFY_SCAN_MEMO.set(verify);
    assert!(with.dump() == whole.dump() && with_scan == whole_scan);
    assert_eq!(hits, 1);
}

/// Mutant: the source content a node no longer writes (a deleted row) is not read.
#[test]
fn mutant_style_delta_ignoring_gaps_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleDeltaIgnoresGaps);
    assert!(!kept_after(rows(crate::journal::ids::StepKind::Delete, 0)).0);
}

/// Mutant: the source tag of a re-rendered node (a restyled cell) is not read.
#[test]
fn mutant_style_delta_ignoring_the_old_tag_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleDeltaIgnoresOldTag);
    assert!(!kept_after(on(0, 0, 1, CellCall::StyleIndex(0))).0);
}

/// PR #605 round 1, m1: a part a registry plan re-registered is detached, so its clean tree is
/// not its original bytes; the memo of those bytes (here with a larger `s` and `numFmtId` than
/// the new tree has) must not be taken for it.
#[test]
fn the_scan_memo_is_not_taken_for_a_detached_part() {
    assert!(detached_scan_is_whole());
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::ScanMemoIgnoresDetached);
    assert!(!detached_scan_is_whole());
}

fn detached_scan_is_whole() -> bool {
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let sheet2 = "xl/worksheets/sheet2.xml";
    let s2 = r#"<sheetData><row r="1"><c r="A1" s="3" numFmtId="300"><v>5</v></c></row></sheetData>"#;
    let base = package(&[("Sheet1", "<sheetData/>".into()), ("Sheet2", s2.into())], &[plain("x")], None, &custom_styles(false));
    let mut wb = crate::workbook::Workbook::from_bytes(base).unwrap();
    let (_, memo) = Styles::activate_with(&mut wb, None).unwrap();
    let doc = ooxml_core::XmlDocument::parse(br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" s="1"><v>5</v></c></row></sheetData></worksheet>"#).unwrap();
    let mut plan = ooxml_core::RegistryPlan::new(&wb.pkg);
    plan.stage_part(&wb.pkg, sheet2, doc).unwrap();
    wb.pkg.apply(plan).unwrap();
    assert!(wb.pkg.is_detached(sheet2) && wb.pkg.state(sheet2) == Some(ooxml_core::PartStateKind::Parsed { dirty: false }));
    let (with, with_scan) = Styles::activate_with(&mut wb, Some(&memo)).unwrap();
    let (whole, whole_scan) = Styles::activate_with(&mut wb, None).unwrap();
    VERIFY_SCAN_MEMO.set(verify);
    with.dump() == whole.dump() && with_scan == whole_scan
}

/// PR #609 round 1, m1: `Sheet1` has its largest `style` (2) on `col` B, above every cell's `s`.
fn col_base() -> Vec<u8> {
    let s1 = r#"<cols><col min="2" max="2" width="10" style="2" customWidth="1"/></cols><sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="C1" s="1"><v>2</v></c></row></sheetData>"#;
    let s2 = r#"<sheetData><row r="1"><c r="A1" s="1"><v>5</v></c></row></sheetData>"#;
    package(&[("Sheet1", s1.into()), ("Sheet2", s2.into())], &[plain("x")], None, &custom_styles(false))
}

/// Verification off: a scan (the memo), `edit` of `Sheet1`, an activation with the memo;
/// whether it equals a whole scan, and how often the delta was taken.
fn col_edit_scan_is_whole(edit: impl FnOnce(&mut crate::Worksheet<'_>)) -> (bool, usize) {
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let mut wb = crate::workbook::Workbook::from_bytes(col_base()).unwrap();
    let (_, memo) = Styles::activate_with(&mut wb, None).unwrap();
    edit(&mut wb.worksheet_by_index(0).unwrap());
    let hits = SCAN_DELTA_HITS.get();
    let (with, with_scan) = Styles::activate_with(&mut wb, Some(&memo)).unwrap();
    let hits = SCAN_DELTA_HITS.get() - hits;
    let (whole, whole_scan) = Styles::activate_with(&mut wb, None).unwrap();
    VERIFY_SCAN_MEMO.set(verify);
    (with.dump() == whole.dump() && with_scan == whole_scan, hits)
}

/// Deleting the `col` that holds the maximum falls back (mutant B: removed text ignores `col`);
/// a new `col` above the maximum takes the delta and counts it (mutant E: `added` ignores `col`).
#[test]
fn the_style_delta_reads_col_style() {
    assert_eq!(col_edit_scan_is_whole(|ws| _ = ws.delete_cols(1, 1).unwrap()), (true, 0));
    assert_eq!(col_edit_scan_is_whole(|ws| ws.set_column_style_index(4, 4, 3).unwrap()), (true, 1));
}

/// Column edits through the Journal, verification on: each activation that used the memo is
/// compared with a whole scan.
#[test]
fn column_edits_save_with_the_style_delta_verified() {
    use crate::journal::ids::{Axis, StepKind};
    let cols = |kind, at| OpInput { sheet: 0, kind: OpKind::Structural { axis: Axis::Col, kind, at, count: 1 } };
    for policy in [SavePolicy::Rebase, SavePolicy::Reopen] {
        let mut j = Journal::open(col_base()).unwrap();
        j.set_save_policy(policy);
        j.save().unwrap();
        let hits = SCAN_DELTA_HITS.get();
        for op in [
            OpInput { sheet: 0, kind: OpKind::Cols { first: 5, last: 5, call: crate::journal::op::ColCall::Width(20.0) } },
            cols(StepKind::Insert, 0),
            on(0, 0, 4, CellCall::Number(3.0)),
            cols(StepKind::Delete, 2),
        ] {
            put(&mut j, op);
            j.save().unwrap();
            assert!(registry_is_a_whole_scan(&mut j) || policy == SavePolicy::Reopen, "{policy:?}");
        }
        assert!(SCAN_DELTA_HITS.get() > hits, "{policy:?}: the style delta was never taken");
    }
}

/// ADR-0024, "the save serializes an edited sheet once": under `Rebase` the refresh runs on the
/// rebased shadow and reads each re-rendered part from its source, the output's text
/// (`VERIFY_SERIALIZE_ONCE` compares that text with the tree serialized when the output's memo was
/// taken). A session of edits (writes, a session `xf`, scan text, structural ops) gives the same
/// outputs, the same kept registries and the same memos as the order before (the refresh before
/// the serialization), with the memo and without it.
#[test]
fn the_deferred_refresh_equals_the_refresh_before_the_serialization() {
    use crate::journal::commit::{DEFERRED_REFRESHES, SERIALIZE_ONCE};
    use crate::journal::ids::StepKind;
    let ops = || {
        vec![
            on(0, 0, 0, CellCall::Font(bold())),
            on(0, 2, 0, CellCall::Number(9.0)),
            on(0, 2, 1, CellCall::Fill(red())),
            on(1, 4, 0, CellCall::String("<c s=\"99\"/> numFmtId=\"900\" dxfId=\"7\"".into())),
            rows(StepKind::Insert, 1),
            on(0, 0, 1, CellCall::StyleIndex(0)),
            rows(StepKind::Delete, 0),
            on(0, 6, 3, CellCall::Formula("1+1".into())),
            rows(StepKind::Insert, 0),
        ]
    };
    for memo in [true, false] {
        let run = |once: bool| {
            let was = SERIALIZE_ONCE.replace(once);
            let mut j = Journal::open(delta_base()).unwrap();
            let deferred = DEFERRED_REFRESHES.get();
            let mut out = vec![j.save().unwrap()];
            let mut kept = Vec::new();
            for op in ops() {
                if !memo {
                    j.style_scan = None;
                }
                put(&mut j, op);
                out.push(j.save().unwrap());
                kept.push((j.shadow.registries.styles.as_ref().map(Styles::dump), j.style_scan.clone()));
                assert!(registry_is_a_whole_scan(&mut j));
            }
            SERIALIZE_ONCE.set(was);
            (out, kept, DEFERRED_REFRESHES.get() - deferred)
        };
        let (once, once_kept, deferred) = run(true);
        let (twice, twice_kept, none) = run(false);
        assert!(once == twice, "memo {memo}: the output changed");
        assert!(once_kept == twice_kept, "memo {memo}: the kept registry or memo changed");
        assert_eq!((deferred, none), (ops().len(), 0), "memo {memo}");
    }
}

/// Mutant: the refresh of the rebased shadow takes the Base's memo; the restyled `Sheet1` (a new
/// `xf`, a larger `s`) is read from the stale entry.
#[test]
fn mutant_refresh_taking_the_base_memo_is_killed() {
    assert!(!kept_registries_are_whole_scans(Some(SaveMutant::RefreshTakesBaseMemo), false));
}

/// Mutant: the output's memo is taken before C5 and C7 change the trees (the written cell grows
/// `dimension` and takes its canonical form); `VERIFY_SERIALIZE_ONCE` finds the rebased source
/// differs from the tree serialized then. Without the verification the save goes through.
#[test]
fn mutant_output_memo_before_c7_is_caught_by_the_verification() {
    use crate::journal::commit::VERIFY_SERIALIZE_ONCE;
    let s1 = r#"<dimension ref="A1:B1"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><v>2</v></c></row></sheetData>"#;
    let base = package(&[("Sheet1", s1.into())], &[plain("x")], None, &custom_styles(false));
    let session = || {
        let mut j = Journal::open(base.clone()).unwrap();
        put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
        j.save().unwrap();
        j.mutant = Some(SaveMutant::OutputMemoBeforeC7);
        put(&mut j, on(0, 9, 5, CellCall::Number(4.0)));
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| j.save().map(drop)))
            .err()
            .is_some_and(|p| p.downcast_ref::<String>().is_some_and(|m| m.contains("the rebased source is not the serialized tree")))
    };
    assert!(session(), "the verification let the stale text through");
    let was = VERIFY_SERIALIZE_ONCE.replace(false);
    let panicked = session();
    VERIFY_SERIALIZE_ONCE.set(was);
    assert!(!panicked);
}

/// PR #611 M1: `Sheet1` gains `dxfId="1"` (two new `dxf`s and a conditional format) and a cell
/// write, saved under `Rebase` after a save that left a memo: the deferred refresh must read the
/// edited sheet's ids from the output's text, not from the Base's memo. Verification off; whether
/// the kept registry equals a whole scan.
fn dxf_edit_is_rescanned() -> bool {
    use super::barrier::{add_dxf, cf, greater_than};
    use crate::journal::commit::DEFERRED_REFRESHES;
    use crate::journal::op::CfMode;
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let mut j = Journal::open(base()).unwrap();
    put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
    j.save().unwrap();
    assert!(j.style_scan.is_some());
    put(&mut j, add_dxf(true));
    put(&mut j, add_dxf(false));
    put(&mut j, cf("A1:A3", greater_than(Some(1)), CfMode::Add));
    put(&mut j, on(0, 1, 0, CellCall::Number(3.0)));
    let deferred = DEFERRED_REFRESHES.get();
    j.save().unwrap();
    assert_eq!(DEFERRED_REFRESHES.get() - deferred, 1, "the refresh was not deferred");
    let ok = registry_is_a_whole_scan(&mut j);
    VERIFY_SCAN_MEMO.set(verify);
    ok
}

#[test]
fn the_deferred_refresh_reads_an_edited_sheets_ids_from_the_output() {
    assert!(dxf_edit_is_rescanned());
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::OutputMemoKeepsIds);
    assert!(!dxf_edit_is_rescanned());
}

/// PR #611 m2: `output_memo` on a package whose `Sheet2` a registry plan re-registered (detached,
/// a clean tree with a smaller `s` than the memo's): the tree is not the text the memo describes,
/// so no style delta is taken for it and the refresh of the output reads it whole.
fn output_memo_of_a_detached_sheet() -> Option<crate::registry::styles::PartScan> {
    let sheet2 = "xl/worksheets/sheet2.xml";
    let s2 = r#"<sheetData><row r="1"><c r="A1" s="3"><v>5</v></c></row></sheetData>"#;
    let base = package(&[("Sheet1", "<sheetData/>".into()), ("Sheet2", s2.into())], &[plain("x")], None, &custom_styles(false));
    let mut wb = crate::workbook::Workbook::from_bytes(base).unwrap();
    let (_, memo) = Styles::activate_with(&mut wb, None).unwrap();
    let doc = ooxml_core::XmlDocument::parse(br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" s="1"><v>5</v></c></row></sheetData></worksheet>"#).unwrap();
    let mut plan = ooxml_core::RegistryPlan::new(&wb.pkg);
    plan.stage_part(&wb.pkg, sheet2, doc).unwrap();
    wb.pkg.apply(plan).unwrap();
    assert!(wb.pkg.is_detached(sheet2));
    crate::registry::styles::output_memo(&wb, &memo).get(sheet2).copied()
}

#[test]
fn the_output_memo_takes_no_style_delta_for_a_detached_sheet() {
    assert_eq!(output_memo_of_a_detached_sheet(), None);
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::OutputMemoIgnoresDetached);
    assert!(output_memo_of_a_detached_sheet().is_some());
}

/// PR #611 m1: a clean tree is scanned from its source, but within the part size limit, as
/// `read_part` inflating it was. A sheet that fits the limit when opened grows past it in an
/// edit; after the rebase its clean tree's source is the output's text, and the next activation
/// refuses it with the error the read gave.
fn rebased_oversized_sheet_scan() -> crate::Result<()> {
    let base = package(&[("Sheet1", "<sheetData/>".into())], &[plain("x")], None, &custom_styles(false));
    let limit = 4096;
    let options = ooxml_core::Package::from_bytes(base.clone()).unwrap().parse_options().with_max_part_bytes(limit);
    let pkg = ooxml_core::Package::from_bytes_with(std::sync::Arc::<[u8]>::from(base), options).unwrap();
    let mut wb = crate::workbook::Workbook::from_package(pkg).unwrap();
    let mut ws = wb.worksheet_by_index(0).unwrap();
    for r in 0..200 {
        ws.cell_mut(r, 0).unwrap().set_number(1.0).unwrap();
    }
    let (bytes, plan) = wb.to_bytes_rebasable().unwrap();
    wb.rebase_after_save(plan.expect("rebasable"), &crate::rebase::RebaseHooks::default()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let reopened = ooxml_core::Package::from_bytes_with(bytes, options).unwrap();
    assert!(matches!(reopened.read_part(sheet), Err(ooxml_core::Error::PartTooLarge { .. })), "the output's sheet is within the limit");
    assert_eq!(wb.pkg.state(sheet), Some(ooxml_core::PartStateKind::Parsed { dirty: false }));
    // off: its own `read_part` would refuse the part too
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let r = Styles::activate_with(&mut wb, None).map(drop);
    VERIFY_SCAN_MEMO.set(verify);
    r
}

#[test]
fn the_scan_of_a_rebased_tree_keeps_the_part_size_limit() {
    let limit = |r: crate::Result<()>| matches!(r, Err(crate::Error::Core(ooxml_core::Error::PartTooLarge { part, limit: 4096 })) if part == "xl/worksheets/sheet1.xml");
    assert!(limit(rebased_oversized_sheet_scan()));
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::ScanSourceIgnoresLimit);
    assert!(rebased_oversized_sheet_scan().is_ok());
}

/// PR #611 round 2 m1: the save of a sheet an edit grew past `max_part_bytes` is refused under
/// both policies (main's `Rebase` wrote it with `Ok`; the file could not be opened again under the
/// same limit). The refusal changes nothing: the Base is the same bytes, and once the edit is cut
/// the session saves the Base and goes on.
fn oversized_sheet_save(policy: SavePolicy) -> std::result::Result<Vec<u8>, crate::journal::JournalError> {
    let base = package(&[("Sheet1", "<sheetData/>".into())], &[plain("x")], None, &custom_styles(false));
    let mut j = Journal::open(base).unwrap();
    j.set_save_policy(policy);
    put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
    let saved = j.save().unwrap();
    for r in 0..200 {
        put(&mut j, on(0, r, 1, CellCall::Number(1.0)));
    }
    let r = j.save();
    if r.is_err() {
        assert_eq!(&j.base()[..], &saved[..], "{policy:?}: the refused save changed the Base");
        j.truncate(j.commit_mark).unwrap();
        assert_eq!(j.save().unwrap(), saved, "{policy:?}: the save after the refusal is not the Base");
        put(&mut j, on(0, 1, 0, CellCall::Number(2.0)));
        j.save().unwrap();
    }
    r
}

#[test]
fn a_save_that_grows_a_sheet_past_the_part_size_limit_is_refused_and_changes_nothing() {
    let _limit = scopeguard(4096);
    for policy in [SavePolicy::Rebase, SavePolicy::Reopen] {
        let e = format!("{:?}", oversized_sheet_save(policy).expect_err("over the limit"));
        assert!(e.contains("PartTooLarge") && e.contains("xl/worksheets/sheet1.xml") && e.contains("4096"), "{policy:?}: {e}");
    }
    // without the limit (main's `Rebase` result) the same edit saves
    crate::journal::replay::SHADOW_MAX_PART_BYTES.set(None);
    assert!(oversized_sheet_save(SavePolicy::Rebase).is_ok());
}

/// Sets the shadows' `max_part_bytes` until dropped.
fn scopeguard(limit: u64) -> impl Drop {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            crate::journal::replay::SHADOW_MAX_PART_BYTES.set(None);
        }
    }
    crate::journal::replay::SHADOW_MAX_PART_BYTES.set(Some(limit));
    Reset
}

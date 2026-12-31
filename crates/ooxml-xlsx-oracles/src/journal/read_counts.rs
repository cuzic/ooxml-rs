//! The reads of fixed Journal sequences, pinned by count (ADR-0024, "the save's reads are pinned
//! by count"). The speed-ups of PRs #605 and #609-#617 (the scan memo, the style delta, the open's
//! counts, the narrowed rebuilds, the views-only sheet, `sst_scan`) change no output, so only a
//! count of what was read sees one undone. Each phase's counts ([`crate::read_counts`]) must equal
//! [`PINNED`] (main 469794ad's values): more fails as a speed-up undone, fewer fails until the table
//! is lowered, so a later regression cannot hide under a stale bound. #612 (CPU only) reads nothing
//! less and is not covered. The verifications that read more (`VERIFY_SCAN_MEMO`, `VERIFY_NARROW`,
//! ...) are off here, as in the measurements.

use super::barrier2::on;
use super::commit::{open, run_ops};
use super::fixtures::{custom_styles, package, plain};
use super::sheets::{del, ren};
use super::*;
use crate::lib_journal::ids::{Axis, StepKind};
use crate::lib_journal::op::BarrierCall::SetSheetState;
use crate::read_counts::{NAMES, get};

/// `Sheet1` (300 rows: numbers, a formula, a `t="s"` cell, `s` up to 1; no `tabSelected`, so a delete
/// or a hide that moves the active tab stages it for `select_tab`), `Sheet2` (60 rows, formulas
/// over `Sheet1`), `Extra` (10 rows); one `sst` item.
fn base() -> Vec<u8> {
    let mut s1 = String::from(r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData>"#);
    for r in 1..=300 {
        s1.push_str(&format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c><c r="B{r}" s="{}"><v>{}</v></c><c r="C{r}" t="s"><v>0</v></c><c r="D{r}"><f>A{r}*2</f><v>{}</v></c></row>"#, r % 2, r * 3, r * 2));
    }
    s1.push_str("</sheetData>");
    let mut s2 = String::from(r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData>"#);
    for r in 1..=60 {
        s2.push_str(&format!(r#"<row r="{r}"><c r="A{r}"><f>Sheet1!A{r}+1</f><v>{}</v></c></row>"#, r + 1));
    }
    s2.push_str("</sheetData>");
    let mut extra = String::from(r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData>"#);
    for r in 1..=10 {
        extra.push_str(&format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c></row>"#));
    }
    extra.push_str("</sheetData>");
    package(&[("Sheet1", s1), ("Sheet2", s2), ("Extra", extra)], &[plain("x")], None, &custom_styles(false))
}

type Counts = [u32; 8];

/// The phases of every sequence, each opened afresh under `Rebase`: (label, counts).
fn phases() -> Vec<(String, Counts)> {
    use crate::SheetState::{Hidden, Visible};
    let base = base();
    let mut out = Vec::new();
    let mut seq = |name: &str, steps: &[(&str, Vec<OpInput>)]| {
        let before = get();
        let mut j = open(&base, None);
        out.push((format!("{name}: open"), sub(get(), before)));
        for (label, ops) in steps {
            let before = get();
            run_ops(&mut j, ops);
            if !ops.is_empty() {
                out.push((format!("{name}: {label}"), sub(get(), before)));
            }
            // ADR-0032 G2 (PR #623 m1): the "full" sequence forces the full rebuild on its first save
            let forced = name == "full" && *label == "num";
            crate::rebase::FORCE_FULL.set(forced);
            let (full, before) = (super::rebase::full_outcomes(), get());
            let saved = j.save();
            crate::rebase::FORCE_FULL.set(false);
            saved.unwrap_or_else(|e| panic!("{name}: {label}: {e:?}"));
            out.push((format!("{name}: save after {label}"), sub(get(), before)));
            // ADR-0029: the other pinned counts are a vouched save's (a full rebuild loads the whole workbook)
            assert_eq!(super::rebase::full_outcomes(), full + u32::from(forced), "{name}: {label}: the save took the full rebuild or not");
        }
    };
    let ins = OpInput::ts_new(0, OpKind::Structural { axis: Axis::Row, kind: StepKind::Insert, at: 5, count: 1 });
    seq("noop", &[("nothing", vec![])]);
    seq("number", &[("num", vec![num("A1", 7.0)]), ("num 2", vec![num("A2", 8.0)]), ("nothing", vec![])]);
    seq("string", &[("string", vec![c1("E1", CellCall::String("new".into()))])]);
    // ADR-0032 G2 (PR #623 m1): a full-rebuild save takes the moved text memo; the next session's
    // first string write and its save take the output's counts
    seq("full", &[("num", vec![num("A1", 7.0)]), ("string", vec![ins.clone(), c1("E1", CellCall::String("new".into()))])]);
    seq("delete", &[("delete_sheet", vec![del("Extra")])]);
    seq("state", &[("hide", vec![on(2, SetSheetState(Hidden))]), ("show", vec![on(2, SetSheetState(Visible))])]);
    seq("rename", &[("rename", vec![ren("Extra", "Renamed")])]);
    seq("insert", &[("insert_rows", vec![ins])]);
    // ADR-0031 N: a name edit and a print reference take the narrowed rebuild
    seq("names", &[
        ("set_defined_name", vec![super::names::set("Kept", "Sheet1!$A$1:$A$3", None)]),
        ("set_print_references", vec![super::names::prints(0, false, &["Sheet1!$A$1:$B$2"])]),
    ]);
    // ADR-0031 T: a tab colour takes the narrowed rebuild with its sheet views-only; the same
    // colour again is not logged
    let green = &[("rgb", "FF00FF00")];
    seq("tab", &[
        ("set_tab_color", vec![super::tab_color::tab(0, green)]),
        ("same colour", vec![super::tab_color::tab(0, green)]),
        ("remove", vec![super::tab_color::tab(0, &[])]),
    ]);
    // #656 U1: the save's `sst` activation walks the copy's tree (no `sst_sheet` read of it);
    // #656 U2: its style activation and refresh, and the next style write's, walk it too
    seq("copy", &[
        ("copy_sheet", vec![super::copy::copy(0, "Copy", 3)]),
        ("style", vec![c1("E1", CellCall::NumFormat("0.000".into()))]),
    ]);
    out
}

fn sub(a: Counts, b: Counts) -> Counts {
    std::array::from_fn(|i| a[i] - b[i])
}

/// main 469794ad: whole_load, census, context, index, style_part, sheet_scan, sst_sheet, formula_scan.
#[rustfmt::skip]
const PINNED: &[(&str, Counts)] = &[
    ("noop: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("noop: save after nothing", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("number: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("number: num", [0, 0, 0, 1, 0, 0, 0, 0]),
    ("number: save after num", [0, 0, 0, 0, 4, 0, 0, 0]),
    ("number: num 2", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("number: save after num 2", [0, 0, 0, 0, 3, 0, 0, 0]),
    ("number: save after nothing", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("string: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("string: string", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("string: save after string", [0, 0, 0, 0, 3, 0, 0, 0]),
    // ADR-0032 G2 (PR #623 m1): the full rebuild loads the workbook but its style counts take
    // the moved text memo (4 parts read; an open reads 9); the save carries no `t="s"` count of
    // a re-rendered sheet (G2 note, decision (B)), so the full rebuild's `sst` counts and the
    // next session's string write after an insert scan the 2 re-rendered sheets; #656 U1: they
    // walk their trees instead (was sheet_scan 2, sst_sheet 2 in both)
    ("full: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("full: num", [0, 0, 0, 1, 0, 0, 0, 0]),
    ("full: save after num", [1, 3, 1, 1, 4, 0, 0, 0]),
    // ADR-0033 R1: the insert moves `Sheet1`'s census slice and row index (`Sheet2`, rewritten,
    // is scanned; the indexes of `Sheet2` and `Extra` are the op's own `ensure_index`)
    ("full: string", [0, 1, 1, 2, 0, 0, 0, 0]),
    ("full: save after string", [0, 0, 0, 1, 4, 0, 0, 0]),
    ("delete: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("delete: delete_sheet", [0, 0, 0, 0, 0, 1, 0, 8]),
    ("delete: save after delete_sheet", [0, 0, 0, 0, 5, 0, 0, 0]),
    ("state: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("state: hide", [0, 0, 1, 1, 0, 0, 0, 0]),
    ("state: save after hide", [0, 0, 0, 0, 3, 0, 0, 0]),
    ("state: show", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("state: save after show", [0, 0, 0, 0, 2, 0, 0, 0]),
    ("rename: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("rename: rename", [0, 0, 0, 0, 0, 0, 0, 9]),
    ("rename: save after rename", [0, 0, 0, 0, 2, 0, 0, 0]),
    ("insert: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    // ADR-0033 R1: no whole load; the edited sheet is neither scanned nor indexed again
    ("insert: insert_rows", [0, 1, 1, 2, 0, 0, 0, 0]),
    ("insert: save after insert_rows", [0, 0, 0, 1, 4, 0, 0, 0]),
    // ADR-0031 N: the identity map (the whole rebuild would read the census and the contexts)
    ("names: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("names: set_defined_name", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("names: save after set_defined_name", [0, 0, 0, 0, 2, 0, 0, 0]),
    ("names: set_print_references", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("names: save after set_print_references", [0, 0, 0, 0, 2, 0, 0, 0]),
    // ADR-0031 T: nothing read again for the coloured sheet (a touched one: census, context, index)
    ("tab: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    ("tab: set_tab_color", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("tab: save after set_tab_color", [0, 0, 0, 0, 2, 0, 0, 0]),
    ("tab: same colour", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("tab: save after same colour", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("tab: remove", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("tab: save after remove", [0, 0, 0, 0, 2, 0, 0, 0]),
    // #656 U1: the save's `sst` activation walks the copy's (detached) tree (before: sheet_scan 3, sst_sheet 1);
    // #656 U2: so do its style activation and deferred refresh (before: sheet_scan 2). Every open
    // walks the sheet it parsed (before: sheet_scan 3)
    ("copy: open", [1, 3, 1, 1, 9, 2, 0, 0]),
    // #656 U6a: the copy's row index is the source's (before: index 1)
    ("copy: copy_sheet", [0, 2, 0, 0, 0, 2, 0, 0]),
    // #656 U3: the copy keeps the style registry, so the save's R4 does not activate it again
    // (before: style_part 12). The 6 left are the deferred style refresh after the rebase reading
    // the parts the save changed, which have no text memo entry: `[Content_Types].xml`,
    // `workbook.xml`, its rels, `styles.xml`, `sharedStrings.xml` (`@count`) and the copy (review n1)
    ("copy: save after copy_sheet", [0, 1, 0, 1, 6, 0, 0, 0]),
    ("copy: style", [0, 0, 0, 0, 0, 0, 0, 0]),
    ("copy: save after style", [0, 0, 0, 0, 2, 0, 0, 0]),
];

/// The phases whose counts exceed their pinned value, and the ones below it: `phase: counter pinned -> got`.
fn check() -> (Vec<String>, Vec<String>) {
    let got = phases();
    assert_eq!(got.len(), PINNED.len(), "the phases changed: {got:?}");
    let (mut over, mut under) = (Vec::new(), Vec::new());
    for ((label, counts), (pinned_label, pinned)) in got.iter().zip(PINNED) {
        assert_eq!(label, pinned_label, "the phases changed");
        let show = |i: usize| format!("{} {} -> {}", NAMES[i], pinned[i], counts[i]);
        let o: Vec<_> = (0..8).filter(|&i| counts[i] > pinned[i]).map(show).collect();
        let u: Vec<_> = (0..8).filter(|&i| counts[i] < pinned[i]).map(show).collect();
        if !o.is_empty() {
            over.push(format!("{label}: {}", o.join(", ")));
        }
        if !u.is_empty() {
            under.push(format!("{label}: {}", u.join(", ")));
        }
    }
    (over, under)
}

/// `measure::measuring`, with the switches that undo a speed-up set off here rather than read from
/// the environment (`OOXML_NARROW_OFF`).
fn measuring() {
    super::measure::measuring();
    crate::workbook::NARROW_OFF.with(|c| c.set(false));
    crate::sheet_ops::VIEWS_ONLY_OFF.with(|c| c.set(false));
    crate::sheet_ops::TAB_COLOR_TOUCHED.with(|c| c.set(false));
}

#[test]
fn the_reads_of_fixed_sequences_match_their_pinned_counts() {
    measuring();
    let views = crate::rebase::VIEWS_REBASED.get();
    let (over, under) = check();
    assert!(over.is_empty(), "more reads than pinned (a speed-up undone?):\n  {}\nIf the extra reads are intended, raise the value in PINNED and say why in the PR.", over.join("\n  "));
    assert!(under.is_empty(), "fewer reads than pinned: lower these values in PINNED (`print_counts` prints the table):\n  {}", under.join("\n  "));
    // the delete and the hide move the active tab: `Sheet1` is staged for `tabSelected` alone and
    // the save takes it as edited (`views_only`, PR #614)
    assert!(crate::rebase::VIEWS_REBASED.get() > views, "no save took a views-only sheet: the fixture no longer covers PR #614");
}

#[test]
#[ignore = "prints the table for PINNED"]
fn print_counts() {
    measuring();
    for (label, c) in phases() {
        println!("    ({label:?}, {c:?}),");
    }
}

/// The switches that undo a speed-up exceed the pinned counts: every structural op does the whole
/// rebuild (C6f follow-ups 5-7), and a worksheet `select_tab` alone staged counts as touched
/// (PR #614, PR #616's hide).
#[test]
fn undoing_a_speed_up_exceeds_the_pinned_counts() {
    measuring();
    for (name, switch, phase) in [
        ("NARROW_OFF", &crate::workbook::NARROW_OFF, ""),
        ("VIEWS_ONLY_OFF", &crate::sheet_ops::VIEWS_ONLY_OFF, ""),
        // ADR-0031 T: the tab-only sheet counted as touched
        ("TAB_COLOR_TOUCHED", &crate::sheet_ops::TAB_COLOR_TOUCHED, "tab: set_tab_color:"),
    ] {
        switch.set(true);
        let (over, _) = check();
        switch.set(false);
        assert!(over.iter().any(|o| o.starts_with(phase)), "{name}: the pinned counts did not see it: {over:?}");
    }
}

/// ADR-0032 §7: the save that does not carry the text memo's entries of the parts it raw-copies to
/// their new source ids reads them again in the next save.
#[test]
fn a_save_without_the_kept_entries_exceeds_the_pinned_counts() {
    measuring();
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::TextMemoDropsKept);
    let (over, _) = check();
    assert!(over.iter().any(|o| o.starts_with("number: save after num 2:")), "TextMemoDropsKept: {over:?}");
}

/// ADR-0032 §3: a failed save replays the log on a fresh shadow of the Base, opened under the
/// Base's `ArchiveId`, so the text memo moved into it still describes its parts: the save after the
/// failure reads only the parts the edit re-renders, twice (the replayed shadow's style registry is
/// inactive, so R4 activates it before the deferred refresh: 4 + 4). The mutant opens the replay
/// under a fresh id and reads every part at R4.
#[cfg(feature = "fault-injection")]
fn save_after_a_failed_save() -> Counts {
    let mut j = open(&base(), None);
    run_ops(&mut j, &[num("A1", 7.0)]);
    *j.ts_save_fault_mut() = Some((crate::lib_journal::commit::SaveStep::Serialize, false));
    let before = j.base().clone();
    assert!(j.save().is_err());
    assert!(j.base() == &before, "Err => byte-identical");
    let before = get();
    j.save().unwrap();
    sub(get(), before)
}

#[test]
#[cfg(feature = "fault-injection")]
fn the_save_after_a_recover_takes_the_text_memo() {
    measuring();
    assert_eq!(save_after_a_failed_save(), [0, 0, 0, 0, 8, 0, 0, 0]);
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::ReplayUnderFreshArchiveId);
    let got = save_after_a_failed_save();
    assert!(got[4] > 8, "ReplayUnderFreshArchiveId: {got:?}");
}

/// #656 U3, sequential: the reads of the string and style writes right after a `copy_sheet` of a
/// workbook whose registries a write activated. `drop` (the mutant `STRUCTURAL_DROPS_REGISTRIES`):
/// the copy drops them, as before U3.
fn write_after_copy(drop: bool) -> Counts {
    let mut wb = Workbook::from_bytes(base()).unwrap();
    let write = |wb: &mut Workbook, a1: &str, call: CellCall| {
        crate::lib_journal::op::apply_seq(wb, &OpInput::ts_new(0, OpKind::Cell { at: at(a1), call })).unwrap();
    };
    write(&mut wb, "E1", CellCall::String("first".into()));
    write(&mut wb, "E2", CellCall::Fill(red()));
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(drop));
    wb.copy_sheet(crate::SheetRef::Index(0), "Copy", 1).unwrap();
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
    let before = get();
    write(&mut wb, "E3", CellCall::String("next".into()));
    write(&mut wb, "E4", CellCall::Fill(blue()));
    sub(get(), before)
}

#[test]
fn the_writes_after_a_copy_read_no_sheet() {
    measuring();
    assert_eq!(write_after_copy(false), [0; 8], "the copy keeps both registries");
    let dropped = write_after_copy(true);
    assert!(dropped[4] > 0 && dropped[5] + dropped[6] > 0, "the mutant activates both again: {dropped:?}");
}

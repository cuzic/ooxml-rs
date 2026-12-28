//! Barrier ops, part 1 (ADR-0024 §4.1, J1c1): merges, hyperlinks, validations,
//! conditional formats, autofilter, `add_differential_format`. Oracle 1's
//! pre-save per-op assertions on fixed cases, the key and target white-box
//! checks, replay, and the hand mutants.

use super::fixtures::{custom_styles, group_workbook, oracle_workbook, package, plain};
use super::*;
use crate::journal::op::{BarrierCall, CfMode, Op};
use crate::{
    CfOperator, DxfFormat, DxfFont, Link, LinkOptions, Rule, RuleKind, Validation,
};

/// A hand mutant of the barrier ops, switched on a `Journal` (`barrier_mutant`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BarrierMutant {
    /// No cell is a target of a barrier op.
    NoTargets,
    /// The first hidden cell of a `merge_clearing` is not a target.
    DropFirstHidden,
    /// A hyperlink's text target is the range's last cell, not its anchor.
    LinkTargetLast,
    /// A barrier op pushes no key.
    NoKey,
    /// Replay writes ranges from their ids, not from the text as given.
    ReplayCanonical,
    /// `add_table` has no target (J1c2).
    TableNoTargets,
    /// Constructing the ordinary input prefix for add_table fails.
    TableProjectionFails,
    /// A salted-by-the-OS password protection is accepted (J1c2).
    AllowUnsalted,
}

#[cfg(test)]
crate::mutant_env::named_mutant!(BarrierMutant, "barrier.rs", [
    NoTargets,
    DropFirstHidden,
    LinkTargetLast,
    NoKey,
    ReplayCanonical,
    TableNoTargets,
    TableProjectionFails,
    AllowUnsalted,
]);

pub(crate) fn barrier(sheet: usize, range: Option<&str>, call: BarrierCall) -> OpInput {
    OpInput {
        sheet,
        kind: OpKind::Barrier {
            range: range.map(str::to_owned),
            call,
        },
    }
}

pub(crate) fn merge(r: &str) -> OpInput {
    barrier(0, Some(r), BarrierCall::Merge)
}

pub(crate) fn merge_clearing(r: &str) -> OpInput {
    barrier(0, Some(r), BarrierCall::MergeClearing)
}

pub(crate) fn unmerge(r: &str) -> OpInput {
    barrier(0, Some(r), BarrierCall::Unmerge)
}

pub(crate) fn link(r: &str, l: Link, text: Option<&str>) -> OpInput {
    let opts = LinkOptions {
        text: text.map(str::to_owned),
        ..LinkOptions::default()
    };
    barrier(0, Some(r), BarrierCall::SetHyperlink(l, opts))
}

pub(crate) fn remove_link(r: &str) -> OpInput {
    barrier(0, Some(r), BarrierCall::RemoveHyperlink)
}

pub(crate) fn validation(r: &str, v: Validation) -> OpInput {
    barrier(0, Some(r), BarrierCall::AddValidation(v))
}

pub(crate) fn remove_validation(r: &str) -> OpInput {
    barrier(0, Some(r), BarrierCall::RemoveValidation)
}

pub(crate) fn cf(r: &str, rule: Rule, mode: CfMode) -> OpInput {
    barrier(0, Some(r), BarrierCall::AddConditionalFormat(rule, mode))
}

pub(crate) fn greater_than(dxf: Option<u32>) -> Rule {
    let r = Rule::new(RuleKind::CellIs(CfOperator::GreaterThan, "1".into(), None));
    match dxf {
        Some(d) => r.with_dxf(d),
        None => r,
    }
}

pub(crate) fn autofilter(r: &str) -> OpInput {
    barrier(0, Some(r), BarrierCall::SetAutofilter)
}

pub(crate) fn remove_autofilter() -> OpInput {
    barrier(0, None, BarrierCall::RemoveAutofilter)
}

pub(crate) fn add_dxf(bold: bool) -> OpInput {
    let d = DxfFormat {
        font: Some(DxfFont {
            bold,
            italic: !bold,
            ..DxfFont::default()
        }),
        ..DxfFormat::default()
    };
    barrier(0, None, BarrierCall::AddDxf(d))
}

fn base() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

fn group() -> Vec<u8> {
    group_workbook("A1:H6")
}

/// A refusal: the same error kind on both sides (checked by `Pair::step`),
/// and every byte of both workbooks as it was (`Err` => byte-identical).
pub(crate) fn refuse(p: &mut Pair, op: OpInput) -> Error {
    let (seq_before, shadow_before) = (
        p.seq.to_bytes().unwrap(),
        p.j.shadow().to_bytes().unwrap(),
    );
    let (log, next) = (p.j.log().len(), p.j.next_seq());
    let e = p.step(op.clone()).expect_err("a refusal");
    assert!(p.seq.to_bytes().unwrap() == seq_before, "{op:?}: sequential bytes");
    assert!(p.j.shadow().to_bytes().unwrap() == shadow_before, "{op:?}: shadow bytes");
    assert_eq!((p.j.log().len(), p.j.next_seq()), (log, next), "{op:?}: log");
    e
}

pub(crate) fn barrier_seqs(j: &Journal) -> Vec<u64> {
    let mut v: Vec<u64> = j
        .keys()
        .iter()
        .filter(|(k, _)| matches!(k, Key::Barrier(_)))
        .flat_map(|(_, s)| s.iter().copied())
        .collect();
    v.sort_unstable();
    v
}

/// Replay rebuilds the shadow byte for byte (§3.2): `input_of` round-trips
/// every logged barrier op.
pub(crate) fn assert_replays(p: &mut Pair) {
    let before = p.j.shadow().to_bytes().unwrap();
    p.j.rebuild().expect("replay");
    assert!(p.j.shadow().to_bytes().unwrap() == before, "replay changed the shadow");
}

#[test]
fn b01_merge_unmerge_and_their_refusals() {
    let mut p = Pair::new(&base());
    p.step(merge("B5:C5")).unwrap();
    assert!(matches!(refuse(&mut p, merge("B5:C5")), Error::MergeOverlap { .. }));
    assert!(matches!(refuse(&mut p, merge("D10")), Error::MergeSingleCell(_)));
    // hidden values: B1 "x" under A1:B1
    assert!(matches!(
        refuse(&mut p, merge("A1:B1")),
        Error::MergeWouldHideValues { .. }
    ));
    assert!(matches!(refuse(&mut p, unmerge("D1:D2")), Error::NoSuchMerge(_)));
    p.step(unmerge("B5:C5")).unwrap();
    p.step(unmerge("B4:C4")).unwrap(); // a Base merge
    p.finish();
    assert_eq!(barrier_seqs(&p.j), vec![1, 2, 3]);
    // a merge targets no cell
    assert_eq!(p.j.open_snapshots(), 0);
    assert_replays(&mut p);
}

/// The brief's fixed case: `merge_clearing("B3:C3")` clears `C3 = 7`.
#[test]
fn b02_merge_clearing_b3_c3() {
    let mut p = Pair::new(&base());
    p.step(merge_clearing("B3:C3")).unwrap();
    p.finish();
    let c3 = p.j.cell_key(0, at("C3"));
    assert_eq!(p.j.open_snapshots(), 1, "only the hidden cell C3 is a target");
    assert_eq!(p.j.changed_cells(), vec![c3], "C3 differs from its snapshot");
    assert!(p.j.snapshot_node(&c3).flatten().is_some());
    // a keyed write into the hidden cell is refused on both sides
    assert!(matches!(refuse(&mut p, num("C3", 1.0)), Error::MergedCell { .. }));
    // the anchor stays writable
    p.step(num("B3", 4.0)).unwrap();
    p.finish();
    assert_replays(&mut p);
}

/// Hidden cells of several kinds: a formula, an inline string, a shared string.
#[test]
fn b03_merge_clearing_formula_and_string_cells() {
    let mut p = Pair::new(&base());
    p.step(merge_clearing("C1:D2")).unwrap();
    p.finish();
    // C1 is the anchor; D1 (rich shared), C2 (formula), D2 (inline) are hidden
    assert_eq!(p.j.open_snapshots(), 3);
    assert_eq!(p.j.changed_cells().len(), 3);
    assert_replays(&mut p);
}

#[test]
fn b04_merge_clearing_refusals_on_a_shared_master_and_an_array() {
    let mut p = Pair::new(&group());
    // D2 is the master of C2:E3
    assert!(matches!(
        refuse(&mut p, merge_clearing("C2:E2")),
        Error::SharedFormulaMaster { .. }
    ));
    assert!(matches!(
        refuse(&mut p, merge_clearing("G1:G2")),
        Error::ArrayAnchor { .. }
    ));
    // its value in a non-anchor cell is already merged
    assert!(matches!(refuse(&mut p, merge_clearing("A6:B6")), Error::MergeOverlap { .. }));
    assert_eq!(p.j.open_snapshots(), 0, "a refusal leaves no snapshot");
    p.finish();
}

/// The brief's fixed case: a hyperlink with text at the missing cell `D10`,
/// outside the dimension.
#[test]
fn b05_hyperlink_with_text_at_d10() {
    let mut p = Pair::new(&base());
    p.step(link("D10", Link::Url("https://example.com/a".into()), Some("go")))
        .unwrap();
    p.finish();
    let d10 = p.j.cell_key(0, at("D10"));
    assert_eq!(p.j.open_snapshots(), 1);
    assert!(
        matches!(p.j.snapshot_node(&d10), Some(None)),
        "a missing cell: a None snapshot"
    );
    assert_eq!(p.j.changed_cells(), vec![d10]);
    // removing the link leaves the text, as sequentially
    p.step(remove_link("D10")).unwrap();
    p.finish();
    assert_eq!(p.j.changed_cells(), vec![d10]);
    assert_replays(&mut p);
}

#[test]
fn b06_hyperlink_without_text_and_with_a_location() {
    let mut p = Pair::new(&base());
    p.step(link("A1:B1", Link::Location("Sheet2!A1".into()), None)).unwrap();
    p.step(link("C5", Link::File("a b.xlsx".into()), None)).unwrap();
    p.finish();
    assert_eq!(p.j.open_snapshots(), 0, "no text, no target");
    assert_replays(&mut p);
}

/// A hyperlink's text goes through the cell write: the same text written
/// back (R2) restores the snapshot, and the anchor of a range is the target.
#[test]
fn b07_hyperlink_text_written_back_and_on_a_range_anchor() {
    let mut p = Pair::new(&base());
    p.step(link("A1:A2", Link::Url("https://e.org".into()), Some("x"))).unwrap();
    p.finish();
    assert_eq!(p.j.cell_key(0, at("A1")), p.j.changed_cells()[0]);
    assert_eq!(p.j.open_snapshots(), 1, "the anchor A1, not A2");
    // B1 already holds the shared string "x"; the link's text reuses it (#540)
    p.step(link("B1", Link::Url("https://e.org/b".into()), Some("x"))).unwrap();
    p.finish();
    assert_replays(&mut p);
}

/// Issue #540 (ADR-0014 section 4, R2-2): a hyperlink's text is the same write as
/// `set_string`: a shared string when the workbook has a table (an existing item
/// reused, else one appended), never `t="inlineStr"`. Both sides agree.
#[test]
fn b07b_hyperlink_text_is_a_shared_string_540() {
    let mut p = Pair::new(&base());
    p.step(link("A1", Link::Url("https://e.org/a".into()), Some("x"))).unwrap();
    p.step(link("A2", Link::Url("https://e.org/b".into()), Some("fresh text"))).unwrap();
    p.finish();
    for wb in [&mut p.seq, p.j.shadow_mut()] {
        let xml = sheet_xml540(wb);
        assert!(xml.contains(r#"<c r="A1" t="s"><v>0</v></c>"#), "reuse of item 0: {xml}");
        assert!(xml.contains(r#"<c r="A2" t="s"><v>3</v></c>"#), "a new item: {xml}");
        assert!(!xml.contains("fresh text"), "{xml}");
        let sst = String::from_utf8(super::allowed::part(&wb.to_bytes().unwrap(), "xl/sharedStrings.xml")).unwrap();
        assert!(sst.contains("<t>fresh text</t>"), "{sst}");
    }
    assert_replays(&mut p);
}

fn sheet_xml540(wb: &mut Workbook) -> String {
    let part = wb.sheets[0].part.clone().unwrap();
    wb.pkg.xml_part(&part).unwrap().serialize()
}

#[test]
fn b08_hyperlink_refusals() {
    let mut p = Pair::new(&base());
    p.step(link("A1:B2", Link::Url("https://e.org".into()), None)).unwrap();
    assert!(matches!(
        refuse(&mut p, link("B2:C3", Link::Url("https://e.org".into()), Some("t"))),
        Error::HyperlinkOverlap { .. }
    ));
    // C4 is the hidden half of the merge B4:C4
    assert!(matches!(
        refuse(&mut p, link("C4", Link::Url("https://e.org".into()), Some("t"))),
        Error::MergedCell { .. }
    ));
    assert!(matches!(
        refuse(&mut p, link("D4", Link::Location("Nope!A1".into()), None)),
        Error::UnknownSheet(_)
    ));
    assert!(matches!(
        refuse(&mut p, remove_link("D4")),
        Error::NoSuchRule { .. }
    ));
    // text refused: the anchor holds a formula under no merge, but the text is too long
    let long = "x".repeat(32_768);
    assert!(matches!(
        refuse(&mut p, link("D4", Link::Url("https://e.org".into()), Some(&long))),
        Error::StringTooLong(_)
    ));
    assert_eq!(p.j.open_snapshots(), 0, "refused text writes leave no snapshot");
    p.finish();
}

#[test]
fn b09_validation_add_remove_and_refusals() {
    let mut p = Pair::new(&base());
    p.step(validation("A1:A3", Validation::list(&["a", "b"]))).unwrap();
    p.step(validation("C1:C2 D1", Validation::custom("A1>0"))).unwrap();
    assert!(matches!(
        refuse(&mut p, validation("A2", Validation::any())),
        Error::ValidationOverlap { .. }
    ));
    assert!(matches!(
        refuse(&mut p, validation("D5", Validation::custom("Sheet2!A1>0"))),
        Error::CrossSheetReference { .. }
    ));
    assert!(matches!(
        refuse(&mut p, remove_validation("B9")),
        Error::NoSuchRule { .. }
    ));
    p.step(remove_validation("A1:A3")).unwrap();
    p.finish();
    assert_replays(&mut p);
}

#[test]
fn b10_conditional_formats_with_a_dxf_in_every_mode() {
    let mut p = Pair::new(&base());
    // no dxf yet: dxfId 0 dangles
    let e = refuse(&mut p, cf("A1:A3", greater_than(Some(0)), CfMode::Add));
    assert!(matches!(e, Error::InvalidSetting { .. }), "{e:?}");
    p.step(add_dxf(true)).unwrap();
    p.step(cf("A1:A3", greater_than(Some(0)), CfMode::Add)).unwrap();
    p.step(cf("A1:A3", greater_than(Some(0)), CfMode::Append)).unwrap();
    p.step(cf("B1:B2", greater_than(Some(0)), CfMode::First)).unwrap();
    p.step(cf("C1", greater_than(None), CfMode::Add)).unwrap();
    assert!(matches!(
        refuse(&mut p, cf("D1", greater_than(Some(7)), CfMode::Add)),
        Error::InvalidSetting { .. }
    ));
    p.finish();
    assert_replays(&mut p);
}

#[test]
fn b11_add_dxf_reuses_an_equal_dxf_and_takes_no_sheet() {
    let mut p = Pair::new(&base());
    p.step(add_dxf(true)).unwrap();
    p.step(add_dxf(true)).unwrap();
    p.step(add_dxf(false)).unwrap();
    p.finish();
    let Op::Barrier { sheet, range, .. } = &p.j.log()[0].op else {
        panic!("a barrier op")
    };
    assert!(sheet.is_none() && range.is_none(), "workbook scope, no range");
    assert_replays(&mut p);
}

#[test]
fn b12_autofilter_set_replace_and_remove() {
    let mut p = Pair::new(&base());
    p.step(remove_autofilter()).unwrap(); // none: accepted, nothing to do
    p.step(autofilter("A1:C5")).unwrap();
    p.step(autofilter("A1:C4")).unwrap(); // rewrites the ref
    assert!(matches!(refuse(&mut p, autofilter("A1:")), Error::InvalidReference(_)));
    p.step(remove_autofilter()).unwrap();
    p.finish();
    assert_replays(&mut p);
}

/// `Err` => byte-identical for the two kinds that need a special Base.
#[test]
fn b13_active_filter_and_dangling_dxf_refusals() {
    let sheet = r#"<dimension ref="A1:C2"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><autoFilter ref="A1:C2"><filterColumn colId="0"><filters><filter val="1"/></filters></filterColumn></autoFilter>"#;
    let styles = custom_styles(false);
    let bytes = package(&[("Sheet1", sheet.to_owned())], &[plain("x")], None, &styles);
    let mut p = Pair::new(&bytes);
    assert!(matches!(refuse(&mut p, remove_autofilter()), Error::FilterActive));
    assert!(matches!(
        refuse(&mut p, autofilter("A1:C1")),
        Error::AutoFilterExists
    ));
    p.finish();
    let sheet = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><conditionalFormatting sqref="A1"><cfRule type="expression" dxfId="3" priority="1"><formula>1</formula></cfRule></conditionalFormatting>"#;
    let bytes = package(&[("Sheet1", sheet.to_owned())], &[plain("x")], None, &styles);
    let mut p = Pair::new(&bytes);
    assert!(matches!(
        refuse(&mut p, add_dxf(true)),
        Error::DanglingReference { .. }
    ));
    p.finish();
}

/// Ranges are logged by ids and replayed from the text as given: lower
/// case, `$` and several ranges survive a rebuild byte for byte.
#[test]
fn b14_replay_keeps_the_range_text_as_given() {
    let mut p = Pair::new(&base());
    p.step(validation("$a$1:a3 c1", Validation::list(&["a"]))).unwrap();
    p.step(link("d9", Link::Url("https://e.org".into()), Some("t"))).unwrap();
    p.step(merge("b5:c5")).unwrap();
    p.finish();
    assert_replays(&mut p);
}

/// Keyed and barrier ops interleave: a merge turns a later keyed write into a
/// refusal on both sides; unmerging lifts it.
#[test]
fn b15_interleaved_with_keyed_ops() {
    let mut p = Pair::new(&base());
    p.step(num("C5", 3.0)).unwrap();
    p.step(merge_clearing("B5:C5")).unwrap();
    assert!(matches!(refuse(&mut p, num("C5", 9.0)), Error::MergedCell { .. }));
    p.step(unmerge("B5:C5")).unwrap();
    p.step(num("C5", 3.0)).unwrap();
    p.step(num("B2", 1.0)).unwrap();
    p.finish();
    assert_eq!(barrier_seqs(&p.j), vec![2, 3]);
    assert_replays(&mut p);
}

/// The five hand mutants. Each runs the scenario that exercises its piece and
/// must fail one of the assertions above.
fn scenario(m: Option<BarrierMutant>) {
    let mut p = Pair::new(&base());
    p.j.barrier_mutant = m;
    p.step(merge_clearing("B3:C3")).unwrap();
    let c3 = p.j.cell_key(0, at("C3"));
    assert_eq!(p.j.open_snapshots(), 1);
    assert_eq!(p.j.changed_cells(), vec![c3]);
    p.step(merge_clearing("C1:D2")).unwrap();
    assert_eq!(p.j.open_snapshots(), 4);
    p.step(link("D10:E11", Link::Url("https://e.org".into()), Some("t")))
        .unwrap();
    let d10 = p.j.cell_key(0, at("D10"));
    assert!(p.j.changed_cells().contains(&d10), "the anchor D10 is the target");
    assert_eq!(p.j.open_snapshots(), 5);
    p.step(validation("$a$1:a3 c5", Validation::list(&["a"]))).unwrap();
    assert_eq!(barrier_seqs(&p.j), vec![1, 2, 3, 4]);
    p.finish();
    assert_replays(&mut p);
    // The logged ops come back as the inputs given (ranges as written). A byte
    // comparison of the shadow does not see a range text that parses to the same
    // ranges, and the replay's own `debug_assert_eq!` exists in debug builds only:
    // this keeps `ReplayCanonical` killed with and without debug assertions.
    assert_eq!(p.j.log().len(), p.applied.len());
    for (l, given) in p.j.log().iter().zip(&p.applied) {
        let back = p.j.input_of(&l.op).expect("input_of");
        assert_eq!(format!("{:?}", back.kind), format!("{:?}", given.kind), "seq {}: input_of gives back what was appended", l.seq);
    }
}

#[test]
fn the_scenario_passes_without_a_mutant() {
    scenario(None);
}

fn killed(m: BarrierMutant) {
    let r = std::panic::catch_unwind(|| scenario(Some(m)));
    assert!(r.is_err(), "{m:?} survived");
}

#[test]
fn mutant_no_targets_is_killed() {
    killed(BarrierMutant::NoTargets);
}

#[test]
fn mutant_drop_first_hidden_is_killed() {
    killed(BarrierMutant::DropFirstHidden);
}

#[test]
fn mutant_link_target_last_is_killed() {
    killed(BarrierMutant::LinkTargetLast);
}

#[test]
fn mutant_no_barrier_key_is_killed() {
    killed(BarrierMutant::NoKey);
}

#[test]
fn mutant_replay_canonical_range_is_killed() {
    killed(BarrierMutant::ReplayCanonical);
}

/// A defect J1c1's generator found on `main` before PR #182 (existing s-less
/// cells are xf 0): `set_style_index(0)` on an existing s-less cell under a
/// `col/@style`, then a style patch.
#[test]
fn fixed_known_s_less_style_index_zero_then_fill_under_a_column_style() {
    run(
        &base(),
        [
            c1("B1", CellCall::StyleIndex(0)),
            c1("B1", CellCall::Fill(red())),
        ],
    );
}

/// m1 (PR 199 round 1): `add_differential_format` is workbook-scoped and the
/// sequential call ignores the sheet index, so an out-of-range one is `Ok` on
/// both sides and must not panic in `op_of`; the log keeps no sheet.
#[test]
fn add_dxf_with_an_out_of_range_sheet_matches_sequential() {
    let mut input = add_dxf(true);
    input.sheet = 99;
    let mut p = run(&base(), []);
    p.step(input).unwrap();
    assert!(matches!(
        p.j.log().last().unwrap().op,
        Op::Barrier { sheet: None, range: None, call: BarrierCall::AddDxf(_) }
    ));
    p.step(add_dxf(false)).unwrap();
}

/// Issue #602: `set_autofilter` creates `_xlnm._FilterDatabase`, so the formulas
/// that use it (and their dependents) lose their caches and `fullCalcOnLoad` is
/// set. The Journal's save strips and flags what the sequential save does.
#[test]
fn autofilter_name_dependents_lose_their_caches_on_both_sides_602() {
    let sheet = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="E1"><f>ROWS(_xlnm._FilterDatabase)</f><v>9</v></c><c r="F1"><f>E1+1</f><v>10</v></c><c r="G1"><f>1+1</f><v>2</v></c></row><row r="2"><c r="A2"><v>2</v></c></row></sheetData>"#;
    let bytes = package(&[("Sheet1", sheet.to_owned())], &[plain("x")], None, &custom_styles(false));
    let mut p = Pair::new(&bytes);
    p.step(autofilter("A1:A2")).unwrap();
    let out = p.finish();
    let (seq, j) = (Doc::of(&out.seq), Doc::of(out.journal.as_ref().expect("the Journal saved")));
    assert_eq!(seq.caches().len(), 1, "the sequential side strips E1 and F1 only");
    assert_eq!(j.caches(), seq.caches());
    assert!(seq.full_calc_on_load());
    assert_eq!(j.full_calc_on_load(), seq.full_calc_on_load());
}

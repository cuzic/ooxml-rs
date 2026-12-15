//! Oracle 1's save-side predicates (J1b): each predicate fails on the
//! violation it exists for (hand-built outputs, so each is a mutation of
//! the writer), and the fixed cases that need the cache and `dimension`
//! claims. Both sides are checked by [`Pair::finish`].

use super::fixed::rezip_replace;
use super::fixtures::{
    custom_styles, group_workbook, meta_workbook, oracle_workbook, package, plain,
};
use super::predicates::{
    Doc, SideRecord, Who, check_side, p_cache, p_calc_chain, p_dimension, p_indices, p_metadata,
    p_sst, p_strip_subset,
};
use super::*;

const SHEET1: &str = "xl/worksheets/sheet1.xml";
const WORKBOOK: &str = "xl/workbook.xml";

fn base() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

fn rec(side: Who) -> SideRecord {
    SideRecord::new(side)
}

fn failure(r: Result<(), String>, what: &str) {
    let e = r.expect_err(what);
    assert!(e.contains(what), "{e}");
}

fn docs(out: &[u8]) -> (Doc, Doc) {
    (Doc::of(&base()), Doc::of(out))
}

// ---- each predicate fails on its violation ----

#[test]
fn p_sst_unique_count_and_range() {
    let b = base();
    let out = rezip_replace(
        &b,
        "xl/sharedStrings.xml",
        r#"uniqueCount="3""#,
        r#"uniqueCount="4""#,
    );
    let (bd, od) = docs(&out);
    failure(p_sst(&bd, &od, &rec(Who::Sequential)), "uniqueCount");
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="B1" t="s"><v>0</v>"#,
        r#"<c r="B1" t="s"><v>9</v>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_sst(&bd, &od, &rec(Who::Sequential)), "index 9");
}

#[test]
fn p_sst_count_is_a_journal_side_predicate() {
    let b = base();
    // a number over the `t="s"` cell B1, `count` unchanged: the sequential
    // side's own behavior (F4), the Journal's is R4's
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="B1" t="s"><v>0</v></c>"#,
        r#"<c r="B1"><v>5</v></c>"#,
    );
    let (bd, od) = docs(&out);
    p_sst(&bd, &od, &rec(Who::Sequential)).expect("the sequential side is not held to count");
    failure(p_sst(&bd, &od, &rec(Who::Journal)), "count");
    // with the count moved by the difference it holds
    let out = rezip_replace(&out, "xl/sharedStrings.xml", r#"count="3""#, r#"count="2""#);
    let (bd, od) = docs(&out);
    p_sst(&bd, &od, &rec(Who::Journal)).expect("count follows the cells");
}

#[test]
fn p_indices_s_cm_vm_and_dxf_in_range() {
    let b = base();
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="A1"><v>1</v>"#,
        r#"<c r="A1" s="9"><v>1</v>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_indices(&bd, &od, &rec(Who::Sequential)), "s=9");
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="A1"><v>1</v>"#,
        r#"<c r="A1" cm="1"><v>1</v>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_indices(&bd, &od, &rec(Who::Sequential)), "cm=1");
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="A1"><v>1</v>"#,
        r#"<c r="A1" vm="1"><v>1</v>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_indices(&bd, &od, &rec(Who::Sequential)), "vm=1");
    // `dxfs count="0"`: a conditional format naming dxf 0 dangles
    let out = rezip_replace(
        &b,
        SHEET1,
        "</mergeCells>",
        r#"</mergeCells><conditionalFormatting sqref="A1"><cfRule type="cellIs" dxfId="0" priority="1" operator="equal"><formula>1</formula></cfRule></conditionalFormatting>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_indices(&bd, &od, &rec(Who::Sequential)), "dxfId 0");
}

#[test]
fn p_indices_no_unreferenced_session_item_is_a_journal_predicate() {
    let b = base();
    // a fifth `xf` nothing uses, at the end
    let out = rezip_replace(
        &b,
        "xl/styles.xml",
        r#"<cellXfs count="4">"#,
        r#"<cellXfs count="5">"#,
    );
    let out = rezip_replace(
        &out,
        "xl/styles.xml",
        "</cellXfs>",
        r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#,
    );
    let (bd, od) = docs(&out);
    p_indices(&bd, &od, &rec(Who::Sequential)).expect("the sequential side keeps unused xfs");
    // as the Journal side the unused session entry fails
    failure(p_indices(&bd, &od, &rec(Who::Journal)), "cellXfs entry 4");
    // a session string nobody points at
    let out = rezip_replace(
        &b,
        "xl/sharedStrings.xml",
        "</sst>",
        "<si><t>zz</t></si></sst>",
    );
    let out = rezip_replace(
        &out,
        "xl/sharedStrings.xml",
        r#"uniqueCount="3""#,
        r#"uniqueCount="4""#,
    );
    let (bd, od) = docs(&out);
    p_indices(&bd, &od, &rec(Who::Sequential)).expect("sequential");
    failure(p_indices(&bd, &od, &rec(Who::Journal)), "sst item 3");
}

#[test]
fn p_metadata_presence() {
    let (without, with) = (Doc::of(&base()), Doc::of(&meta_workbook()));
    failure(
        p_metadata(&with, &without, &rec(Who::Sequential)),
        "dropped",
    );
    failure(p_metadata(&without, &with, &rec(Who::Journal)), "appeared");
    let mut r = rec(Who::Journal);
    r.dynamic_formula = true;
    p_metadata(&without, &with, &r).expect("a dynamic formula may add the part");
    p_metadata(&with, &with, &rec(Who::Journal)).expect("kept");
}

#[test]
fn p_dimension_sequential_covers_what_it_wrote() {
    let b = base();
    let mut wb = Workbook::from_bytes(b.clone()).unwrap();
    crate::journal::op::apply_seq(&mut wb, &num("D10", 1.0)).unwrap();
    let out = wb.to_bytes().unwrap();
    let mut r = rec(Who::Sequential);
    r.targets.insert((0, at("D10")));
    check_side(&b, &out, &r).expect("the real sequential output");
    let out = rezip_replace(
        &out,
        SHEET1,
        r#"<dimension ref="A1:D10"/>"#,
        r#"<dimension ref="A1:C5"/>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_dimension(&bd, &od, &r), "D10");
    // and a dimension that appears or vanishes
    let out2 = rezip_replace(&b, SHEET1, r#"<dimension ref="A1:C5"/>"#, "");
    let (bd, od) = docs(&out2);
    failure(p_dimension(&bd, &od, &rec(Who::Sequential)), "present");
}

#[test]
fn p_dimension_journal_rules() {
    let b = base();
    // rule 1: a changed cell outside the dimension
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="A1"><v>1</v></c>"#,
        r#"<c r="A1"><v>1</v></c><c r="F9"><v>1</v></c>"#,
    );
    let mut r = rec(Who::Journal);
    r.changed.insert((0, at("F9")));
    r.targets.insert((0, at("F9")));
    let (bd, od) = docs(&out);
    failure(p_dimension(&bd, &od, &r), "F9");
    // a cell that differs but is missing from the changed set
    let mut r = rec(Who::Journal);
    r.targets.insert((0, at("F9")));
    let wide = rezip_replace(
        &out,
        SHEET1,
        r#"<dimension ref="A1:C5"/>"#,
        r#"<dimension ref="A1:F9"/>"#,
    );
    let (wbd, wod) = docs(&wide);
    failure(p_dimension(&wbd, &wod, &r), "not in the changed set");
    let (bd, od) = docs(&out);
    // rule 2, without the changed set: a targeted cell that differs from the
    // Base (here: it has no Base cell) must be covered all the same
    let mut r = rec(Who::Journal);
    r.targets.insert((0, at("F9")));
    failure(p_dimension(&bd, &od, &r), "F9");
    // a targeted cell equal to the Base's does not count
    let mut r = rec(Who::Journal);
    r.targets.insert((0, at("A1")));
    p_dimension(&bd, &bd, &r).expect("equal cell");
    // no changed cell: the Base's bytes
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<dimension ref="A1:C5"/>"#,
        r#"<dimension ref="A1:D9"/>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_dimension(&bd, &od, &rec(Who::Journal)), "no cell differs");
    p_dimension(&bd, &od, &rec(Who::Sequential)).expect("the sequential side may grow it");
}

#[test]
fn p_calc_chain_only_when_the_formula_set_is_the_bases() {
    let b = base();
    // A5 loses its formula, the chain stays
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="A5"><f>1+1</f><v>2</v></c>"#,
        r#"<c r="A5"><v>2</v></c>"#,
    );
    let (bd, od) = docs(&out);
    failure(
        p_calc_chain(&bd, &od, &rec(Who::Sequential)),
        "formula-cell set",
    );
    // same set, the chain kept: fine, byte-equal
    p_calc_chain(&bd, &bd, &rec(Who::Journal)).expect("kept");
    // a structural op met its condition
    let mut r = rec(Who::Journal);
    r.structural_calc_chain = true;
    failure(p_calc_chain(&bd, &bd, &r), "structural");
    // different bytes
    let out = rezip_replace(
        &b,
        "xl/calcChain.xml",
        r#"<c r="C2"/>"#,
        r#"<c r="C2" i="1"/>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_calc_chain(&bd, &od, &rec(Who::Journal)), "byte-equal");
}

#[test]
fn p_cache_both_halves_and_the_flag() {
    let b = base();
    // half 1: a kept <v> that is not the Base's
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<f>A1*2</f><v>2</v>"#,
        r#"<f>A1*2</f><v>3</v>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_cache(&bd, &od, &rec(Who::Sequential)), "kept <v>");
    // half 2: A1 changed, C1 = A1*2 keeps its (Base) cache
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="A1"><v>1</v></c>"#,
        r#"<c r="A1"><v>5</v></c>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_cache(&bd, &od, &rec(Who::Sequential)), "C1");
    // the formula text itself changed under a kept <v>
    let out = rezip_replace(
        &b,
        SHEET1,
        r#"<f>A1*2</f><v>2</v>"#,
        r#"<f>A1*3</f><v>2</v>"#,
    );
    let (bd, od) = docs(&out);
    failure(p_cache(&bd, &od, &rec(Who::Sequential)), "own content");
    // stripped properly: C1, C2 lose <v> (A1's dependents), flag set: fine
    let ok = rezip_replace(
        &b,
        SHEET1,
        r#"<c r="A1"><v>1</v></c>"#,
        r#"<c r="A1"><v>5</v></c>"#,
    );
    let ok = rezip_replace(&ok, SHEET1, r#"<f>A1*2</f><v>2</v>"#, r#"<f>A1*2</f>"#);
    let ok = rezip_replace(
        &ok,
        SHEET1,
        r#"<f>SUM(A1:A3)</f><v>6</v>"#,
        r#"<f>SUM(A1:A3)</f>"#,
    );
    let ok = rezip_replace(
        &ok,
        "xl/worksheets/sheet2.xml",
        r#"<f>Sheet1!A1+1</f><v>2</v>"#,
        r#"<f>Sheet1!A1+1</f>"#,
    );
    let mut r = rec(Who::Sequential);
    r.targets.insert((0, at("A1")));
    r.content_written.insert((0, at("A1")));
    // ... but the flag is missing (a cache of a cell the side did not write went)
    let (bd, od) = docs(&ok);
    failure(p_cache(&bd, &od, &r), "fullCalcOnLoad");
    let flagged = rezip_replace(
        &ok,
        WORKBOOK,
        r#"<calcPr calcId="191029"/>"#,
        r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#,
    );
    let (bd, od) = docs(&flagged);
    p_cache(&bd, &od, &r).expect("stripped and flagged");
    // an extra flag: nothing happened
    let extra = rezip_replace(
        &b,
        WORKBOOK,
        r#"<calcPr calcId="191029"/>"#,
        r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#,
    );
    let (bd, od) = docs(&extra);
    failure(p_cache(&bd, &od, &rec(Who::Sequential)), "fullCalcOnLoad");
    // a Base flag stays
    p_cache(&od, &od, &rec(Who::Sequential)).expect("the Base had it");
}

#[test]
fn p_cache_structural_direction() {
    let b = base();
    let (bd, _) = docs(&b);
    let mut r = rec(Who::Journal);
    r.structural_strips.insert((0, at("C1")));
    failure(p_cache(&bd, &bd, &r), "structural op strips it");
}

#[test]
fn p_strip_subset_of_the_sequential_set() {
    let b = base();
    let stripped = rezip_replace(&b, SHEET1, r#"<f>A1*2</f><v>2</v>"#, r#"<f>A1*2</f>"#);
    p_strip_subset(&b, &b, &stripped).expect("the Journal strips less");
    p_strip_subset(&b, &stripped, &stripped).expect("equal");
    failure(p_strip_subset(&b, &stripped, &b), "the Journal strips");
    // value-preserving formula removal (the documented divergence): `D3`
    // loses its shared `f` and keeps 22; `B4 = D3+1` may be stripped by R3
    let g = group_workbook("A1:H6");
    let removed = rezip_replace(
        &g,
        SHEET1,
        r#"<c r="D3"><f t="shared" si="0"/><v>22</v></c>"#,
        r#"<c r="D3"><v>22</v></c>"#,
    );
    let b4 = rezip_replace(
        &removed,
        SHEET1,
        r#"<f>D3+1</f><v>23</v>"#,
        r#"<f>D3+1</f>"#,
    );
    p_strip_subset(&g, &b4, &removed).expect("a dependent of the removal");
    // ... and nothing else
    let h1 = rezip_replace(
        &b4,
        "xl/worksheets/sheet2.xml",
        r#"<f>Sheet1!C2*2</f><v>22</v>"#,
        r#"<f>Sheet1!C2*2</f>"#,
    );
    failure(p_strip_subset(&g, &h1, &removed), "the Journal strips");
}

// ---- fixed cases whose claim is about the cache or `dimension` ----

fn cache(out: &[u8], sheet: usize, a1: &str) -> Option<(Option<String>, String)> {
    Doc::of(out).cache_of((sheet, at(a1)))
}

#[test]
fn fixed_46_dimension_range_and_a_no_op_write() {
    // under `A1:A2`, 7 over the constant 7 at C3: the sequential call grows
    // the dimension, R1 skips on the Journal side (oracle 1, dimension row)
    let mut p = Pair::new(&oracle_workbook("A1:A2"));
    p.step(num("C3", 7.0)).unwrap();
    let out = p.finish();
    let d = out.seq;
    assert!(
        Doc::of(&d).dimension(0).as_deref() == Some("A1:C3"),
        "{:?}",
        Doc::of(&d).dimension(0)
    );
}

#[test]
fn fixed_47_dimension_for_a_far_write_and_conditional_skips() {
    let mut p = Pair::new(&oracle_workbook("A1:C5"));
    p.step(num("D10", 1.0)).unwrap();
    let out = p.finish();
    assert_eq!(Doc::of(&out.seq).dimension(0).as_deref(), Some("A1:D10"));
    // a conditional skip writes nothing: `A1` stays (D10 missing, C3 a constant)
    let mut p = Pair::new(&oracle_workbook("A1"));
    p.step(remove_formula("C3")).unwrap();
    p.step(remove_formula("D10")).unwrap();
    let out = p.finish();
    assert_eq!(Doc::of(&out.seq).dimension(0).as_deref(), Some("A1"));
}

#[test]
fn fixed_48_the_same_text_formula_after_a_constant_keeps_the_snapshots_cache() {
    // J1 open question (PR #178 round 2, B1): `set_number(C1)` then the
    // same-text `set_formula(C1)` — R2 restores the Base node with its `<v>`
    let mut p = Pair::new(&base());
    p.step(num("C1", 9.0)).unwrap();
    p.step(formula("C1", "A1*2")).unwrap();
    let out = p.finish();
    // the sequential side writes the formula without a cache; the predicates hold
    assert_eq!(cache(&out.seq, 0, "C1"), None);
    if let Some(j) = &out.journal {
        assert_eq!(
            cache(j, 0, "C1"),
            Some((None, "2".into())),
            "restored to the snapshot's cache"
        );
    }
}

pub(super) fn match_workbook() -> Vec<u8> {
    let a = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><f>MATCH(7,B!A:A,0)</f><v>3</v></c></row></sheetData>"#;
    let b = r#"<dimension ref="A1:A6"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>7</v></c></row><row r="6"><c r="A6"><v>9</v></c></row></sheetData>"#;
    package(
        &[("A", a.to_owned()), ("B", b.to_owned())],
        &[plain("x")],
        None,
        &custom_styles(false),
    )
}

#[test]
fn fixed_49_set_font_on_a_missing_cell_under_a_whole_column_match() {
    let mut p = Pair::new(&match_workbook());
    p.step(cell(1, "A7", CellCall::Font(bold()))).unwrap();
    let out = p.finish();
    assert!(
        cache(&out.seq, 0, "A1").is_some(),
        "the sequential side keeps the cache"
    );
    if let Some(j) = &out.journal {
        assert!(cache(j, 0, "A1").is_some(), "the Journal keeps it too");
    }
}

#[test]
fn fixed_50_a_style_only_change_of_an_input_keeps_the_dependents_cache() {
    let mut p = Pair::new(&base());
    p.step(c1("A1", CellCall::Font(italic()))).unwrap();
    let out = p.finish();
    for o in [Some(&out.seq), out.journal.as_ref()].into_iter().flatten() {
        assert!(cache(o, 0, "C1").is_some(), "C1 keeps its cache");
    }
}

#[test]
fn fixed_51_hand_off_keeps_the_other_sheets_cache() {
    // round 8 M1, with `Sheet2!A1 = Sheet1!C2*2`: the split groups' text does
    // not change, so the cache stays on both sides (the Journal's strip set
    // must be a subset of the sequential one)
    let mut p = Pair::new(&group_workbook("A1:H6"));
    p.step(formula("E3", "$A3+E$1")).unwrap();
    p.step(write_cells(&[
        ("D2", WriteValue::Number(1.0)),
        ("E3", WriteValue::Number(2.0)),
    ]))
    .unwrap();
    let out = p.finish();
    // D2 and E3 changed content; C2 (the hand-off's new master) did not
    assert!(
        cache(&out.seq, 1, "A1").is_some(),
        "{:?}",
        cache(&out.seq, 1, "A1")
    );
}

#[test]
fn fixed_52_array_result_cells_lose_their_cache_under_a_changed_input() {
    // `G2:G3 = {A2:A3*2}`, `set_number(A2, 99)`: no cache for G2 or G3
    let mut p = Pair::new(&group_workbook("A1:H6"));
    p.step(num("A2", 99.0)).unwrap();
    let out = p.finish();
    assert_eq!(cache(&out.seq, 0, "G2"), None);
    assert_eq!(cache(&out.seq, 0, "G3"), None);
}

#[test]
fn fixed_53_hand_off_and_an_input_in_both_orders_strip_the_new_master() {
    for ops in [
        [num("D2", 1.0), num("A2", 99.0)],
        [num("A2", 99.0), num("D2", 1.0)],
    ] {
        let mut p = Pair::new(&group_workbook("A1:H6"));
        for op in ops {
            p.step(op).unwrap();
        }
        let out = p.finish();
        assert_eq!(cache(&out.seq, 0, "C2"), None, "no cache for C2");
        if let Some(j) = &out.journal {
            assert_eq!(cache(j, 0, "C2"), None, "no cache for C2 (Journal)");
        }
    }
}

#[test]
fn the_predicates_are_not_vacuous_on_the_sequential_side() {
    // a write that strips dependents runs through every predicate and sets
    // the flag by itself
    let mut p = Pair::new(&base());
    p.step(num("A1", 5.0)).unwrap();
    let out = p.finish();
    let d = Doc::of(&out.seq);
    assert!(d.full_calc_on_load());
    assert_eq!(d.cache_of((0, at("C1"))), None);
}

#[test]
fn fixed_55_an_input_rewritten_with_its_value_then_the_dependent_rewritten() {
    // the flag is decided per call: `A3` (same value) strips `C2`'s cache
    // while `C2` is not written by that call; a later write of `C2`'s own
    // text does not take the flag back (found by the generator)
    let mut p = Pair::new(&base());
    p.step(num("A3", 3.0)).unwrap();
    p.step(formula("C2", "SUM(A1:A3)")).unwrap();
    let out = p.finish();
    assert!(Doc::of(&out.seq).full_calc_on_load());
}

#[test]
fn fixed_54_a_style_write_does_not_make_a_cell_written_for_the_flag() {
    // `C2 = SUM(A1:A3)`: a number format on it (a style write: not "written"
    // in the flag's sense), then `A3` changed strips its cache, which sets
    // `fullCalcOnLoad` although `C2` is a target of the log (found by the
    // generator, regression seed in proptest-regressions)
    let mut p = Pair::new(&base());
    p.step(c1("C2", CellCall::NumFormat("0.00".into())))
        .unwrap();
    p.step(c1("A3", CellCall::String("y".into()))).unwrap();
    let out = p.finish();
    assert!(Doc::of(&out.seq).full_calc_on_load());
    assert_eq!(cache(&out.seq, 0, "C2"), None);
}

#[test]
fn fixed_56_a_row_property_alone_strips_nothing_even_with_volatile_formulas() {
    // J1b found: `finish_calc` with no seed still strips every `Everything`
    // (volatile) formula; a Row op writes no cell
    let fx = super::poi::fixtures();
    let b = fx
        .iter()
        .find(|(n, _)| n.contains("MatrixFormulaEvalTestData"))
        .expect("the fixture")
        .1
        .clone();
    let mut p = Pair::new(&b);
    p.step(OpInput {
        sheet: 0,
        kind: OpKind::Row {
            row: 60,
            call: crate::journal::op::RowCall::Hidden(false),
        },
    })
    .unwrap();
    let out = p.finish();
    let j = out.journal.expect("the Journal side");
    assert!(!Doc::of(&j).full_calc_on_load());
    assert!(Doc::of(&j).caches().len() > 100, "the caches are kept");
}

// ---- the Journal side kills the save mutants it has switches for ----

use crate::journal::commit::SaveMutant;

/// Does `finish` fail with `m` on, and pass without it?
fn kills(m: SaveMutant, base: &[u8], ops: Vec<OpInput>) {
    let run = |mutant: Option<SaveMutant>| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut p = Pair::new(base);
            p.mutant = mutant;
            for op in &ops {
                let _ = p.step(op.clone());
            }
            p.finish();
        }))
    };
    assert!(run(None).is_ok(), "the scenario passes unmutated");
    assert!(run(Some(m)).is_err(), "{m:?} survives");
}

#[test]
fn mutant_no_r3_is_killed_by_the_cache_predicate() {
    kills(SaveMutant::NoR3, &base(), vec![num("A1", 5.0)]);
}

#[test]
fn mutant_no_r4_is_killed_by_the_unreferenced_session_item_predicate() {
    // a session string written and then overwritten by a number
    kills(
        SaveMutant::NoR4,
        &base(),
        vec![c1("A2", CellCall::String("session".into())), num("A2", 9.0)],
    );
}

#[test]
fn mutant_dimension_by_tracked_is_killed_by_the_dimension_predicate() {
    // `C3` written and restored under `A1:A2`: no changed cell, so the
    // Base's `dimension` bytes
    kills(
        SaveMutant::DimensionByTracked,
        &oracle_workbook("A1:A2"),
        vec![num("C3", 9.0), num("C3", 7.0)],
    );
}

#[test]
fn fixed_57_m1_a_restored_formula_whose_input_changed_sets_the_flag() {
    // round 1, M1: C1 is restored to its snapshot (R2), A1 is a seed, so
    // `finish_calc` strips C1 and flags; "written" is the net content-changed
    // set, not every cell the log targeted
    for ops in [
        vec![num("C1", 5.0), num("A1", 9.0), formula("C1", "A1*2")],
        vec![num("A1", 9.0), num("C1", 5.0), formula("C1", "A1*2")],
    ] {
        let mut p = Pair::new(&base());
        for op in ops {
            p.step(op).unwrap();
        }
        let out = p.finish();
        for o in [Some(&out.seq), out.journal.as_ref()].into_iter().flatten() {
            assert!(Doc::of(o).full_calc_on_load());
            assert_eq!(cache(o, 0, "C1"), None);
        }
    }
}

fn sensitive_workbook() -> Vec<u8> {
    let s = r#"<dimension ref="A1:C1"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>CELL("color",A1)</f><v>0</v></c><c r="C1"><f>B1+1</f><v>1</v></c></row></sheetData>"#;
    package(
        &[("Sheet1", s.to_owned())],
        &[plain("x")],
        None,
        &custom_styles(false),
    )
}

#[test]
fn fixed_58_m1_a_style_only_write_in_a_style_sensitive_workbook_strips_and_flags() {
    // round 1, m1: the style seed alone must reach `finish_calc` (the guard in
    // `save` must not look at content seeds only)
    let mut p = Pair::new(&sensitive_workbook());
    p.step(c1("A1", CellCall::Font(italic()))).unwrap();
    let out = p.finish();
    for o in [Some(&out.seq), out.journal.as_ref()].into_iter().flatten() {
        assert_eq!(cache(o, 0, "B1"), None, "B1 reads A1's style");
        assert_eq!(cache(o, 0, "C1"), None);
        assert!(Doc::of(o).full_calc_on_load());
    }
}

#[test]
fn fixed_59_barrier_ops_run_through_both_sides() {
    // round 1, M2: hyperlink with text (a cell write) and a merge_clearing
    use crate::journal::op::BarrierCall;
    let mut p = Pair::new(&oracle_workbook("A1:A2"));
    p.step(OpInput {
        sheet: 0,
        kind: OpKind::Barrier {
            range: Some("B3:C3".into()),
            call: BarrierCall::MergeClearing,
        },
    })
    .unwrap();
    p.step(OpInput {
        sheet: 0,
        kind: OpKind::Barrier {
            range: Some("D10".into()),
            call: BarrierCall::SetHyperlink(
                crate::Link::Url("https://example.com".into()),
                crate::LinkOptions {
                    text: Some("go".into()),
                    ..Default::default()
                },
            ),
        },
    })
    .unwrap();
    p.finish();
}

/// `B1 = CELL("color", A2)` (style-sensitive), `C1 = B1+1`; row 2 is a
/// styled row (`s="1" customFormat="1"`) with no cells.
fn styled_row_workbook() -> Vec<u8> {
    let s = r#"<dimension ref="A1:C2"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>CELL("color",A2)</f><v>0</v></c><c r="C1"><f>B1+1</f><v>1</v></c></row><row r="2" s="1" customFormat="1"/></sheetData>"#;
    package(
        &[("Sheet1", s.to_owned())],
        &[plain("x")],
        None,
        &custom_styles(false),
    )
}

#[test]
fn fixed_60_round2_m1_style_index_zero_on_a_missing_cell_in_a_styled_row_is_a_style_seed() {
    let mut p = Pair::new(&styled_row_workbook());
    p.step(c1("A2", CellCall::StyleIndex(0))).unwrap();
    let out = p.finish();
    for o in [Some(&out.seq), out.journal.as_ref()].into_iter().flatten() {
        assert_eq!(cache(o, 0, "B1"), None);
        assert_eq!(cache(o, 0, "C1"), None);
        assert!(Doc::of(o).full_calc_on_load());
    }
}

#[test]
fn fixed_61_round2_m1_a_value_written_then_cleared_is_no_style_change() {
    // A2 is created with the row's default `s` (#182) and emptied: the
    // resolved style is what a missing cell shows, and no style call ran, so
    // the Journal keeps `B1`'s cache (the sequential side stripped it at the
    // write)
    let mut p = Pair::new(&styled_row_workbook());
    p.step(num("A2", 5.0)).unwrap();
    p.step(c1("A2", CellCall::ClearValue)).unwrap();
    let out = p.finish();
    assert_eq!(cache(&out.seq, 0, "B1"), None);
    let j = out.journal.expect("the Journal side");
    assert!(cache(&j, 0, "B1").is_some(), "B1 keeps its cache");
    assert!(!Doc::of(&j).full_calc_on_load());
}

#[test]
fn fixed_62_round2_m1_style_index_equal_to_the_row_default_still_creates_the_cell() {
    // the product counts the created cell (existence is a difference), so
    // both sides strip and flag, as for `StyleIndex(0)`
    let mut p = Pair::new(&styled_row_workbook());
    p.step(c1("A2", CellCall::StyleIndex(1))).unwrap();
    let out = p.finish();
    for o in [Some(&out.seq), out.journal.as_ref()].into_iter().flatten() {
        assert!(Doc::of(o).full_calc_on_load());
    }
}

#[test]
fn fixed_63_round3_m1_a_style_call_that_changes_nothing_is_no_seed() {
    // A2 is created by a value write with the row's `s="1"` (#182);
    // `StyleIndex(1)` then leaves it as it is (R1 skips it on the Journal
    // side), and the `ClearValue` leaves a cell the resolved style of which is
    // the row's: no style seed, the Journal keeps `B1`'s cache
    let mut p = Pair::new(&styled_row_workbook());
    p.step(num("A2", 5.0)).unwrap();
    p.step(c1("A2", CellCall::StyleIndex(1))).unwrap();
    p.step(c1("A2", CellCall::ClearValue)).unwrap();
    let out = p.finish();
    let j = out.journal.expect("the Journal side");
    assert!(cache(&j, 0, "B1").is_some(), "B1 keeps its cache");
    assert!(!Doc::of(&j).full_calc_on_load());
}

#[test]
fn equivalent_xfs_preserve_normalized_and_chart_caches() {
    let sheet = r#"<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1"><f>CELL("color",A1)</f><v>0</v></c><c r="C1"><f>B1+1</f><v>1</v></c></row></sheetData>"#;
    let base = package(
        &[("Sheet1", sheet.into()), ("Other", "<sheetData/>".into())],
        &[],
        None,
        &custom_styles(true),
    );
    for (index, expected_value) in [
        (4, crate::worksheet::CellValue::Number(1.0)),
        (2, crate::worksheet::CellValue::Empty),
    ] {
        let input = c1("A1", CellCall::StyleIndex(index));
        let mut p = Pair::new(&base);
        p.step(input.clone()).unwrap();
        let j = &mut p.j;
        assert_eq!(j.read_normalized(0, at("C1")).unwrap().value, expected_value);
        let saved = p.finish_live().journal.unwrap();
        assert_eq!(cache(&saved, 0, "C1").is_some(), index == 4);

        let mut j = Journal::open(base.clone()).unwrap();
        j.append(Api::Native, input).unwrap();
        j.append(Api::Native, super::sheets::chart_over("Sheet1!$C$1:$C$1")).unwrap();
        let chart = super::sheets::chart_parts(&j.save().unwrap());
        let (_, points) = super::sheets::chart_cache_parts(&chart["xl/charts/chart1.xml"]);
        assert_eq!(points[0].1.first().map(|(_, v)| v.as_str()), (index == 4).then_some("1"));
    }
}

#[test]
fn style_seeds_use_base_presence_and_resolved_xfs_across_an_epoch() {
    use crate::journal::op::SheetCall;

    let structural = || OpInput {
        sheet: 0,
        kind: OpKind::Sheet(SheetCall::Add { name: "Extra".into(), position: 1, id: None }),
    };
    // Both the explicit zero and the row's inherited index create a cell.
    for index in [0, 1] {
        let mut p = Pair::new(&styled_row_workbook());
        p.step(c1("A2", CellCall::StyleIndex(index))).unwrap();
        p.step(structural()).unwrap();
        assert_eq!(p.j.calc_inputs().unwrap().style_seeds.len(), 1);
    }

    let sheet = r#"<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1"><f>CELL("color",A1)</f><v>0</v></c></row></sheetData>"#;
    let base = package(&[("Sheet1", sheet.into())], &[], None, &custom_styles(true));
    for (index, seeds) in [(4, 0), (2, 1)] {
        let mut p = Pair::new(&base);
        p.step(c1("A1", CellCall::StyleIndex(index))).unwrap();
        p.step(structural()).unwrap();
        assert_eq!(p.j.calc_inputs().unwrap().style_seeds.len(), seeds);
        p.step(c1("A1", CellCall::StyleIndex(1))).unwrap();
        assert!(p.j.calc_inputs().unwrap().style_seeds.is_empty());
    }
}

#[test]
fn a_created_style_cell_strips_its_dependents_after_an_unrelated_row_insert() {
    use super::model::{Axis, StructOp};

    // E1 makes the workbook style-sensitive. The row insert on Other can
    // invalidate E1 but only the carried style write reaches B1 and C1.
    let sheet = r#"<sheetData><row r="1"><c r="B1"><f>SUM(A2)</f><v>0</v></c><c r="C1"><f>B1+1</f><v>1</v></c><c r="E1"><f>CELL("color",A2)</f><v>0</v></c></row><row r="2" s="1" customFormat="1"/></sheetData>"#;
    let base = package(
        &[("Sheet1", sheet.into()), ("Other", "<sheetData/>".into())],
        &[],
        None,
        &custom_styles(false),
    );
    let mut p = Pair::new(&base);
    p.step(c1("A2", CellCall::StyleIndex(0))).unwrap();
    p.step_structural(StructOp { sheet: 1, axis: Axis::Row, insert: true, at: 50, count: 1 }).unwrap();
    let inputs = p.j.calc_inputs().unwrap();
    for cell in [at("B1"), at("C1")] {
        assert!(!inputs.structural.iter().any(|&(sheet, at, _)| sheet == 0 && at == cell));
    }
    let saved = p.finish_live().journal.unwrap();
    assert_eq!(cache(&saved, 0, "B1"), None);
    assert_eq!(cache(&saved, 0, "C1"), None);
}

//! Table renames as Journal ops (ADR-0031 §5, unit R): the record (the product change), the
//! epoch, the header cell as a target and its echo (round 1 B2), the no-op rule, the narrowed
//! rebuild, truncation, faults, refusals, the save's outcome, and the mutants
//! `TableRenameNoRecord`, `HeaderNotTarget`, `EchoKeptOnTableRename`, `HeaderEchoKept`,
//! `TableNoEpoch`.

use super::commit::run_ops;
use super::fixed::rezip_replace;
use super::fixtures::position_workbook_flat;
use super::*;
use crate::lib_journal::ids::Epoch;
use crate::lib_journal::op::{ColCall, Field, Key, RowCall, TableCall};
use crate::lib_journal::sheets::SheetMutant;
use crate::workbook::NARROWED;

pub(super) fn rename(old: &str, new: &str) -> OpInput {
    OpInput::ts_new(0, OpKind::Table(TableCall::Rename { old: old.into(), new: new.into() }))
}

/// PR #664 round 1 m1: a cell the session made (`D2`, no Base cell) is a clean node after a
/// table rename re-parses the sheet; C7 still takes it as having no Base and drops its
/// `s="0"` (before #664 it was skipped and kept `s="0"`).
#[test]
fn a_session_cell_after_a_table_rename_is_canonicalized() {
    let base = sales_base();
    assert!(!sheet1(&base).contains(r#"<c r="D2""#), "D2 has no Base cell");
    let ops = vec![c1("D2", CellCall::StyleIndex(0)), rename("Sales", "Ts")];
    let mut j = Journal::open(base).unwrap();
    run_ops(&mut j, &ops);
    let out = j.save().unwrap();
    let xml = sheet1(&out);
    assert!(xml.contains(r#"<c r="D2"/>"#), "{xml}");
}

/// #665: a Base cell (`A1`, `<c r="A1">` without `s`) the session changed (a new value, then `s` 0) is a clean node
/// after a table rename re-parses the sheet, with an open tag that is not the Base's. C7 still
/// reads its Base tag: the `s="0"` goes as it does without the rename, and a cell set back
/// to its Base keeps the Base bytes. The sequential call keeps `s="0"` either way (no C7).
#[test]
fn a_base_cell_after_a_table_rename_is_canonicalized_against_the_base() {
    let base = sales_base();
    let a1 = cell_xml(&sheet1(&base), "A1");
    assert!(!a1.contains(" s="), "A1 has no Base `s`: {a1}");
    let saved = |ops: &[OpInput]| {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, ops);
        cell_xml(&sheet1(&j.save().unwrap()), "A1")
    };
    let styled = vec![num("A1", 5.0), c1("A1", CellCall::Font(bold())), c1("A1", CellCall::StyleIndex(0))];
    let plain = saved(&styled);
    assert!(!plain.contains(" s="), "{plain}");
    assert_eq!(saved(&[styled.clone(), vec![rename("Sales", "Ts")]].concat()), plain);
    // the sequential API writes `s="0"` with or without the rename
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    let mut ws = wb.worksheet_by_index(0).unwrap();
    ws.cell_mut(0, 0).unwrap().set_number(5.0).unwrap();
    ws.cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
    wb.rename_table("Sales", "Ts").unwrap();
    assert!(cell_xml(&sheet1(&wb.to_bytes().unwrap()), "A1").contains(r#" s="0""#));
}

/// #665 / PR #668 round 1 m1: the first rename's tag is the Base's. A cell edited again after
/// a rename is dirty over the re-parsed text; a second rename must not take that text as its Base.
#[test]
fn the_first_rename_keeps_the_base_tag() {
    let base = sales_base();
    let saved = |ops: &[OpInput]| {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, ops);
        cell_xml(&sheet1(&j.save().unwrap()), "A1")
    };
    let (r1, r2) = (rename("Sales", "Ts"), rename("Ts", "Tu"));
    let edits = [num("A1", 5.0), c1("A1", CellCall::Font(bold())), c1("A1", CellCall::StyleIndex(0))];
    let late = saved(&[&edits[..], &[r1.clone(), num("A1", 6.0), r2.clone()]].concat());
    assert!(!late.contains(" s="), "{late}");
    assert_eq!(late, saved(&[&[r1, r2][..], &edits[..], &[num("A1", 6.0)]].concat()));
}

/// #665 / PR #668 round 1 m2: a copy's inherited cell has no Base cell even when a table rename
/// took a tag for it (the copy's own text, ADR-0031 §6.2): the no-Base rule wins.
#[test]
fn no_base_wins_over_a_rename_tag() {
    let base = sales_base();
    let copied = |ops: &[OpInput]| {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, ops);
        let out = j.save().unwrap();
        let pkg = ooxml_core::Package::from_bytes(out.clone()).unwrap();
        let name = pkg
            .part_names()
            .find(|n| n.starts_with("xl/worksheets/sheet") && !n.ends_with("sheet1.xml") && !n.ends_with("sheet2.xml"))
            .unwrap()
            .to_owned();
        cell_xml(&part(&out, &name), "A2")
    };
    // the source's `A2` is bold, so the copy's text (the rename's tag for `Cp!A2`) has an `s`
    let pre = [num("A2", 4.0), c1("A2", CellCall::Font(bold())), super::copy::copy(0, "Cp", 2)];
    let edits = [cell(2, "A2", CellCall::Number(7.0)), cell(2, "A2", CellCall::StyleIndex(0))];
    let want = r#"<c r="A2"><v>7</v></c>"#;
    assert_eq!(copied(&[&pre[..], &edits[..], &[rename("Sales", "Ts")]].concat()), want);
    assert_eq!(copied(&[&pre[..], &[rename("Sales", "Ts")], &edits[..]].concat()), want);
    assert_eq!(copied(&[&pre[..], &edits[..]].concat()), want);
}

/// #665 / PR #668 round 1 m3: a save clears the rename tags; the next session's Base is the
/// output. `A1` is saved bold (`s` present), then set to `xf` 0 before a second rename: its
/// `s="0"` stays, as in a Journal opened on the first output.
#[test]
fn a_save_clears_the_rename_tags() {
    let first = [num("A1", 5.0), c1("A1", CellCall::Font(bold())), rename("Sales", "Ts")];
    let second = [num("A1", 6.0), c1("A1", CellCall::StyleIndex(0)), rename("Ts", "Tu")];
    let mut j = Journal::open(sales_base()).unwrap();
    run_ops(&mut j, &first);
    let out1 = j.save().unwrap();
    assert!(cell_xml(&sheet1(&out1), "A1").contains(" s="), "A1 is saved with its bold `s`");
    run_ops(&mut j, &second);
    let continued = cell_xml(&sheet1(&j.save().unwrap()), "A1");
    let mut reopened = Journal::open(out1).unwrap();
    run_ops(&mut reopened, &second);
    assert_eq!(continued, cell_xml(&sheet1(&reopened.save().unwrap()), "A1"));
    assert!(continued.contains(r#" s="0""#), "{continued}");
}

// ---------------------------------------------------------------- rows and cols (#669)

fn row_call(row: u32, call: RowCall) -> OpInput {
    OpInput::ts_new(0, OpKind::Row { row, call })
}

fn col_call(col: u32, call: ColCall) -> OpInput {
    OpInput::ts_new(0, OpKind::Cols { first: col, last: col, call })
}

fn shift(axis: crate::lib_journal::ids::Axis, insert: bool, at: u32, count: u32) -> OpInput {
    use crate::lib_journal::ids::StepKind;
    let kind = if insert { StepKind::Insert } else { StepKind::Delete };
    OpInput::ts_new(0, OpKind::Structural { axis, kind, at, count })
}

/// [`sales_base`] with a Base `col` for column H (right of the table `E1:F3`).
fn cols_base() -> Vec<u8> {
    rezip_replace(&sales_base(), "xl/worksheets/sheet1.xml", "<sheetData>", r#"<cols><col min="8" max="8" width="12" customWidth="1"/></cols><sheetData>"#)
}

/// Sheet 1 of the Journal over `base` after `ops`, saved.
fn saved_sheet(base: &[u8], ops: &[OpInput]) -> String {
    let mut j = Journal::open(base.to_vec()).unwrap();
    run_ops(&mut j, ops);
    sheet1(&j.save().unwrap())
}

/// The edits of #669 (below and right of the table, so rows and cols can move): Base row 4 and
/// a new row 6 hidden and given a height, Base col H hidden, a new col J.
fn axis_edits() -> Vec<OpInput> {
    vec![
        row_call(3, RowCall::Hidden(true)),
        row_call(3, RowCall::Height(20.0)),
        row_call(5, RowCall::Hidden(true)),
        row_call(5, RowCall::Height(20.0)),
        col_call(7, ColCall::Hidden(true)),
        col_call(9, ColCall::Hidden(true)),
        col_call(9, ColCall::Width(9.0)),
    ]
}

/// The open tags of `row` and `col` in `xml`, in order.
fn axis_tags(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for open in ["<row ", "<col "] {
        let mut rest = xml;
        while let Some(i) = rest.find(open) {
            let end = i + rest[i..].find('>').unwrap() + 1;
            out.push(&rest[i..end]);
            rest = &rest[end..];
        }
    }
    out
}

/// #669 (PR #668 round 1 m4): a table rename re-parses the sheet, so rows and cols edited before
/// it are clean nodes afterwards; their attribute order still follows the Base tag taken just
/// before, as when the rename comes first. Rows and cols not edited keep their bytes.
#[test]
fn rows_and_cols_edited_before_a_table_rename_are_ordered() {
    let base = cols_base();
    for r in [rename("Sales", "Ts"), rename_col("Sales", "h1", "h3")] {
        let late = saved_sheet(&base, &[axis_edits(), vec![r.clone()]].concat());
        assert!(late.contains(r#"<row r="4" ht="20" hidden="1" customHeight="1""#), "{late}");
        assert!(late.contains(r#"<row r="6" ht="20" hidden="1" customHeight="1""#), "{late}");
        assert!(late.contains(r#"<col min="8" max="8" width="12" hidden="1" customWidth="1"/>"#), "{late}");
        assert!(late.contains(r#"<col min="10" max="10" width="9" hidden="1" customWidth="1"/>"#), "{late}");
        assert_eq!(late, saved_sheet(&base, &[vec![r], axis_edits()].concat()));
        // the untouched rows keep their Base bytes
        let (b, l) = (sheet1(&base), late.clone());
        let untouched = |x: &str| axis_tags(x).into_iter().filter(|t| t.starts_with("<row") && ![r#"r="4""#, r#"r="6""#].iter().any(|r| t.contains(r))).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(untouched(&b), untouched(&l));
    }
}

/// #669: the tags follow their row and col by id through inserts and deletes after the rename.
#[test]
fn rename_tags_of_rows_and_cols_follow_their_ids() {
    use crate::lib_journal::ids::Axis;
    let base = cols_base();
    let r = rename("Sales", "Ts");
    for moves in [
        vec![shift(Axis::Row, true, 3, 2), shift(Axis::Col, true, 6, 1)],
        vec![shift(Axis::Row, false, 4, 1), shift(Axis::Col, false, 6, 1)],
        // the edited rows and col themselves go: their tags go with them
        vec![shift(Axis::Row, false, 3, 1), shift(Axis::Row, false, 4, 1), shift(Axis::Col, false, 7, 1)],
    ] {
        let late = saved_sheet(&base, &[axis_edits(), vec![r.clone()], moves.clone()].concat());
        assert_eq!(late, saved_sheet(&base, &[vec![r.clone()], axis_edits(), moves.clone()].concat()), "{moves:?}");
        assert!(!late.contains(r#"hidden="1" ht="#), "{late}");
    }
}

/// PR #672 round 1 m1: a tagged row is compared without `r`. A Base row out of schema order
/// that an insert above it only moved keeps its Base order across a later rename.
#[test]
fn a_row_only_moved_before_a_rename_keeps_its_base_order() {
    use crate::lib_journal::ids::Axis;
    let base = rezip_replace(&sales_base(), "xl/worksheets/sheet1.xml", r#"<row r="5""#, r#"<row r="5" customHeight="1" ht="18""#);
    let (ins, r) = (shift(Axis::Row, true, 4, 1), rename("Sales", "Ts"));
    let late = saved_sheet(&base, &[ins.clone(), r.clone()]);
    assert!(late.contains(r#"<row r="6" customHeight="1" ht="18">"#), "{late}");
    assert_eq!(late, saved_sheet(&base, &[r, ins]));
}

/// #669: the first rename's tag wins (a row edited again between two renames), a save clears
/// the tags, and a replay or a truncate takes them again or drops them.
#[test]
fn rename_tags_of_rows_and_cols_through_renames_saves_replays_and_truncates() {
    let base = cols_base();
    let (r1, r2) = (rename("Sales", "Ts"), rename("Ts", "Tu"));
    // set again between the renames: the second rename's tag is the first's re-parsed text
    let again = vec![row_call(5, RowCall::Hidden(false)), row_call(5, RowCall::Hidden(true))];
    let late = saved_sheet(&base, &[axis_edits(), vec![r1.clone()], again.clone(), vec![r2.clone()]].concat());
    assert!(late.contains(r#"<row r="6" ht="20" hidden="1" customHeight="1""#), "{late}");
    assert_eq!(late, saved_sheet(&base, &[vec![r1.clone(), r2.clone()], axis_edits(), again.clone()].concat()));
    // save, then continue: as a Journal opened on the output. Base row 2 is out of schema order;
    // set back to its Base attributes after the save, it is ordered against the output, not
    // against the old Base's tag the rename took
    let odd = rezip_replace(&base, "xl/worksheets/sheet1.xml", r#"<row r="2""#, r#"<row r="2" hidden="1" ht="15" customHeight="1""#);
    let mut j = Journal::open(odd).unwrap();
    run_ops(&mut j, &[axis_edits(), vec![row_call(1, RowCall::Height(20.0)), r1.clone()]].concat());
    let out1 = j.save().unwrap();
    let second = [row_call(1, RowCall::Height(15.0)), col_call(7, ColCall::Width(14.0)), r2.clone()];
    run_ops(&mut j, &second);
    let continued = sheet1(&j.save().unwrap());
    assert!(continued.contains(r#"<row r="2" ht="15" hidden="1" customHeight="1""#), "{continued}");
    assert_eq!(continued, saved_sheet(&out1, &second));
    // replay, and truncate before and after the rename
    let ops = [axis_edits(), vec![r1.clone()], again].concat();
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    j.rebuild().unwrap();
    assert_eq!(sheet1(&j.save().unwrap()), saved_sheet(&base, &ops));
    for cut in 0..=ops.len() as u64 {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &ops);
        j.truncate(cut).unwrap();
        assert_eq!(sheet1(&j.save().unwrap()), saved_sheet(&base, &ops[..cut as usize]), "cut {cut}");
    }
}

pub(super) fn rename_col(table: &str, old: &str, new: &str) -> OpInput {
    OpInput::ts_new(0, OpKind::Table(TableCall::RenameColumn { table: table.into(), old: old.into(), new: new.into() }))
}

/// The position fixture with the table `Sales` on `Sheet1!E1:F3` (headers `h1`, `h2`), a
/// headerless table `Bare` on `Sheet2!C1:D2`, and on `Sheet1` the formulas
/// `G1 = ROWS(INDIRECT("Sales[h1]"))` (2), `G2 = Sales[[#Headers],[h1]]&"x"` ("h1x") and
/// `G3 = SUM(Sales[h1])` (7), with their caches. `dimension` is left at the fixture's
/// `A1:C8`, so a header write outside it grows it (C5).
pub(super) fn sales_base() -> Vec<u8> {
    let mut wb = Workbook::from_bytes(position_workbook_flat()).unwrap();
    {
        let mut ws = wb.worksheet_by_index(0).unwrap();
        ws.cell_mut(0, 4).unwrap().set_string("h1").unwrap();
        ws.cell_mut(0, 5).unwrap().set_string("h2").unwrap();
        for (r, v) in [(1, 3.0), (2, 4.0)] {
            ws.cell_mut(r, 4).unwrap().set_number(v).unwrap();
            ws.cell_mut(r, 5).unwrap().set_number(v * 10.0).unwrap();
        }
        ws.add_table(crate::Table::new(crate::CellRange::parse("E1:F3").unwrap()).name("Sales")).unwrap();
    }
    {
        let mut ws = wb.worksheet_by_index(1).unwrap();
        ws.add_table(crate::Table::new(crate::CellRange::parse("C1:D2").unwrap()).name("Bare").header_row(false)).unwrap();
    }
    let bytes = wb.to_bytes().unwrap();
    let xml = sheet1(&bytes);
    let dim = &xml[xml.find("<dimension ref=\"").unwrap()..];
    let dim = &dim[..dim.find("/>").unwrap() + 2];
    let bytes = rezip_replace(&bytes, "xl/worksheets/sheet1.xml", dim, r#"<dimension ref="A1:C8"/>"#);
    // the caches a calculating application would have written
    let row = |b: &[u8], next: u32, c: &str| rezip_replace(b, "xl/worksheets/sheet1.xml", &format!("</row><row r=\"{next}\">"), &format!("{c}</row><row r=\"{next}\">"));
    let bytes = row(&bytes, 2, r#"<c r="G1"><f>ROWS(INDIRECT("Sales[h1]"))</f><v>2</v></c>"#);
    let bytes = row(&bytes, 3, r#"<c r="G2" t="str"><f>Sales[[#Headers],[h1]]&amp;"x"</f><v>h1x</v></c>"#);
    row(&bytes, 4, r#"<c r="G3"><f>SUM(Sales[h1])</f><v>7</v></c>"#)
}

fn part(bytes: &[u8], name: &str) -> String {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pkg.read_part(name).unwrap().to_vec()).unwrap()
}

fn sheet1(bytes: &[u8]) -> String {
    part(bytes, "xl/worksheets/sheet1.xml")
}

/// The `<c>` element of `a1` in `xml`.
fn cell_xml(xml: &str, a1: &str) -> String {
    let start = xml.find(&format!(r#"<c r="{a1}""#)).unwrap_or_else(|| panic!("no {a1} in {xml}"));
    let end = start + xml[start..].find("</c>").map_or_else(|| xml[start..].find("/>").unwrap() + 2, |e| e + 4);
    xml[start..end].to_owned()
}

/// The rebuilds run so far: the narrowed ones (reused, not) and the whole ones.
fn rebuilds() -> ((u32, u32), u32) {
    (NARROWED.with(std::cell::Cell::get), crate::read_counts::get()[crate::read_counts::Read::WholeLoad as usize])
}

/// The Journal over `base` after `ops` (with `m`), saved; asserts the save's outcome
/// (`full`: ADR-0029's outcome 2, else outcome 1).
fn save_with(base: &[u8], ops: &[OpInput], m: Option<SheetMutant>, full: bool) -> Vec<u8> {
    let mut j = Journal::open(base.to_vec()).unwrap();
    *j.ts_sheet_mutant_mut() = m;
    run_ops(&mut j, ops);
    let (rebased, fulls) = (super::rebase::outcomes(), super::rebase::full_outcomes());
    // #655 (review m2): `TableNoEpoch` restores the pre-rename snapshot and marks the restored
    // nodes clean, so a clean tree differs from its source (in production the epoch stops this);
    // the census walk of it is then not its text scan and the verification would panic
    let verify = crate::workbook::VERIFY_CENSUS_TREE.replace(m != Some(SheetMutant::TableNoEpoch));
    let out = j.save().unwrap();
    crate::workbook::VERIFY_CENSUS_TREE.set(verify);
    assert_eq!(super::rebase::outcomes(), rebased + 1, "the save is rebased");
    assert_eq!(super::rebase::full_outcomes(), fulls + u32::from(full), "outcome {}", if full { 2 } else { 1 });
    out
}

/// Oracle 1 (P, the cache and changed-set predicates) and the live save (outcome 1).
fn check(base: &[u8], ops: &[OpInput]) -> Vec<u8> {
    run(base, ops.to_vec()).finish_live();
    save_with(base, ops, None, false)
}

/// Oracle 1 with a mutant on: `true` when it holds.
fn holds_with(base: &[u8], ops: &[OpInput], m: SheetMutant) -> bool {
    let (base, ops) = (base.to_vec(), ops.to_vec());
    std::panic::catch_unwind(move || {
        let mut p = Pair::new(&base);
        *p.j.ts_sheet_mutant_mut() = Some(m);
        crate::mutant_env::own();
        for op in ops {
            let _ = p.step(op);
        }
        p.finish_live();
    })
    .is_ok()
}

/// Replay rebuilds the shadow byte for byte, and its `calcs` and epoch (oracle 12).
fn replays(base: &[u8], ops: &[OpInput]) -> bool {
    let mut j = Journal::open(base.to_vec()).unwrap();
    run_ops(&mut j, ops);
    let before = (j.shadow().to_bytes().unwrap(), j.ts_calcs().clone(), j.ts_epoch(), j.ts_carried().clone());
    j.rebuild().unwrap();
    before == (j.shadow().to_bytes().unwrap(), j.ts_calcs().clone(), j.ts_epoch(), j.ts_carried().clone())
}

fn content_key(j: &Journal, sheet: usize, a1: &str) -> Key {
    j.field_key(sheet, at(a1), Field::Content)
}

// ---------------------------------------------------------------- the record (§5 product change)

/// The fixed case of §5: `ROWS(INDIRECT("Sales[h1]"))` with a cache, a session write, the rename:
/// the sequential side strips the cache (an `Everything` formula), and only the op's record
/// carries that strip to the Journal's save. `read_range` masks it before the save.
#[test]
fn a_table_rename_strips_an_indirect_cache_through_its_record() {
    let base = sales_base();
    let ops = vec![num("A8", 5.0), rename("Sales", "Sales2")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    assert!(j.ts_calcs().contains_key(&2), "the op's record is kept by seq");
    let read = j.read_range(0, crate::CellRange::parse("G1").unwrap(), &crate::ReadOptions::default()).unwrap();
    assert_eq!(read.cells[0].value, crate::ReadValue::Blank, "the pending strip is masked");
    let out = check(&base, &ops);
    assert_eq!(cell_xml(&sheet1(&out), "G1"), r#"<c r="G1"><f>ROWS(INDIRECT("Sales[h1]"))</f></c>"#);
    assert!(cell_xml(&sheet1(&out), "G3").contains("SUM(Sales2[h1])"));
    assert!(part(&out, "xl/tables/table1.xml").contains(r#"name="Sales2""#));
}

#[test]
fn mutant_table_rename_no_record_keeps_the_stale_cache() {
    let base = sales_base();
    // no cell write: R3 would seed every `Everything` formula from it, record or not
    let ops = vec![rename("Sales", "Sales2")];
    assert_eq!(cell_xml(&sheet1(&check(&base, &ops)), "G1"), r#"<c r="G1"><f>ROWS(INDIRECT("Sales[h1]"))</f></c>"#);
    let out = save_with(&base, &ops, Some(SheetMutant::TableRenameNoRecord), false);
    assert!(cell_xml(&sheet1(&out), "G1").contains("<v>2</v>"), "the mutant keeps the cache");
    assert!(!holds_with(&base, &ops, SheetMutant::TableRenameNoRecord), "oracle 1's cache predicate kills it");
}

/// Round 1 n1: a refused rename leaves no record behind, though the call before it left one.
#[test]
fn a_refused_rename_leaves_no_record() {
    let mut wb = Workbook::from_bytes(sales_base()).unwrap();
    wb.set_calc_policy(crate::workbook::CalcPolicy::Deferred);
    wb.rename_table("Sales", "Sales2").unwrap();
    assert!(wb.take_structural_calc().is_some(), "a rename records");
    wb.set_defined_name("Nn", "Sheet1!$A$1", None, None).unwrap();
    assert!(wb.rename_table("Nope", "X").is_err());
    assert!(wb.take_structural_calc().is_none(), "the refused rename reset the name edit's record");
    wb.set_defined_name("Nn", "Sheet1!$A$2", None, None).unwrap();
    assert!(wb.rename_table_column("Sales2", "nope", "X").is_err());
    assert!(wb.take_structural_calc().is_none(), "the refused column rename too");
}

// ---------------------------------------------------------------- the header cell (§5)

/// A header rename with a dependent: the header is a target, carried when the epoch closes; the
/// dependent's text is rewritten and its cache stripped through the record; the op is keyed
/// `Key::Barrier(seq)` and closes every snapshot.
#[test]
fn a_column_rename_carries_its_header_and_closes_the_epoch() {
    let base = sales_base();
    let ops = vec![num("A8", 5.0), rename_col("Sales", "h1", "h3")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops[..1]);
    assert_eq!(j.open_snapshots(), 1);
    run_ops(&mut j, &ops[1..]);
    assert_eq!((j.open_snapshots(), j.ts_epoch()), (0, Epoch::new(1)), "every snapshot closed, the epoch bumped");
    assert_eq!(super::barrier::barrier_seqs(&j), vec![2], "keyed `Key::Barrier(seq)` (§2.2)");
    let header = j.cell_key(0, at("E1"));
    assert!(j.ts_carried().get(&header).is_some_and(|c| c.ts_content_seq() == Some(2)), "the header is carried with a content mark");
    let out = check(&base, &ops);
    let xml = sheet1(&out);
    assert_eq!(cell_xml(&xml, "G2"), r#"<c r="G2"><f>Sales[[#Headers],[h3]]&amp;"x"</f></c>"#);
    assert!(xml.contains(r#"<dimension ref="A1:G8"/>"#) || xml.contains(r#"<dimension ref="A1:E8"/>"#), "{xml}");
    assert!(part(&out, "xl/tables/table1.xml").contains(r#"name="h3""#));
}

#[test]
fn mutant_header_not_target_is_killed_by_oracle_1() {
    let ops = vec![num("A8", 5.0), rename_col("Sales", "h1", "h3")];
    assert!(!holds_with(&sales_base(), &ops, SheetMutant::HeaderNotTarget));
}

/// The round 9 M1 shape: `G1 = ROWS(INDIRECT("Sales[h1]"))` (cache 2) overwritten, the table
/// renamed (the text stays, its value is now `#REF!`), `G1` written back: the closed epoch makes
/// the write-back a formula without a cache, as sequentially (the record does not name `G1`: it
/// held a number); without it R2 judges the write-back against the Base snapshot.
#[test]
fn the_round_9_m1_shape_across_a_table_rename() {
    let text = r#"ROWS(INDIRECT("Sales[h1]"))"#;
    let ops = vec![num("G1", 9.0), rename("Sales", "Sales2"), formula("G1", text)];
    let out = check(&sales_base(), &ops);
    assert_eq!(cell_xml(&sheet1(&out), "G1"), format!(r#"<c r="G1"><f>{text}</f></c>"#));
    // the mutant saves something else (R2 judges the write-back against the open Base snapshot)
    let bad = save_with(&sales_base(), &ops, Some(SheetMutant::TableNoEpoch), false);
    assert_ne!(cell_xml(&sheet1(&bad), "G1"), cell_xml(&sheet1(&out), "G1"), "TableNoEpoch");
    assert!(!holds_with(&sales_base(), &ops, SheetMutant::TableNoEpoch), "oracle 1 kills TableNoEpoch");
}

/// Round 1 B2: `set_string("h9")` on the header `F1` (header sync renames `h2`), then
/// `rename_table_column("Sales", "h9", "h10")`: the header's echo has ended, and the normalized
/// read and P give `h10`.
#[test]
fn round_1_b2_the_header_echo_ends() {
    let base = sales_base();
    let ops = vec![c1("F1", CellCall::String("h9".into())), rename_col("Sales", "h9", "h10")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops[..1]);
    let key = content_key(&j, 0, "F1");
    assert!(j.echo(&key).unwrap().is_some(), "live before the rename");
    run_ops(&mut j, &ops[1..]);
    assert!(j.echo(&key).unwrap().is_none(), "ended by the rename");
    assert_eq!(j.ts_echo_ends().get(&(key, 1)), Some(&2));
    let read = j.read_normalized(0, at("F1")).unwrap();
    assert_eq!(*read.ts_value(), crate::CellValue::String("h10".into()));
    j.rebuild().unwrap();
    assert!(j.echo(&key).unwrap().is_none(), "a replay ends it again");
    let out = check(&base, &ops);
    assert!(part(&out, "xl/tables/table1.xml").contains(r#"name="h10""#));
}

#[test]
fn mutant_header_echo_kept_is_killed_by_the_b2_case() {
    let mut j = Journal::open(sales_base()).unwrap();
    *j.ts_sheet_mutant_mut() = Some(SheetMutant::HeaderEchoKept);
    crate::mutant_env::own();
    run_ops(&mut j, &[c1("F1", CellCall::String("h9".into())), rename_col("Sales", "h9", "h10")]);
    let key = content_key(&j, 0, "F1");
    assert!(j.echo(&key).unwrap().is_some(), "the mutant keeps the stale `h9` echo");
}

/// Review m1: the table `Far` with headers on `Sheet2!C1:D3` (`h1`, `h2`), and on `Sheet1`
/// `G1 = Sheet2!C1&"y"` ("h1y") and `G2 = Far[[#Headers],[h1]]&"x"` ("h1x") with their caches:
/// the header target is on sheet 1, not 0.
fn far_base() -> Vec<u8> {
    let mut wb = Workbook::from_bytes(position_workbook_flat()).unwrap();
    {
        let mut ws = wb.worksheet_by_index(1).unwrap();
        ws.cell_mut(0, 2).unwrap().set_string("h1").unwrap();
        ws.cell_mut(0, 3).unwrap().set_string("h2").unwrap();
        for (r, v) in [(1, 3.0), (2, 4.0)] {
            ws.cell_mut(r, 2).unwrap().set_number(v).unwrap();
            ws.cell_mut(r, 3).unwrap().set_number(v * 10.0).unwrap();
        }
        ws.add_table(crate::Table::new(crate::CellRange::parse("C1:D3").unwrap()).name("Far")).unwrap();
    }
    let bytes = wb.to_bytes().unwrap();
    let row = |b: &[u8], next: u32, c: &str| rezip_replace(b, "xl/worksheets/sheet1.xml", &format!("</row><row r=\"{next}\">"), &format!("{c}</row><row r=\"{next}\">"));
    let bytes = row(&bytes, 2, r#"<c r="G1" t="str"><f>Sheet2!C1&amp;"y"</f><v>h1y</v></c>"#);
    row(&bytes, 3, r#"<c r="G2" t="str"><f>Far[[#Headers],[h1]]&amp;"x"</f><v>h1x</v></c>"#)
}

/// Review m1: a column rename of a table on `Sheet2` carries the header on `Sheet2` (not the
/// same address on `Sheet1`), rewrites the structured reference and strips the direct one.
#[test]
fn a_column_rename_on_sheet2_carries_its_header() {
    let base = far_base();
    let ops = vec![num("A8", 5.0), rename_col("Far", "h1", "h3")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    let header = j.cell_key(1, at("C1"));
    assert!(j.ts_carried().get(&header).is_some_and(|c| c.ts_content_seq() == Some(2)), "the Sheet2 header is carried");
    assert!(!j.ts_carried().contains_key(&j.cell_key(0, at("C1"))), "not Sheet1's C1");
    let out = check(&base, &ops);
    let xml = sheet1(&out);
    assert_eq!(cell_xml(&xml, "G2"), r#"<c r="G2"><f>Far[[#Headers],[h3]]&amp;"x"</f></c>"#);
    assert!(!cell_xml(&xml, "G1").contains("<v>h1y</v>"), "the direct reference's cache is stripped");
    assert!(replays(&base, &ops));
}

/// Review m1, the B2 shape on `Sheet2`: the header `Sheet2!D1` written, then its column renamed:
/// the header's echo ends.
#[test]
fn the_b2_header_echo_ends_on_sheet2() {
    let base = far_base();
    let ops = vec![cell(1, "D1", CellCall::String("h9".into())), rename_col("Far", "h9", "h10")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops[..1]);
    let key = content_key(&j, 1, "D1");
    assert!(j.echo(&key).unwrap().is_some(), "live before the rename");
    run_ops(&mut j, &ops[1..]);
    assert!(j.echo(&key).unwrap().is_none(), "ended by the rename");
    assert_eq!(*j.read_normalized(1, at("D1")).unwrap().ts_value(), crate::CellValue::String("h10".into()));
    check(&base, &ops);
    assert!(replays(&base, &ops));
}

/// A column rename on a headerless table has no target; one naming a missing column is the
/// call's refusal (below).
#[test]
fn a_column_rename_without_a_header_row_has_no_target() {
    let base = sales_base();
    let ops = vec![num("A8", 5.0), rename_col("Bare", "Column1", "Qty")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    assert_eq!(j.current_seq(), 2, "logged");
    assert!(j.ts_carried().keys().all(|k| k.ts_sheet() == j.ts_sheets()[0]), "no cell of `Sheet2` is carried");
    check(&base, &ops);
    assert!(replays(&base, &ops));
}

// ---------------------------------------------------------------- echoes of rewritten formulas

#[test]
fn a_rename_ends_the_echo_of_a_session_formula_it_rewrites() {
    let base = sales_base();
    let ops = vec![formula("H1", "SUM(Sales[h2])"), formula("H2", "A1+1"), rename("Sales", "Sales2")];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    let (h1, h2) = (content_key(&j, 0, "H1"), content_key(&j, 0, "H2"));
    assert!(j.echo(&h1).unwrap().is_none(), "the shadow's text is now `SUM(Sales2[h2])`");
    assert_eq!(j.ts_echo_ends().get(&(h1, 1)), Some(&3));
    assert!(j.echo(&h2).unwrap().is_some(), "a formula the rename left alone keeps its echo");
    check(&base, &ops);
    // the mutant keeps the stale text's echo
    let mut j = Journal::open(base).unwrap();
    *j.ts_sheet_mutant_mut() = Some(SheetMutant::EchoKeptOnTableRename);
    crate::mutant_env::own();
    run_ops(&mut j, &ops);
    assert!(j.echo(&h1).unwrap().is_some(), "EchoKeptOnTableRename");
}

// ---------------------------------------------------------------- no-op calls (§2.5)

#[test]
fn a_rename_to_the_same_name_is_not_logged() {
    let base = sales_base();
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &[num("A8", 2.0)]);
    let (seq, len, bytes, epoch) = (j.current_seq(), j.log().len(), j.shadow().to_bytes().unwrap(), j.ts_epoch());
    let taken = rebuilds();
    for op in [rename("Sales", "Sales"), rename("sales", "Sales"), rename_col("Sales", "h1", "h1"), rename_col("Bare", "Column2", "Column2")] {
        assert_eq!(j.append(Api::Native, op.clone()).unwrap(), seq, "{op:?}");
        assert_eq!((j.current_seq(), j.log().len(), j.ts_epoch()), (seq, len, epoch), "{op:?}: not logged");
        assert_eq!(j.open_snapshots(), 1, "{op:?}: no snapshot closed");
    }
    assert!(j.shadow().to_bytes().unwrap() == bytes);
    assert_eq!(rebuilds(), taken, "no rebuild ran");
}

// ---------------------------------------------------------------- the narrowed rebuild (§5 "Rebuild")

#[test]
fn a_table_rename_takes_the_narrowed_rebuild_once() {
    for op in [rename("Sales", "Sales2"), rename_col("Sales", "h1", "h3"), rename_col("Bare", "Column1", "Qty"), rename_col("Sales", "h2", "H2")] {
        let mut j = Journal::open(sales_base()).unwrap();
        let before = rebuilds();
        run_ops(&mut j, std::slice::from_ref(&op));
        let after = rebuilds();
        assert_eq!(j.current_seq(), 1, "{op:?}: logged");
        // (a whole load in a test is `verify_narrow`'s)
        assert_eq!(((after.0).0 - (before.0).0, (after.0).1 - (before.0).1), (1, 0), "{op:?}: the narrowed rebuild, taken once");
    }
}

/// ADR-0032 §5, M6's check on the op that rebuilds past `finish` (PR #644 M1): a table rename
/// that leaves the sheet it rewrites out of `touched` fails the check itself, before
/// `verify_narrow` compares the rebuild with a whole one.
#[test]
fn the_touched_check_runs_on_a_table_rename() {
    use crate::workbook::{NARROW_MUTANT, NarrowMutant};
    let mut wb = Workbook::from_bytes(sales_base()).unwrap();
    NARROW_MUTANT.set(NarrowMutant::RenameDocsUntouched);
    crate::mutant_env::own();
    let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wb.rename_table("Sales", "Sales2"))).unwrap_err();
    NARROW_MUTANT.set(NarrowMutant::None);
    let msg = e.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(msg.contains("not in `touched`"), "killed by another failure: {msg}");
}

/// The product change does not change a `Workbook`'s output under the default policy: the same
/// calls with the whole rebuild (`NARROW_OFF`) and with the identity map write the same bytes,
/// and the record is not read there (ADR-0031 Consequences).
#[test]
fn the_product_change_keeps_the_default_output() {
    let calls: [fn(&mut Workbook); 3] = [
        |wb| drop(wb.rename_table("Sales", "Sales2").unwrap()),
        |wb| drop(wb.rename_table_column("Sales2", "h1", "h3").unwrap()),
        |wb| drop(wb.rename_table_column("Bare", "Column1", "Qty").unwrap()),
    ];
    let out = |narrow_off: bool| {
        crate::workbook::NARROW_OFF.with(|c| c.set(narrow_off));
        let mut wb = Workbook::from_bytes(sales_base()).unwrap();
        for call in &calls {
            call(&mut wb);
            wb.worksheet_by_index(0).unwrap().cell_mut(9, 0).unwrap().set_string("after").unwrap();
        }
        crate::workbook::NARROW_OFF.with(|c| c.set(false));
        wb.to_bytes().unwrap()
    };
    let (narrow, whole) = (out(false), out(true));
    // the header write appends a shared string: a cache of the items read before is not kept
    let mut wb = Workbook::from_bytes(sales_base()).unwrap();
    let header = |wb: &mut Workbook| wb.worksheet_by_index(0).unwrap().cell(0, 4).unwrap().unwrap().value().unwrap();
    assert_eq!(header(&mut wb), crate::CellValue::String("h1".into()));
    wb.rename_table_column("Sales", "h1", "h3").unwrap();
    assert_eq!(header(&mut wb), crate::CellValue::String("h3".into()));
    assert!(narrow == whole, "the identity map changes the output");
    // and the first call's strips are applied (the policy strips; the record changes nothing)
    assert_eq!(cell_xml(&sheet1(&whole), "G1"), r#"<c r="G1"><f>ROWS(INDIRECT("Sales[h1]"))</f></c>"#);
}

// ---------------------------------------------------------------- a formula header and calcChain (#636)

/// [`sales_base`] with the header `E1` a formula (`"h"&"1"`, cache `h1`) that calcChain lists.
/// `only`: calcChain lists `E1` alone; else `E1` after the fixture's entries.
fn formula_header_base(only: bool) -> Vec<u8> {
    let base = sales_base();
    let e1 = cell_xml(&sheet1(&base), "E1");
    let base = rezip_replace(&base, "xl/worksheets/sheet1.xml", &e1, r#"<c r="E1" t="str"><f>"h"&amp;"1"</f><v>h1</v></c>"#);
    let chain = part(&base, "xl/calcChain.xml");
    let entries = &chain[chain.find("<c ").unwrap()..chain.rfind("</calcChain>").unwrap()];
    let to = if only { r#"<c r="E1" i="1"/>"#.to_owned() } else { format!(r#"{entries}<c r="E1" i="1"/>"#) };
    rezip_replace(&base, "xl/calcChain.xml", entries, &to)
}

fn has_calc_chain(bytes: &[u8]) -> bool {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    pkg.contains("xl/calcChain.xml")
        || part(bytes, "xl/_rels/workbook.xml.rels").contains("calcChain")
        || part(bytes, "[Content_Types].xml").contains("calcChain")
}

/// A formula header written as a string removes calcChain with its relationship and content
/// type, as a plain cell write over a formula does (ADR-0003 §4.3: the part goes, entries are
/// not maintained), whether calcChain lists other cells or `E1` alone. The Journal's save finds
/// the removal from the formula set (the record keeps `removes_calc_chain: false`, ADR-0031 §5)
/// and oracle 1 holds.
#[test]
fn a_formula_header_rename_removes_the_calc_chain() {
    for only in [false, true] {
        let base = formula_header_base(only);
        assert!(has_calc_chain(&base) && part(&base, "xl/calcChain.xml").contains(r#"<c r="E1""#));
        let mut wb = Workbook::from_bytes(base.clone()).unwrap();
        wb.rename_table_column("Sales", "h1", "h3").unwrap();
        let out = wb.to_bytes().unwrap();
        assert!(!has_calc_chain(&out), "only {only}: calcChain kept");
        assert!(!cell_xml(&sheet1(&out), "E1").contains("<f>"), "only {only}: the header is a string");
        // as a plain write over another formula cell (`B1`; a write to `E1` is the header's own)
        let mut plain = Workbook::from_bytes(base.clone()).unwrap();
        plain.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("x").unwrap();
        assert!(!has_calc_chain(&plain.to_bytes().unwrap()));
        let ops = vec![num("A8", 5.0), rename_col("Sales", "h1", "h3")];
        let saved = check(&base, &ops);
        assert!(!has_calc_chain(&saved), "only {only}: the Journal keeps calcChain");
        assert!(replays(&base, &ops), "only {only}");
        // ADR-0024 C3: `Deferred` (the shadow) takes no calcChain step at append (review m2)
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &ops);
        assert!(j.shadow().ts_calc_chain().is_some(), "only {only}: the shadow removed calcChain at append");
    }
}

/// The header a shared master (`E1:F1`, `si="0"`) whose text names the renamed column: the header
/// write hands the group off to `F1` (ADR-0003 §4.2), with the text as the rename rewrote it, and
/// removes calcChain (review M1).
#[test]
fn a_shared_master_header_rename_hands_the_group_off() {
    let base = formula_header_base(false);
    let xml = sheet1(&base);
    let base = rezip_replace(&base, "xl/worksheets/sheet1.xml", &cell_xml(&xml, "E1"),
        r#"<c r="E1" t="str"><f t="shared" ref="E1:F1" si="0">IF(ROWS(Sales[h1]),"h"&amp;(COLUMN()-4))</f><v>h1</v></c>"#);
    let base = rezip_replace(&base, "xl/worksheets/sheet1.xml", &cell_xml(&xml, "F1"), r#"<c r="F1" t="str"><f t="shared" si="0"/><v>h2</v></c>"#);
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    wb.rename_table_column("Sales", "h1", "h3").unwrap();
    let out = wb.to_bytes().unwrap();
    assert!(!cell_xml(&sheet1(&out), "E1").contains("<f"), "{}", sheet1(&out));
    // the cache goes with the rewritten text (a dependent of the renamed column)
    assert_eq!(
        cell_xml(&sheet1(&out), "F1"),
        r#"<c r="F1"><f t="shared" si="0" ref="F1">IF(ROWS(Sales[h3]),"h"&amp;(COLUMN()-4))</f></c>"#,
    );
    assert!(!has_calc_chain(&out));
    let ops = vec![num("A8", 5.0), rename_col("Sales", "h1", "h3")];
    check(&base, &ops);
    assert!(replays(&base, &ops));
}

/// A workbook whose calcChain cannot be removed (a relationship of another type also targets it):
/// the formula header's rename refuses as a plain write over a formula does, and changes nothing
/// (review m1).
#[test]
fn a_formula_header_rename_refuses_an_unremovable_calc_chain() {
    let base = formula_header_base(false);
    let rels = part(&base, "xl/_rels/workbook.xml.rels");
    let base = rezip_replace(&base, "xl/_rels/workbook.xml.rels", "</Relationships>",
        r#"<Relationship Id="rIdX" Type="http://example.com/x" Target="calcChain.xml"/></Relationships>"#);
    assert!(part(&base, "xl/_rels/workbook.xml.rels") != rels);
    let untouched = Workbook::from_bytes(base.clone()).unwrap().to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    for _ in 0..2 {
        let e = wb.rename_table_column("Sales", "h1", "h3");
        std::assert_matches!(e, Err(crate::Error::Core(ooxml_core::Error::RemovePartRefused { .. })), "{e:?}");
        assert!(wb.to_bytes().unwrap() == untouched);
    }
}

/// The header a vertical shared master (`E1:E2`) whose text would leave the sheet once moved to
/// `E2`: the hand-off refuses with `SharedFormulaMaster` (ADR-0003 §4.2), twice alike, and the
/// package stays byte-identical; the Journal refuses the append and saves the Base (review m1).
#[test]
fn a_shared_master_header_rename_refuses_a_hand_off_off_the_sheet() {
    let base = formula_header_base(false);
    let xml = sheet1(&base);
    let base = rezip_replace(&base, "xl/worksheets/sheet1.xml", &cell_xml(&xml, "E1"),
        r#"<c r="E1" t="str"><f t="shared" ref="E1:E2" si="0">"h"&amp;ROWS(A1:A1048576)</f><v>h1</v></c>"#);
    let base = rezip_replace(&base, "xl/worksheets/sheet1.xml", &cell_xml(&xml, "E2"), r#"<c r="E2"><f t="shared" si="0"/><v>3</v></c>"#);
    let untouched = Workbook::from_bytes(base.clone()).unwrap().to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    for _ in 0..2 {
        let e = wb.rename_table_column("Sales", "h1", "h3");
        std::assert_matches!(e, Err(crate::Error::SharedFormulaMaster { ref cell, .. }) if cell == "E1", "{e:?}");
        assert!(wb.to_bytes().unwrap() == untouched);
    }
    let mut j = Journal::open(base.clone()).unwrap();
    let e = j.append(Api::Native, rename_col("Sales", "h1", "h3"));
    std::assert_matches!(e, Err(JournalError::Op(crate::Error::SharedFormulaMaster { .. })), "{e:?}");
    assert!(j.save().unwrap() == Journal::open(base).unwrap().save().unwrap());
}

/// A string header keeps calcChain byte for byte (the other entries stay).
#[test]
fn a_string_header_rename_keeps_the_calc_chain() {
    let base = sales_base();
    let chain = part(&base, "xl/calcChain.xml");
    let mut wb = Workbook::from_bytes(base.clone()).unwrap();
    wb.rename_table_column("Sales", "h1", "h3").unwrap();
    assert_eq!(part(&wb.to_bytes().unwrap(), "xl/calcChain.xml"), chain);
    let ops = vec![rename_col("Sales", "h1", "h3")];
    assert_eq!(part(&check(&base, &ops), "xl/calcChain.xml"), chain);
    let mut j = Journal::open(base).unwrap();
    run_ops(&mut j, &ops);
    assert!(j.ts_calcs().values().all(|c| !c.ts_removes_calc_chain()));
}

/// The refusals before the header write still leave the package byte-identical (calcChain too).
#[test]
fn a_refused_formula_header_rename_changes_nothing() {
    let base = formula_header_base(false);
    let untouched = Workbook::from_bytes(base.clone()).unwrap().to_bytes().unwrap();
    for (old, new) in [("h1", "H2"), ("h1", ""), ("nope", "X")] {
        let mut wb = Workbook::from_bytes(base.clone()).unwrap();
        assert!(wb.rename_table_column("Sales", old, new).is_err(), "{old} -> {new}");
        assert!(wb.to_bytes().unwrap() == untouched, "{old} -> {new}");
    }
}

// ---------------------------------------------------------------- truncate, replay, faults

/// Oracle 1 over `ops`, and at every cut the truncated Journal equals one opened afresh.
fn truncates(base: &[u8], ops: &[OpInput]) {
    check(base, ops);
    for cut in 0..=ops.len() as u64 {
        let mut j = Journal::open(base.to_vec()).unwrap();
        run_ops(&mut j, ops);
        j.truncate(cut).unwrap();
        let mut t = Journal::open(base.to_vec()).unwrap();
        run_ops(&mut t, &ops[..cut as usize]);
        assert!(j.shadow().to_bytes().unwrap() == t.shadow().to_bytes().unwrap(), "cut {cut}");
        assert_eq!((j.ts_calcs().clone(), j.ts_epoch()), (t.ts_calcs().clone(), t.ts_epoch()), "cut {cut}");
        assert!(j.save().unwrap() == t.save().unwrap(), "cut {cut}");
    }
}

/// A formula header renamed twice, and renamed away and back around a formula naming it: the
/// Journal's calcChain follows the formula set (the record keeps `false`; review m3).
#[test]
fn a_formula_header_rename_truncates() {
    let base = formula_header_base(false);
    truncates(&base, &[rename_col("Sales", "h1", "h3"), rename_col("Sales", "h3", "h4")]);
    truncates(&base, &[
        num("A8", 5.0), rename_col("Sales", "h1", "h3"), formula("H1", "SUM(Sales[h3])"),
        rename_col("Sales", "h3", "h1"), num("A7", 1.0),
    ]);
}

#[test]
fn a_rename_then_truncate_before_it_replays_without_it() {
    let base = sales_base();
    let ops = vec![num("A8", 5.0), rename("Sales", "Sales2"), rename_col("Sales2", "h1", "h3"), formula("H1", "SUM(Sales2[h3])")];
    assert!(replays(&base, &ops));
    check(&base, &ops);
    for cut in 0..=ops.len() as u64 {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &ops);
        let fast = j.ts_fast_stats().ts_ineligible();
        j.truncate(cut).unwrap();
        if cut < 3 {
            assert!(j.ts_fast_stats().ts_ineligible() > fast, "cut {cut}: a table rename is never fast");
        }
        let mut t = Journal::open(base.clone()).unwrap();
        run_ops(&mut t, &ops[..cut as usize]);
        assert!(j.shadow().to_bytes().unwrap() == t.shadow().to_bytes().unwrap(), "cut {cut}");
        assert_eq!((j.ts_calcs().clone(), j.ts_epoch()), (t.ts_calcs().clone(), t.ts_epoch()), "cut {cut}");
        assert!(j.save().unwrap() == t.save().unwrap(), "cut {cut}");
    }
}

/// A fault inside a table rename is undone by replay: `Internal` at seq n+1, the Journal not
/// broken and equal to its never-failed twin, and the same op appended again takes the same seq.
#[cfg(feature = "fault-injection")]
#[test]
fn a_fault_in_a_table_rename_is_undone_by_replay() {
    use crate::journal::replay::{feed, same, twin};
    use crate::workbook::ApplyStep;
    let base = sales_base();
    let prefix = vec![num("A8", 2.0), c1("F1", CellCall::String("h9".into()))];
    let mut reached = Vec::new();
    let steps = [ApplyStep::Registry, ApplyStep::StructuralRebuild, ApplyStep::Strip, ApplyStep::Registries, ApplyStep::Target, ApplyStep::Index];
    for (which, op) in [rename("Sales", "Sales2"), rename_col("Sales", "h9", "h3"), rename_col("Bare", "Column1", "Qty")].into_iter().enumerate() {
        for step in steps {
            let mut j = Journal::open(base.clone()).unwrap();
            let ok = feed(&mut j, &prefix);
            let n = ok.len() as u64;
            j.shadow_mut().inject_apply_failure(step);
            let Err(JournalError::Internal { seq, .. }) = j.append(Api::Native, op.clone()) else { continue };
            reached.push((which, step));
            assert_eq!(seq, n + 1, "{op:?} at {step:?}");
            assert!(!j.ts_broken(), "{op:?} at {step:?}");
            let mut t = twin(&base, &ok);
            same(&mut j, &mut t);
            assert_eq!(j.append(Api::Native, op.clone()).unwrap(), n + 1, "{op:?} at {step:?}");
            t.append(Api::Native, op.clone()).unwrap();
            same(&mut j, &mut t);
            assert!(j.shadow().to_bytes().unwrap() == t.shadow().to_bytes().unwrap(), "{op:?} at {step:?}");
        }
    }
    println!("faults reached: {reached:?}");
    for which in 0..3 {
        assert!(reached.iter().any(|&(w, _)| w == which), "no fault reached op {which}: {reached:?}");
    }
    assert!(reached.iter().any(|&(w, s)| w == 1 && s == ApplyStep::Target), "the header write: {reached:?}");
}

// ---------------------------------------------------------------- refusals (Err => byte-identical)

#[test]
fn a_refused_table_rename_changes_nothing() {
    let base = sales_base();
    for (what, op) in [
        ("an unknown table", rename("Nope", "X")),
        ("an invalid new name", rename("Sales", "1bad")),
        ("a name in use", rename("Sales", "MyRange")),
        ("another table's name", rename("Sales", "Bare")),
        ("an unknown column", rename_col("Sales", "nope", "X")),
        ("a duplicate column name", rename_col("Sales", "h1", "H2")),
        ("an invalid column name", rename_col("Sales", "h1", "")),
        ("a column of an unknown table", rename_col("Nope", "h1", "X")),
    ] {
        let mut j = Journal::open(base.clone()).unwrap();
        run_ops(&mut j, &[num("A8", 2.0), c1("E1", CellCall::String("h1".into()))]);
        let fp = (j.shadow().to_bytes().unwrap(), j.current_seq(), j.keys().clone(), j.open_snapshots(), j.ts_epoch(), j.ts_calcs().clone(), j.ts_carried().clone());
        let taken = rebuilds();
        let e = j.append(Api::Native, op.clone()).expect_err(what);
        assert!(matches!(e, JournalError::Op(_)), "{what}: {e:?}");
        let after = (j.shadow().to_bytes().unwrap(), j.current_seq(), j.keys().clone(), j.open_snapshots(), j.ts_epoch(), j.ts_calcs().clone(), j.ts_carried().clone());
        assert!(after == fp, "{what}: the Journal changed");
        assert_eq!(rebuilds(), taken, "{what}: no rebuild ran");
        let key = content_key(&j, 0, "E1");
        assert!(j.echo(&key).unwrap().is_some(), "{what}: the header's echo is live");
        // the sequential call refuses the same way (oracle 1)
        let mut p = Pair::new(&base);
        p.step(num("A8", 2.0)).unwrap();
        p.step(c1("E1", CellCall::String("h1".into()))).unwrap();
        assert!(p.step(op).is_err(), "{what}");
    }
}

// ---------------------------------------------------------------- the save's outcome (§5 "Save")

/// A rename that rewrites a pivot cache's `worksheetSource/@name` re-renders a part outside the
/// rebase's allowed set: ADR-0029's outcome 2 (the full rebuild), and oracle 1 holds.
#[test]
fn a_rename_that_rewrites_a_pivot_source_takes_the_full_rebuild() {
    let ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut pkg = ooxml_core::Package::from_bytes(sales_base()).unwrap();
    pkg.add_part(
        ooxml_core::PartNameRequest::Exact("xl/pivotCache/pivotCacheDefinition1.xml".into()),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml",
        format!(r#"<pivotCacheDefinition xmlns="{ns}"><cacheSource type="worksheet"><worksheetSource name="Sales"/></cacheSource></pivotCacheDefinition>"#).as_bytes(),
    )
    .unwrap();
    let base = pkg.to_bytes().unwrap();
    let ops = vec![num("A8", 5.0), rename("Sales", "Sales2")];
    run(&base, ops.clone()).finish_live();
    let out = save_with(&base, &ops, None, true);
    assert!(part(&out, "xl/pivotCache/pivotCacheDefinition1.xml").contains(r#"name="Sales2""#));
    // without the pivot part, the same ops take outcome 1
    save_with(&sales_base(), &ops, None, false);
}


/// #650: a string header renamed away and back. Both sides grow `dimension` to `A1:E8`: the
/// sequential side by its two header writes, the Journal by the header's carried mark from the
/// first rename's epoch (ADR-0024 C5). Oracle 1 must judge the header after the op that closes
/// its epoch, not before it.
#[test]
fn a_string_header_renamed_back_keeps_its_carried_dimension() {
    let base = sales_base();
    truncates(&base, &[rename_col("Sales", "h1", "h3"), rename_col("Sales", "h3", "h1")]);
    // the header written in the same epoch and renamed back to its snapshot: R2 restores it, so
    // it is not carried and grows nothing
    truncates(&base, &[c1("F1", CellCall::String("h9".into())), rename_col("Sales", "h9", "h2")]);
}

/// #653: a copy inherits the source's carried marks (ADR-0031 C1), so oracle 1 gives the copy
/// the source's carried cells: E2 carried by the table rename, written back, then copied (both
/// sides write the copy's `dimension` as `A1:E8`); and the copy after #650's `h1→h3→h1`.
#[test]
fn a_copy_takes_the_sources_carried_dimension() {
    let base = sales_base();
    truncates(&base, &[num("E2", 9.0), rename("Sales", "Sx"), num("E2", 3.0), super::copy::copy(0, "C", 2)]);
    truncates(&base, &[rename_col("Sales", "h1", "h3"), rename_col("Sales", "h3", "h1"), super::copy::copy(0, "C", 2)]);
}

// ---------------------------------------------------------------- Base spelling (#674)

/// [`sales_base`] with Base nodes spelled with single quotes and double spaces: col H, row 5
/// (with Excel's prefixed `x14ac:dyDescent`, PR #718 m1) and cell `A5` (`t='n'`).
fn spelled_base() -> Vec<u8> {
    let p = "xl/worksheets/sheet1.xml";
    let rels = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let b = rezip_replace(&sales_base(), p, rels, &format!(r#"{rels} xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac""#));
    let b = rezip_replace(&b, p, "<sheetData>", r#"<cols><col min="8" max="8" width="12"  customWidth='1'/></cols><sheetData>"#);
    let b = rezip_replace(&b, p, r#"<row r="5">"#, r#"<row r="5"  ht='18' customHeight="1" x14ac:dyDescent='0.25'>"#);
    rezip_replace(&b, p, r#"<c r="A5">"#, r#"<c  r='A5' t='n'>"#)
}

/// The #674 cases: an edit that keeps the spelling (a shift) with one that re-renders the tag
/// (`hidden`, `s`), in both orders, a col set back to its Base attributes, and a value set back
/// to the Base's after a shift.
fn spelling_cases() -> Vec<(&'static str, Vec<OpInput>)> {
    use crate::lib_journal::ids::Axis;
    vec![
        ("inscol,hide", vec![shift(Axis::Col, true, 6, 1), col_call(8, ColCall::Hidden(true))]),
        ("hide,inscol", vec![col_call(7, ColCall::Hidden(true)), shift(Axis::Col, true, 6, 1)]),
        ("insrow,hiderow", vec![shift(Axis::Row, true, 3, 1), row_call(5, RowCall::Hidden(true))]),
        ("hiderow,insrow", vec![row_call(4, RowCall::Hidden(true)), shift(Axis::Row, true, 3, 1)]),
        ("insrow,bold", vec![shift(Axis::Row, true, 3, 1), c1("A6", CellCall::Font(bold()))]),
        ("bold,insrow", vec![c1("A5", CellCall::Font(bold())), shift(Axis::Row, true, 3, 1)]),
        // set back to the Base's attributes: still re-rendered, as without the rename
        ("hide,unhide", vec![col_call(7, ColCall::Hidden(true)), col_call(7, ColCall::Hidden(false))]),
        ("width,inscol,width back", vec![col_call(7, ColCall::Width(5.0)), shift(Axis::Col, true, 6, 1), col_call(8, ColCall::Width(12.0))]),
        ("height,insrow,height back", vec![row_call(4, RowCall::Height(20.0)), shift(Axis::Row, true, 3, 1), row_call(5, RowCall::Height(18.0))]),
    ]
}

/// #674: a table rename keeps the Base spelling (quotes, spaces) of the cols, rows and cells
/// edited before it, so the save is the same wherever the rename comes; and a save in the
/// middle gives what a Journal opened on its output gives.
#[test]
fn a_table_rename_keeps_the_base_spelling_of_nodes_edited_before_it() {
    let base = spelled_base();
    for (name, ops) in spelling_cases() {
        for r in [rename("Sales", "Ren_a"), rename_col("Sales", "h1", "h3")] {
            let first = saved_sheet(&base, &[vec![r.clone()], ops.clone()].concat());
            for k in 1..=ops.len() {
                let at_k = [&ops[..k], std::slice::from_ref(&r), &ops[k..]].concat();
                assert_eq!(saved_sheet(&base, &at_k), first, "{name}, rename after op {k}");
                // (c) save after the rename, then go on: as a Journal opened on the output
                let mut j = Journal::open(base.clone()).unwrap();
                run_ops(&mut j, &at_k[..=k]);
                let out1 = j.save().unwrap();
                run_ops(&mut j, &at_k[k + 1..]);
                let continued = sheet1(&j.save().unwrap());
                assert_eq!(continued, saved_sheet(&out1, &at_k[k + 1..]), "{name}, saved after the rename at {k}");
            }
        }
    }
    let saved = |name: &str| {
        let ops = spelling_cases().into_iter().find(|(n, _)| *n == name).unwrap().1;
        saved_sheet(&base, &[ops, vec![rename("Sales", "Ren_a")]].concat())
    };
    let col = saved("inscol,hide");
    assert!(col.contains(r#"<col min="9" max="9" width="12" hidden="1"  customWidth='1'/>"#), "{col}");
    let row = saved("insrow,hiderow");
    assert!(row.contains(r#"<row r="6"  ht='18' hidden="1" customHeight="1" x14ac:dyDescent='0.25'>"#), "{row}");
    let cell = saved("bold,insrow");
    assert!(cell.contains(r#" t='n'>"#), "{cell}");
    let unhidden = saved("hide,unhide");
    assert!(unhidden.contains(r#"<col min="8" max="8" width="12" customWidth="1"/>"#), "{unhidden}");
    let back = saved("width,inscol,width back");
    assert!(back.contains(r#"<col min="9" max="9" width="12"  customWidth='1'/>"#), "{back}");
}

//! ADR-0023 U4b-2: the Journal's `write_changed_cells` and `clear_range`
//! against the sequential `Workbook` ones (oracles 3 second half, 7, and
//! §6.2 m1 pending strips).

use super::fixtures::{custom_styles, oracle_workbook, package};
use super::*;
use crate::{CellRange, CellValue, Col, DateKind, FormulaRead, FormulaText, RangeRead, ReadOptions, ReadValue, SheetRef, Table};

/// The sequential reference and the Journal over one Base.
struct Twin {
    seq: Workbook,
    j: Journal,
}

type Out = Result<usize, String>;

impl Twin {
    fn new(base: &[u8]) -> Twin {
        Twin {
            seq: Workbook::from_bytes(base.to_vec()).unwrap(),
            j: Journal::open(base.to_vec()).unwrap(),
        }
    }

    fn op(&mut self, input: OpInput) {
        super::super::op::apply_seq(&mut self.seq, &input).unwrap();
        self.j.append(Api::Native, input).unwrap();
    }

    fn changed(&mut self, writes: &[(CellIndex, WriteValue)]) -> Out {
        let before = state_of_journal(&self.j);
        let cw: Vec<_> = writes.iter().map(|(at, v)| (*at, cell_write(v))).collect();
        let s = self.seq.write_changed_cells(SheetRef::Index(0), &cw);
        let j = self.j.write_changed_cells(0, writes);
        self.same(s, j, &before)
    }

    fn clear(&mut self, range: &str) -> Out {
        let before = state_of_journal(&self.j);
        let range = CellRange::parse(range).unwrap();
        let s = self.seq.clear_range(SheetRef::Index(0), range);
        let j = self.j.clear_range(0, range);
        self.same(s, j, &before)
    }

    fn same(
        &mut self,
        s: Result<usize, Error>,
        j: Result<usize, JournalError>,
        before: &JournalState,
    ) -> Out {
        match (s, j) {
            (Ok(a), Ok(b)) => {
                assert_eq!(a, b, "the number written");
                if a == 0 {
                    assert_eq!(&state_of_journal(&self.j), before, "nothing written, the Journal is untouched");
                }
                Ok(a)
            }
            (Err(es), Err(JournalError::Op(ej))) => {
                assert_eq!(std::mem::discriminant(&es), std::mem::discriminant(&ej), "{es:?} / {ej:?}");
                assert_eq!(es.kind(), ej.kind());
                assert_eq!(&state_of_journal(&self.j), before, "Err => the Journal is untouched");
                Err(es.kind().to_owned())
            }
            (s, j) => panic!("sequential {s:?}, Journal {j:?}"),
        }
    }

    /// The two sides save the same projection (oracle 1's P).
    fn finish(&mut self) -> Vec<u8> {
        let seq = self.seq.to_bytes().unwrap();
        let journal = journal_save(&mut self.j);
        // the Journal's save restores cells from snapshots, so an empty
        // `<c/>` may be spelled differently: compared as oracle 1 does
        if let Some(d) = first_diff(&project(&seq), &project(&journal)) {
            panic!("the sequential save and the Journal's differ at {d}");
        }
        // P leaves the formula caches out: compare them here (M4)
        assert_eq!(formula_caches(&seq), formula_caches(&journal), "the formula caches of the two saves");
        journal
    }
}

/// Every formula cell of every worksheet part with its `t` and `<v>`
/// (round 1 M4: P does not compare them).
fn formula_caches(bytes: &[u8]) -> Vec<(String, String, Option<String>, Option<String>)> {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    let mut out = Vec::new();
    for i in 1..=4 {
        let name = format!("xl/worksheets/sheet{i}.xml");
        let Ok(raw) = pkg.read_part(&name) else { continue };
        let xml = String::from_utf8(raw).unwrap();
        let mut rest = xml.as_str();
        while let Some(a) = rest.find("<c ") {
            rest = &rest[a..];
            let open_end = rest.find('>').unwrap();
            if rest[..open_end].ends_with('/') {
                rest = &rest[open_end..];
                continue;
            }
            let end = rest.find("</c>").unwrap();
            let cell = &rest[..end];
            let head = &cell[..open_end];
            let attr = |k: &str| {
                head.find(&format!(" {k}=\"")).map(|p| {
                    let v = &head[p + k.len() + 3..];
                    v[..v.find('"').unwrap()].to_owned()
                })
            };
            if cell.contains("<f") {
                let v = cell.find("<v>").map(|p| cell[p + 3..cell.find("</v>").unwrap()].to_owned());
                let t = attr("t").filter(|t| t != "n");
                out.push((name.clone(), attr("r").unwrap(), t, v));
            }
            rest = &rest[end..];
        }
    }
    out
}

fn n(a1: &str, v: f64) -> (CellIndex, WriteValue) {
    (at(a1), WriteValue::Number(v))
}

fn s(a1: &str, v: &str) -> (CellIndex, WriteValue) {
    (at(a1), WriteValue::String(v.into()))
}

fn sheet_xml(rows: &str) -> Vec<u8> {
    package(&[("Sheet1", format!("<sheetData>{}</sheetData>", rows.replace('\'', "\"")))], &[], None, &custom_styles(false))
}

/// A fill-down shared group `B1:B4` (`A*2`), a second `C1:C4` (`A+1`).
fn two_groups() -> Vec<u8> {
    sheet_xml(concat!(
        "<row r='1'><c r='A1'><v>1</v></c>",
        "<c r='B1'><f t='shared' ref='B1:B4' si='0'>A1*2</f><v>2</v></c>",
        "<c r='C1'><f t='shared' ref='C1:C4' si='1'>A1+1</f><v>2</v></c>",
        "<c r='D1'><f>B1+C1</f><v>4</v></c></row>",
        "<row r='2'><c r='A2'><v>2</v></c><c r='B2'><f t='shared' si='0'/><v>4</v></c>",
        "<c r='C2'><f t='shared' si='1'/><v>3</v></c><c r='D2'><f>B2+C2</f><v>7</v></c></row>",
        "<row r='3'><c r='A3'><v>3</v></c><c r='B3'><f t='shared' si='0'/><v>6</v></c>",
        "<c r='C3'><f t='shared' si='1'/><v>4</v></c></row>",
        "<row r='4'><c r='A4'><v>4</v></c><c r='B4'><f t='shared' si='0'/><v>8</v></c>",
        "<c r='C4'><f t='shared' si='1'/><v>5</v></c></row>",
    ))
}

// ---- clear_range ------------------------------------------------------------

#[test]
fn clearing_a_whole_group_or_two_matches_the_sequential_call() {
    for range in ["B1:B4", "B1:C4", "A1:D4"] {
        let mut t = Twin::new(&two_groups());
        let out = t.clear(range);
        assert!(out.is_ok(), "{range}: {out:?}");
        t.finish();
    }
    let mut t = Twin::new(&two_groups());
    assert_eq!(t.clear("B1:B4"), Ok(4));
    assert_eq!(t.j.log().len(), 1, "one op");
    let bytes = t.finish();
    let xml = String::from_utf8(ooxml_core::Package::from_bytes(bytes).unwrap().read_part("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    assert!(!xml.contains("si=\"0\""), "an orphan shared formula: {xml}");
}

#[test]
fn clearing_part_of_a_group_refuses_like_the_sequential_call() {
    // (the master alone hands the group off to the next member, in both)
    for range in ["B1:B3", "B2:B4", "B1:B1", "C2:C3"] {
        let mut t = Twin::new(&two_groups());
        let out = t.clear(range);
        assert_eq!(out.is_err(), range != "B1:B1", "{range}: {out:?}");
        t.finish();
    }
}

#[test]
fn clearing_nothing_appends_nothing() {
    let mut t = Twin::new(&two_groups());
    assert_eq!(t.clear("F1:H9"), Ok(0));
    assert_eq!(t.j.log().len(), 0);
    assert_eq!(t.j.next_seq(), 1);
    t.op(num("A1", 5.0));
    assert_eq!(t.clear("F1:H9"), Ok(0));
    assert_eq!(t.j.log().len(), 1);
    t.finish();
}

#[test]
fn clear_range_refuses_what_the_sequential_call_refuses() {
    let mut t = Twin::new(&two_groups());
    let bad = CellRange { first: at("A1"), last: CellIndex { row: crate::reference::MAX_ROWS, col: 0 } };
    let before = state_of_journal(&t.j);
    let s = t.seq.clear_range(SheetRef::Index(0), bad).unwrap_err();
    let j = t.j.clear_range(0, bad).unwrap_err();
    assert!(matches!(&j, JournalError::Op(e) if e.kind() == s.kind()), "{s:?} {j:?}");
    assert_eq!(state_of_journal(&t.j), before);
    // a sheet that is not there
    assert!(t.j.clear_range(5, bad).is_err());
    assert_eq!(state_of_journal(&t.j), before);
}

#[test]
fn a_clear_after_edits_sees_the_view() {
    let mut t = Twin::new(&two_groups());
    t.op(num("A1", 9.0));
    t.op(formula("D2", "A2*5"));
    assert!(t.clear("B1:D2").is_err(), "a part of group C");
    assert_eq!(t.clear("B1:C4"), Ok(8));
    t.finish();
}

// ---- write_changed_cells: shared groups --------------------------------------

#[test]
fn whole_groups_are_replaced_in_one_call() {
    let mut t = Twin::new(&two_groups());
    let writes: Vec<_> = ["B1", "B2", "B3", "B4"].iter().enumerate().map(|(i, c)| n(c, 10.0 + i as f64)).collect();
    assert_eq!(t.changed(&writes), Ok(4));
    assert_eq!(t.j.log().len(), 1);
    t.finish();
    // a formula column replaced by a different formula, and a value column
    let mut t = Twin::new(&two_groups());
    let mut writes: Vec<_> = ["B1", "B2", "B3", "B4"].iter().map(|c| (at(c), WriteValue::Formula("A1*3".into()))).collect();
    writes.extend(["C1", "C2", "C3", "C4"].iter().map(|c| (at(c), WriteValue::Number(1.0))));
    assert_eq!(t.changed(&writes), Ok(8));
    t.finish();
}

#[test]
fn a_drop_that_leaves_part_of_a_group_still_refuses() {
    // B2..B4 equal their translated master text: dropped; B1 is alone
    let mut t = Twin::new(&two_groups());
    let writes = [
        (at("B1"), WriteValue::Formula("A1*9".into())),
        (at("B2"), WriteValue::Formula("A2*2".into())),
        (at("B3"), WriteValue::Formula("A3*2".into())),
        (at("B4"), WriteValue::Formula("A4*2".into())),
    ];
    let out = t.changed(&writes);
    assert_eq!(out, Ok(1), "the master alone is handed off, in both");
    t.finish();
    // part of a group, as numbers
    let mut t = Twin::new(&two_groups());
    assert_eq!(t.changed(&[n("B2", 1.0), n("B3", 1.0)]), Err("SharedFormulaMaster".into()));
    t.finish();
}

#[test]
fn everything_equal_writes_nothing_and_appends_nothing() {
    let mut t = Twin::new(&two_groups());
    let writes = [n("A1", 1.0), n("A2", 2.0), n("B1", 2.0), (at("D1"), WriteValue::Formula("B1+C1".into()))];
    assert_eq!(t.changed(&writes), Ok(0));
    assert_eq!(t.j.log().len(), 0);
    assert_eq!(t.j.next_seq(), 1);
    t.finish();
}

#[test]
fn validation_comes_before_the_drop_and_duplicates_refuse() {
    let mut t = Twin::new(&two_groups());
    assert_eq!(t.changed(&[n("A1", 1.0), (at("A2"), WriteValue::Number(f64::NAN))]), Err("InvalidNumber".into()));
    assert_eq!(t.changed(&[n("A1", 1.0), n("A1", 1.0)]), Err("DuplicateCellWrite".into()));
    assert!(t.changed(&[n("A1", 1.0), (at("A2"), WriteValue::Error("nope".into()))]).is_err());
    assert!(t.changed(&[(at("A2"), WriteValue::DateTime(date(), DateKind::Elapsed))]).is_err());
    t.finish();
}

#[test]
fn a_string_only_write_that_drops_leaves_no_registry_behind() {
    let base = package(&[("Sheet1", "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>same</t></is></c></row></sheetData>".into())], &[], None, &custom_styles(false));
    let mut t = Twin::new(&base);
    assert_eq!(t.changed(&[s("A1", "same")]), Ok(0));
    assert!(t.j.shadow().registries.strings.is_none());
    assert_eq!(t.changed(&[s("A1", "other"), s("B1", "new")]), Ok(2));
    t.finish();
}

// ---- every kind of write ----------------------------------------------------

#[test]
fn every_kind_of_write_value_matches_the_sequential_call() {
    let kinds: Vec<(CellIndex, WriteValue)> = vec![
        n("E1", 1.5),
        s("E2", "text"),
        (at("E3"), WriteValue::IsoDate("2024-01-02T03:04:05.000Z".into())),
        (at("E4"), WriteValue::DateTime(date(), DateKind::Date)),
        (at("E5"), WriteValue::Duration(0.5)),
        (at("E6"), WriteValue::Error("#N/A".into())),
        (at("E7"), WriteValue::Bool(true)),
        (at("E8"), WriteValue::Clear),
        (at("E9"), WriteValue::Formula("=A1+1".into())),
        (at("E10"), WriteValue::FormulaWithResult("A1+2".into(), CellValue::Number(3.0))),
        (at("E11"), WriteValue::RemoveFormula),
        (at("E12"), WriteValue::ClearValue),
    ];
    // each kind alone
    for kind in &kinds {
        let mut t = Twin::new(&oracle_workbook("A1:E12"));
        let out = t.changed(std::slice::from_ref(kind));
        assert!(out.is_ok(), "{kind:?}: {out:?}");
        t.finish();
    }
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    let wrote = t.changed(&kinds).unwrap();
    assert!(wrote >= 9, "{wrote}");
    t.finish();
}

#[test]
fn a_formula_with_a_result_is_never_dropped_and_echoes_as_a_formula() {
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    let same = (at("C1"), WriteValue::FormulaWithResult("A1*2".into(), CellValue::Number(2.0)));
    assert_eq!(t.changed(std::slice::from_ref(&same)), Ok(1));
    assert_eq!(t.changed(&[same]), Ok(1));
    let k = t.j.cell_key(0, at("C1"));
    let key = super::super::op::Key::Cell {
        sheet: k.sheet,
        row: k.row,
        col: k.col,
        field: super::super::op::Field::Content,
    };
    assert!(t.j.echoes_a_formula(&key), "the echo of FormulaWithResult is a formula");
    t.finish();
}

// ---- §6.2 m1: pending strips -------------------------------------------------

#[test]
fn a_cache_value_over_a_pending_strip_is_applied_like_the_sequential_call() {
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    // C1 (`A1*2`, cached 2) loses its cache to the edit of A1
    t.op(num("A1", 5.0));
    // writing the old cache back replaces the formula in both
    assert_eq!(t.changed(&[n("C1", 2.0)]), Ok(1));
    let bytes = t.finish();
    let xml = String::from_utf8(ooxml_core::Package::from_bytes(bytes).unwrap().read_part("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    assert!(!xml.contains("A1*2"), "{xml}");
    // and the formula text, equal to the cell's, is dropped
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    t.op(num("A1", 5.0));
    assert_eq!(t.changed(&[(at("C1"), WriteValue::Formula("A1*2".into()))]), Ok(0));
    // a string cache and a boolean one
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    t.op(num("A1", 5.0));
    assert_eq!(t.changed(&[n("C1", 2.0), n("C2", 6.0)]), Ok(2));
    t.finish();
}

#[test]
fn an_unstripped_cache_is_still_dropped() {
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    // C2 does not depend on B1: nothing pends for it
    t.op(c1("B1", CellCall::String("y".into())));
    assert_eq!(t.changed(&[n("C1", 2.0), n("C2", 6.0)]), Ok(0));
    t.finish();
}

// ---- oracle 3 (second half): read, then write back --------------------------

/// A sheet with a table header, a merge whose member stores a value, a
/// fill-down shared column, a plain formula with a cache, a date, an array
/// (anchor and members) and blanks.
fn rich() -> Vec<u8> {
    let range = |a1: &str| CellRange::parse(a1).unwrap();
    let mut wb = Workbook::new().unwrap();
    {
        let mut ws = wb.worksheet().unwrap();
        ws.write_string(0, 0, "h1").unwrap();
        ws.write_string(0, 1, "h2").unwrap();
        for (row, (a, b)) in [(1.0, 10.0), (2.0, 20.0), (3.0, 30.0)].into_iter().enumerate() {
            ws.write_number(1 + row as u32, 0, a).unwrap();
            ws.write_number(1 + row as u32, 1, b).unwrap();
        }
        ws.add_table(Table::new(range("A1:B4")).name("T").columns([Col::new("h1"), Col::new("h2")])).unwrap();
        ws.write_string(0, 3, "title").unwrap();
        ws.write_number(0, 4, 5.0).unwrap();
        ws.merge_preserving_covered_values("D1:E1").unwrap();
        let cached = vec![CellValue::Number(2.0), CellValue::Number(4.0), CellValue::Number(6.0)];
        ws.set_shared_formula(range("C2:C4"), "A2*2", cached).unwrap();
        ws.cell_mut(0, 5).unwrap().set_formula_with_result("SUM(A2:A4)", CellValue::Number(6.0)).unwrap();
        ws.cell_mut(0, 6).unwrap().set_datetime(date()).unwrap();
        ws.write_string(4, 8, "text").unwrap();
        ws.write_number(2, 10, 4.0).unwrap();
        ws.write_number(3, 10, 6.0).unwrap();
        ws.cell_mut(1, 10)
            .unwrap()
            .set_array_formula_with_result("A2:A4*2", range("K2:K4"), false, CellValue::Number(2.0))
            .unwrap();
    }
    wb.to_bytes().unwrap()
}

const REGION: &str = "A1:L6";

/// What a binding writes back after a read: every non-blank value, or, in
/// formula mode, the formula text of every formula cell.
fn writes_of(read: &RangeRead, formula_mode: bool) -> Vec<(CellIndex, WriteValue)> {
    let mut out = Vec::new();
    for (i, cell) in read.cells.iter().enumerate() {
        let at = CellIndex {
            row: read.range.first.row + i as u32 / read.width,
            col: read.range.first.col + i as u32 % read.width,
        };
        if formula_mode && let FormulaText::Text(text) = &cell.formula {
            out.push((at, WriteValue::Formula(text.clone())));
            continue;
        }
        let write = match &cell.value {
            ReadValue::Blank => continue,
            ReadValue::Number(n) => WriteValue::Number(*n),
            ReadValue::Text(s) => WriteValue::String(s.clone()),
            ReadValue::Bool(b) => WriteValue::Bool(*b),
            ReadValue::Error(e) => WriteValue::Error(e.clone()),
            ReadValue::DateTime(d) | ReadValue::Time(d) => WriteValue::DateTime(*d, cell.date_kind.unwrap()),
            ReadValue::Duration(d) => WriteValue::Duration(*d),
        };
        out.push((at, write));
    }
    out
}

fn read_of(t: &mut Twin, region: &str, formulas: FormulaRead) -> RangeRead {
    let opts = ReadOptions { formulas, ..ReadOptions::default() };
    let range = CellRange::parse(region).unwrap();
    // the two sides read alike (U4c), so the writes are the same
    let expected = t.seq.read_range(SheetRef::Index(0), range, &opts).unwrap();
    assert_eq!(t.j.read_range(0, range, &opts).unwrap(), expected);
    expected
}

fn replace(writes: &mut [(CellIndex, WriteValue)], a1: &str, with: WriteValue) {
    writes.iter_mut().find(|(at_, _)| *at_ == at(a1)).expect(a1).1 = with;
}

#[test]
fn a_round_trip_changes_nothing_in_either_mode() {
    for (formulas, formula_mode) in [(FormulaRead::Omit, false), (FormulaRead::Text, true)] {
        let mut t = Twin::new(&rich());
        let read = read_of(&mut t, REGION, formulas);
        let writes = writes_of(&read, formula_mode);
        assert!(writes.len() > 15, "{}", writes.len());
        assert_eq!(t.changed(&writes), Ok(0));
        assert_eq!(t.j.log().len(), 0);
        t.finish();
    }
}

#[test]
fn one_changed_value_or_formula_is_written_alone() {
    for (formulas, formula_mode, cell, with) in [
        (FormulaRead::Omit, false, "E1", WriteValue::Number(6.0)),
        (FormulaRead::Omit, false, "I5", WriteValue::String("other".into())),
        (FormulaRead::Omit, false, "C3", WriteValue::Number(1.0)),
        (FormulaRead::Text, true, "C3", WriteValue::Formula("A3*3".into())),
        (FormulaRead::Text, true, "F1", WriteValue::Formula("SUM(A2:A3)".into())),
        (FormulaRead::Text, true, "K2", WriteValue::Formula("A2:A4*3".into())),
        (FormulaRead::Omit, false, "K3", WriteValue::Number(1.0)),
        (FormulaRead::Omit, false, "A1", WriteValue::String("renamed".into())),
    ] {
        let mut t = Twin::new(&rich());
        let read = read_of(&mut t, REGION, formulas);
        let mut writes = writes_of(&read, formula_mode);
        replace(&mut writes, cell, with.clone());
        let out = t.changed(&writes);
        // (the array anchor and member and the merge member refuse (a header rename applies), as sequentially)
        assert_eq!(out.is_ok(), !matches!(cell, "K3" | "K2" | "E1"), "{cell}: {out:?}");
        t.finish();
    }
}

#[test]
fn a_formula_mode_round_trip_over_part_of_a_shared_column_changes_nothing() {
    let mut t = Twin::new(&rich());
    let read = read_of(&mut t, "C3:C4", FormulaRead::Text);
    let writes = writes_of(&read, true);
    assert_eq!(writes.len(), 2);
    assert_eq!(t.changed(&writes), Ok(0));
    // one changed member
    let mut changed = writes.clone();
    replace(&mut changed, "C3", WriteValue::Formula("A3*9".into()));
    // (a lone member is just replaced, in both)
    assert_eq!(t.changed(&changed), Ok(1));
    t.finish();
}

fn assert_free(input: &[u8], region: &str, formulas: FormulaRead, formula_mode: bool) {
    let mut t = Twin::new(input);
    let read = read_of(&mut t, region, formulas);
    let writes = writes_of(&read, formula_mode);
    assert!(!writes.is_empty());
    assert_eq!(t.changed(&writes), Ok(0));
    t.finish();
}

#[test]
fn excel_spelled_numbers_in_array_regions_and_str_results_round_trip_for_free() {
    let input = sheet_xml(concat!(
        "<row r='1'><c r='A1'><f t='array' ref='A1:A2'>1/{3;3}</f><v>0.33333333333333331</v></c>",
        "<c r='B1'><f t='array' ref='B1:B2'>{1;2}*1E-3</f><v>1E-3</v></c>",
        "<c r='C1'><v>0.10000000000000001</v></c>",
        "<c r='D1' t='str'><f t='array' ref='D1:D2'>\"a\"&amp;{\"b\";\"c\"}</f><v>ab</v></c></row>",
        "<row r='2'><c r='A2'><v>0.33333333333333331</v></c><c r='B2'><v>2E-3</v></c>",
        "<c r='D2' t='str'><v>ac</v></c></row>",
    ));
    for (formulas, formula_mode) in [(FormulaRead::Omit, false), (FormulaRead::Text, true)] {
        assert_free(&input, "A1:D2", formulas, formula_mode);
    }
    let mut t = Twin::new(&input);
    assert_eq!(t.changed(&[n("C1", 0.5)]), Ok(1));
    assert_eq!(t.changed(&[n("A2", 0.5)]), Err("ArrayResultCell".into()));
    assert!(t.changed(&[s("D2", "zz")]).is_err());
    t.finish();
}

#[test]
fn strings_with_phonetics_rich_runs_or_duplicate_items_round_trip_for_free() {
    let sst = [
        "<si><t>東京</t><phoneticPr fontId=\"1\"/></si>".to_owned(),
        "<si><r><rPr><b/></rPr><t>a</t></r><r><t>b</t></r></si>".to_owned(),
        "<si><t>dup</t></si>".to_owned(),
        "<si><t>dup</t><rPh sb=\"0\" eb=\"1\"><t>x</t></rPh></si>".to_owned(),
    ];
    let body = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>1</v></c><c r=\"C1\" t=\"s\"><v>2</v></c><c r=\"D1\" t=\"s\"><v>3</v></c></row></sheetData>";
    let input = package(&[("Sheet1", body.into())], &sst, None, &custom_styles(false));
    assert_free(&input, "A1:D1", FormulaRead::Omit, false);
    assert_free(&input, "A1:D1", FormulaRead::Text, true);
    let mut t = Twin::new(&input);
    assert_eq!(t.changed(&[s("A1", "大阪"), s("B1", "ab"), s("E1", "new")]), Ok(2));
    t.finish();
}

// ---- replay, truncate and echo ----------------------------------------------

#[test]
fn a_replay_keeps_the_groups_of_a_logged_op() {
    // the cut op is a two-cell write, which no cell restore undoes: the
    // shadow is rebuilt by replaying the kept ops, the group clear among them
    let mut t = Twin::new(&two_groups());
    t.op(num("A1", 5.0));
    assert_eq!(t.clear("B1:B4"), Ok(4));
    t.j.append(Api::Native, write_cells(&[("F1", WriteValue::Number(1.0)), ("F2", WriteValue::Number(2.0))])).unwrap();
    t.j.truncate(2).expect("a replay that keeps the group clear");
    assert_eq!(t.j.log().len(), 2);
    // the Journal is the one that ran only the kept ops
    t.finish();
    // and a whole-group write replays the same way
    let mut t = Twin::new(&two_groups());
    let writes: Vec<_> = ["C1", "C2", "C3", "C4"].iter().map(|c| n(c, 30.0)).collect();
    assert_eq!(t.changed(&writes), Ok(4));
    t.j.append(Api::Native, write_cells(&[("F1", WriteValue::Number(1.0)), ("F2", WriteValue::Number(2.0))])).unwrap();
    t.j.truncate(1).expect("replay");
    t.finish();
}

#[test]
fn a_recovered_journal_replays_a_group_op() {
    let mut t = Twin::new(&two_groups());
    assert_eq!(t.clear("B1:C4"), Ok(8));
    // a stale mark makes the next call settle by replay
    t.j.stale = Some(crate::journal::replay::Mark { log_len: t.j.log().len(), next_seq: t.j.next_seq() });
    t.j.settle().expect("replay keeps the groups");
    t.finish();
}

// ---- round 1 (PR 514) -------------------------------------------------------

#[test]
fn a_formula_with_a_new_cache_over_the_same_text_is_kept_m1() {
    // C1 is `A1*2` cached 2 in the Base: the new cache 99 is the caller's
    let w = || (at("C1"), WriteValue::FormulaWithResult("A1*2".into(), CellValue::Number(99.0)));
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    assert_eq!(t.changed(&[w()]), Ok(1));
    let bytes = t.finish();
    assert!(formula_caches(&bytes).iter().any(|c| c.1 == "C1" && c.3.as_deref() == Some("99")));
    // after an input edit that leaves C1's strip pending
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    t.op(num("A1", 5.0));
    assert_eq!(t.changed(&[w()]), Ok(1));
    let bytes = t.finish();
    assert!(formula_caches(&bytes).iter().any(|c| c.1 == "C1" && c.3.as_deref() == Some("99")));
    // the same cache as the Base's, over a pending strip: the write's
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    t.op(num("A1", 5.0));
    let same = (at("C1"), WriteValue::FormulaWithResult("A1*2".into(), CellValue::Number(2.0)));
    assert!(t.changed(&[same]).is_ok());
    t.finish();
    // the Base's own cache, written back as a result
    let mut t = Twin::new(&oracle_workbook("A1:E12"));
    let same = (at("C1"), WriteValue::FormulaWithResult("A1*2".into(), CellValue::Number(2.0)));
    assert!(t.changed(&[same]).is_ok());
    t.finish();
}

#[test]
fn clearing_over_a_pending_strip_does_not_read_the_stale_cache_m2() {
    let base = sheet_xml("<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f>A1*2</f><v>abc</v></c></row>");
    let mut t = Twin::new(&base);
    t.op(num("A1", 5.0));
    assert_eq!(t.clear("B1:B1"), Ok(1));
    t.finish();
}

#[test]
fn a_date_write_is_a_style_write_for_a_style_dependent_formula_m3() {
    let base = sheet_xml(
        "<row r='1'><c r='A1'><v>45293</v></c><c r='B1' t='str'><f>CELL(\"format\",A1)</f><v>G</v></c></row>",
    );
    for w in [WriteValue::DateTime(date(), DateKind::Date), WriteValue::Duration(0.5)] {
        let mut t = Twin::new(&base);
        assert_eq!(t.changed(&[(at("A1"), w.clone())]), Ok(1), "{w:?}");
        let bytes = t.finish();
        assert!(formula_caches(&bytes).iter().all(|c| c.3.is_none()), "stripped: {:?}", formula_caches(&bytes));
        // the same through write_cells (no groups), appended on both sides
        let mut t = Twin::new(&base);
        t.op(write_cells(&[("A1", w)]));
        let bytes = t.finish();
        assert!(formula_caches(&bytes).iter().all(|c| c.3.is_none()), "{:?}", formula_caches(&bytes));
    }
}

#[test]
fn a_chart_over_a_written_cache_whose_input_came_back_to_base_is_allowed() {
    // C2 gets a cache from a write; A2 is written and put back, which the
    // sequential side counts as a change of an input (it strips C2) and the
    // net rule does not: the chart point is the written cache, not the Base's
    use crate::journal::op::SheetCall;
    let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$C$1:$C$3"));
    let mut p = Pair::new(&super::fixtures::group_workbook("A1:H6"));
    let fwr = WriteValue::FormulaWithResult("A1+A2+1".into(), CellValue::Number(2.0));
    p.step(OpInput { sheet: 0, kind: OpKind::WriteCells { cells: vec![(at("C2"), fwr)], groups: true } }).unwrap();
    p.step(c1("A2", CellCall::String("shbait".into()))).unwrap();
    p.step(c1("A2", CellCall::Number(1.0))).unwrap();
    p.step(OpInput { sheet: 0, kind: OpKind::Sheet(SheetCall::AddChart { name: "Extra2".into(), chart: Box::new(chart), position: 2 }) }).unwrap();
    p.finish();
}

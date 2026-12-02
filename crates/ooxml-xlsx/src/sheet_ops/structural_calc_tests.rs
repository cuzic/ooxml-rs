//! `StructuralCalc` (ADR-0024 C3c): a structural op returns its own strip
//! decision under every policy, `Deferred` plans the strip for validity only,
//! and `finish_calc_with` over the record equals the sequential op.

use std::collections::HashSet;

use super::StructuralCalc;
use crate::edit::CalcInputs;
use crate::{CalcPolicy, CellIndex, CellValue, Workbook};

fn at(cell: &str) -> CellIndex {
    CellIndex::parse(cell).unwrap()
}

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../reference/fixtures/xlsx/{rel}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Op {
    InsertRows(u32, u32),
    DeleteRows(u32, u32),
    InsertCols(u32, u32),
    DeleteCols(u32, u32),
    AddSheet(usize),
    MoveSheet(usize, usize),
    RenameSheet,
    DeleteLastSheet,
}

const OPS: [Op; 10] = [
    Op::InsertRows(0, 1),
    Op::InsertRows(1, 2),
    Op::DeleteRows(0, 1),
    Op::DeleteRows(1, 1),
    Op::InsertCols(1, 1),
    Op::DeleteCols(0, 1),
    Op::AddSheet(0),
    Op::MoveSheet(0, 1),
    Op::RenameSheet,
    Op::DeleteLastSheet,
];

impl Op {
    fn run(self, wb: &mut Workbook) -> crate::Result<()> {
        match self {
            Op::InsertRows(a, n) => wb.worksheet_by_index(0)?.insert_rows(a, n).map(drop),
            Op::DeleteRows(a, n) => wb.worksheet_by_index(0)?.delete_rows(a, n).map(drop),
            Op::InsertCols(a, n) => wb.worksheet_by_index(0)?.insert_cols(a, n).map(drop),
            Op::DeleteCols(a, n) => wb.worksheet_by_index(0)?.delete_cols(a, n).map(drop),
            Op::AddSheet(p) => wb.add_sheet("Added", p),
            Op::MoveSheet(f, t) => wb.move_sheet(f, t),
            Op::RenameSheet => {
                let first = wb.sheet_names().next().unwrap().to_owned();
                wb.rename_sheet(&first, "Renamed").map(drop)
            }
            Op::DeleteLastSheet => {
                let last = wb.sheet_names().last().unwrap().to_owned();
                wb.delete_sheet(&last).map(drop)
            }
        }
    }

    /// Where a pre-edit cell is after the op (`None`: deleted with it).
    fn map(self, (s, c): (usize, CellIndex), sheets: usize) -> Option<(usize, CellIndex)> {
        let shift = |v: u32, at: u32, n: u32, del: bool| -> Option<u32> {
            if !del {
                Some(if v >= at { v + n } else { v })
            } else if v < at {
                Some(v)
            } else if v >= at + n {
                Some(v - n)
            } else {
                None
            }
        };
        match self {
            Op::InsertRows(a, n) if s == 0 => Some((s, CellIndex { row: shift(c.row, a, n, false)?, ..c })),
            Op::DeleteRows(a, n) if s == 0 => Some((s, CellIndex { row: shift(c.row, a, n, true)?, ..c })),
            Op::InsertCols(a, n) if s == 0 => Some((s, CellIndex { col: shift(c.col, a, n, false)?, ..c })),
            Op::DeleteCols(a, n) if s == 0 => Some((s, CellIndex { col: shift(c.col, a, n, true)?, ..c })),
            Op::AddSheet(p) => Some((if s >= p { s + 1 } else { s }, c)),
            Op::MoveSheet(f, t) => {
                let mut perm: Vec<usize> = (0..sheets).collect();
                let x = perm.remove(f);
                perm.insert(t, x);
                Some((perm.iter().position(|&o| o == s)?, c))
            }
            Op::DeleteLastSheet => (s + 1 != sheets).then_some((s, c)),
            _ => Some((s, c)),
        }
    }
}

fn all_cells(wb: &mut Workbook) -> Vec<(usize, CellIndex)> {
    let mut out = Vec::new();
    for sheet in 0..wb.sheets.len() {
        let Some(part) = wb.sheets[sheet].part.clone() else { continue };
        if !matches!(wb.sheets[sheet].kind, crate::census::SheetKind::Worksheet) {
            continue;
        }
        // a sheet without usable row numbers has no cells to compare
        if wb.ensure_index(sheet).is_err() {
            continue;
        }
        let index = wb.indexes.get(&sheet).unwrap();
        let Ok(rows) = index.rows(&part) else { continue };
        for e in rows {
            for &(col, _) in index.cells(e, &part).unwrap() {
                out.push((sheet, CellIndex { row: e.row - 1, col }));
            }
        }
    }
    out
}

/// A cell's value read, as text (an unreadable cell reads as its error, the
/// same before and after).
fn value(wb: &mut Workbook, (s, c): (usize, CellIndex)) -> String {
    let ws = wb.worksheet_by_index(s).unwrap();
    match ws.cell(c.row, c.col) {
        Ok(Some(cell)) => format!("{:?}", cell.value()),
        Ok(None) => empty(),
        Err(e) => format!("{e:?}"),
    }
}

fn empty() -> String {
    format!("{:?}", Ok::<_, ()>(CellValue::Empty))
}

/// `t="s"` cells in every worksheet part.
fn shared_cells(wb: &mut Workbook) -> i64 {
    let mut n = 0;
    for p in crate::registry::census_sheet_parts(wb) {
        n += crate::registry::scan_sheet(&wb.pkg.read_part(&p).unwrap()).unwrap().shared as i64;
    }
    n
}

fn open(bytes: &[u8], policy: CalcPolicy) -> Workbook {
    let mut wb = Workbook::from_bytes(bytes.to_vec()).unwrap();
    wb.set_calc_policy(policy);
    wb
}

/// Runs the whole contract for one op on one book; returns its record
/// when the op succeeded.
fn check(name: &str, bytes: &[u8], op: Op) -> Option<StructuralCalc> {
    let ctx = format!("{name} {op:?}");
    let mut base = open(bytes, CalcPolicy::StripDependentCaches);
    let sheets = base.sheets.len();
    let had_chain = base.calc_chain.is_some();
    let base_flag = base.calc.full_calc_on_load;
    let manual = base.calc.manual;
    let cells = all_cells(&mut base);
    let before: Vec<String> = cells.iter().map(|&k| value(&mut base, k)).collect();
    let untouched = base.to_bytes().unwrap();
    let base_shared = shared_cells(&mut base);

    let mut seq = open(bytes, CalcPolicy::StripDependentCaches);
    let mut def = open(bytes, CalcPolicy::Deferred);
    let (rs, rd) = (op.run(&mut seq), op.run(&mut def));
    // refusals are the same under both policies, and change nothing
    assert_eq!(rs.is_ok(), rd.is_ok(), "{ctx}: {rs:?} vs {rd:?}");
    if let (Err(a), Err(b)) = (&rs, &rd) {
        assert_eq!(format!("{a:?}"), format!("{b:?}"), "{ctx}");
        assert!(seq.to_bytes().unwrap() == untouched, "{ctx}: strip refusal changed bytes");
        assert!(def.to_bytes().unwrap() == untouched, "{ctx}: deferred refusal changed bytes");
        assert!(seq.take_structural_calc().is_none() && def.take_structural_calc().is_none(), "{ctx}");
        return None;
    }
    rs.unwrap();
    let rec = def.take_structural_calc().expect("a record");
    assert_eq!(seq.take_structural_calc().as_ref(), Some(&rec), "{ctx}: record differs by policy");
    assert!(def.take_structural_calc().is_none(), "taken once");

    // Deferred changes no cache, flag or calcChain
    assert_eq!(def.calc.full_calc_on_load, base_flag, "{ctx}: flag at write");
    assert_eq!(def.calc_chain.is_some(), had_chain, "{ctx}: calcChain at write");
    for (k, b) in cells.iter().zip(&before) {
        if let Some(m) = op.map(*k, sheets) {
            assert_eq!(&value(&mut def, m), b, "{ctx}: Deferred changed the value at {k:?}");
        }
    }

    // the record is the sequential op's strip, read from the output
    let recorded: HashSet<_> = rec.strips.iter().copied().collect();
    let mut stripped = HashSet::new();
    for (k, b) in cells.iter().zip(&before) {
        let Some(m) = op.map(*k, sheets) else { continue };
        if *b != empty() && value(&mut seq, m) == empty() {
            stripped.insert(*k);
        }
    }
    let surviving: HashSet<_> = recorded.iter().copied().filter(|k| op.map(*k, sheets).is_some()).collect();
    assert_eq!(surviving, stripped, "{ctx}: strips");
    assert_eq!(recorded.len(), rec.strips.len(), "{ctx}: no duplicate strips");
    // the flag and the chain, as the sequential op left them
    assert_eq!(seq.calc.full_calc_on_load, base_flag || (rec.needs_full_calc && !manual), "{ctx}: flag");
    if had_chain {
        assert_eq!(seq.calc_chain.is_none(), rec.removes_calc_chain, "{ctx}: calcChain");
    }
    // `t="s"` cells the op deleted
    assert_eq!(base_shared - shared_cells(&mut def), rec.sst_cells_removed as i64, "{ctx}: sst");

    // Deferred + finish_calc over the record == sequential
    let post: Vec<(usize, CellIndex)> = rec.strips.iter().filter_map(|&k| op.map(k, sheets)).collect();
    let inputs = CalcInputs::new(&[], &[], &[], &[]).with_structural(&post, rec.needs_full_calc, rec.removes_calc_chain);
    def.finish_calc_with(&inputs, false).unwrap();
    assert!(def.to_bytes().unwrap() == seq.to_bytes().unwrap(), "{ctx}: finish != sequential");
    Some(rec)
}

const BOOKS: &[&str] = &[
    "synthetic/o1_precise.xlsx",
    "synthetic/o1_arrays.xlsx",
    "synthetic/o1_shared.xlsx",
    "synthetic/o1_manual.xlsx",
    "synthetic/o1_no_calcpr.xlsx",
    "synthetic/o1_duplicate_caches.xlsx",
    "synthetic/o1_everything_offset.xlsx",
    "poi/shared_formulas.xlsx",
    "poi/MatrixFormulaEvalTestData.xlsx",
    "poi/reordered_sheets.xlsx",
    "poi/TwoSheetsOneHidden.xlsx",
    "poi/70005-countifs.xlsx",
    "poi/xlookup.xlsx",
    "poi/InlineString.xlsx",
];

#[test]
fn record_matches_sequential_on_fixtures() {
    let (mut ok, mut with_strips, mut with_chain, mut with_flag, mut with_sst) = (0, 0, 0, 0, 0);
    for book in BOOKS {
        let bytes = fixture(book);
        for op in OPS {
            if let Some(rec) = check(book, &bytes, op) {
                ok += 1;
                with_strips += usize::from(!rec.strips.is_empty());
                with_chain += usize::from(rec.removes_calc_chain);
                with_flag += usize::from(rec.needs_full_calc);
                with_sst += usize::from(rec.sst_cells_removed > 0);
            }
        }
    }
    // the sweep is not vacuous
    assert!(ok >= 40, "only {ok} ops succeeded");
    assert!(with_strips >= 8, "only {with_strips} records with strips");
    assert!(with_chain >= 3 && with_flag >= 8, "chain {with_chain} flag {with_flag}");
    assert!(with_sst >= 1, "no sst cell deleted");
}

/// Two sheets: `A!A1 = 1`, `B!A1 = A1*2` (cached), `C1 = A1+1` (cached).
fn cached_book() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.set_calc_policy(CalcPolicy::Deferred);
    wb.add_sheet("B", 1).unwrap();
    wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number(1.0).unwrap();
    wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap()
        .set_formula_with_result("A1+1", CellValue::Number(2.0)).unwrap();
    wb.worksheet_by_index(1).unwrap().cell_mut(0, 0).unwrap()
        .set_formula_with_result("Sheet1!A1*2", CellValue::Number(2.0)).unwrap();
    wb.to_bytes().unwrap()
}

#[test]
fn uncached_formula_still_needs_full_calc() {
    // `=B!A1` without `<v>`, then insert_rows(B, 0, 1): nothing to strip,
    // yet the sequential op sets the flag (review round 10, m3).
    let mut wb = Workbook::new().unwrap();
    wb.set_calc_policy(CalcPolicy::Deferred); // no flag from the formula add
    wb.add_sheet("B", 1).unwrap();
    wb.worksheet_by_index(1).unwrap().cell_mut(0, 0).unwrap().set_number(1.0).unwrap();
    wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_formula("B!A1").unwrap();
    let bytes = wb.to_bytes().unwrap();

    let mut seq = open(&bytes, CalcPolicy::StripDependentCaches);
    seq.worksheet_by_index(1).unwrap().insert_rows(0, 1).unwrap();
    let mut def = open(&bytes, CalcPolicy::Deferred);
    def.worksheet_by_index(1).unwrap().insert_rows(0, 1).unwrap();
    let rec = def.take_structural_calc().unwrap();
    assert!(rec.strips.is_empty() && rec.needs_full_calc, "{rec:?}");
    assert!(seq.calc.full_calc_on_load && !def.calc.full_calc_on_load);

    // without the structural flag the finish sets nothing; with it, the
    // sequential output
    let none = CalcInputs::new(&[], &[], &[], &[]);
    let mut plain = Workbook::from_bytes(def.to_bytes().unwrap()).unwrap();
    plain.set_calc_policy(CalcPolicy::Deferred);
    plain.finish_calc_with(&none, false).unwrap();
    assert!(!plain.calc.full_calc_on_load);
    def.finish_calc_with(&none.with_structural(&[], rec.needs_full_calc, rec.removes_calc_chain), false).unwrap();
    assert!(def.calc.full_calc_on_load);
    assert!(def.to_bytes().unwrap() == seq.to_bytes().unwrap());
}

#[test]
fn manual_mode_keeps_the_flag_off() {
    let bytes = fixture("synthetic/o1_manual.xlsx");
    let mut def = open(&bytes, CalcPolicy::Deferred);
    def.worksheet_by_index(0).unwrap().insert_rows(0, 1).unwrap();
    let rec = def.take_structural_calc().unwrap();
    assert!(rec.needs_full_calc, "the raw condition is recorded");
    def.finish_calc_with(&CalcInputs::new(&[], &[], &[], &[]).with_structural(&[], true, false), false).unwrap();
    assert!(!def.calc.full_calc_on_load);
}

#[test]
fn delete_sheet_removes_calc_chain() {
    let bytes = fixture("synthetic/o1_precise.xlsx");
    let mut base = open(&bytes, CalcPolicy::Deferred);
    assert!(base.calc_chain.is_some());
    base.delete_sheet("Sheet2").unwrap();
    let rec = base.take_structural_calc().unwrap();
    assert!(rec.removes_calc_chain && rec.needs_full_calc, "{rec:?}");
    assert!(base.calc_chain.is_some(), "Deferred keeps calcChain at write");
    let mut seq = open(&bytes, CalcPolicy::StripDependentCaches);
    seq.delete_sheet("Sheet2").unwrap();
    assert!(seq.calc_chain.is_none());
    let inputs = CalcInputs::new(&[], &[], &[], &[]);
    // the chain goes only with the record's flag
    let mut without = Workbook::from_bytes(base.to_bytes().unwrap()).unwrap();
    without.set_calc_policy(CalcPolicy::Deferred);
    without.finish_calc_with(&inputs, false).unwrap();
    assert!(without.calc_chain.is_some());
    // Sheet2 (position 1) is gone: later sheets shift down
    let post: Vec<_> = rec.strips.iter().map(|&(s, c)| (if s > 1 { s - 1 } else { s }, c)).collect();
    base.finish_calc_with(&inputs.with_structural(&post, rec.needs_full_calc, rec.removes_calc_chain), false).unwrap();
    assert!(base.calc_chain.is_none());
    assert!(base.to_bytes().unwrap() == seq.to_bytes().unwrap());
}

#[test]
fn cached_dependents_are_recorded_by_pre_edit_position() {
    let bytes = cached_book();
    let mut def = open(&bytes, CalcPolicy::Deferred);
    def.worksheet_by_index(0).unwrap().insert_rows(0, 1).unwrap();
    let rec = def.take_structural_calc().unwrap();
    let got: HashSet<_> = rec.strips.iter().copied().collect();
    // C1 reads A1, B!A1 reads Sheet1!A1: both held a cache before the shift
    assert_eq!(got, HashSet::from([(0, at("C1")), (1, at("A1"))]));
    assert_eq!(value(&mut def, (0, at("C2"))), format!("{:?}", Ok::<_, ()>(CellValue::Number(2.0))), "Deferred kept the cache");
}

/// `cached_book` with the rows of `B`'s sheet part swapped, so the strip
/// plan refuses there.
fn scrambled_book() -> Vec<u8> {
    let mut wb = Workbook::from_bytes(cached_book()).unwrap();
    wb.worksheet_by_index(1).unwrap().cell_mut(1, 0).unwrap().set_number(5.0).unwrap();
    let bytes = wb.to_bytes().unwrap();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let names: Vec<String> = zip.file_names().map(|n| n.expect("name").into_owned()).collect();
        for name in names {
            let mut buf = Vec::new();
            std::io::Read::read_to_end(&mut zip.by_name(&name).unwrap(), &mut buf).unwrap();
            files.push((name, buf));
        }
    }
    let sheet = files.iter_mut().find(|(n, _)| n == "xl/worksheets/sheet2.xml").unwrap();
    let xml = String::from_utf8(sheet.1.clone()).unwrap();
    let first = xml.find("<row ").unwrap();
    let second = xml[first + 5..].find("<row ").unwrap() + first + 5;
    let end1 = xml[first..].find("</row>").unwrap() + first + "</row>".len();
    let end2 = xml[second..].find("</row>").unwrap() + second + "</row>".len();
    sheet.1 = format!("{}{}{}{}{}", &xml[..first], &xml[second..end2], &xml[end1..second], &xml[first..end1], &xml[end2..]).into_bytes();
    let mut out = std::io::Cursor::new(Vec::new());
    {
        use std::io::Write;
        let mut zw = zip::ZipWriter::new(&mut out);
        for (name, buf) in &files {
            zw.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(buf).unwrap();
        }
        zw.finish().unwrap();
    }
    out.into_inner()
}

#[test]
fn refusals_are_equal_and_change_nothing() {
    let bytes = scrambled_book();
    type RefusedOp = fn(&mut Workbook) -> crate::Result<()>;
    let ops: [(&str, RefusedOp); 3] = [
        ("insert_rows", |w| w.worksheet_by_index(0)?.insert_rows(0, 1).map(drop)),
        ("insert_cols", |w| w.worksheet_by_index(0)?.insert_cols(0, 1).map(drop)),
        ("delete_sheet", |w| w.delete_sheet("Sheet1").map(drop)),
    ];
    for (name, op) in ops {
        let mut seq = open(&bytes, CalcPolicy::StripDependentCaches);
        let mut def = open(&bytes, CalcPolicy::Deferred);
        let (before_s, before_d) = (seq.to_bytes().unwrap(), def.to_bytes().unwrap());
        let (a, b) = (op(&mut seq), op(&mut def));
        let (a, b) = (a.expect_err(name), b.expect_err(name));
        assert_eq!(format!("{a:?}"), format!("{b:?}"), "{name}");
        assert!(seq.to_bytes().unwrap() == before_s, "{name}");
        assert!(def.to_bytes().unwrap() == before_d, "{name}: Err changed bytes");
        assert!(def.take_structural_calc().is_none(), "{name}: record after Err");
    }
}

#[test]
fn a_noop_or_refused_call_leaves_no_stale_record() {
    let bytes = cached_book();
    let mut def = open(&bytes, CalcPolicy::Deferred);
    def.worksheet_by_index(0).unwrap().insert_rows(0, 1).unwrap();
    // not taken, then a no-op move: the old record must not survive
    def.move_sheet(0, 0).unwrap();
    assert!(def.take_structural_calc().is_none());
    def.worksheet_by_index(0).unwrap().insert_rows(0, 1).unwrap();
    assert!(def.worksheet_by_index(0).unwrap().insert_rows(0, 0).is_err());
    assert!(def.take_structural_calc().is_none());
}

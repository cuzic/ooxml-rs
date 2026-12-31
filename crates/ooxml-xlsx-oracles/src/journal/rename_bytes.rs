//! #670: byte checks across table renames (ADR-0024 oracle 13, "Across table renames"). The fixture's
//! formulas name the table (`sales_base`), so a rename re-parses `Sheet1` and C7 reads the
//! tags it took (#665, PR #668), and two Base cells have `s="0"` (`A2` also out of schema order).
//!
//! - Rename order: a session with its table renames moved to the front is the same
//!   session, so the saved bytes are equal. This holds because no other op names a table or
//!   touches its range: the cell ops write outside `E1:F3` and `G1:G3`, the row ops (insert,
//!   delete, height, hidden) act below row 3 and the col ops right of column `G`, the copy
//!   is of `Sheet2` (its table `Bare` is not renamed), and no cell is written on both sides
//!   of a rename (see `rename_order`).
//! - Oracle 13 over the same generator: a save, then a second session with renames, on the
//!   saved Journal and on a fresh open of its output.

use proptest::prelude::*;

use super::fixed::rezip_replace;
use super::tables::{rename, rename_col, sales_base};
use super::*;

use crate::lib_journal::ids::{Axis, StepKind};
use crate::lib_journal::op::{ColCall, RowCall};

fn cases() -> u32 {
    std::env::var("OOXML_RENAME_BYTES_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(48)
}

/// `sales_base` with `A2` = `<c r="A2" t="n" s="0">` and `A4` = `<c r="A4" s="0">`, Base row 5
/// and a Base `col` for column H both out of schema order (#675: the row/col tags of #672).
fn base() -> Vec<u8> {
    let s = "xl/worksheets/sheet1.xml";
    let b = rezip_replace(&sales_base(), s, r#"<c r="A2"><v>2</v></c>"#, r#"<c r="A2" t="n" s="0"><v>2</v></c>"#);
    let b = rezip_replace(&b, s, r#"<c r="A4"><v>4</v></c>"#, r#"<c r="A4" s="0"><v>4</v></c>"#);
    let b = rezip_replace(&b, s, r#"<row r="5""#, r#"<row r="5" customHeight="1" ht="18""#);
    rezip_replace(&b, s, "<sheetData>", r#"<cols><col min="8" max="8" customWidth="1" width="12"/></cols><sheetData>"#)
}

const CELLS: [(usize, &str); 13] = [
    (0, "A1"), (0, "A2"), (0, "A3"), (0, "A4"), (0, "A5"), (0, "A8"), (0, "B6"), (0, "D1"), (0, "D2"),
    (1, "A2"), (1, "B1"), (2, "A2"), (2, "C1"),
];

fn op_s() -> impl Strategy<Value = OpInput> {
    let call = prop_oneof![
        (1u8..4).prop_map(|v| CellCall::Number(f64::from(v))),
        Just(CellCall::StyleIndex(0)),
        Just(CellCall::Font(bold())),
        Just(CellCall::ClearValue),
    ];
    let shift = |axis, ins, at| OpInput::ts_new(0, OpKind::Structural { axis, kind: if ins { StepKind::Insert } else { StepKind::Delete }, at, count: 1 });
    // row and col properties (#675): rows below the table, cols right of `G` (the formulas)
    let row_call = prop_oneof![(1u8..4).prop_map(|h| RowCall::Height(f64::from(h) * 6.0)), any::<bool>().prop_map(RowCall::Hidden)];
    let col_call = prop_oneof![(1u8..4).prop_map(|w| ColCall::Width(f64::from(w) * 5.0)), any::<bool>().prop_map(ColCall::Hidden)];
    prop_oneof![
        8 => (0..CELLS.len(), call).prop_map(|(i, c)| cell(CELLS[i].0, CELLS[i].1, c)),
        1 => (3u32..10, any::<bool>()).prop_map(move |(at, ins)| shift(Axis::Row, ins, at)),
        1 => (7u32..11, any::<bool>()).prop_map(move |(at, ins)| shift(Axis::Col, ins, at)),
        2 => (3u32..8, row_call).prop_map(|(row, call)| OpInput::ts_new(0, OpKind::Row { row, call })),
        2 => (7u32..10, col_call).prop_map(|(c, call)| OpInput::ts_new(0, OpKind::Cols { first: c, last: c, call })),
        1 => Just(super::copy::copy(1, "Cp", 2)),
    ]
}

/// The ops, and where the renames go (sorted; one or two renames).
fn session_s() -> impl Strategy<Value = (Vec<OpInput>, Vec<usize>, bool)> {
    // a copy block in most cases (PR #671 round 1 m1): a `Sheet2` cell is set to `xf` 0 or bold,
    // `Sheet2` is copied, and the copy's cell is set to `xf` 0, so the copy holds an `s="0"` that
    // C7 drops (a cell with no Base); random ops seldom build this
    let block = prop::option::weighted(0.75, (0usize..10, any::<bool>()));
    (prop::collection::vec(op_s(), 1..10), prop::collection::vec(0usize..10, 1..=2), any::<bool>(), block).prop_map(|(mut ops, mut at, table_first, block)| {
        if let Some((k, bold_first)) = block {
            let pre = cell(1, "A2", if bold_first { CellCall::Font(bold()) } else { CellCall::StyleIndex(0) });
            let k = k.min(ops.len());
            ops.splice(k..k, [pre, super::copy::copy(1, "Cp", 2), cell(2, "A2", CellCall::StyleIndex(0))]);
        }
        at.iter_mut().for_each(|k| *k = (*k).min(ops.len()));
        at.sort_unstable();
        // a cell is written between one pair of renames only (see `rename_order`)
        let mut first = std::collections::BTreeMap::new();
        let mut kept = Vec::new();
        let mut new_at = at.clone();
        for (i, op) in ops.into_iter().enumerate() {
            let seg = at.iter().filter(|&&k| k <= i).count();
            if let OpKind::Cell { at: p, .. } = &op.ts_kind()
                && *first.entry((op.ts_sheet(), *p)).or_insert(seg) != seg
            {
                new_at.iter_mut().zip(&at).filter(|&(_, &k)| k > i).for_each(|(n, _)| *n -= 1);
                continue;
            }
            kept.push(op);
        }
        (kept, new_at, table_first)
    })
}

/// `n` renames of the table `t` (to `nt`) and of its column `c` (to `nc`), in that order when
/// `table_first`. Returns the table's and the column's names after them too.
fn renames_of((t, c): (&str, &str), (nt, nc): (&str, &str), n: usize, table_first: bool) -> (Vec<OpInput>, (String, String)) {
    let both = if table_first { [rename(t, nt), rename_col(nt, c, nc)] } else { [rename_col(t, c, nc), rename(t, nt)] };
    let table_renamed = table_first || n == 2;
    let col_renamed = !table_first || n == 2;
    let names = (if table_renamed { nt } else { t }.to_owned(), if col_renamed { nc } else { c }.to_owned());
    (both[..n].to_vec(), names)
}

fn renames(n: usize, table_first: bool) -> Vec<OpInput> {
    renames_of(("Sales", "h1"), ("Ts", "k1"), n, table_first).0
}

/// `ops` with the renames inserted at `at` (positions in `ops`).
fn interleave(ops: &[OpInput], at: &[usize], rs: &[OpInput]) -> Vec<OpInput> {
    let mut out = Vec::new();
    let mut r = rs.iter();
    for (i, op) in ops.iter().enumerate() {
        out.extend(at.iter().filter(|&&k| k == i).map(|_| r.next().unwrap().clone()));
        out.push(op.clone());
    }
    out.extend(r.cloned());
    out
}

/// The refusals, the cell each cell op names (by id) and the saved bytes of `ops` on a
/// Journal over `base`.
fn saved(base: &[u8], ops: &[OpInput]) -> (Vec<bool>, Vec<Option<CellKey>>, Vec<u8>) {
    let _twins = crate::comments::threads::StateGuids::on();
    let mut j = Journal::open(base.to_vec()).unwrap();
    let mut keys = Vec::new();
    let refused = ops
        .iter()
        .map(|op| {
            keys.push(match *op.ts_kind() {
                OpKind::Cell { at, .. } if op.ts_sheet() < j.ts_sheets().len() => Some(j.cell_key(op.ts_sheet(), at)),
                _ => None,
            });
            j.append(Api::Native, op.clone()).is_err()
        })
        .collect();
    (refused, keys, j.save().unwrap())
}

const SKIP: &str = "a cell is written on both sides of a rename";

/// The copy of `Sheet2` (no `s` in its Base) writes no `s="0"`: its cells have no Base cell
/// (ADR-0031 §6.2), and C7 writes `xf` 0 as no `s` there (ADR-0024 C7, round 9 n1).
fn copy_has_no_s0(out: &[u8]) -> Result<(), String> {
    let pkg = ooxml_core::Package::from_bytes(out.to_vec()).unwrap();
    for name in pkg.part_names().filter(|n| n.starts_with("xl/worksheets/sheet") && !n.ends_with("/sheet1.xml") && !n.ends_with("/sheet2.xml")) {
        let xml = String::from_utf8(pkg.read_part(name).unwrap().to_vec()).unwrap();
        if xml.contains(r#" s="0""#) {
            return Err(format!("the copy {name} writes s=\"0\": {xml}"));
        }
    }
    Ok(())
}

/// Rename order: `Err` names the first part whose bytes differ.
fn rename_order(base: &[u8], ops: &[OpInput], at: &[usize], table_first: bool) -> Result<(), String> {
    let rs = renames(at.len(), table_first);
    let late = interleave(ops, at, &rs);
    let first = [&rs[..], ops].concat();
    let ((rl, keys, l), (rf, _, f)) = (saved(base, &late), saved(base, &first));
    let late_pos: Vec<usize> = at.iter().enumerate().map(|(n, &k)| k + n).collect();
    // A rename closes an epoch: a cell written on both sides of it and set back to its Base
    // keeps the later epoch's form and strips its dependents' caches (ADR-0024 §7.1 C7, R3; PR
    // #668 round 1, P3). Moving the rename keeps the meaning only when no cell (by id, so row
    // shifts count) is written on both sides; the generator mostly ensures it by position.
    let mut seg_of = BTreeMap::new();
    for (i, k) in keys.iter().enumerate() {
        let seg = late_pos.iter().filter(|&&p| p < i).count();
        if let Some(k) = k
            && *seg_of.entry(*k).or_insert(seg) != seg
        {
            return Err(SKIP.into());
        }
    }
    // the renames are accepted wherever they stand; the other ops' refusals are the same
    let others = |r: &[bool], pos: &dyn Fn(usize) -> bool| r.iter().enumerate().filter(|&(i, _)| !pos(i)).map(|(_, &x)| x).collect::<Vec<_>>();
    assert!(late_pos.iter().all(|&i| !rl[i]) && rf[..rs.len()].iter().all(|&x| !x), "a rename was refused");
    if others(&rl, &|i| late_pos.contains(&i)) != others(&rf, &|i| i < rs.len()) {
        return Err("refusals differ".into());
    }
    copy_has_no_s0(&l)?;
    if l == f {
        return Ok(());
    }
    let (pl, pf) = (ooxml_core::Package::from_bytes(l).unwrap(), ooxml_core::Package::from_bytes(f).unwrap());
    for name in pl.part_names() {
        let (a, b) = (pl.read_part(name).unwrap(), pf.read_part(name).ok());
        if b.as_deref() != Some(&a[..]) {
            let b = b.unwrap_or_default();
            let i = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
            let near = |s: &[u8]| String::from_utf8_lossy(&s[i.saturating_sub(60)..(i + 60).min(s.len())]).into_owned();
            return Err(format!("{name} at byte {i}:\n late:  {}\n first: {}", near(&a), near(&b)));
        }
    }
    Err("the packages differ outside their parts".into())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Rename order: renames moved to the front give the same bytes (PR #668 round 1, P1 and P3).
    #[test]
    fn renames_moved_to_the_front_give_the_same_bytes((ops, at, table_first) in session_s()) {
        let r = rename_order(&base(), &ops, &at, table_first);
        prop_assume!(r.as_ref().err().is_none_or(|e| e != SKIP));
        if let Err(e) = r {
            panic!("{e}\nops: {ops:#?}\nrenames at {at:?} (table first: {table_first})");
        }
    }

    /// Oracle 13 with table renames in both sessions (PR #668 round 1, P4).
    #[test]
    fn bisimulation_after_a_save_across_table_renames((l1, at1, t1) in session_s(), (l2, at2, t2) in session_s(), x in prop::sample::select(&["A1", "A3", "A5"][..])) {
        let mut live = Journal::open(base()).unwrap();
        // `x` is bold before L1's renames and set to `xf` 0 first in L2: the save must drop the
        // rename's tag (the Base had no `s`, the output has one; PR #671 round 1 m1)
        let (r1, names) = renames_of(("Sales", "h1"), ("Ts", "k1"), at1.len(), t1);
        for op in [&[c1(x, CellCall::Font(bold()))][..], &interleave(&l1, &at1, &r1)].concat() {
            let _ = live.append(Api::Native, op);
        }
        // the second session renames the names the first left (round 1 n1)
        let (r2, _) = renames_of((&names.0, &names.1), ("Tu", "k2"), at2.len(), t2);
        let l2 = [&[c1(x, CellCall::StyleIndex(0))][..], &interleave(&l2, &at2, &r2)].concat();
        if let Err(e) = super::bisim::bisimulate(&mut live, &super::bisim::steps(&l2), None) {
            panic!("{e}\nL1: {l1:#?}\nrenames at {at1:?} (table first: {t1})\nL2: {l2:#?}");
        }
    }
}

//! Oracles 4 and 11 (ADR-0024 "Test oracles"): a log F and a log L that is F
//! with noise inserted save byte-identically, equal in P, and each output's
//! diff against the Base lies in §9.1's allowed rows.
//!
//! The noise is the ADR's: blocks of keyed ops on cells that hold their Base
//! content when the block starts and that R2 can restore (not shared or
//! array members, not cells whose `f` has attributes `set_formula` does not
//! write: the fixtures' `table` lists the eligible cells, `excluded` the
//! rest). Variants: (1) cells F never writes; (2) also cells F writes later
//! (before F's first op there), and a different value before each of F's
//! full content ops; (3) a style round trip after F's content ops; (4) noise
//! on the excluded cells, compared in P only. Structural ops are J2.

use std::mem::{Discriminant, discriminant};

use proptest::prelude::*;

use super::allowed::{BaseScan, expected, locality, scan_base};
use super::fixtures::{group_workbook, oracle_workbook, out_of_order_dependent_workbook};
use super::*;
use crate::lib_journal::commit::SaveMutant;
use crate::lib_journal::op::{ColCall, RowCall};
use super::barrier::{add_dxf, cf, greater_than, link, merge, merge_clearing, remove_autofilter, remove_link, remove_validation, unmerge, validation};
use crate::lib_journal::op::CfMode;
use crate::{Link, SheetProtection, SheetState, Validation, WorkbookProtection};
use crate::lib_journal::sheets::SheetMutant;

// ---- fixtures ----

#[derive(Clone, Copy, Debug)]
enum Fx {
    Oracle(&'static str),
    Group,
    /// `Sheet2` depends on `Sheet1!A1` and has its rows out of order: writes
    /// to `Sheet1!A1` are refused.
    OutOfOrder,
    /// `Oracle("A1:C5")` with a threaded comment on `B2` (`remove_comment_thread`).
    Thread,
}

/// A cell the noise may touch: its sheet, A1, and the call that writes its
/// Base content back (`None`: no call reproduces it, e.g. a rich string).
#[derive(Clone, Debug)]
struct NCell {
    sheet: usize,
    a1: &'static str,
    put: Option<CellCall>,
    /// The Base has no such cell: its Base content is empty (§4.4), and R2
    /// with a missing snapshot is to remove the `c` again.
    missing: bool,
}

fn nc(sheet: usize, a1: &'static str, put: Option<CellCall>) -> NCell {
    NCell { sheet, a1, put, missing: false }
}

fn s(t: &str) -> CellCall {
    CellCall::String(t.into())
}

fn f(t: &str) -> CellCall {
    CellCall::Formula(t.into())
}

impl Fx {
    fn bytes(self) -> Vec<u8> {
        match self {
            Fx::Oracle(dim) => oracle_workbook(dim),
            Fx::Group => group_workbook("A1:H6"),
            Fx::OutOfOrder => out_of_order_dependent_workbook(),
            Fx::Thread => super::barrier2::thread_base(),
        }
    }

    /// Cells that hold plain Base content and that R2 can restore.
    fn table(self) -> Vec<NCell> {
        use CellCall::{Bool, Number, StringInline};
        match self {
            Fx::Oracle(_) | Fx::Thread => vec![
                nc(0, "A1", Some(Number(1.0))),
                nc(0, "B1", Some(s("x"))),
                nc(0, "C1", Some(f("A1*2"))),
                nc(0, "D1", None),
                nc(0, "A2", Some(Number(2.0))),
                nc(0, "C2", Some(f("SUM(A1:A3)"))),
                nc(0, "D2", Some(StringInline("il".into()))),
                nc(0, "A3", Some(Number(3.0))),
                nc(0, "C3", Some(Number(7.0))),
                nc(0, "A4", Some(Bool(true))),
                nc(0, "B4", Some(s("m"))),
                nc(0, "A5", Some(f("1+1"))),
                nc(1, "A1", Some(f("Sheet1!A1+1"))),
            ],
            Fx::Group => vec![
                nc(0, "C1", Some(Number(10.0))),
                nc(0, "D1", Some(Number(20.0))),
                nc(0, "E1", Some(Number(30.0))),
                nc(0, "H1", Some(f("SUM(C2:E3)"))),
                nc(0, "A2", Some(Number(1.0))),
                nc(0, "A3", Some(Number(2.0))),
                nc(0, "B4", Some(f("D3+1"))),
                nc(0, "A6", Some(Number(5.0))),
                // a merge's non-anchor cell: value writes are refused (`MergedCell`), so style blocks only
                nc(0, "B6", None),
                nc(1, "A1", Some(f("Sheet1!C2*2"))),
            ],
            // every write in `Sheet2` and to `Sheet1!A1` is refused: no noise,
            // but F's refusals are compared with L's
            Fx::OutOfOrder => Vec::new(),
        }
    }

    /// `Sheet1` cells the Base lacks.
    fn missing(self) -> Vec<NCell> {
        let lacking: &[&'static str] = match self {
            Fx::Oracle(_) => &["D3", "E5", "B2", "A8"],
            Fx::Thread => &["D3", "E5", "E4", "A8"],
            Fx::Group => &["F4", "E5", "B2", "A8"],
            Fx::OutOfOrder => &[],
        };
        lacking.iter().map(|a1| NCell { sheet: 0, a1, put: None, missing: true }).collect()
    }

    /// Shared and array members and masters (variant 4), with the call that
    /// writes back the text each holds.
    fn excluded(self) -> Vec<NCell> {
        match self {
            Fx::Oracle(_) | Fx::OutOfOrder | Fx::Thread => Vec::new(),
            Fx::Group => vec![
                nc(0, "C2", Some(f("$A2+C$1"))),
                nc(0, "D2", Some(f("$A2+D$1"))),
                nc(0, "E2", Some(f("$A2+E$1"))),
                nc(0, "C3", Some(f("$A3+C$1"))),
                nc(0, "D3", Some(f("$A3+D$1"))),
                nc(0, "E3", Some(f("$A3+E$1"))),
                nc(0, "G2", Some(f("A2:A3*2"))),
                nc(0, "G3", Some(CellCall::Number(4.0))),
            ],
        }
    }

    /// Cells a write is refused on (shared and array members, the cell the
    /// out-of-order dependent reads, a merge's non-anchor cell).
    fn refuses(self, a1: &str) -> bool {
        self.excluded().iter().any(|e| e.a1 == a1) || (matches!(self, Fx::OutOfOrder) && a1 == "A1")
            || (matches!(self, Fx::Group) && a1 == "B6") // a merge's non-anchor cell
    }

    /// Where F writes: the table's `Sheet1` cells, the excluded ones (not in
    /// variant 4) and a few cells the Base lacks.
    fn targets(self, variant: u8) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = self.table().iter().filter(|c| c.sheet == 0).map(|c| c.a1).collect();
        if let Fx::OutOfOrder = self {
            v.extend(["A1", "B1"]);
        }
        if variant != 4 {
            v.extend(self.excluded().iter().map(|c| c.a1));
        }
        // cells the Base lacks (`D3` is a shared member in the group workbook)
        let lacking = match self {
            Fx::Oracle(_) => ["D3", "E5", "B2", "A8"],
            Fx::Thread => ["D3", "E5", "E4", "A8"],
            Fx::Group => ["F4", "E5", "B2", "A8"],
            Fx::OutOfOrder => ["B2", "C1", "A3", "A8"],
        };
        let extra: Vec<&'static str> = lacking.into_iter().filter(|a| !v.contains(a)).collect();
        v.extend(extra);
        v
    }
}

// ---- generated data ----

const NUMS: [f64; 5] = [1.0, 2.0, 3.0, 7.0, 42.5];
const STRS: [&str; 4] = ["x", "m", "zz", "hello"];
const FORMULAS: [&str; 4] = ["A1*2", "1+1", "SUM(A1:A3)", "A2+3"];
const ERRORS: [&str; 2] = ["#N/A", "#DIV/0!"];

#[derive(Clone, Debug)]
enum FCall {
    Num(u8),
    Str(u8),
    Inline(u8),
    Bool(bool),
    Err(u8),
    Date,
    Formula(u8),
    RemoveFormula,
    Clear,
    Style(u8, u8),
}

#[derive(Clone, Debug)]
enum WLit {
    Num(u8),
    Str(u8),
    Formula(u8),
    Remove,
    Clear,
}

#[derive(Clone, Debug)]
enum FOp {
    Single {
        pos: u8,
        call: FCall,
        /// Variant 3: a style round trip after it (the patch's selector).
        rt: Option<u8>,
    },
    Write(Vec<(u8, WLit)>),
    /// A row property (`Sheet1`): row, property, value selector.
    Row(u8, u8, u8),
    /// A column property over `first..first + len`: property, value selector.
    Cols(u8, u8, u8, u8),
    /// A barrier op (never noise): kind, range selector, selector.
    Barrier(u8, u8, u8),
}

#[derive(Clone, Debug)]
struct NoiseG {
    cell: u8,
    block: u8,
    a: u8,
    slot: u8,
}

#[derive(Clone, Debug)]
struct Case {
    fx: Fx,
    variant: u8,
    f: Vec<FOp>,
    noise: Vec<NoiseG>,
}

fn call_of(c: &FCall) -> CellCall {
    match c {
        FCall::Num(i) => CellCall::Number(NUMS[*i as usize % NUMS.len()]),
        FCall::Str(i) => s(STRS[*i as usize % STRS.len()]),
        FCall::Inline(i) => CellCall::StringInline(format!("in{}", i % 2)),
        FCall::Bool(b) => CellCall::Bool(*b),
        FCall::Err(i) => CellCall::Error(ERRORS[*i as usize % ERRORS.len()].into()),
        FCall::Date => CellCall::DateTime(date()),
        FCall::Formula(i) => f(FORMULAS[*i as usize % FORMULAS.len()]),
        FCall::RemoveFormula => CellCall::RemoveFormula,
        FCall::Clear => CellCall::ClearValue,
        FCall::Style(k, a) => patch(*k, *a),
    }
}

/// A style patch: bold, italic, fill, number format, border or an index.
fn patch(k: u8, a: u8) -> CellCall {
    match k % 6 {
        0 => CellCall::Font(bold()),
        1 => CellCall::Font(italic()),
        2 => CellCall::Fill(if a.is_multiple_of(2) { red() } else { blue() }),
        3 => CellCall::NumFormat(["0.0%", "0.00", "yyyy-mm-dd"][a as usize % 3].into()),
        4 => CellCall::Border(thin()),
        _ => CellCall::StyleIndex(u32::from(a % 4)),
    }
}

/// A full content op: one that writes the whole content (variant 2's `pre`).
fn is_full_content(c: &FCall) -> bool {
    matches!(
        c,
        FCall::Num(_) | FCall::Str(_) | FCall::Inline(_) | FCall::Bool(_) | FCall::Err(_) | FCall::Date | FCall::Formula(_)
    )
}

fn is_content(c: &FCall) -> bool {
    !matches!(c, FCall::Style(..))
}

fn wvalue(w: &WLit) -> WriteValue {
    match w {
        WLit::Num(i) => WriteValue::Number(NUMS[*i as usize % NUMS.len()]),
        WLit::Str(i) => WriteValue::String(STRS[*i as usize % STRS.len()].into()),
        WLit::Formula(i) => WriteValue::Formula(FORMULAS[*i as usize % FORMULAS.len()].into()),
        WLit::Remove => WriteValue::RemoveFormula,
        WLit::Clear => WriteValue::ClearValue,
    }
}

// ---- the plan: F and L as lists of items ----

#[derive(Clone, Debug)]
enum It {
    /// F's `i`th op.
    F(usize, OpInput),
    /// A noise op.
    N(OpInput),
    /// Variant 2's write of a different value before F's `i`th op (not
    /// strict), run only when F alone accepts that op (ADR-0024 J2 note).
    Pre(usize, OpInput),
    /// A style round trip: `patch`, then the index the cell has when it runs.
    Rt { sheet: usize, a1: String, patch: CellCall },
}

struct Plan {
    base: Vec<u8>,
    items: Vec<It>,
    variant: u8,
}

/// A value that differs from the one `call` writes (variant 2's `pre`).
fn different(call: &CellCall) -> CellCall {
    match call {
        CellCall::String(t) if t == "pre" => CellCall::Number(31337.5),
        _ => s("pre"),
    }
}

fn change_value(a: u8) -> CellCall {
    match a % 7 {
        0 => CellCall::Number(5.5),
        1 => s("n1"),
        2 => CellCall::StringInline("n2".into()),
        3 => CellCall::Bool(true),
        4 => CellCall::Error("#N/A".into()),
        5 => f("2+3"),
        _ => CellCall::Number(-1.0),
    }
}

/// The noise block on `c`: a change and a write-back, a patch and a
/// write-back of the Base index, a write of the Base value, or a write of
/// the Base index.
fn block(c: &NCell, kind: u8, a: u8, base_s: Option<u32>) -> Vec<OpInput> {
    block_calls(c, kind, a, base_s).into_iter().map(|call| cell(c.sheet, c.a1, call)).collect()
}

/// The calls of [`block`], without the cell's address.
fn block_calls(c: &NCell, kind: u8, a: u8, base_s: Option<u32>) -> Vec<CellCall> {
    let idx = CellCall::StyleIndex(base_s.unwrap_or(0));
    if c.missing {
        // a value then back to empty, or a patch then index 0
        return if kind.is_multiple_of(2) {
            vec![change_value(a), CellCall::ClearValue]
        } else {
            vec![patch(a, a / 6), idx]
        };
    }
    match (kind % 4, &c.put) {
        (0, Some(put)) => {
            let change = change_value(a);
            vec![change, put.clone()]
        }
        (2, Some(put)) => vec![put.clone()],
        (3, _) => vec![idx],
        _ => vec![patch(a, a / 6), idx],
    }
}

const RANGES: [&str; 8] = ["E1:F1", "E2:F3", "D7:E8", "A1:A3", "C1:C2", "B2:C3", "G1", "A8:B8"];

/// A barrier op of F, and the cells it touches as noise must see them (a
/// merge's range, a hyperlink's text anchor): no noise on them after it.
fn barrier_kind(kind: u8) -> u8 {
    if kind >= 150 { 24 + (kind - 150) % 9 } else { kind % 24 }
}

fn barrier_op(kind: u8, r: u8, v: u8) -> (OpInput, Vec<String>) {
    let range = RANGES[r as usize % RANGES.len()];
    let cells = |text: &str| -> Vec<String> {
        let Ok(r) = crate::CellRange::parse(text) else { return Vec::new() };
        (r.first.row..=r.last.row)
            .flat_map(|row| (r.first.col..=r.last.col).map(move |col| CellIndex { row, col }.to_string()))
            .collect()
    };
    // kinds 150.. are the part-writing ops (24..=32), about 40% of the draws
    match barrier_kind(kind) {
        0 => (merge(range), cells(range)),
        1 => (merge_clearing(range), cells(range)),
        2 => (unmerge(range), cells(range)),
        3 => {
            let text = v.is_multiple_of(2).then_some("go");
            let l = if v.is_multiple_of(3) { Link::Location("Sheet2!A1".into()) } else { Link::Url("https://example.com/a".into()) };
            let anchor = cells(range).into_iter().take(usize::from(text.is_some())).collect();
            (link(range, l, text), anchor)
        }
        4 => (remove_link(range), Vec::new()),
        5 => {
            let val = if v.is_multiple_of(2) { Validation::list(&["a", "b"]) } else { Validation::custom("A1>0") };
            (validation(range, val), Vec::new())
        }
        6 => (remove_validation(range), Vec::new()),
        7 => {
            let mode = [CfMode::Add, CfMode::First, CfMode::Append][usize::from(v % 3)];
            (cf(range, greater_than(None), mode), Vec::new())
        }
        // `set_autofilter` closes the epoch since ADR-0031 N (#626), so a write-back across it is
        // compared only up to P: it is drawn in `history/across.rs`, and this kind is a row break
        // with bounds (odd `v`) or a tab colour (even `v`; ADR-0031 T: a barrier without an epoch,
        // the same colour again is a no-op)
        8 if v % 2 == 1 => (super::barrier::barrier(0, None, crate::lib_journal::op::BarrierCall::AddRowBreakSpan(1 + u32::from(v % 8), 0, 2 + u32::from(v % 5))), Vec::new()),
        8 => {
            const COLORS: [&[(&str, &str)]; 4] = [&[("rgb", "FF00FF00")], &[], &[("theme", "4"), ("tint", "0.5")], &[("rgb", "FFFF0000")]];
            (super::tab_color::tab(0, COLORS[usize::from(v / 2) % COLORS.len()]), Vec::new())
        }
        9 => (remove_autofilter(), Vec::new()),
        10 => (add_dxf(v.is_multiple_of(2)), Vec::new()),
        // J1c2's sheet-level ops (no cells), and the part-writing ones
        // (J1g: oracle 4 judges the parts and relationships they add)
        k => {
            use crate::lib_journal::op::BarrierCall as B;
            use super::barrier2::{cell_call, image, spark};
            const NOTE_AT: [&str; 4] = ["C3", "E2", "D10", "A8"];
            let note_at = NOTE_AT[usize::from(v) % NOTE_AT.len()];
            let call = match k {
                11 => B::AddRowBreak(1 + u32::from(v % 8)),
                12 => B::AddColBreak(1 + u32::from(v % 5)),
                13 => B::FreezePanes(u32::from(v % 3), u32::from(v % 2) + 1),
                14 => B::Unfreeze,
                15 => B::SplitPanes(1500.0 + f64::from(v), 0.0),
                16 => B::ViewSelection(Some("A1".into()), Some("B2".into()), None),
                17 => B::Zoom(50 + u32::from(v % 100)),
                18 => B::ShowGridlines(v.is_multiple_of(2)),
                19 => B::RightToLeft(v.is_multiple_of(2)),
                20 => B::ViewDisplay(Some(100), Some(v.is_multiple_of(2)), Some(true), None, None),
                21 => if v.is_multiple_of(2) { B::ProtectSheet(SheetProtection::new()) } else { B::UnprotectSheet },
                22 => if v.is_multiple_of(2) { B::ProtectWorkbook(WorkbookProtection::default()) } else { B::UnprotectWorkbook },
                24 => return (spark(&[("H1", "Sheet1!A1:C1")]), Vec::new()),
                25 => return (cell_call(note_at, B::AddNote(crate::Note::new("n").author("Ana"))), Vec::new()),
                26 => return (cell_call(note_at, B::SetNoteText("changed".into())), Vec::new()),
                27 => return (cell_call(note_at, B::RemoveNote), Vec::new()),
                28 => return (image(note_at), Vec::new()),
                32 => return (cell_call("B2", B::RemoveCommentThread), Vec::new()),
                29 => {
                    // a table on a free block; the cells it writes (a superset)
                    // are the cells it touches
                    let text = ["H1:I4", "G7:H9"][usize::from(v) % 2];
                    let t = crate::Table::new(crate::CellRange::parse(text).expect("a range"))
                        .columns([crate::Col::new("Item"), crate::Col::new("Amount")]);
                    let touched = t.write_candidates().into_iter().map(|c| c.to_string()).collect();
                    return (super::barrier::barrier(0, None, B::AddTable(t)), touched);
                }
                30 => B::SetTableStyle("Table1".into(), Some(crate::TableStyle::Medium(2)), [true, false, true, false]),
                31 => B::RemoveTable(format!("Table{}", 1 + v % 2)),
                // k = 23 (the default arm) with a high `v`: no existing case draws one
                _ if v >= 128 => B::SetActiveSheet,
                _ => B::SetSheetState(if v.is_multiple_of(2) { SheetState::Visible } else { SheetState::Hidden }),
            };
            (super::barrier::barrier(if matches!(call, B::SetActiveSheet) { usize::from(v % 2) } else { 0 }, None, call), Vec::new())
        }
    }
}

/// One F op: the cells it touches, its items, and a round trip after it.
type FPlan = (Vec<String>, Vec<It>, Option<(usize, String, u8)>);

/// One F op's plan (the cells it touches, its items, a round trip after it);
/// `hidden` collects the cells a merge of F hides.
fn f_plan_of(case: &Case, targets: &[&'static str], i: usize, op: &FOp, hidden: &mut Vec<String>) -> FPlan {
    match op {
        FOp::Single { pos, call, rt } => {
            let a1 = targets[*pos as usize % targets.len()];
            let c = call_of(call);
            let mut items = Vec::new();
            // variant 2: a different value before every full content op (not on
            // cells F's op is refused on: the write before would be too, or not)
            if case.variant == 2 && !case.fx.refuses(a1) && !hidden.iter().any(|h| h == a1) && is_full_content(call) {
                items.push(It::Pre(i, c1(a1, different(&c))));
            }
            items.push(It::F(i, c1(a1, c)));
            let mut rt_item = None;
            if case.variant == 3
                && is_content(call)
                && let Some(k) = rt
            {
                rt_item = Some((0, a1.to_owned(), *k));
            }
            (vec![a1.to_owned()], items, rt_item)
        }
        FOp::Row(row, kind, v) => {
            let call = match kind % 3 {
                0 => RowCall::Height(10.0 + f64::from(*v % 30)),
                1 => RowCall::Hidden(v % 2 == 0),
                _ => RowCall::Outline(1 + v % 3),
            };
            let op = OpInput::ts_new(0, OpKind::Row { row: u32::from(row % 9), call });
            (Vec::new(), vec![It::F(i, op)], None)
        }
        FOp::Cols(first, len, kind, v) => {
            let first = u32::from(first % 6);
            let last = first + u32::from(len % 3);
            let call = match kind % 3 {
                0 => ColCall::Width(8.0 + f64::from(*v % 20)),
                1 => ColCall::Hidden(v % 2 == 0),
                _ => ColCall::Outline(1 + v % 3),
            };
            let op = OpInput::ts_new(0, OpKind::Cols { first, last, call });
            (Vec::new(), vec![It::F(i, op)], None)
        }
        FOp::Barrier(kind, r, v) => {
            let (op, touched) = barrier_op(*kind, *r, *v);
            if matches!(barrier_kind(*kind), 0 | 1) {
                // a merge hides every cell of its range but the anchor
                hidden.extend(touched.iter().skip(1).cloned());
            }
            (touched, vec![It::F(i, op)], None)
        }
        FOp::Write(cells) => {
            let mut at_: Vec<&'static str> = Vec::new();
            let mut list = Vec::new();
            for (pos, w) in cells {
                let a1 = targets[*pos as usize % targets.len()];
                if !at_.contains(&a1) {
                    at_.push(a1);
                    list.push((a1, wvalue(w)));
                }
            }
            let mut items = Vec::new();
            // the same for each full content entry of a batch (a batch with
            // a cell the API refuses is refused whole: no pre-writes then)
            if case.variant == 2 && !at_.iter().any(|a| case.fx.refuses(a) || hidden.iter().any(|h| h == a)) {
                for (a1, w) in &list {
                    if matches!(w, WriteValue::Number(_) | WriteValue::String(_) | WriteValue::Formula(_)) {
                        items.push(It::Pre(i, c1(a1, s("pre"))));
                    }
                }
            }
            items.push(It::F(i, write_cells(&list)));
            (at_.iter().map(|a| (*a).to_owned()).collect(), items, None)
        }
    }
}

fn plan(case: &Case, scan: &BaseScan) -> Plan {
    let base = case.fx.bytes();
    let targets = case.fx.targets(case.variant);
    let n = case.f.len();
    // cells an earlier merge in F hides: writes to them are refused from then on
    let mut hidden: Vec<String> = Vec::new();
    // F's ops, and the cells each touches
    let mut f_ops: Vec<FPlan> = Vec::new();
    for (i, op) in case.f.iter().enumerate() {
        f_ops.push(f_plan_of(case, &targets, i, op, &mut hidden));
    }
    // noise: where each block may go
    let pool: Vec<NCell> = if case.variant == 4 {
        case.fx.excluded()
    } else {
        // not `fx.missing()`: ADR §4.4 says R2 does not remove the empty `c` a
        // write creates (see `twenty_k::a_cell_the_base_lacks_is_not_restored_to_missing`)
        case.fx.table()
    };
    let touched = |a1: &str, sheet: usize| -> Option<usize> {
        (sheet == 0).then(|| f_ops.iter().position(|(t, ..)| t.iter().any(|x| x == a1))).flatten()
    };
    let mut blocks: Vec<(usize, Vec<OpInput>)> = Vec::new();
    for g in &case.noise {
        if pool.is_empty() {
            break;
        }
        let c = &pool[g.cell as usize % pool.len()];
        let first = touched(c.a1, c.sheet);
        let limit = match (case.variant, first) {
            (1 | 3, Some(_)) => continue, // F writes it: not this variant's noise
            // before F's first op on the cell: after it the Base text is not a write-back
            // (the 20,000-case run found variant 4 writing it after a hyperlink's text)
            (2 | 4, Some(i)) => i,
            _ => n,
        };
        let base_s = scan.s.get(&(c.sheet, c.a1.to_owned())).copied();
        blocks.push((g.slot as usize % (limit + 1), block(c, g.block, g.a, base_s)));
    }
    let mut items = Vec::new();
    for slot in 0..=n {
        for (_, ops) in blocks.iter().filter(|(sl, _)| *sl == slot) {
            items.extend(ops.iter().cloned().map(It::N));
        }
        if let Some((_, its, rt)) = f_ops.get(slot) {
            items.extend(its.iter().cloned());
            if let Some((_, a1, k)) = rt {
                items.push(It::Rt { sheet: 0, a1: a1.clone(), patch: patch(*k, *k / 6) });
            }
        }
    }
    Plan { base, items, variant: case.variant }
}

// ---- driving ----

/// Refusals that depend on how a shared or array group is stored (variant 4 only).
const GROUP_STORAGE_REFUSALS: &[&str] = &["SharedFormulaMaster"];

/// F and L first differ in a refusal that depends on group storage. Only the
/// first difference is judged: after it F and L have applied different ops, so
/// a later op may be refused differently as a consequence (a merge refused in
/// L only leaves L's cells unmerged for F's next merge).
fn group_storage_difference(f: &[Refusal], l: &[Refusal]) -> bool {
    f.len() == l.len()
        && f.iter().zip(l).find(|(a, b)| a != b).is_some_and(|(a, b)| {
            [a, b].iter().filter_map(|r| r.as_ref()).all(|(_, n)| GROUP_STORAGE_REFUSALS.contains(&n.as_str()))
        })
}

#[test]
fn only_group_storage_refusal_differences_are_skipped() {
    let r = |n: &str| Some((discriminant(&Error::NoSuchNote), n.to_owned()));
    assert!(group_storage_difference(&[None], &[r("SharedFormulaMaster")]));
    assert!(!group_storage_difference(&[None], &[r("MergedCell")]), "another refusal must fail");
    assert!(!group_storage_difference(&[r("MergedCell")], &[r("SharedFormulaMaster")]));
    assert!(group_storage_difference(&[None, r("MergeOverlap")], &[r("SharedFormulaMaster"), r("MergeWouldHideValues")]));
    assert!(!group_storage_difference(&[r("MergeOverlap"), None], &[r("MergeWouldHideValues"), r("SharedFormulaMaster")]), "a non-storage first difference must fail");
}

/// A merge refused by group storage in L only (noise on the master `D2` hands the
/// group to `C2`): F's later merge of the same range then meets F's merge
/// (`MergeOverlap`) and L's the values (`MergeWouldHideValues`), a consequence
/// of the first difference, not a second one (the cc in `history.txt`).
#[test]
fn a_refusal_after_a_group_storage_difference_is_not_compared() {
    let case = Case {
        fx: Fx::Group,
        variant: 4,
        f: vec![
            FOp::Barrier(121, 44, 0),
            FOp::Single { pos: 0, call: FCall::Num(0), rt: None },
            FOp::Single { pos: 0, call: FCall::Num(0), rt: None },
            FOp::Single { pos: 0, call: FCall::Num(0), rt: None },
            FOp::Barrier(24, 140, 0),
        ],
        noise: vec![NoiseG { cell: 73, block: 0, a: 0, slot: 6 }],
    };
    let stats = check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(stats.skipped, 1);
}

/// #855: F makes `H1` a table header (`AddTable H1:I4`), then writes a bool
/// there, refused (`TableHeaderCell`). Variant 2's `Pre "pre"` before that
/// write would rename the column in L only: it runs only when F accepts the op.
#[test]
fn no_pre_write_before_an_op_f_refuses() {
    let case = Case {
        fx: Fx::Group,
        variant: 2,
        noise: vec![],
        f: vec![
            FOp::Single { pos: 3, call: FCall::RemoveFormula, rt: None },
            FOp::Barrier(155, 0, 0),
            FOp::Single { pos: 3, call: FCall::Bool(false), rt: None },
        ],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
}

/// A refusal: its kind and the variant's name.
type Refusal = Option<(Discriminant<Error>, String)>;

struct Out {
    bytes: Vec<u8>,
    /// The changed set (`differs`) by (sheet, A1), before the save.
    changed: Vec<(usize, String)>,
    /// F's ops' results, by F index.
    f_results: Vec<Refusal>,
    noise_ops: u32,
    round_trips: u32,
}

/// `f_ok`: whether F alone accepted each of its ops (`It::Pre` runs only before an accepted one).
fn drive(base: &[u8], items: &[It], with_noise: bool, strict: bool, f_ok: &[bool], m: Option<SaveMutant>) -> Result<Out, String> {
    let mut j = Journal::open(base.to_vec()).map_err(|e| format!("open: {e:?}"))?;
    *j.ts_mutant_mut() = m;
    drive_journal(j, items, with_noise, strict, f_ok)
}

fn drive_journal(mut j: Journal, items: &[It], with_noise: bool, strict: bool, f_ok: &[bool]) -> Result<Out, String> {
    let (mut f_results, mut noise_ops, mut round_trips) = (Vec::new(), 0, 0);
    for it in items {
        match it {
            It::F(i, op) => {
                let r = match j.append(Api::Native, op.clone()) {
                    Ok(_) => None,
                    Err(JournalError::Op(e)) => Some((discriminant(&e), format!("{e:?}").split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_owned())),
                    Err(e) => return Err(format!("F op {i} {op:?}: {e:?}")),
                };
                f_results.push(r);
            }
            // a refused F op overwrites nothing: the write before it would stay (#855)
            It::Pre(i, op) if with_noise && f_ok.get(*i).copied().unwrap_or(false) => {
                noise_ops += 1;
                let _ = j.append(Api::Native, op.clone());
            }
            It::N(op) if with_noise => {
                noise_ops += 1;
                if let Err(e) = j.append(Api::Native, op.clone())
                    && strict
                {
                    return Err(format!("noise op {op:?} refused: {e:?}"));
                }
            }
            It::Rt { sheet, a1, patch } if with_noise => {
                let snap = j
                    .shadow_mut()
                    .snapshot_cell(*sheet, at(a1))
                    .map_err(|e| format!("snapshot {a1}: {e:?}"))?;
                // R2 does not restore a cell to missing (`r2_missing_cell_stays_present`):
                // a round trip needs the cell F's op left
                let Some(node) = snap.node() else { continue };
                let cur = node
                    .attr(ooxml_core::QName::new("", "s"))
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0);
                round_trips += 1;
                for call in [patch.clone(), CellCall::StyleIndex(cur)] {
                    if let Err(e) = j.append(Api::Native, cell(*sheet, a1, call.clone()))
                        && strict
                    {
                        return Err(format!("round trip {a1} {call:?} refused: {e:?}"));
                    }
                }
            }
            _ => {}
        }
    }
    let changed = j
        .tracked_differs()
        .into_iter()
        .filter(|(_, d)| *d)
        .map(|(k, _)| {
            let (sheet, at) = index_of_key(&j, &k);
            (sheet, at.to_string())
        })
        .collect();
    let bytes = j.save().map_err(|e| format!("save: {e:?}"))?;
    Ok(Out { bytes, changed, f_results, noise_ops, round_trips })
}

#[derive(Default, Debug)]
struct Stats {
    noise_ops: u32,
    round_trips: u32,
    f_refused: u32,
    /// Accepted row, column and barrier ops of F.
    prop_ok: u32,
    /// Accepted part-writing barrier ops of F (sparklines, notes, threads, images, tables).
    part_ok: u32,
    /// Variant 4 cases whose refusals differ between F and L (not comparable).
    skipped: u32,
}

/// Runs F and L and checks oracle 11 (and oracle 4 for variants 1-3).
fn run_plan(p: &Plan, m: Option<SaveMutant>) -> Result<Stats, String> {
    let strict = p.variant != 4;
    let fo = drive(&p.base, &p.items, false, strict, &[], m)?;
    let f_ok: Vec<bool> = fo.f_results.iter().map(Option::is_none).collect();
    let lo = drive(&p.base, &p.items, true, strict, &f_ok, m)?;
    if fo.f_results != lo.f_results {
        // Variant 4 writes shared and array members, whose group storage then
        // differs between F and L (a split group): a sequential API refuses by
        // that storage, so a *group-storage* refusal may differ (found by the
        // 20,000-case run). Any other difference is a failure (round 1, m2).
        if !strict && group_storage_difference(&fo.f_results, &lo.f_results) {
            return Ok(Stats { skipped: 1, ..Stats::default() });
        }
        return Err(format!("F's refusals differ: {:?} vs {:?}", fo.f_results, lo.f_results));
    }
    if strict {
        // oracle 4, with the cells the ops name taken from the op list
        let scan = scan_base(&p.base);
        let ops_of = |all: bool| -> Vec<OpInput> {
            p.items
                .iter()
                .filter_map(|it| match it {
                    It::F(_, op) => Some(op.clone()),
                    It::N(op) if all => Some(op.clone()),
                    It::Pre(i, op) if all && f_ok[*i] => Some(op.clone()),
                    It::Rt { sheet, a1, patch } if all => Some(cell(*sheet, a1, patch.clone())),
                    _ => None,
                })
                .collect()
        };
        for (name, o, all) in [("F", &fo, false), ("L", &lo, true)] {
            let ops = ops_of(all);
            let mut wb = Workbook::from_bytes(p.base.clone()).map_err(|e| format!("base: {e:?}"))?;
            let exp = expected(&mut wb, &scan, &ops.iter().collect::<Vec<_>>());
            locality(&p.base, &o.bytes, &o.changed, &exp).map_err(|e| format!("oracle 4 on {name}: {e}"))?;
        }
    }
    let d = first_diff(&project(&fo.bytes), &project(&lo.bytes));
    if let Some(d) = &d {
        let d: String = d.chars().take(std::env::var("OOXML_J1_DIFF").ok().and_then(|v| v.parse().ok()).unwrap_or(600)).collect();
        return Err(format!("P differs at {d}"));
    }
    if strict && fo.bytes != lo.bytes {
        return Err(format!("outputs differ in bytes (P equal): {}", byte_diff(&fo.bytes, &lo.bytes)));
    }
    let prop_ok = p
        .items
        .iter()
        .filter(|it| matches!(it, It::F(i, op) if fo.f_results[*i].is_none()
            && matches!(op.ts_kind(), OpKind::Row { .. } | OpKind::Cols { .. } | OpKind::Barrier { .. })))
        .count();
    let part_ok = p
        .items
        .iter()
        .filter(|it| {
            use crate::lib_journal::op::BarrierCall as B;
            matches!(it, It::F(i, input) if fo.f_results[*i].is_none()
                && matches!(input.ts_kind(), OpKind::Barrier { call, .. } if matches!(call, B::AddSparklines(_) | B::AddNote(_) | B::SetNoteText(_) | B::RemoveNote
                    | B::RemoveCommentThread | B::InsertImage(..) | B::RemoveImage(_) | B::AddTable(_)
                    | B::RemoveTable(_) | B::SetTableStyle(..) | B::SetTableFilterButton(..))))
        })
        .count();
    Ok(Stats {
        part_ok: u32::try_from(part_ok).unwrap_or(u32::MAX),
        prop_ok: u32::try_from(prop_ok).unwrap_or(u32::MAX),
        noise_ops: lo.noise_ops,
        round_trips: lo.round_trips,
        f_refused: u32::try_from(fo.f_results.iter().flatten().count()).unwrap_or(u32::MAX),
        skipped: 0,
    })
}

fn byte_diff(a: &[u8], b: &[u8]) -> String {
    use super::allowed::entries;
    let (ea, eb) = (entries(a), entries(b));
    let mut out = Vec::new();
    for (n, x) in &ea {
        match eb.iter().find(|(m, _)| m == n) {
            None => out.push(format!("{n}: only in F")),
            Some((_, y)) if x != y => {
                let at = x.iter().zip(y).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len()));
                let cut = |v: &[u8]| String::from_utf8_lossy(&v[at.saturating_sub(80)..(at + 80).min(v.len())]).into_owned();
                out.push(format!("{n} at {at}:\n  F: {}\n  L: {}", cut(x), cut(y)));
            }
            _ => {}
        }
    }
    for (n, _) in &eb {
        if !ea.iter().any(|(m, _)| m == n) {
            out.push(format!("{n}: only in L"));
        }
    }
    out.join("\n")
}

fn check_case(case: &Case, m: Option<SaveMutant>) -> Result<Stats, String> {
    let scan = scan_base(&case.fx.bytes());
    let p = plan(case, &scan);
    run_plan(&p, m).map_err(|e| format!("{e}\ncase: {case:#?}\nitems: {:#?}", p.items))
}

// ---- strategies ----

fn fcall_s() -> impl Strategy<Value = FCall> {
    prop_oneof![
        4 => (0u8..5).prop_map(FCall::Num),
        2 => (0u8..4).prop_map(FCall::Str),
        1 => (0u8..2).prop_map(FCall::Inline),
        1 => any::<bool>().prop_map(FCall::Bool),
        1 => (0u8..2).prop_map(FCall::Err),
        1 => Just(FCall::Date),
        2 => (0u8..4).prop_map(FCall::Formula),
        1 => Just(FCall::RemoveFormula),
        1 => Just(FCall::Clear),
        3 => (0u8..6, 0u8..4).prop_map(|(k, a)| FCall::Style(k, a)),
    ]
}

fn wlit_s() -> impl Strategy<Value = WLit> {
    prop_oneof![
        3 => (0u8..5).prop_map(WLit::Num),
        2 => (0u8..4).prop_map(WLit::Str),
        2 => (0u8..4).prop_map(WLit::Formula),
        1 => Just(WLit::Remove),
        1 => Just(WLit::Clear),
    ]
}

fn fop_s() -> impl Strategy<Value = FOp> {
    prop_oneof![
        6 => (any::<u8>(), fcall_s(), prop::option::of(0u8..36))
            .prop_map(|(pos, call, rt)| FOp::Single { pos, call, rt }),
        1 => prop::collection::vec((any::<u8>(), wlit_s()), 1..=3).prop_map(FOp::Write),
        1 => (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c)| FOp::Row(a, b, c)),
        1 => (any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c, d)| FOp::Cols(a, b, c, d)),
        2 => (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c)| FOp::Barrier(a, b, c)),
    ]
}

fn noise_s() -> impl Strategy<Value = NoiseG> {
    (any::<u8>(), 0u8..4, 0u8..36, any::<u8>()).prop_map(|(cell, block, a, slot)| NoiseG { cell, block, a, slot })
}

fn case_s() -> impl Strategy<Value = Case> {
    let fx = prop_oneof![
        3 => (Just(Fx::Oracle("A1:C5")), 1u8..=3),
        1 => (Just(Fx::Oracle("A1:A2")), 1u8..=3),
        1 => (Just(Fx::Oracle("A1")), 1u8..=3),
        4 => (Just(Fx::Group), 1u8..=4),
        1 => (Just(Fx::OutOfOrder), 1u8..=3),
        1 => (Just(Fx::Thread), 1u8..=3),
    ];
    (
        fx,
        prop::collection::vec(fop_s(), 0..=8),
        prop::collection::vec(noise_s(), 0..=6),
    )
        .prop_map(|((fx, variant), f, noise)| Case { fx, variant, f, noise })
}

fn cases() -> u32 {
    crate::journal::case_count("OOXML_J1_CASES", 256)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 11 (with oracle 4), at the CI case count.
    #[test]
    fn history_independence(case in case_s()) {
        check_case(&case, None).map_err(TestCaseError::fail)?;
    }
}

mod across;
mod table;
mod twenty_k;

// ---- fixed cases and mutants ----

fn item_ops(base: &[u8], f: Vec<OpInput>, noise_before: Vec<It>, variant: u8) -> Plan {
    let mut items: Vec<It> = noise_before;
    items.extend(f.into_iter().enumerate().map(|(i, op)| It::F(i, op)));
    Plan { base: base.to_vec(), items, variant }
}

fn noise(ops: Vec<OpInput>) -> Vec<It> {
    ops.into_iter().map(It::N).collect()
}

fn oracle_base() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

/// A fixed case per mutant: it passes, and fails under `m`.
fn kills(m: SaveMutant, p: &Plan) {
    run_plan(p, None).unwrap_or_else(|e| panic!("the unmutated Journal fails: {e}"));
    assert!(run_plan(p, Some(m)).is_err(), "{m:?} survived oracle 11");
}

#[test]
fn mutant_r2_removed_is_killed() {
    // a value changed and written back under dependents: R2 restores it, so
    // nothing is stripped; without R2 the dependents lose their caches
    let p = item_ops(&oracle_base(), vec![num("D3", 9.0)], noise(vec![num("A1", 9.0), num("A1", 1.0)]), 1);
    kills(SaveMutant::NoR2, &p);
}

#[test]
fn mutant_r4_removed_is_killed() {
    // a session string written and written away: R4 drops the item
    let p = item_ops(
        &oracle_base(),
        vec![num("D3", 9.0)],
        noise(vec![c1("A2", s("session only")), num("A2", 2.0)]),
        1,
    );
    kills(SaveMutant::NoR4, &p);
}

#[test]
fn mutant_c7_off_is_killed() {
    // a style round trip on a cell without `s`: C7 leaves no `s="0"`
    let mut p = item_ops(&oracle_base(), vec![num("D3", 9.0)], vec![], 3);
    p.items.push(It::Rt { sheet: 0, a1: "D3".into(), patch: CellCall::Font(bold()) });
    kills(SaveMutant::NoC7, &p);
}

#[test]
fn mutant_dimension_by_restored_cell_is_killed() {
    // the Base's dimension is A1:A2; the restored write at C3 must not grow it
    let base = oracle_workbook("A1:A2");
    let p = item_ops(&base, vec![num("A1", 5.0)], noise(vec![num("C3", 9.0), num("C3", 7.0)]), 1);
    kills(SaveMutant::DimensionByTracked, &p);
}

#[test]
fn a_noise_block_on_every_table_cell_is_history_independent() {
    for fx in [Fx::Oracle("A1:C5"), Fx::Oracle("A1:A2"), Fx::Group, Fx::OutOfOrder, Fx::Thread] {
        let scan = scan_base(&fx.bytes());
        for c in fx.table() {
            for kind in 0..4 {
                for a in 0..(if kind < 2 { 7 } else { 1 }) {
                    let base_s = scan.s.get(&(c.sheet, c.a1.to_owned())).copied();
                    let ops = block(&c, kind, a, base_s);
                    let p = item_ops(&fx.bytes(), vec![num("A8", 1.0)], noise(ops.clone()), 1);
                    run_plan(&p, None).unwrap_or_else(|e| panic!("{fx:?} {} {kind} {a}: {ops:?}\n{e}", c.a1));
                }
            }
        }
    }
}

// ---- oracle 4 on its own: the output of `D3 = 9`, hand-edited ----

/// `bytes` with `f` applied to the text of part `name`.
fn edit_part(bytes: &[u8], name: &str, from: &str, to: &str) -> Vec<u8> {
    use std::io::Write;
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (n, body) in super::allowed::entries(bytes) {
        let body = if n == name {
            let t = String::from_utf8(body).unwrap();
            assert!(t.contains(from), "{name} lacks {from}");
            t.replacen(from, to, 1).into_bytes()
        } else {
            body
        };
        out.start_file(n, opts).unwrap();
        out.write_all(&body).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// The Journal's output after `ops` on `base`, the changed set and what the ops expect.
fn journal_output(base: &[u8], ops: &[OpInput]) -> D3 {
    let mut j = Journal::open(base.to_vec()).unwrap();
    for op in ops {
        j.append(Api::Native, op.clone()).unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    }
    let changed = j
        .tracked_differs()
        .into_iter()
        .filter(|(_, d)| *d)
        .map(|(k, _)| {
            let (sheet, at) = index_of_key(&j, &k);
            (sheet, at.to_string())
        })
        .collect();
    let out = j.save().unwrap();
    let mut wb = Workbook::from_bytes(base.to_vec()).unwrap();
    let exp = expected(&mut wb, &scan_base(base), &ops.iter().collect::<Vec<_>>());
    (base.to_vec(), out, changed, exp)
}

type D3 = (Vec<u8>, Vec<u8>, Vec<(usize, String)>, super::allowed::Expected);

fn d3_output() -> D3 {
    journal_output(&oracle_base(), &[num("D3", 9.0)])
}

#[test]
fn locality_accepts_the_journals_own_output() {
    let (base, out, changed, exp) = d3_output();
    locality(&base, &out, &changed, &exp).expect("D3, its row, the strips and the registries");
}

/// Row, column and barrier ops: the Journal's own output is inside oracle 4's
/// rows (round 2, M1).
#[test]
fn locality_accepts_row_column_and_barrier_ops() {
    use super::barrier::*;
    let one = |name: &str, base: Vec<u8>, ops: Vec<OpInput>| {
        let (base, out, changed, exp) = journal_output(&base, &ops);
        locality(&base, &out, &changed, &exp).unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    let o = oracle_base();
    one("merge", o.clone(), vec![merge("E1:F1")]);
    one("merge_clearing", o.clone(), vec![merge_clearing("A1:A3")]);
    one("unmerge", o.clone(), vec![unmerge("B4:C4")]);
    one("cf", o.clone(), vec![cf("A1:A3", greater_than(None), CfMode::Add)]);
    one("cf first", o.clone(), vec![cf("A1:A3", greater_than(None), CfMode::Add), cf("A1:A3", greater_than(None), CfMode::First)]);
    one("validation", o.clone(), vec![validation("A1:A3", Validation::list(&["a", "b"]))]);
    one("hyperlink", o.clone(), vec![link("E1", Link::Url("https://example.com/a".into()), None)]);
    one("hyperlink text", o.clone(), vec![link("D10", Link::Url("https://example.com/a".into()), Some("go"))]);
    one("remove hyperlink", o.clone(), vec![link("E1", Link::Url("https://example.com/a".into()), None), remove_link("E1")]);
    one("autofilter", o.clone(), vec![autofilter("A1:C5"), remove_autofilter()]);
    one("dxf", o.clone(), vec![add_dxf(true)]);
    one(
        "row",
        o.clone(),
        vec![OpInput::ts_new(0, OpKind::Row { row: 1, call: RowCall::Height(30.0) })],
    );
    one(
        "row outline",
        o.clone(),
        vec![OpInput::ts_new(0, OpKind::Row { row: 8, call: RowCall::Outline(2) })],
    );
    one(
        "cols",
        o.clone(),
        vec![OpInput::ts_new(0, OpKind::Cols { first: 4, last: 4, call: ColCall::Width(20.0) })],
    );
    // J1c2's sheet-level ops
    let on = |call: crate::lib_journal::op::BarrierCall| super::barrier::barrier(0, None, call);
    use crate::lib_journal::op::BarrierCall as B;
    one("breaks", o.clone(), vec![on(B::AddRowBreak(3)), on(B::AddColBreak(2)), on(B::AddRowBreakSpan(8, 1, 4))]);
    one("freeze", o.clone(), vec![on(B::FreezePanes(1, 2)), on(B::Unfreeze), on(B::SplitPanes(1800.0, 0.0))]);
    one(
        "selection",
        o.clone(),
        vec![on(B::SplitPanes(1800.0, 0.0)), on(B::ViewSelection(Some("A1".into()), Some("B2".into()), Some("topRight".into())))],
    );
    one("view", o.clone(), vec![on(B::Zoom(150)), on(B::ShowGridlines(false)), on(B::RightToLeft(true))]);
    one(
        "view display",
        o.clone(),
        vec![on(B::ViewDisplay(Some(120), Some(false), Some(false), Some(true), Some("pageBreakPreview".into())))],
    );
    one("protect sheet", o.clone(), vec![on(B::ProtectSheet(SheetProtection::new())), on(B::UnprotectSheet)]);
    one("protect sheet only", o.clone(), vec![on(B::ProtectSheet(SheetProtection::new()))]);
    one("protect workbook", o.clone(), vec![on(B::ProtectWorkbook(WorkbookProtection::default()))]);
    one("unprotect workbook", o.clone(), vec![on(B::ProtectWorkbook(WorkbookProtection::default())), on(B::UnprotectWorkbook)]);
    one("active sheet", o.clone(), vec![super::barrier::barrier(1, None, B::SetActiveSheet)]);
    one("sheet state", o.clone(), vec![super::barrier::barrier(1, None, B::SetSheetState(SheetState::Hidden))]);
    // round 4, m1: only the named sheet's `state` may change
    let (base, out, changed, exp) =
        journal_output(&o, &[super::barrier::barrier(1, None, B::SetSheetState(SheetState::Hidden))]);
    let hide_sheet1 = edit_part(&out, "xl/workbook.xml", r#"<sheet name="Sheet1""#, r#"<sheet name="Sheet1" state="hidden""#);
    assert!(locality(&base, &hide_sheet1, &changed, &exp).is_err(), "hiding Sheet1 passed after the op hid Sheet2");
    one(
        "cols outline",
        o,
        vec![OpInput::ts_new(0, OpKind::Cols { first: 1, last: 2, call: ColCall::Outline(1) })],
    );
}

/// J1g (J1c2 follow-up): oracle 4 judges the part-writing ops too. Each
/// op's own output lies inside the rows `expected` derives from the op list
/// (the parts and relationships they add), and a stray part or element does
/// not.
#[test]
fn locality_accepts_the_part_writing_ops() {
    use super::barrier2::{cell_call, image, on, spark, table, thread_base};
    use crate::lib_journal::op::BarrierCall as B;
    use crate::{Col, Note, Total};
    let one = |name: &str, base: Vec<u8>, ops: Vec<OpInput>| {
        let (base, out, changed, exp) = journal_output(&base, &ops);
        locality(&base, &out, &changed, &exp).unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    let o = oracle_base();
    let note = |t: &str| B::AddNote(Note::new(t).author("Ana"));
    one("sparklines", o.clone(), vec![spark(&[("D1", "Sheet1!A1:C1"), ("D2", "Sheet1!A2:C2")])]);
    one("note", o.clone(), vec![cell_call("C3", note("hi"))]);
    one(
        "notes add, text, remove",
        o.clone(),
        vec![
            cell_call("C3", note("hi")),
            cell_call("D10", note("far")),
            cell_call("C3", B::SetNoteText("changed".into())),
            cell_call("D10", B::RemoveNote),
        ],
    );
    one("note added and removed", o.clone(), vec![cell_call("C3", note("hi")), cell_call("C3", B::RemoveNote)]);
    one("image", o.clone(), vec![image("E2"), image("F3")]);
    one("table", o.clone(), vec![table("E1:F4", |t| t)]);
    one(
        "table with totals and a style",
        o.clone(),
        vec![
            table("E1:F5", |t| t.columns([Col::new("Item"), Col::new("Amount").total(Total::Sum)]).totals_row(true)),
            on(0, B::SetTableStyle("Table1".into(), Some(crate::TableStyle::Medium(2)), [true, false, true, false])),
            on(0, B::SetTableFilterButton("Table1".into(), 0, false)),
        ],
    );
    one("table added and removed", o.clone(), vec![table("E1:F4", |t| t), on(0, B::RemoveTable("Table1".into()))]);
    one("thread removed", thread_base(), vec![cell_call("B2", B::RemoveCommentThread)]);
    // a stray part, relationship or override is not allowed by the ops that name
    // none of them (round 1, m3)
    let add_entry = |out: &[u8], name: &str| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(out.to_vec())).unwrap();
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..z.len() {
            let f = z.by_index_raw(i).unwrap();
            w.raw_copy_file(f).unwrap();
        }
        w.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut w, b"x").unwrap();
        w.finish().unwrap().into_inner()
    };
    let (base, out, changed, exp) = journal_output(&o, &[cell_call("C3", note("hi"))]);
    assert!(locality(&base, &add_entry(&out, "xl/media/stray.png"), &changed, &exp).is_err(), "an image part appeared under a note op");
    let styles_rel = edit_part(&out, "xl/_rels/workbook.xml.rels", r#"Target="styles.xml""#, r#"Target="styles2.xml""#);
    assert!(locality(&base, &styles_rel, &changed, &exp).is_err(), "the styles relationship changed under a note op");
    let (base, out, changed, exp) = journal_output(&o, &[image("E2")]);
    locality(&base, &out, &changed, &exp).expect("the image op's own output");
    let styles_ct = edit_part(&out, "[Content_Types].xml", r#"PartName="/xl/styles.xml""#, r#"PartName="/xl/styles2.xml""#);
    assert!(locality(&base, &styles_ct, &changed, &exp).is_err(), "the styles override changed under an image op");
    let other_sheet = add_entry(&out, "xl/worksheets/_rels/sheet2.xml.rels");
    assert!(locality(&base, &other_sheet, &changed, &exp).is_err(), "another sheet's rels appeared under an image op");
    let other_drawing = add_entry(&out, "xl/drawings/other/drawing9.xml");
    assert!(locality(&base, &other_drawing, &changed, &exp).is_err(), "a stray drawing part appeared");
    // PR #257 round 2 m1: the sheet's relationships may appear only with the family's
    // own `Type` (an unrelated hyperlink relationship under an image op fails)
    let stray_rel = edit_part(
        &out,
        "xl/worksheets/_rels/sheet1.xml.rels",
        "</Relationships>",
        r#"<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/></Relationships>"#,
    );
    assert!(locality(&base, &stray_rel, &changed, &exp).is_err(), "an unrelated hyperlink relationship passed under an image op");
    let (base, out, changed, exp) = journal_output(&o, &[spark(&[("D1", "Sheet1!A1:C1")])]);
    let no_tail = edit_part(&out, "xl/worksheets/sheet1.xml", "<sheetFormatPr defaultRowHeight=\"15\"/>", "<sheetFormatPr defaultRowHeight=\"16\"/>");
    assert!(locality(&base, &no_tail, &changed, &exp).is_err(), "a stray edit under a sparkline op");
}

/// PR #270 round 1 m4: an external hyperlink op may add a hyperlink
/// relationship, not a drawing one.
#[test]
fn locality_rejects_a_foreign_relationship_under_a_hyperlink_op() {
    let (base, out, changed, exp) = journal_output(&oracle_base(), &[link("D10", Link::Url("https://example.com/a".into()), Some("go"))]);
    locality(&base, &out, &changed, &exp).expect("the hyperlink op's own output");
    let stray = edit_part(
        &out,
        "xl/worksheets/_rels/sheet1.xml.rels",
        "</Relationships>",
        r#"<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing9.xml"/></Relationships>"#,
    );
    assert!(locality(&base, &stray, &changed, &exp).is_err(), "a drawing relationship passed under a hyperlink op");
}

#[test]
fn locality_rejects_hand_edited_outputs() {
    let (base, out, changed, exp) = d3_output();
    let s1 = "xl/worksheets/sheet1.xml";
    let s2 = "xl/worksheets/sheet2.xml";
    let cases: [(&str, Vec<u8>); 8] = [
        // an unrelated Base formula rewritten (not a strip)
        ("A5 formula text", edit_part(&out, s1, "<f>1+1</f><v>2</v>", "<f>1+5</f><v>6</v>")),
        // `A1` is a formula cell on Sheet2 only: Sheet1!A1 may not change
        ("Sheet1!A1 value", edit_part(&out, s1, r#"<c r="A1"><v>1</v></c>"#, r#"<c r="A1"><v>99</v></c>"#)),
        // `D3` is changed on Sheet1 only: Sheet2 may not gain one
        (
            "Sheet2!D3 created",
            edit_part(&out, s2, "</row></sheetData>", r#"</row><row r="3"><c r="D3"><v>1</v></c></row></sheetData>"#),
        ),
        // a row no op touched
        ("row attributes", edit_part(&out, s1, r#"<row r="5">"#, r#"<row r="5" ht="40" customHeight="1">"#)),
        (
            "row 6 attributes dropped",
            edit_part(&out, s1, r#"<row r="6" s="2" customFormat="1"/>"#, r#"<row r="6"/>"#),
        ),
        ("dimension", edit_part(&out, s1, r#"<dimension ref="A1:D5"/>"#, r#"<dimension ref="A1:Z99"/>"#)),
        // m1: the cache of a formula nothing written reaches is dropped
        ("cache dropped on a non-dependent", edit_part(&out, s1, "<f>1+1</f><v>2</v>", "<f>1+1</f>")),
        // an unrelated element no op touches
        ("sheetFormatPr", edit_part(&out, s1, r#"<sheetFormatPr defaultRowHeight="15"/>"#, r#"<sheetFormatPr defaultRowHeight="16"/>"#)),
    ];
    for (name, bad) in &cases {
        assert!(locality(&base, bad, &changed, &exp).is_err(), "{name} passed oracle 4");
    }
    // a stray changed cell: the changed set must lie in what the ops name
    let stray = vec![(0, "D3".to_owned()), (0, "A5".to_owned())];
    assert!(locality(&base, &out, &stray, &exp).is_err(), "a changed set wider than the ops");
}

/// m1: a strip is allowed on a dependent of a written cell, and a cache may
/// not appear where the Base had none.
#[test]
fn locality_judges_strips_by_the_dependents_of_the_written_cells() {
    let (base, out, changed, exp) = journal_output(&oracle_base(), &[num("A1", 9.0)]);
    locality(&base, &out, &changed, &exp).expect("C1 and C2 depend on A1");
    let s1 = "xl/worksheets/sheet1.xml";
    // a dependent that kept its cache is also fine (the sequential side's strip is a subset)
    let kept = edit_part(&out, s1, "<f>A1*2</f>", "<f>A1*2</f><v>2</v>");
    let _ = kept;
    // an added cache: the Base's `C1` has none here, so the output may not gain one
    let no_cache_base = edit_part(&base, s1, "<f>A1*2</f><v>2</v>", "<f>A1*2</f>");
    let (base2, out2, changed2, exp2) = journal_output(&no_cache_base, &[num("A1", 9.0)]);
    locality(&base2, &out2, &changed2, &exp2).expect("nothing to strip");
    let added = edit_part(&out2, s1, "<f>A1*2</f>", "<f>A1*2</f><v>18</v>");
    assert!(locality(&base2, &added, &changed2, &exp2).is_err(), "an added cache passed oracle 4");
    // a cache that is not stripped but changed
    let changed_v = edit_part(&base, s1, r#"<c r="C2"><f>SUM(A1:A3)</f><v>6</v>"#, r#"<c r="C2"><f>SUM(A1:A3)</f><v>7</v>"#);
    assert!(locality(&base, &changed_v, &changed, &exp).is_err(), "a changed cache passed oracle 4");
}

/// Round 3, M3: a Base entry no op touches may not be rewritten or removed.
#[test]
fn locality_rejects_changes_to_untouched_base_entries() {
    use super::barrier::*;
    let s1 = "xl/worksheets/sheet1.xml";
    // a Base with a conditional format and a validation on A1:A3
    let (_, with, ..) = journal_output(
        &oracle_base(),
        &[
            cf("A1:A3", greater_than(None), CfMode::Add),
            validation("A1:A3", Validation::list(&["a", "b"])),
            validation("C1:C2", Validation::custom("A1>0")),
        ],
    );
    // cf("E1:E2") adds a block; the Base's A1:A3 block is not rewritten
    let (base, out, changed, exp) = journal_output(&with, &[cf("E1:E2", greater_than(None), CfMode::Add)]);
    locality(&base, &out, &changed, &exp).expect("the new block");
    let bad = edit_part(&out, s1, r#"<conditionalFormatting sqref="A1:A3">"#, r#"<conditionalFormatting sqref="A1:A4">"#);
    assert!(locality(&base, &bad, &changed, &exp).is_err(), "an untouched CF block was rewritten");
    // remove_validation("C1:C2") touches no Base entry
    let (base, out, changed, exp) = journal_output(&with, &[remove_validation("C1:C2")]);
    locality(&base, &out, &changed, &exp).expect("nothing removed");
    let bad = edit_part(&out, s1, r#"allowBlank="1" sqref="A1:A3">"#, r#"allowBlank="1" sqref="A1:A4">"#);
    assert!(locality(&base, &bad, &changed, &exp).is_err(), "an untouched DV was rewritten");
    // an added validation leaves the Base's alone
    let (base, out, changed, exp) = journal_output(&with, &[validation("E1:E2", Validation::custom("A1>0"))]);
    locality(&base, &out, &changed, &exp).expect("the new validation");
    let bad = edit_part(&out, s1, r#"allowBlank="1" sqref="A1:A3">"#, r#"allowBlank="1" sqref="A1:A4">"#);
    assert!(locality(&base, &bad, &changed, &exp).is_err(), "an untouched DV was rewritten by an add");
    // a column op on E leaves column B (a Base `col`) alone
    let (base, out, changed, exp) = journal_output(
        &oracle_base(),
        &[OpInput::ts_new(0, OpKind::Cols { first: 4, last: 4, call: ColCall::Width(20.0) })],
    );
    locality(&base, &out, &changed, &exp).expect("column E");
    let col_b = r#"<col min="2" max="2" width="10" style="1" customWidth="1"/>"#;
    for (name, bad) in [
        ("an untouched col deleted", edit_part(&out, s1, col_b, "")),
        ("an untouched col rewritten", edit_part(&out, s1, r#"width="10""#, r#"width="11""#)),
    ] {
        assert!(locality(&base, &bad, &changed, &exp).is_err(), "{name} passed oracle 4");
    }
}

/// m1 / M1: a merge's output with one unrelated attribute changed fails.
#[test]
fn locality_rejects_a_merge_with_an_unrelated_change() {
    use super::barrier::merge;
    let (base, out, changed, exp) = journal_output(&oracle_base(), &[merge("E1:F1")]);
    locality(&base, &out, &changed, &exp).expect("the merge itself");
    let s1 = "xl/worksheets/sheet1.xml";
    for (name, bad) in [
        ("sheetFormatPr", edit_part(&out, s1, r#"<sheetFormatPr defaultRowHeight="15"/>"#, r#"<sheetFormatPr defaultRowHeight="15" x="1"/>"#)),
        ("a cols width", edit_part(&out, s1, r#"width="10""#, r#"width="11""#)),
        ("a row", edit_part(&out, s1, r#"<row r="2">"#, r#"<row r="2" ht="20" customHeight="1">"#)),
        ("a cell", edit_part(&out, s1, r#"<c r="A1"><v>1</v></c>"#, r#"<c r="A1"><v>2</v></c>"#)),
        ("mergeCell text", edit_part(&out, s1, r#"<mergeCell ref="B4:C4"/>"#, r#"<mergeCell ref="B4:C5"/>"#)),
    ] {
        assert!(locality(&base, &bad, &changed, &exp).is_err(), "{name} passed oracle 4 after a merge");
    }
}

/// Round 3, M2: a merge in F hides `C2`, so the batch after it is refused; the
/// writes before it must not reach `D2` either.
#[test]
fn pre_writes_skip_cells_a_merge_in_f_hides() {
    let case = Case {
        fx: Fx::Oracle("A1:C5"),
        variant: 2,
        f: vec![
            // kind 1 is `merge_clearing`, range 5 is `B2:C3`
            FOp::Barrier(1, 5, 0),
            // positions 6 and 5 are `D2` and `C2`
            FOp::Write(vec![(6, WLit::Num(0)), (5, WLit::Num(0))]),
        ],
        noise: vec![],
    };
    check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn the_generator_exercises_noise_round_trips_and_every_variant() {
    if crate::journal::skip_in_pr("the_generator_exercises_noise_round_trips_and_every_variant") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut st, mut by_variant) = (Stats::default(), [0u32; 5]);
    for _ in 0..256 {
        let case = case_s().new_tree(&mut runner).unwrap().current();
        let r = check_case(&case, None).unwrap_or_else(|e| panic!("{e}"));
        st.noise_ops += r.noise_ops;
        st.round_trips += r.round_trips;
        st.f_refused += r.f_refused;
        st.prop_ok += r.prop_ok;
        st.part_ok += r.part_ok;
        st.skipped += r.skipped;
        by_variant[case.variant as usize] += 1;
    }
    println!("{st:?} {by_variant:?}");
    assert!(st.noise_ops > 500, "{st:?}");
    assert!(st.round_trips > 10, "{st:?}");
    assert!(st.f_refused > 0, "{st:?}");
    assert!(st.prop_ok > 100, "row, column and barrier ops reach F: {st:?}");
    assert!(st.skipped < 20, "variant 4 skips too many cases: {st:?}");
    assert!(st.part_ok > 20, "part-writing ops reach F: {st:?}");
    assert!(by_variant[1..].iter().all(|n| *n > 10), "{by_variant:?}");
}

/// Owner decision on PR #278 (2026-12-03): P equality of F and L is required
/// for noise that does not overlap a chart's source cells or their precedents;
/// the generator does not draw chart sheets (J3e), so overlapping noise is a
/// fixed-order test. Noise that writes a precedent (`A1`) or a source cell
/// (`C1`) and writes its Base content back, before or after the chart, leaves
/// the Journal's net rule nothing to strip: both outputs hold the Base caches.
#[test]
fn noise_overlapping_a_chart_source_is_net_zero_in_both_outputs() {
    use super::sheets::chart_over;
    let base = oracle_workbook("A1:C5");
    let chart = || It::F(0, chart_over("Sheet1!$C$1:$C$3"));
    let noise = [
        vec![It::N(num("A1", 9.0)), It::N(num("A1", 1.0))],
        vec![It::N(num("C1", 9.0)), It::N(formula("C1", "A1*2"))],
    ];
    for block in noise {
        for before in [true, false] {
            let n = || block.iter().map(|it| match it { It::N(op) => It::N(op.clone()), _ => unreachable!() });
            let items: Vec<It> = if before { n().chain([chart()]).collect() } else { [chart()].into_iter().chain(n()).collect() };
            let f = drive(&base, &items, false, true, &[], None).unwrap();
            let l = drive(&base, &items, true, true, &[], None).unwrap();
            assert_eq!(f.f_results, l.f_results);
            assert_eq!(first_diff(&project(&f.bytes), &project(&l.bytes)), None, "before={before}");
        }
    }
}

/// PR #278 m5. Owner decision 2: P equality of F (the history without noise)
/// and L (the history with it) is not required when the noise overlaps a
/// chart's source cells or their precedents and straddles the chart. The two
/// histories then differ in `xl/charts/chart1.xml` only, and the caches are
/// those of the state at the time of AddChart: F's chart sees the Base (2, 6, 7);
/// L's sees the pending noise (its dependents stripped). Both are fixed here.
/// The mutant `ChartReadsStaleCache` (the chart reads the Base caches) makes L
/// equal F in the first two rows and fails this test.
fn chart_points_of(base: &[u8], noise_before: &OpInput, noise_after: &OpInput, with_noise: bool, mutant: Option<SheetMutant>) -> (Vec<(usize, String)>, Vec<u8>) {
    let mut j = Journal::open(base.to_vec()).unwrap();
    *j.ts_sheet_mutant_mut() = mutant;
    if with_noise {
        j.append(Api::Native, noise_before.clone()).unwrap();
    }
    j.append(Api::Native, super::sheets::chart_over("Sheet1!$C$1:$C$3")).unwrap();
    if with_noise {
        j.append(Api::Native, noise_after.clone()).unwrap();
    }
    let bytes = j.save().unwrap();
    let parts = super::sheets::chart_parts(&bytes);
    let (_, mut refs) = super::sheets::chart_cache_parts(&parts["xl/charts/chart1.xml"]);
    (refs.remove(0).1, bytes)
}

fn chart_f_and_l(mutant: Option<SheetMutant>) {
    let base = oracle_workbook("A1:C5");
    let p = |v: &[(usize, &str)]| v.iter().map(|(i, s)| (*i, (*s).to_owned())).collect::<Vec<_>>();
    // (noise before, noise after, F's points, L's points)
    let rows = [
        (num("A1", 9.0), num("A1", 1.0), p(&[(0, "2"), (1, "6"), (2, "7")]), p(&[(2, "7")])),
        (num("A3", 9.0), num("A3", 3.0), p(&[(0, "2"), (1, "6"), (2, "7")]), p(&[(0, "2"), (2, "7")])),
        (num("C1", 9.0), formula("C1", "A1*2"), p(&[(0, "2"), (1, "6"), (2, "7")]), p(&[(0, "9"), (1, "6"), (2, "7")])),
    ];
    for (before, after, f_want, l_want) in rows {
        let (f, fb) = chart_points_of(&base, &before, &after, false, mutant);
        let (l, lb) = chart_points_of(&base, &before, &after, true, mutant);
        assert_eq!(f, f_want, "F after {before:?}");
        assert_eq!(l, l_want, "L after {before:?}");
        // the one part in which the histories differ
        let keys = crate::lib_journal::project::diff_keys(&project(&fb), &project(&lb));
        assert_eq!(keys, vec!["xl/charts/chart1.xml".to_owned()], "{before:?}");
    }
}

#[test]
fn noise_straddling_a_chart_makes_f_and_l_differ_in_the_chart_only() {
    chart_f_and_l(None);
}

#[test]
fn mutant_a_stale_chart_read_is_caught_by_the_straddling_case() {
    let r = std::panic::catch_unwind(|| chart_f_and_l(Some(SheetMutant::ChartReadsStaleCache)));
    assert!(r.is_err(), "the stale-cache mutant survives the F/L case");
}

/// Independent point and dependency model for the two chart ranges of this
/// profile. The formulas and Base values are from oracle_workbook("A1:C5").
/// The chart-specific checks in this profile do not run Oracle 4.
struct ChartPoint {
    cell: &'static str,
    base: u16,
    precedents: &'static [&'static str],
}

const CHART_POINTS: [ChartPoint; 3] = [
    ChartPoint { cell: "C1", base: 2, precedents: &["A1"] },
    ChartPoint { cell: "C2", base: 6, precedents: &["A1", "A2", "A3"] },
    ChartPoint { cell: "C3", base: 7, precedents: &[] },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChartNoisePlacement {
    Before,
    Across,
    After,
}

fn check_generated_chart_history(
    start: usize,
    noise_cell: &'static str,
    restore: OpInput,
    value: u16,
    placement: ChartNoisePlacement,
    mutant: Option<SheetMutant>,
) -> Result<(), String> {
    use super::sheets::{chart_cache_parts, chart_over, chart_parts};

    let sources = &CHART_POINTS[start..start + 2];
    let range = format!("Sheet1!$C${}:$C${}", start + 1, start + 2);
    let chart = It::F(0, chart_over(&range));
    let write = It::N(num(noise_cell, f64::from(value)));
    let restore = It::N(restore);
    let items = match placement {
        ChartNoisePlacement::Before => [write, restore, chart],
        ChartNoisePlacement::Across => [write, chart, restore],
        ChartNoisePlacement::After => [chart, write, restore],
    };
    let base = oracle_workbook("A1:C5");
    let f = drive(&base, &items, false, true, &[], None)?;
    let mut j = Journal::open(base).map_err(|e| format!("open L: {e:?}"))?;
    *j.ts_sheet_mutant_mut() = mutant;
    let l = drive_journal(j, &items, true, true, &[])?;
    assert_eq!(f.f_results, [None], "AddChart in F");
    assert_eq!(l.f_results, f.f_results, "AddChart in L");
    assert_eq!(l.noise_ops, 2);

    let overlap = sources.iter().any(|point| {
        point.cell == noise_cell || point.precedents.contains(&noise_cell)
    });
    let differs_at_chart = placement == ChartNoisePlacement::Across && overlap;
    const CHART: &str = "xl/charts/chart1.xml";
    let differences = crate::lib_journal::project::diff_keys(&project(&f.bytes), &project(&l.bytes));
    let expected: &[&str] = if differs_at_chart { &[CHART] } else { &[] };
    if differences != expected {
        return Err(format!("expected P differences {expected:?}, got {differences:?}"));
    }
    if placement != ChartNoisePlacement::Across && f.bytes != l.bytes {
        return Err(format!("same-side noise changed bytes:\n{}", byte_diff(&f.bytes, &l.bytes)));
    }

    let f_charts = chart_parts(&f.bytes);
    let l_charts = chart_parts(&l.bytes);
    assert_eq!(f_charts.len(), 1);
    assert_eq!(l_charts.len(), 1);
    let (f_skeleton, f_caches) = chart_cache_parts(&f_charts[CHART]);
    let (l_skeleton, l_caches) = chart_cache_parts(&l_charts[CHART]);
    assert_eq!(l_skeleton, f_skeleton, "chart XML outside cache points");
    let base_points: Vec<_> = sources.iter().enumerate()
        .map(|(i, point)| (i, point.base.to_string()))
        .collect();
    assert_eq!(f_caches, [(range.clone(), base_points)]);
    let noisy_points: Vec<_> = sources.iter().enumerate().filter_map(|(i, point)| {
        if differs_at_chart && point.precedents.contains(&noise_cell) {
            return None;
        }
        let value = if differs_at_chart && point.cell == noise_cell { value } else { point.base };
        Some((i, value.to_string()))
    }).collect();
    assert_eq!(l_caches, [(range, noisy_points)]);
    Ok(())
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(4))]

    #[test]
    fn generated_chart_histories_classify_source_and_precedent_overlap(value in 10u16..1024) {
        for start in 0..2 {
            for (cell_name, restore) in [
                ("A1", num("A1", 1.0)),
                ("A3", num("A3", 3.0)),
                ("A4", cell(0, "A4", CellCall::Bool(true))),
                ("C1", formula("C1", "A1*2")),
                ("C3", num("C3", 7.0)),
            ] {
                for placement in [
                    ChartNoisePlacement::Before,
                    ChartNoisePlacement::Across,
                    ChartNoisePlacement::After,
                ] {
                    check_generated_chart_history(start, cell_name, restore.clone(), value, placement, None)
                        .unwrap_or_else(|e| panic!("{cell_name}, range {start}, {placement:?}, value {value}: {e}"));
                }
            }
        }
    }
}

#[test]
fn generated_chart_histories_reject_stale_precedent_caches() {
    for start in 0..2 {
        for (cell_name, restore) in [("A1", num("A1", 1.0)), ("A3", num("A3", 3.0))] {
            let error = check_generated_chart_history(
                start, cell_name, restore, 10, ChartNoisePlacement::Across,
                Some(SheetMutant::ChartReadsStaleCache),
            ).unwrap_err();
            assert_eq!(error, "expected P differences [\"xl/charts/chart1.xml\"], got []");
        }
    }
}

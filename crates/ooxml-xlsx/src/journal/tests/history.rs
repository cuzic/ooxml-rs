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
use crate::journal::commit::SaveMutant;

// ---- fixtures ----

#[derive(Clone, Copy, Debug)]
enum Fx {
    Oracle(&'static str),
    Group,
    /// `Sheet2` depends on `Sheet1!A1` and has its rows out of order: writes
    /// to `Sheet1!A1` are refused.
    OutOfOrder,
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
        }
    }

    /// Cells that hold plain Base content and that R2 can restore.
    fn table(self) -> Vec<NCell> {
        use CellCall::{Bool, Number, StringInline};
        match self {
            Fx::Oracle(_) => vec![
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
            Fx::Group => &["F4", "E5", "B2", "A8"],
            Fx::OutOfOrder => &[],
        };
        lacking.iter().map(|a1| NCell { sheet: 0, a1, put: None, missing: true }).collect()
    }

    /// Shared and array members and masters (variant 4), with the call that
    /// writes back the text each holds.
    fn excluded(self) -> Vec<NCell> {
        match self {
            Fx::Oracle(_) | Fx::OutOfOrder => Vec::new(),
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
    /// Variant 2's write of a different value before an F op (not strict).
    Pre(OpInput),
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
    let idx = CellCall::StyleIndex(base_s.unwrap_or(0));
    if c.missing {
        // a value then back to empty, or a patch then index 0
        let ops = if kind.is_multiple_of(2) {
            vec![change_value(a), CellCall::ClearValue]
        } else {
            vec![patch(a, a / 6), idx]
        };
        return ops.into_iter().map(|call| cell(c.sheet, c.a1, call)).collect();
    }
    let ops = match (kind % 4, &c.put) {
        (0, Some(put)) => {
            let change = change_value(a);
            vec![change, put.clone()]
        }
        (2, Some(put)) => vec![put.clone()],
        (3, _) => vec![idx],
        _ => vec![patch(a, a / 6), idx],
    };
    ops.into_iter().map(|call| cell(c.sheet, c.a1, call)).collect()
}

/// One F op: the cells it touches, its items, and a round trip after it.
type FPlan = (Vec<&'static str>, Vec<It>, Option<(usize, String, u8)>);

fn plan(case: &Case, scan: &BaseScan) -> Plan {
    let base = case.fx.bytes();
    let targets = case.fx.targets(case.variant);
    let n = case.f.len();
    // F's ops, and the cells each touches
    let mut f_ops: Vec<FPlan> = Vec::new();
    for (i, op) in case.f.iter().enumerate() {
        match op {
            FOp::Single { pos, call, rt } => {
                let a1 = targets[*pos as usize % targets.len()];
                let c = call_of(call);
                let mut items = Vec::new();
                // variant 2: a different value before every full content op (not on
                // cells F's op is refused on: the write before would be too, or not)
                if case.variant == 2 && !case.fx.refuses(a1) && is_full_content(call) {
                    items.push(It::Pre(c1(a1, different(&c))));
                }
                items.push(It::F(i, c1(a1, c)));
                let mut rt_item = None;
                if case.variant == 3
                    && is_content(call)
                    && let Some(k) = rt
                {
                    rt_item = Some((0, a1.to_owned(), *k));
                }
                f_ops.push((vec![a1], items, rt_item));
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
                if case.variant == 2 && !at_.iter().any(|a| case.fx.refuses(a)) {
                    for (a1, w) in &list {
                        if matches!(w, WriteValue::Number(_) | WriteValue::String(_) | WriteValue::Formula(_)) {
                            items.push(It::Pre(c1(a1, s("pre"))));
                        }
                    }
                }
                items.push(It::F(i, write_cells(&list)));
                f_ops.push((at_, items, None));
            }
        }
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
        (sheet == 0).then(|| f_ops.iter().position(|(t, ..)| t.contains(&a1))).flatten()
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
            (2, Some(i)) => i,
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

type Refusal = Option<Discriminant<Error>>;

struct Out {
    bytes: Vec<u8>,
    /// The changed set (`differs`) by (sheet, A1), before the save.
    changed: Vec<(usize, String)>,
    /// F's ops' results, by F index.
    f_results: Vec<Refusal>,
    noise_ops: u32,
    round_trips: u32,
}

fn drive(base: &[u8], items: &[It], with_noise: bool, strict: bool, m: Option<SaveMutant>) -> Result<Out, String> {
    let mut j = Journal::open(base.to_vec()).map_err(|e| format!("open: {e:?}"))?;
    j.mutant = m;
    let (mut f_results, mut noise_ops, mut round_trips) = (Vec::new(), 0, 0);
    for it in items {
        match it {
            It::F(i, op) => {
                let r = match j.append(Api::Native, op.clone()) {
                    Ok(_) => None,
                    Err(JournalError::Op(e)) => Some(discriminant(&e)),
                    Err(e) => return Err(format!("F op {i} {op:?}: {e:?}")),
                };
                f_results.push(r);
            }
            It::Pre(op) if with_noise => {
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
}

/// Runs F and L and checks oracle 11 (and oracle 4 for variants 1-3).
fn run_plan(p: &Plan, m: Option<SaveMutant>) -> Result<Stats, String> {
    let strict = p.variant != 4;
    let fo = drive(&p.base, &p.items, false, strict, m)?;
    let lo = drive(&p.base, &p.items, true, strict, m)?;
    if fo.f_results != lo.f_results {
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
                    It::N(op) | It::Pre(op) if all => Some(op.clone()),
                    It::Rt { sheet, a1, patch } if all => Some(cell(*sheet, a1, patch.clone())),
                    _ => None,
                })
                .collect()
        };
        for (name, o, all) in [("F", &fo, false), ("L", &lo, true)] {
            let ops = ops_of(all);
            let exp = expected(&scan, &ops.iter().collect::<Vec<_>>());
            locality(&p.base, &o.bytes, &o.changed, &exp).map_err(|e| format!("oracle 4 on {name}: {e}"))?;
        }
    }
    let d = first_diff(&project(&fo.bytes), &project(&lo.bytes));
    if let Some(d) = &d {
        let d: String = d.chars().take(600).collect();
        return Err(format!("P differs at {d}"));
    }
    if strict && fo.bytes != lo.bytes {
        return Err(format!("outputs differ in bytes (P equal): {}", byte_diff(&fo.bytes, &lo.bytes)));
    }
    Ok(Stats {
        noise_ops: lo.noise_ops,
        round_trips: lo.round_trips,
        f_refused: u32::try_from(fo.f_results.iter().flatten().count()).unwrap_or(u32::MAX),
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
    ];
    (
        fx,
        prop::collection::vec(fop_s(), 0..=8),
        prop::collection::vec(noise_s(), 0..=6),
    )
        .prop_map(|((fx, variant), f, noise)| Case { fx, variant, f, noise })
}

fn cases() -> u32 {
    std::env::var("OOXML_J1_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Oracle 11 (with oracle 4), at the CI case count.
    #[test]
    fn history_independence(case in case_s()) {
        check_case(&case, None).map_err(TestCaseError::fail)?;
    }
}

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
    for fx in [Fx::Oracle("A1:C5"), Fx::Oracle("A1:A2"), Fx::Group, Fx::OutOfOrder] {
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

/// Base, the Journal's output after `D3 = 9`, its changed set and what the op expects.
type D3 = (Vec<u8>, Vec<u8>, Vec<(usize, String)>, super::allowed::Expected);

fn d3_output() -> D3 {
    let base = oracle_base();
    let mut j = Journal::open(base.clone()).unwrap();
    let op = num("D3", 9.0);
    j.append(Api::Native, op.clone()).unwrap();
    let out = j.save().unwrap();
    let exp = expected(&scan_base(&base), &[&op]);
    (base, out, vec![(0, "D3".to_owned())], exp)
}

#[test]
fn locality_accepts_the_journals_own_output() {
    let (base, out, changed, exp) = d3_output();
    locality(&base, &out, &changed, &exp).expect("D3, its row, the strips and the registries");
}

#[test]
fn locality_rejects_hand_edited_outputs() {
    let (base, out, changed, exp) = d3_output();
    let s1 = "xl/worksheets/sheet1.xml";
    let s2 = "xl/worksheets/sheet2.xml";
    let cases: [(&str, Vec<u8>); 6] = [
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
    ];
    for (name, bad) in &cases {
        assert!(locality(&base, bad, &changed, &exp).is_err(), "{name} passed oracle 4");
    }
    // a stray changed cell: the changed set must lie in what the ops name
    let stray = vec![(0, "D3".to_owned()), (0, "A5".to_owned())];
    assert!(locality(&base, &out, &stray, &exp).is_err(), "a changed set wider than the ops");
    // a cache strip passes with a write, and not without one
    let stripped = edit_part(&out, s1, "<f>1+1</f><v>2</v>", "<f>1+1</f>");
    let stripped = edit_part(&stripped, s1, r#"<c r="A5">"#, r#"<c r="A5" t="n">"#);
    locality(&base, &stripped, &changed, &exp).expect("a strip of a formula cell is allowed");
    let none = super::allowed::Expected { named: exp.named.clone(), writes_content: false };
    assert!(locality(&base, &stripped, &changed, &none).is_err(), "strips need a write");
}

#[test]
fn the_generator_exercises_noise_round_trips_and_every_variant() {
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
        by_variant[case.variant as usize] += 1;
    }
    println!("{st:?} {by_variant:?}");
    assert!(st.noise_ops > 500, "{st:?}");
    assert!(st.round_trips > 10, "{st:?}");
    assert!(st.f_refused > 0, "{st:?}");
    assert!(by_variant[1..].iter().all(|n| *n > 10), "{by_variant:?}");
}

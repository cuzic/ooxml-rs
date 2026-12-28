//! Decision tables for oracle 1 (issue #739). One row is a fixed case (a fixture, a save mode,
//! ops) and what the last op must do; `run_all` runs them. The shared part is [`Row`],
//! [`observe`] and [`run`]: later tables (DT-2, DT-3, ...) build `Row`s and call `run`. DT-2
//! (barrier ops) needs nothing more; DT-3 (structural and sheet ops) puts `GenOp::Structural` /
//! `GenOp::SheetOp` in `ops`, which [`step_gen`] already runs.
//!
//! Rows are built by `fn`, not `const`, because `GenOp::Write` owns a `Vec`; the expectation
//! matrices and the axes are `const`.

use super::*;

/// What the Journal did with the row's last op.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Want {
    /// Logged and applied.
    Accepted,
    /// Logged, but R1 skipped the apply (`applied == false`).
    Skipped,
    /// Accepted by both sides and nothing logged.
    NoOp,
    /// Refused by both sides with this `Error` variant (the `Debug` name up to its first `(`/` `).
    Refused(&'static str),
}

/// Which restore R2 did for the last op (`Journal::stats` delta).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum R2 {
    Nothing,
    /// A full restore of this kind (`value`, `formula`, `shared`, `inline`).
    Full(&'static str),
    /// A content-only restore.
    Content,
}

pub(super) struct Row {
    pub(super) name: String,
    pub(super) fx: Fx,
    /// The save runs under `force_full` (ADR-0029 §5), else the default policy.
    pub(super) forced: bool,
    pub(super) ops: Vec<GenOp>,
    pub(super) want: Want,
    pub(super) r2: R2,
}

/// One generated op on the `Pair`, whatever its kind: a keyed or barrier op goes through
/// `Resolver::resolve`, a structural op and a sheet op through the `Pair`'s own entry points
/// (`drive` does the same). This is the extension point DT-3 uses: its rows may hold
/// `GenOp::Structural` and `GenOp::SheetOp` as well. A sheet op with nothing to do (`input` is
/// `None`) counts as accepted and logs nothing.
pub(super) fn step_gen(p: &mut Pair, r: &mut Resolver, op: &GenOp) -> Result<(), Error> {
    match op {
        GenOp::Structural(s) => p.step_structural(s.op()),
        GenOp::SheetOp(g) => g.input(&p.j).map_or(Ok(()), |input| p.step(input)),
        _ => p.step(r.resolve(op)),
    }
}

/// Runs the row's ops on a `Pair` (which asserts oracle 1's per-op checks, among them equal
/// refusals and `Err => Journal untouched`) and reports what the last op did.
pub(super) fn observe(row: &Row) -> (Pair, Want, R2) {
    let mut r = Resolver::new(row.fx);
    let mut p = Pair::new(&row.fx.bytes());
    let (last, head) = row.ops.split_last().expect("a row has ops");
    for op in head {
        // a setup op is part of the row's premise: it must be accepted
        step_gen(&mut p, &mut r, op).unwrap_or_else(|e| panic!("row {}: setup op {op:?} refused: {e:?}", row.name));
    }
    let (log, full, content) = (p.j.log().len(), p.j.stats().full.clone(), p.j.stats().content);
    let result = step_gen(&mut p, &mut r, last);
    let want = match result {
        Err(e) => {
            let d = format!("{e:?}");
            let end = d.find(|c: char| !c.is_alphanumeric()).unwrap_or(d.len());
            Want::Refused(Box::leak(d[..end].to_owned().into_boxed_str()))
        }
        Ok(()) if p.j.log().len() == log => Want::NoOp,
        Ok(()) if p.j.log().last().is_some_and(|o| o.applied) => Want::Accepted,
        Ok(()) => Want::Skipped,
    };
    let kind = p.j.stats().full.iter().find(|(k, n)| **n > full.get(*k).copied().unwrap_or(0)).map(|(k, _)| *k);
    let r2 = match kind {
        Some(k) => R2::Full(k),
        None if p.j.stats().content > content => R2::Content,
        None => R2::Nothing,
    };
    (p, want, r2)
}

/// Asserts the row's outcome, then oracle 1's save side: `finish_live` (P equal, predicates,
/// the live save equals a replay's, the rebased shadow is a fresh open).
pub(super) fn run(row: &Row) {
    let _g = row.forced.then(super::super::rebase::force_full);
    let (mut p, want, r2) = observe(row);
    assert_eq!((want, r2), (row.want, row.r2), "row {}: outcome", row.name);
    p.finish_live();
}

pub(super) fn run_all(rows: &[Row]) {
    for row in rows {
        run(row);
    }
}

// ---- DT-1 keyed_op_outcomes -------------------------------------------------------------

const STATES: [&str; 5] = ["base", "empty", "shared", "array", "again"];

const LITS: [(&str, Lit); 12] = [
    ("number", Lit::Number(7.0)),
    ("str", Lit::Str("abc")),
    ("inline", Lit::Inline("x")),
    ("rich", Lit::Rich(false)),
    ("bool", Lit::Bool(true)),
    ("error", Lit::Error("#N/A")),
    ("datetime", Lit::DateTime),
    ("formula", Lit::Formula("A1*2")),
    ("own_formula", Lit::OwnFormula),
    ("remove_formula", Lit::RemoveFormula),
    ("clear_value", Lit::ClearValue),
    ("dynamic", Lit::Dynamic("1+1")),
];

const FIXTURES: [Fx; 3] = [Fx::Oracle("A1:C5"), Fx::Group, Fx::Sensitive];


/// `EXPECT[lit][state]`: what the last write does, and the R2 restore it causes. Each cell is
/// read against ADR-0024 §7.1, not just frozen from a run: an array member refuses every write
/// (`ArrayResultCell`, ADR-0003); a second identical write to an existing, non-group cell is an R1
/// skip (§7.1 R1 (a)-(c)); a second spill onto its own anchor is `ArrayAnchor`; a write to a
/// shared member is applied (R1 (b): group cells are never skipped); a write to a missing cell is
/// applied (R1 (a)). `remove_formula` on A2, which has no formula, is a conditional op left alone
/// (§7.2 step 4 counts "skipped by R1" and "left alone" separately): applied, not skipped, in the
/// base and again states. This pins an implementation choice: R1 (c) read literally would allow a
/// skip, and the output is the same either way (R1 is an optimisation, §7.1). No
/// row restores, since none writes a Base value back (the family rows below do).
const EXPECT: [[(Want, R2); 5]; 12] = [
    // number
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // str
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // inline
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // rich
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // bool
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // error
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // datetime
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // formula
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // own_formula
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // remove_formula
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Accepted, R2::Nothing)],
    // clear_value
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
    // dynamic
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Refused("ArrayAnchor"), R2::Nothing)],
];

/// The target cell of each state (`Grid(row, col)`): a Base number (`A2`), an empty cell (`J10`),
/// a member of the shared group (Group `C3`), a member of the array (Group `G3`), and `A2`
/// written twice with the same lit (the second hits R1's "same key, same value" skip).
const TARGETS: [Where; 5] = [Where::Grid(1, 0), Where::Grid(9, 9), Where::Grid(2, 2), Where::Grid(2, 6), Where::Grid(1, 0)];

fn dt1_lit_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for (l, (lname, lit)) in LITS.iter().enumerate() {
        for (s, sname) in STATES.iter().enumerate() {
            // states 0, 1 and 4 take offsets 0, 1 and 2, so every lit meets all three fixtures
            let fx = if s == 2 || s == 3 { Fx::Group } else { FIXTURES[(l + [0, 1, 0, 0, 2][s]) % 3] };
            let write = || GenOp::Content(TARGETS[s].clone(), Value::Lit(lit.clone()));
            let ops = if s == 4 { vec![write(), write()] } else { vec![write()] };
            let (want, r2) = EXPECT[l][s];
            rows.push(Row { name: format!("dt1/{lname}/{sname}"), fx, forced: (l / 3 + s) % 2 == 1, ops, want, r2 });
        }
    }
    rows
}

fn w(r: u32, c: u32) -> Where {
    Where::Grid(r, c)
}

fn num(wh: Where, n: f64) -> GenOp {
    GenOp::Content(wh, Value::Lit(Lit::Number(n)))
}

fn rc(row: bool, shape: u8, prop: u8, val: u8) -> GenOp {
    GenOp::RowCol(Rc { sheet2: false, row, first: 1, len: 2, shape, prop, val })
}

/// Part B: the other op families, one group each, with the states that can change their
/// outcome. `FAMILIES` holds (name, fixture, ops, want, r2).
fn dt1_family_rows() -> Vec<Row> {
    let o = Fx::Oracle("A1:C5");
    let g = Fx::Group;
    let styles = [
        ("font", StyleK::Font(true)),
        ("fill", StyleK::Fill(true)),
        ("border", StyleK::Border),
        ("numfmt", StyleK::NumFmt(true)),
        ("format", StyleK::Format),
        ("index", StyleK::Index(1)),
        ("index99", StyleK::Index(99)),
        ("named", StyleK::Named(false)),
    ];
    let mut spec: Vec<(String, Fx, Vec<GenOp>)> = Vec::new();
    for (n, k) in &styles {
        spec.push((format!("style/{n}/base"), o, vec![GenOp::Style(w(1, 0), k.clone())]));
        spec.push((format!("style/{n}/shared"), g, vec![GenOp::Style(w(2, 2), k.clone())]));
    }
    // m3: the style-sensitive fixture (`E1 = CELL("format", A1)`) meets every style kind (R3 (c))
    for (n, k) in &styles {
        spec.push((format!("style/{n}/sensitive"), Fx::Sensitive, vec![GenOp::Style(w(0, 0), k.clone())]));
    }
    spec.push(("write/plain".into(), o, vec![GenOp::Write(vec![(w(1, 0), WVal::Number(1.0)), (w(9, 9), WVal::Str("x"))], false)]));
    spec.push(("write/duplicate".into(), o, vec![GenOp::Write(vec![(w(1, 0), WVal::Number(1.0))], true)]));
    spec.push(("groups/member".into(), g, vec![GenOp::Groups(vec![(w(2, 2), WVal::Number(1.0))])]));
    spec.push(("groups/array".into(), g, vec![GenOp::Groups(vec![(w(2, 6), WVal::Number(1.0))])]));
    for kind in 0..4u8 {
        spec.push((format!("block/{kind}/write"), g, vec![GenOp::Block { kind, write: true }]));
    }
    spec.push(("block/0/clear".into(), g, vec![GenOp::Block { kind: 0, write: false }]));
    for k in 0..4u8 {
        spec.push((format!("twohalf/{k}"), o, vec![GenOp::TwoHalf(w(1, 0), k)]));
    }
    for k in 0..5u8 {
        spec.push((format!("bait/{k}"), if k == 1 || k == 4 { g } else { o }, vec![GenOp::Bait(k)]));
    }
    spec.push(("shared_bait/away".into(), o, vec![GenOp::SharedBait]));
    spec.push(("shared_bait/back".into(), o, vec![GenOp::SharedBait, GenOp::SharedBait]));
    spec.push(("shared_bait/group_back".into(), g, vec![GenOp::SharedBait, GenOp::SharedBait]));
    spec.push(("shared_bait/out_of_order".into(), Fx::OutOfOrder, vec![GenOp::SharedBait]));
    spec.push(("content/out_of_order".into(), Fx::OutOfOrder, vec![num(w(0, 0), 5.0)]));
    spec.push(("revert/after_write".into(), o, vec![num(w(1, 0), 9.0), GenOp::Content(w(1, 0), Value::Revert)]));
    // M1: R2 restores in the kind the snapshot had. ADR-0024 §7.1 R2: a target back in its
    // snapshot state is restored; §4.4 compares content with its type and formula text.
    // C1 holds `=A1*2` (kind formula), D2 an inline string `il`, Oracle fixture.
    spec.push(("r2/formula".into(), o, vec![num(w(0, 2), 9.0), GenOp::Content(w(0, 2), Value::Revert)]));
    spec.push(("r2/inline".into(), o, vec![num(w(1, 3), 9.0), GenOp::Content(w(1, 3), Value::Revert)]));
    // §7.1 R2 "if only its content is back (`s` differs) ... a content restore": 9 over A2, a bold
    // font (content stays 9, `s` differs), then 2 again: content back, `s` differs. (Without the 9,
    // R1 skips the final write: content and `s` already equal, §7.1 R1 (c).)
    spec.push(("r2/content_only".into(), o, vec![num(w(1, 0), 9.0), GenOp::Style(w(1, 0), StyleK::Font(true)), GenOp::Content(w(1, 0), Value::Revert)]));
    // m1 (round 2): the same on the formula cell C1, where the content restore changes the output:
    // §7.1 R2 "the cache comes back" (A2's plain number serializes the same either way).
    spec.push(("r2/content_only_formula".into(), o, vec![num(w(0, 2), 9.0), GenOp::Style(w(0, 2), StyleK::Font(true)), GenOp::Content(w(0, 2), Value::Revert)]));
    // m1: §7.1 R1: a call with several ops is skipped only as a whole; a missing cell is never a
    // no-op (round 5 M1), even for `set_style_index(0)` under a column style (Oracle col B, style 1).
    spec.push(("r1/write_all_noop".into(), o, vec![GenOp::Write(vec![(w(1, 0), WVal::Number(2.0))], false)]));
    spec.push(("r1/write_partly_noop".into(), o, vec![GenOp::Write(vec![(w(1, 0), WVal::Number(2.0)), (w(9, 9), WVal::Number(5.0))], false)]));
    spec.push(("r1/missing_cell_style0".into(), o, vec![GenOp::Style(w(8, 1), StyleK::Index(0))]));
    // m2: `remove_formula` on a formula cell (C1) applies; a second one finds no formula, a
    // "conditional op left alone" (§7.2 step 4 counts it apart from an R1 skip): the Journal logs
    // it applied and does nothing. This pins an implementation choice: a skip would satisfy §7.1
    // too (R1 is an optimisation, invisible in the output).
    spec.push(("remove_formula/formula_cell".into(), o, vec![GenOp::Content(w(0, 2), Value::Lit(Lit::RemoveFormula))]));
    spec.push(("remove_formula/formula_cell_again".into(), o, vec![GenOp::Content(w(0, 2), Value::Lit(Lit::RemoveFormula)), GenOp::Content(w(0, 2), Value::Lit(Lit::RemoveFormula))]));
    spec.push(("revert/untouched".into(), o, vec![GenOp::Content(w(1, 0), Value::Revert)]));
    spec.push(("repeat/after_write".into(), o, vec![num(w(1, 0), 9.0), GenOp::Content(w(1, 0), Value::Repeat)]));
    spec.push(("rowcol/row_height".into(), o, vec![rc(true, 50, 0, 0)]));
    spec.push(("rowcol/row_height_nan".into(), o, vec![rc(true, 50, 0, 3)]));
    spec.push(("rowcol/row_hidden".into(), o, vec![rc(true, 50, 1, 0)]));
    spec.push(("rowcol/col_width".into(), o, vec![rc(false, 50, 0, 0)]));
    spec.push(("rowcol/col_full".into(), o, vec![rc(false, 0, 1, 0)]));
    spec.push(("rowcol/col_reversed".into(), o, vec![rc(false, 3, 0, 0)]));
    spec.push(("rowcol/col_outline".into(), o, vec![rc(false, 50, 2, 1)]));
    spec.push(("disp_table/add".into(), o, vec![GenOp::Barrier(BGen::DispTable { kind: 0, k: 0 })]));
    spec.push(("disp_table/style".into(), o, vec![GenOp::Barrier(BGen::DispTable { kind: 0, k: 0 }), GenOp::Barrier(BGen::DispTable { kind: 1, k: 0 })]));
    spec.push(("disp_table/remove".into(), o, vec![GenOp::Barrier(BGen::DispTable { kind: 0, k: 1 }), GenOp::Barrier(BGen::DispTable { kind: 2, k: 1 })]));
    spec.push(("disp_table/missing".into(), o, vec![GenOp::Barrier(BGen::DispTable { kind: 2, k: 0 })]));
    spec.into_iter()
        .enumerate()
        .map(|(i, (name, fx, ops))| {
            let (want, r2) = FAMILY_EXPECT.iter().find(|(n, ..)| *n == name).map_or((Want::Accepted, R2::Nothing), |(_, w, r)| (*w, *r));
            Row { name: format!("dt1/{name}"), fx, forced: i % 2 == 1, ops, want, r2 }
        })
        .collect()
}

/// Outcomes of part B that are not `Accepted` with no restore.
const FAMILY_EXPECT: &[(&str, Want, R2)] = &[
    ("r2/formula", Want::Accepted, R2::Full("formula")),
    ("r2/inline", Want::Accepted, R2::Full("inline")),
    ("r2/content_only", Want::Accepted, R2::Content),
    ("r2/content_only_formula", Want::Accepted, R2::Content),
    ("r1/write_all_noop", Want::Skipped, R2::Nothing),
    // applied whole, not skipped (§7.1 R1, round 9 m5), though A2's own write is a no-op; A2 then
    // ends in its snapshot state, so R2 restores it (§7.1 R2: for each target of the call)
    ("r1/write_partly_noop", Want::Accepted, R2::Full("value")),
    ("style/index99/sensitive", Want::Refused("StyleIndexOutOfRange"), R2::Nothing),
    ("style/named/sensitive", Want::Refused("NoSuchStyle"), R2::Nothing),
    ("style/index99/base", Want::Refused("StyleIndexOutOfRange"), R2::Nothing),
    ("style/index99/shared", Want::Refused("StyleIndexOutOfRange"), R2::Nothing),
    ("style/named/base", Want::Refused("NoSuchStyle"), R2::Nothing),
    ("style/named/shared", Want::Refused("NoSuchStyle"), R2::Nothing),
    ("write/duplicate", Want::Refused("DuplicateCellWrite"), R2::Nothing),
    ("groups/array", Want::Refused("ArrayResultCell"), R2::Nothing),
    ("block/1/write", Want::Refused("SharedFormulaMaster"), R2::Nothing),
    ("block/3/write", Want::Refused("SharedFormulaMaster"), R2::Nothing),
    ("bait/0", Want::Refused("MergedCell"), R2::Nothing),
    ("bait/1", Want::Refused("ArrayResultCell"), R2::Nothing),
    ("bait/2", Want::Refused("InvalidNumber"), R2::Nothing),
    ("bait/3", Want::Refused("MergedCell"), R2::Nothing),
    ("bait/4", Want::Refused("ArrayResultCell"), R2::Nothing),
    ("shared_bait/back", Want::Accepted, R2::Full("shared")),
    ("shared_bait/group_back", Want::Accepted, R2::Full("value")),
    ("shared_bait/out_of_order", Want::Refused("OutOfOrder"), R2::Nothing),
    ("content/out_of_order", Want::Refused("OutOfOrder"), R2::Nothing),
    ("revert/after_write", Want::Accepted, R2::Full("value")),
    ("revert/untouched", Want::Skipped, R2::Nothing),
    ("repeat/after_write", Want::Skipped, R2::Nothing),
    ("rowcol/row_height_nan", Want::Refused("InvalidSetting"), R2::Nothing),
    ("rowcol/col_reversed", Want::Refused("InvalidSetting"), R2::Nothing),
    ("disp_table/missing", Want::Refused("NoSuchTable"), R2::Nothing),
];

/// DT-1 backs oracle 1 (i) and (iii) and oracle 12: per op family and target state, both sides
/// accept or refuse alike (`Pair::step`), a refusal leaves the Journal untouched, R1 skips a write
/// that repeats the current value, R2 restores a Base value in the kind the cell had, and the
/// save is what a replay saves (`finish_live`).
///
/// Axes. Part A is the full product of the 12 `Lit` kinds and the 5 target states (60 rows): the
/// outcome of a content write depends on the pair (every kind is refused on an array member, only
/// a dynamic write is refused on a spill anchor it already wrote), so no pair may be dropped.
/// Part B has one group per other family and only the states that can change its outcome (styles:
/// Base cell and shared member; blocks: the four shapes; the rest: their own refusals). Fixture x
/// save mode are only pairwise: part A takes `FIXTURES[(lit + offset(state)) % 3]` (offsets 0, 1, 2 for base, empty, again: every lit meets all three fixtures) and
/// `forced = (lit / 3 + state) % 2 == 1` (the states that need the group fixture keep it), part B
/// alternates `forced`; every fixture meets both modes. OutOfOrder only has the rows that refuse.
#[test]
fn dt1_keyed_op_outcomes() {
    let (a, b) = (dt1_lit_rows(), dt1_family_rows());
    assert_eq!((a.len(), b.len()), (60, 53 + 8 + 9));
    run_all(&a);
    run_all(&b);
}

// ---- DT-4 apply_fault_steps -------------------------------------------------------------

/// DT-4 backs oracle 1's fault clause (ADR-0024 O1: an op that fails inside the apply, by an
/// `Err` or a panic, leaves the log, the sequence number, the keys, the open snapshots, the
/// tracked cells and every part's bytes as they were, and the recovered Journal then takes the
/// same op and saves what a replay saves). Axes: the 7 steps `drive` can inject (`ALL_STEPS`) x
/// {Err, panic}, the full product (14 rows): the two failure modes recover by different paths
/// (`Internal` is settled by the Journal itself, a panic by the next call's `settle`) and each
/// step sits at a different point of the apply, so no pair is redundant. Each step gets the
/// smallest op that reaches it (`reachable`); a row whose fault does not fire fails.
#[cfg(feature = "fault-injection")]
fn dt4_rows() -> Vec<(ApplyStep, bool, Fx, GenOp)> {
    let o = Fx::Oracle("A1:C5");
    let cases = [
        (ApplyStep::Target, o, num(w(1, 0), 7.0)),
        (ApplyStep::LaterTarget, o, GenOp::Write(vec![(w(1, 0), WVal::Number(1.0)), (w(9, 9), WVal::Number(2.0))], false)),
        (ApplyStep::Registries, o, GenOp::Style(w(1, 0), StyleK::Font(true))),
        (ApplyStep::HandOff, Fx::Group, num(w(1, 3), 7.0)),
        (ApplyStep::Index, o, GenOp::Content(w(9, 9), Value::Lit(Lit::Formula("A1*2")))),
        (ApplyStep::RangeFeature, o, rc(true, 50, 0, 0)),
        (ApplyStep::Registry, o, GenOp::Content(w(9, 9), Value::Lit(Lit::Dynamic("1+1")))),
    ];
    cases.into_iter().flat_map(|(s, fx, op)| [false, true].map(|panic| (s, panic, fx, op.clone()))).collect()
}

#[cfg(feature = "fault-injection")]
fn run_fault(step: ApplyStep, panic: bool, fx: Fx, op: &GenOp) {
    let tag = format!("dt4/{step:?}/{}", if panic { "panic" } else { "err" });
    let mut r = Resolver::new(fx);
    let mut p = Pair::new(&fx.bytes());
    let input = r.resolve(op);
    let before = state_of_journal(&p.j);
    if panic {
        p.j.shadow_mut().inject_apply_panic(step);
    } else {
        p.j.shadow_mut().inject_apply_failure(step);
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.j.append(Api::Native, input.clone())));
    p.j.shadow_mut().fault = None;
    match (&result, panic) {
        (Err(_), true) => p.j.settle().expect("recovery by replay"),
        (Ok(Err(JournalError::Internal { .. })), false) => assert!(!p.j.broken, "{tag}: the recovery failed"),
        _ => panic!("{tag}: the fault did not fire as expected: {result:?}"),
    }
    let after = state_of_journal(&p.j);
    assert_eq!(after.log, before.log, "{tag}: log");
    assert_eq!(after.next_seq, before.next_seq, "{tag}: next_seq");
    assert_eq!(after.keys, before.keys, "{tag}: keys");
    assert_eq!(after.open, before.open, "{tag}: open");
    assert_eq!(after.tracked, before.tracked, "{tag}: tracked");
    let (pa, pb) = (ooxml_core::Package::from_bytes(after.bytes).unwrap(), ooxml_core::Package::from_bytes(before.bytes).unwrap());
    // the same set of parts (a part the failed op removed, `calcChain.xml`, must be back)
    let names = |p: &ooxml_core::Package| p.part_names().map(str::to_owned).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(names(&pa), names(&pb), "{tag}: part names");
    for n in pa.part_names() {
        assert_eq!(pa.read_part(n).ok(), pb.read_part(n).ok(), "{tag}: {n} differs after recovery");
    }
    // the recovered Journal takes the op (the op is accepted on a clean Pair), and both sides agree
    p.step(input).unwrap_or_else(|e| panic!("{tag}: the recovered Journal refused the op: {e:?}"));
    p.finish_live();
}

#[cfg(feature = "fault-injection")]
#[test]
fn dt4_apply_fault_steps() {
    let rows = dt4_rows();
    assert_eq!(rows.len(), 14);
    for (step, panic, fx, op) in &rows {
        run_fault(*step, *panic, *fx, op);
    }
}

/// m1 (round 2): a content restore changes output bytes only on a formula cell, where "the cache
/// comes back" (ADR-0024 §7.1 R2); the oracles compare caches loosely (a Journal that strips less
/// than the sequential side is allowed), so no table row sees it and this test reads the bytes.
/// Row `r2/content_only_formula` over Oracle: C1 is `=A1*2` with cache 2; after 9, bold, revert
/// the shadow must hold `<f>A1*2</f><v>2</v>` in C1 again.
#[test]
fn dt1_a_content_restore_brings_the_formula_cache_back() {
    let row = dt1_family_rows().into_iter().find(|r| r.name == "dt1/r2/content_only_formula").expect("the row");
    let (p, ..) = observe(&row);
    let pkg = ooxml_core::Package::from_bytes(p.j.shadow().to_bytes().unwrap()).unwrap();
    let sheet = String::from_utf8(pkg.read_part("xl/worksheets/sheet1.xml").unwrap().to_vec()).unwrap();
    let start = sheet.find(r#"<c r="C1""#).expect("C1");
    let cell = &sheet[start..start + sheet[start..].find("</c>").expect("end of C1")];
    assert!(cell.contains("<f>A1*2</f><v>2</v>"), "the restored C1 lost its cache: {cell}");
}

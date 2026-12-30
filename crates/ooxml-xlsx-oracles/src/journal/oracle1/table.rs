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
    observe_with(row, &|_| {})
}

/// [`observe`] with `hook` run on the fresh `Pair` first: a mutant table switches a hand mutant on
/// there and expects some row to fail.
pub(super) fn observe_with(row: &Row, hook: &dyn Fn(&mut Pair)) -> (Pair, Want, R2) {
    let mut r = Resolver::new(row.fx);
    let mut p = Pair::new(&row.fx.bytes());
    hook(&mut p);
    let (last, head) = row.ops.split_last().expect("a row has ops");
    for op in head {
        // a setup op is part of the row's premise: it must be accepted
        step_gen(&mut p, &mut r, op).unwrap_or_else(|e| panic!("row {}: setup op {op:?} refused: {e:?}", row.name));
    }
    let (log, full, content) = (p.j.log().len(), p.j.stats().ts_full().clone(), p.j.stats().ts_content());
    let result = step_gen(&mut p, &mut r, last);
    let want = match result {
        Err(e) => {
            let d = format!("{e:?}");
            let end = d.find(|c: char| !c.is_alphanumeric()).unwrap_or(d.len());
            Want::Refused(Box::leak(d[..end].to_owned().into_boxed_str()))
        }
        Ok(()) if p.j.log().len() == log => Want::NoOp,
        Ok(()) if p.j.log().last().is_some_and(|o| o.ts_applied()) => Want::Accepted,
        Ok(()) => Want::Skipped,
    };
    let kind = p.j.stats().ts_full().iter().find(|(k, n)| **n > full.get(*k).copied().unwrap_or(0)).map(|(k, _)| *k);
    let r2 = match kind {
        Some(k) => R2::Full(k),
        None if p.j.stats().ts_content() > content => R2::Content,
        None => R2::Nothing,
    };
    (p, want, r2)
}

/// Asserts the row's outcome, then oracle 1's save side: `finish_live` (P equal, predicates,
/// the live save equals a replay's, the rebased shadow is a fresh open).
pub(super) fn run(row: &Row) {
    run_with(row, &|_| {});
}

pub(super) fn run_with(row: &Row, hook: &dyn Fn(&mut Pair)) {
    let _g = row.forced.then(super::super::rebase::force_full);
    let (mut p, want, r2) = observe_with(row, hook);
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

const LITS: [(&str, Lit); 13] = [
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
    ("rich_declared", Lit::RichDecl(false)), // ADR-0039 RT: last, so the other rows keep their fixtures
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
const EXPECT: [[(Want, R2); 5]; 13] = [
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
    // rich_declared
    [(Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Accepted, R2::Nothing), (Want::Refused("ArrayResultCell"), R2::Nothing), (Want::Skipped, R2::Nothing)],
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
/// Axes. Part A is the full product of the 13 `Lit` kinds and the 5 target states (65 rows): the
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
    assert_eq!((a.len(), b.len()), (65, 53 + 8 + 9));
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
    *p.j.shadow_mut().ts_fault_mut() = None;
    match (&result, panic) {
        (Err(_), true) => p.j.settle().expect("recovery by replay"),
        (Ok(Err(JournalError::Internal { .. })), false) => assert!(!p.j.ts_broken(), "{tag}: the recovery failed"),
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

// ---- DT-2 barrier_kind_outcomes ---------------------------------------------------------

fn bg(b: BGen) -> GenOp {
    GenOp::Barrier(b)
}

use Want::{Accepted as A, Refused as X};

/// `(name, fixture, ops, want)`: the last op is the one judged, the ones before it are its premise.
type Spec = (&'static str, Fx, Vec<GenOp>, Want);

/// The DT-2 rows. A refusal's variant is the sequential call's own check, which ADR-0024 §4.5 and
/// oracle 1 (i) make the Journal's too (`Pair::step` asserts the same variant on both sides):
/// `merge` refuses to hide a value (`MergeWouldHideValues`) or overlap a merge (`MergeOverlap`),
/// `merge_clearing` refuses a shared master or an array anchor among the hidden cells
/// (`SharedFormulaMaster`, `ArrayAnchor`; ADR-0003: a group is not split), `unmerge` needs a merge,
/// a range that does not parse is `InvalidReference`, a link goes on a merged range's anchor only
/// (`MergedCell`, `hyperlink.rs` "a link in a merged range goes on its anchor"), a link to a missing
/// sheet or without a scheme is `UnknownSheet` / `InvalidUrl`, a removal of what is not there is
/// `NoSuchRule` / `NoSuchNote` / `NoSuchImage` / `NoSuchTable`, a validation formula over another
/// sheet or a list item with a comma is `CrossSheetReference` / `ListItemHasComma`, a rule over a
/// `dxf` that does not exist is `InvalidSetting`, a table over data is `TableRange`, a selection
/// needs panes, a zoom needs 10..=400, the last visible sheet cannot be hidden, a tab colour list
/// with an unknown key is `Malformed`. An accepted barrier op is always `Accepted`: R1 skips keyed
/// writes only (§7.1), and a barrier op restores nothing (R2 is a keyed rule).
fn dt2_spec() -> Vec<Spec> {
    let o = Fx::Oracle("A1:C5");
    let g = Fx::Group;
    let link = |r, kind, text| bg(BGen::Link { r, kind, text });
    let val = |r, kind| bg(BGen::Validation { r, kind });
    let cf = |r, mode, dxf| bg(BGen::Cf { r, mode, dxf });
    let note = |cell, kind| bg(BGen::Note { cell, kind });
    let table = |kind, r| bg(BGen::Table { kind, r });
    let view = |k, s| bg(BGen::View(k, s));
    vec![
        // merges
        ("merge/free", o, vec![bg(BGen::Merge(1))], A),
        ("merge/hides_value", o, vec![bg(BGen::Merge(0))], X("MergeWouldHideValues")),
        ("merge/overlaps_merge", o, vec![bg(BGen::Merge(3))], X("MergeOverlap")),
        ("merge/bad_range", o, vec![bg(BGen::Merge(13))], X("InvalidReference")),
        ("merge_clearing/free", o, vec![bg(BGen::MergeClearing(0))], A),
        ("merge_clearing/overlaps_merge", o, vec![bg(BGen::MergeClearing(3))], X("MergeOverlap")),
        ("merge_clearing/array_range", g, vec![bg(BGen::MergeClearing(12))], X("ArrayAnchor")),
        ("merge_clearing/shared_group", g, vec![bg(BGen::MergeClearing(6))], X("SharedFormulaMaster")),
        ("unmerge/present", o, vec![bg(BGen::Unmerge(3))], A),
        ("unmerge/absent", o, vec![bg(BGen::Unmerge(0))], X("NoSuchMerge")),
        ("unmerge/after_merge", o, vec![bg(BGen::Merge(1)), bg(BGen::Unmerge(1))], A),
        // hyperlinks
        ("hyperlink/url", o, vec![link(7, 0, 0)], A),
        ("hyperlink/location", o, vec![link(7, 1, 0)], A),
        ("hyperlink/file_text", o, vec![link(4, 2, 1)], A),
        ("hyperlink/missing_sheet", o, vec![link(7, 3, 0)], X("UnknownSheet")),
        ("hyperlink/no_scheme", o, vec![link(7, 4, 0)], X("InvalidUrl")),
        ("hyperlink/bad_range", o, vec![link(13, 0, 0)], X("InvalidReference")),
        ("hyperlink/text_on_range", o, vec![link(2, 0, 1)], A),
        ("hyperlink/range_over_merge", o, vec![link(3, 0, 2)], X("MergedCell")),
        ("remove_hyperlink/present", o, vec![link(7, 0, 0), bg(BGen::RemoveLink(7))], A),
        ("remove_hyperlink/absent", o, vec![bg(BGen::RemoveLink(7))], X("NoSuchRule")),
        // validations
        ("validation/list", o, vec![val(7, 0)], A),
        ("validation/custom", o, vec![val(7, 1)], A),
        ("validation/lower_case_range", o, vec![val(10, 0)], A),
        ("validation/dollar_multi_range", o, vec![val(11, 0)], A),
        ("validation/other_sheet", o, vec![val(7, 2)], X("CrossSheetReference")),
        ("validation/list_with_comma", o, vec![val(7, 3)], X("ListItemHasComma")),
        ("validation/bad_range", o, vec![val(13, 0)], X("InvalidReference")),
        ("remove_validation/present", o, vec![val(7, 0), bg(BGen::RemoveValidation(7))], A),
        ("remove_validation/absent", o, vec![bg(BGen::RemoveValidation(7))], X("NoSuchRule")),
        // conditional formats, autofilter, dxf
        ("cf/no_format", o, vec![cf(7, 0, 2)], A),
        ("cf/format_missing", o, vec![cf(7, 0, 0)], X("InvalidSetting")),
        ("cf/format_after_dxf", o, vec![bg(BGen::Dxf(0)), cf(7, 1, 0)], A),
        ("autofilter/set", o, vec![bg(BGen::Filter(7))], A),
        ("remove_autofilter/absent", o, vec![bg(BGen::RemoveFilter)], A),
        ("remove_autofilter/present", o, vec![bg(BGen::Filter(7)), bg(BGen::RemoveFilter)], A),
        ("dxf/add", o, vec![bg(BGen::Dxf(0))], A),
        // part two: sparklines, notes, threads, images
        ("sparklines/own_sheet", o, vec![bg(BGen::Spark(0))], A),
        ("sparklines/other_sheet", o, vec![bg(BGen::Spark(1))], A),
        ("add_note/missing_cell", o, vec![note(2, 0)], A),
        ("add_note/existing_note", o, vec![note(2, 0), note(2, 0)], X("NoteExists")),
        ("set_note_text/present", o, vec![note(2, 0), note(2, 1)], A),
        ("set_note_text/absent", o, vec![note(2, 1)], X("NoSuchNote")),
        ("remove_note/present", o, vec![note(2, 0), note(2, 2)], A),
        ("remove_note/absent", o, vec![note(2, 2)], X("NoSuchNote")),
        ("remove_thread/absent", o, vec![bg(BGen::Thread(1))], X("NoSuchNote")),
        ("insert_image/free", o, vec![bg(BGen::Image { kind: 0, at: 0 })], A),
        ("remove_image/present", o, vec![bg(BGen::Image { kind: 0, at: 0 }), bg(BGen::Image { kind: 1, at: 0 })], A),
        ("remove_image/absent", o, vec![bg(BGen::Image { kind: 1, at: 0 })], X("NoSuchImage")),
        // tables
        ("add_table/free", o, vec![table(0, 0)], A),
        ("add_table/after_keyed_write", o, vec![num_at(1, 0, 9.0), table(0, 0)], A),
        ("add_table/overlaps_data", o, vec![table(0, 2)], X("TableRange")),
        ("remove_table/present", o, vec![table(0, 0), table(1, 0)], A),
        ("remove_table/absent", o, vec![table(1, 0)], X("NoSuchTable")),
        ("table_style/present", o, vec![table(0, 0), table(2, 0)], A),
        ("table_style/absent", o, vec![table(2, 0)], X("NoSuchTable")),
        ("table_filter_button/present", o, vec![table(0, 0), table(3, 0)], A),
        ("table_filter_button/absent", o, vec![table(3, 0)], X("NoSuchTable")),
        // breaks, views, sheet state, protection
        ("break/row", o, vec![bg(BGen::Break { kind: 0, n: 3 })], A),
        ("break/col", o, vec![bg(BGen::Break { kind: 1, n: 3 })], A),
        ("break/span", o, vec![bg(BGen::Break { kind: 2, n: 3 })], A),
        ("freeze/sheet1", o, vec![view(0, 0)], A),
        ("freeze/missing_sheet", o, vec![view(0, 2)], X("NoSuchSheet")),
        ("unfreeze/sheet2", o, vec![view(2, 1)], A),
        ("split/sheet1", o, vec![view(3, 0)], A),
        ("view_selection/no_panes", o, vec![view(4, 0)], X("InvalidSetting")),
        ("view_selection/after_split", o, vec![view(3, 0), view(4, 0)], A),
        ("zoom/in_range", o, vec![view(5, 0)], A),
        ("zoom/out_of_range", o, vec![view(5, 1)], X("InvalidSetting")),
        ("view_display/sheet1", o, vec![view(6, 0)], A),
        ("gridlines/sheet1", o, vec![view(7, 0)], A),
        ("rtl/sheet2", o, vec![view(8, 1)], A),
        ("sheet_state/hide", o, vec![bg(BGen::State { sheet2: true, s: 0 })], A),
        ("sheet_state/hide_all", o, vec![bg(BGen::State { sheet2: true, s: 0 }), bg(BGen::State { sheet2: false, s: 0 })], X("LastVisibleSheet")),
        ("protect_sheet/plain", o, vec![bg(BGen::Prot(0))], A),
        ("unprotect_sheet/present", o, vec![bg(BGen::Prot(0)), bg(BGen::Prot(1))], A),
        ("unprotect_sheet/absent", o, vec![bg(BGen::Prot(1))], A),
        ("protect_workbook/salted", o, vec![bg(BGen::Prot(2))], A),
        ("unprotect_workbook/present", o, vec![bg(BGen::Prot(2)), bg(BGen::Prot(3))], A),
        ("tab_color/set", o, vec![bg(BGen::TabColor { sheet: 0, k: 1 })], A),
        ("tab_color/missing_sheet", o, vec![bg(BGen::TabColor { sheet: 2, k: 1 })], X("NoSuchSheet")),
        ("tab_color/bad_key", o, vec![bg(BGen::TabColor { sheet: 0, k: 6 })], X("Malformed")),
    ]
}

fn dt2_rows() -> Vec<Row> {
    dt2_spec()
        .into_iter()
        .enumerate()
        .map(|(i, (name, fx, ops, want))| Row { name: format!("dt2/{name}"), fx, forced: i % 2 == 1, ops, want, r2: R2::Nothing })
        .collect()
}


// ---- DT-3 structural_and_sheet_ops ------------------------------------------------------

use Want::NoOp as N;

fn st(sheet2: bool, row: bool, insert: bool, at: u32, count: u32) -> GenOp {
    GenOp::Structural(SGen { sheet: usize::from(sheet2), row, insert, at, count })
}

fn sh(kind: u8, which: u8, name: u8) -> GenOp {
    GenOp::SheetOp(SheetG { kind, which, name })
}

fn nm(kind: u8, which: u8, scope: u8) -> GenOp {
    GenOp::Names(NameG { kind, which, scope })
}

fn tb(kind: u8, which: u8, new: u8) -> GenOp {
    GenOp::Table(TableG { kind, which, new })
}

fn num_at(r: u32, c: u32, n: f64) -> GenOp {
    GenOp::Content(w(r, c), Value::Lit(Lit::Number(n)))
}

fn tc(sheet: u8, k: u8) -> GenOp {
    bg(BGen::TabColor { sheet, k })
}

/// The DT-3 rows. A refusal is the sequential call's (ADR-0031 §2.1: no new refusal; ADR-0024
/// §4.5): a delete through part of an array is `ArrayFormulaSplit` (ADR-0018), a row or column
/// past the sheet's limit or a zero count is `InvalidStructuralBand`, an insert at a table
/// is `StructureBlocked` (a table part would move), a dependent on a sheet with rows out of order
/// is `OutOfOrder` (the strip is refused, as for a keyed write), a sheet name taken is
/// `DuplicateSheetName`, a copy of a chart sheet is `NotAWorksheet`, a name scope past the last
/// sheet is `InvalidArgument`, a table name that is invalid, or a column name that is taken, is
/// `InvalidTableName` / `DuplicateColumnName`; an empty or missing column is the table layer's
/// `TableRange`. A call the sequential API takes as a no-op leaves no trace (§2.5, ADR-0024 §9.2):
/// deleting a sheet the session did not make is not drawn at all (`SheetG::input` is `None`), a
/// rename to the same name, the same name edit twice, the same print references or tab colour,
/// the same table or column name. A tab colour that drops a key the colour holds is logged (§4).
fn dt3_spec() -> Vec<Spec> {
    let o = Fx::Oracle("A1:C5");
    let g = Fx::Group;
    let p = Fx::Position;
    let t = Fx::Thread;
    let add = || sh(0, 0, 0);
    let rows = |insert, at, count| st(false, true, insert, at, count);
    let cols = |insert, at, count| st(false, false, insert, at, count);
    let mut v: Vec<Spec> = vec![
        // row and column ops
        ("rows/insert_top", o, vec![rows(true, 0, 1)], A),
        ("rows/insert_past_data", o, vec![rows(true, 9, 2)], A),
        ("rows/insert_shifts_merge", o, vec![rows(true, 3, 1)], A),
        ("rows/delete_formula_row", o, vec![rows(false, 4, 1)], A),
        ("rows/delete_past_data", o, vec![rows(false, 100, 1)], A),
        ("rows/delete_cuts_array", g, vec![rows(false, 1, 1)], X("ArrayFormulaSplit")),
        ("rows/delete_whole_array", g, vec![rows(false, 1, 2)], A),
        ("cols/delete_in_shared_group", g, vec![cols(false, 3, 1)], A),
        ("rows/insert_past_limit", o, vec![rows(true, 1_048_575, 2)], X("InvalidStructuralBand")),
        ("rows/zero_count", o, vec![rows(true, 0, 0)], X("InvalidStructuralBand")),
        ("rows/insert_after_keyed_write", o, vec![GenOp::Content(w(1, 0), Value::Lit(Lit::Number(9.0))), rows(true, 0, 1)], A),
        ("rows/insert_twice", o, vec![rows(true, 0, 2), rows(true, 6, 2)], A),
        ("rows/far_cell_written_back_across_insert", o, vec![num_at(19, 5, 6.0), rows(true, 100, 1), num_at(19, 5, 7.0), num_at(19, 5, 6.0)], A),
        ("rows/formula_written_before_insert", o, vec![GenOp::Content(w(0, 4), Value::Lit(Lit::Formula("B5*2"))), rows(true, 3, 1)], A),
        ("rows/other_sheet_written_back_across_insert", p, vec![GenOp::Content(Where::Sheet2(0, 0), Value::Lit(Lit::Number(9.0))), rows(true, 1, 1), GenOp::Content(Where::Sheet2(0, 0), Value::Revert)], A),
        ("rows/style_seed_across_insert", Fx::Sensitive, vec![GenOp::Style(w(0, 0), StyleK::Font(true)), rows(true, 50, 1)], A),
        ("rows/insert_then_delete_it", o, vec![rows(true, 0, 1), rows(false, 0, 1)], A),
        ("rows/position_dependent", p, vec![rows(true, 2, 1)], A),
        ("rows/sheet2", p, vec![st(true, true, false, 0, 1)], A),
        ("rows/insert_sheet2", p, vec![st(true, true, true, 0, 1)], A),
        ("cols/delete_sheet2", p, vec![st(true, false, false, 0, 1)], A),
        ("cols/insert_sheet2", p, vec![st(true, false, true, 0, 1)], A),
        ("rows/out_of_order_dependent", Fx::OutOfOrder, vec![rows(true, 0, 1)], X("OutOfOrder")),
        ("cols/insert_start", o, vec![cols(true, 0, 1)], A),
        ("cols/delete_through_merge", o, vec![cols(false, 1, 1)], A),
        ("cols/delete_array_column", g, vec![cols(false, 6, 1)], A),
        ("cols/insert_past_limit", o, vec![cols(true, 16_383, 2)], X("InvalidStructuralBand")),
        // sheet ops
        ("sheet/add", o, vec![add()], A),
        ("sheet/add_taken_name", o, vec![sh(0, 0, 3)], X("DuplicateSheetName")),
        ("sheet/add_twice", o, vec![add(), add()], X("DuplicateSheetName")),
        ("sheet/add_chart", o, vec![sh(3, 0, 0)], A),
        ("sheet/add_chart_over_formulas", o, vec![sh(3, 1, 0)], A),
        ("sheet/add_chart_over_array", g, vec![sh(3, 2, 0)], A),
        // pins the generator, not the Journal: `SheetG::input` draws nothing for a Base sheet (m: n1)
        ("sheet/delete_base_sheet", o, vec![sh(4, 0, 0)], N),
        ("sheet/delete_added_lenient", o, vec![add(), sh(4, 0, 0)], A),
        ("sheet/delete_added_strict", o, vec![add(), sh(4, 1, 0)], A),
        ("sheet/delete_added_allow_empty", o, vec![add(), sh(4, 2, 0)], A),
        ("sheet/rename", o, vec![sh(6, 0, 1)], A),
        ("sheet/rename_taken_name", o, vec![sh(6, 0, 3)], X("DuplicateSheetName")),
        ("sheet/rename_same_name", o, vec![sh(6, 1, 3)], N),
        ("sheet/copy", o, vec![sh(8, 0, 0)], A),
        ("sheet/copy_taken_name", o, vec![sh(8, 0, 15)], X("DuplicateSheetName")),
        ("sheet/copy_of_added_sheet", o, vec![add(), sh(8, 2, 0)], A),
        ("sheet/copy_draws_guids", t, vec![sh(8, 0, 0)], A),
        ("sheet/copy_after_keyed_write", o, vec![GenOp::Content(w(1, 0), Value::Lit(Lit::Number(9.0))), sh(8, 0, 0)], A),
        ("sheet/copy_after_row_insert", o, vec![rows(true, 0, 1), sh(8, 0, 0)], A),
        ("sheet/add_delete_add", o, vec![add(), sh(4, 0, 0), sh(0, 0, 4)], A),
        ("sheet/copy_of_group_after_write", g, vec![GenOp::Content(w(1, 0), Value::Lit(Lit::Number(9.0))), sh(8, 0, 0)], A),
        ("sheet/copy_then_write", o, vec![sh(8, 0, 0), GenOp::Content(w(1, 0), Value::Lit(Lit::Number(9.0)))], A),
        ("sheet/copy_written_back_across_copy", p, vec![num_at(3, 2, 9.0), sh(8, 0, 2), GenOp::Content(w(3, 2), Value::Revert)], A),
        ("sheet/copy_after_writes_outside_dimension", o, vec![num_at(6, 5, 4.0), GenOp::Content(w(2, 0), Value::Lit(Lit::Str("x"))), sh(8, 0, 2)], A),
        ("sheet/copy_after_name_redefine", p, vec![nm(0, 0, 0), sh(8, 0, 2)], A),
        ("sheet/copy_then_row_insert", p, vec![sh(8, 0, 2), rows(true, 1, 1)], A),
        ("sheet/copy_of_chart_sheet", o, vec![sh(3, 0, 0), sh(8, 2, 0)], X("NotAWorksheet")),
        // defined names and print references
        ("names/redefine", p, vec![nm(0, 0, 0)], A),
        ("names/new", p, vec![nm(0, 1, 0)], A),
        ("names/invalid", p, vec![nm(0, 4, 0)], X("InvalidName")),
        ("names/same_twice", p, vec![nm(0, 1, 0), nm(0, 1, 0)], N),
        ("names/remove_existing", p, vec![nm(0, 20, 0)], A),
        ("names/remove_missing", p, vec![nm(0, 21, 0)], N),
        ("names/sheet_scope", p, vec![nm(0, 1, 2)], A),
        ("names/scope_out_of_range", p, vec![nm(0, 1, 7)], X("InvalidArgument")),
        ("names/constant", p, vec![nm(0, 15, 0)], A),
        ("names/batch", p, vec![nm(3, 1, 0)], A),
        ("names/print_area", o, vec![nm(4, 1, 0)], A),
        ("names/print_titles", o, vec![nm(5, 3, 0)], A),
        ("names/print_area_clear_none", o, vec![nm(4, 0, 0)], N),
        ("names/write_back_across_redefine", p, vec![GenOp::Content(w(3, 2), Value::Lit(Lit::Number(9.0))), nm(0, 0, 0), GenOp::Content(w(3, 2), Value::Revert)], A),
        ("names/after_row_delete", p, vec![rows(false, 1, 1), nm(0, 0, 0)], A),
        // tables
        ("table/rename", o, vec![tb(1, 0, 0)], A),
        ("table/rename_case", o, vec![tb(1, 0, 2)], A),
        ("table/rename_same", o, vec![tb(1, 0, 3)], N),
        ("table/rename_to_defined_name", p, vec![tb(1, 0, 5)], X("NameInUse")),
        ("table/rename_invalid", o, vec![tb(1, 0, 6)], X("InvalidTableName")),
        ("table/rename_missing", o, vec![tb(1, 6, 0)], X("NoSuchTable")),
        ("table/column_rename", o, vec![tb(4, 0, 0)], A),
        ("table/column_taken", o, vec![tb(4, 0, 3)], X("DuplicateColumnName")),
        ("table/column_empty", o, vec![tb(4, 0, 5)], X("TableRange")),
        ("table/column_same", o, vec![tb(4, 0, 4)], N),
        ("table/column_missing", o, vec![tb(4, 35, 0)], X("TableRange")),
        ("rows/insert_into_table", o, vec![tb(1, 0, 3), rows(true, 0, 1)], X("StructureBlocked")),
        ("table/column_after_row_insert_below", o, vec![rows(true, 5, 1), tb(4, 0, 0)], A),
        ("table/rename_rewrites_formula", o, vec![tb(7, 0, 0), tb(1, 0, 0)], A),
        // tab colour
        ("tab_color/set", o, vec![tc(0, 1)], A),
        ("tab_color/same_again", o, vec![tc(0, 1), tc(0, 1)], N),
        ("tab_color/remove_none", o, vec![tc(0, 0)], N),
        ("tab_color/theme_drops_tint", o, vec![tc(0, 3), tc(0, 4)], A),
        ("tab_color/added_sheet", o, vec![add(), tc(2, 1)], A),
        ("tab_color/after_row_insert", o, vec![rows(true, 0, 1), tc(1, 2)], A),
    ];
    for (_, _, ops, _) in &mut v {
        *ops = with_table(std::mem::take(ops));
    }
    v
}

/// Rows whose last write is an R2 restore (ADR-0024 §7.1 R2: a target back in its snapshot state).
/// `F20` is written to 6, a row insert closes the epoch (F20 keeps its carried mark, §4.4), it is
/// written to 7 and back to 6: the new snapshot, taken after the insert, holds 6.
const DT3_R2: &[(&str, R2)] = &[("rows/far_cell_written_back_across_insert", R2::Full("value"))];

fn dt3_rows() -> Vec<Row> {
    dt3_spec()
        .into_iter()
        .enumerate()
        .map(|(i, (name, fx, ops, want))| {
            let r2 = DT3_R2.iter().find(|(n, _)| *n == name).map_or(R2::Nothing, |(_, r)| *r);
            Row { name: format!("dt3/{name}"), fx, forced: i % 3 == 1, ops, want, r2 }
        })
        .collect()
}

/// Oracle 12 on a finished row (ADR-0024 §3.2): replaying the log rebuilds the shadow byte for
/// byte and keeps the records the sheet and structural ops logged (`calcs`, ADR-0031 §2.4). With
/// `inputs`, every logged op also comes back from `input_of` as the call that was given (§4.2);
/// `Pair::applied` also holds a refused last call, which is not logged. With `ids`, the ids the
/// structural ops issued are pairwise distinct and no dead sheet id is live again (§5.1: never reused).
fn replays(p: &mut Pair, name: &str, inputs: bool, ids: bool, refused_last: bool) {
    use crate::lib_journal::ids::Run;
    use crate::lib_journal::op::Op;
    let (bytes, calcs) = (p.j.shadow().to_bytes().unwrap(), p.j.ts_calcs().clone());
    if inputs {
        assert_eq!(p.j.log().len(), p.applied.len() - usize::from(refused_last), "row {name}: every accepted op is logged once");
        for (l, given) in p.j.log().iter().zip(&p.applied) {
            let back = p.j.input_of(l.ts_op()).expect("input_of");
            assert_eq!(format!("{:?}", back.ts_kind()), format!("{:?}", given.ts_kind()), "row {name}: seq {} input_of", l.ts_seq());
        }
        // §4.1: a barrier op is keyed by its `seq` (and nothing else), so the barrier entries' seqs are the keys'
        let seqs: Vec<u64> = p.j.log().iter().filter(|l| matches!(l.ts_op(), Op::Barrier { .. })).map(|l| l.ts_seq()).collect();
        assert_eq!(super::super::barrier::barrier_seqs(&p.j), seqs, "row {name}: barrier keys");
    }
    if ids {
        let mut seen = std::collections::HashSet::new();
        for l in p.j.log() {
            if let Op::Structural { fresh, .. } = &l.ts_op() {
                for r in fresh {
                    if let Run::New { first, len } = *r {
                        assert!((first..first + u64::from(len)).all(|n| seen.insert(n)), "row {name}: an id was issued twice");
                    }
                }
            }
        }
        assert!(p.j.ts_sheets().iter().all(|s| !p.j.ts_dead_sheets().contains(s)), "row {name}: a dead sheet id is live again");
    }
    p.j.rebuild().expect("replay");
    assert!(p.j.shadow().to_bytes().unwrap() == bytes, "row {name}: replay changed the shadow");
    assert_eq!(*p.j.ts_calcs(), calcs, "row {name}: replay changed the records");
}

/// `run` plus the replay check, before the save (a save empties the log). `hook` switches a hand
/// mutant on (the mutant tests below); the plain tables pass a no-op.
fn run_replayed(row: &Row, inputs: bool, hook: &dyn Fn(&mut Pair)) {
    let ids = !inputs;
    let _g = row.forced.then(super::super::rebase::force_full);
    let (mut p, want, r2) = observe_with(row, hook);
    assert_eq!((want, r2), (row.want, row.r2), "row {}: outcome", row.name);
    if ids && row.name == "dt3/rows/style_seed_across_insert" {
        // ADR-0024 §4.4 and §7.1 R3: a style write on a style-sensitive workbook is a seed, and a
        // structural op after it keeps the carried style mark, so the seed is still there
        assert!(!p.j.calc_inputs().unwrap().ts_style_seeds().is_empty(), "row {}: the seed was dropped", row.name);
    }
    replays(&mut p, &row.name, inputs, ids, matches!(want, Want::Refused(_)));
    p.finish_live();
}

/// A barrier call the Journal alone refuses (`Unsupported`, ADR-0024 §4.1 part B and §3.2: a call
/// that draws from the clock or the OS cannot be replayed), or accepts; `Pair::step` cannot run
/// these, so they go to the Journal directly. `Err` => byte-identical (§9.3).
fn dt2_direct(hook: &dyn Fn(&mut Pair)) {
    use crate::lib_journal::op::BarrierCall as B;
    use crate::{SheetProtection, WorkbookProtection};
    let mut p = Pair::new(&Fx::Thread.bytes());
    hook(&mut p);
    // a threaded comment is removed (it is at B2; `BGen::Thread` cannot name that cell)
    p.step(barrier::barrier(0, Some("B2"), B::RemoveCommentThread)).expect("dt2/remove_thread/present");
    let refused = [
        ("add_comment", barrier::barrier(0, None, B::Unsupported("add_comment"))),
        ("reply", barrier::barrier(0, None, B::Unsupported("reply"))),
        // §4.1: a password salted by the OS has no replayable salt
        ("protect_sheet_unsalted", barrier::barrier(0, None, B::ProtectSheet(SheetProtection::new().password("pw")))),
        ("protect_workbook_unsalted", barrier::barrier(0, None, B::ProtectWorkbook(WorkbookProtection::default().password("pw")))),
    ];
    for (name, input) in refused {
        let before = state_of_journal(&p.j);
        let e = p.j.append(Api::Native, input).expect_err(name);
        assert!(matches!(e, JournalError::Unsupported { .. }), "dt2/{name}: {e:?}");
        assert_eq!(state_of_journal(&p.j), before, "dt2/{name}: an Unsupported call changed the Journal");
    }
    replays(&mut p, "dt2/direct", true, false, false);
    p.finish_live();
}

/// The table projection (ADR-0024 §4.5): a table over array results is judged on the sequential
/// side's prefix, so after a keyed write it is refused as `ArrayResultCell` (the write stripped
/// the result's cache), and with no write before it as `TableRange` ("cell not empty"). `BGen`
/// has no such range, so the row is built here; `Pair::step` asserts both sides refuse alike.
fn dt2_group_table(hook: &dyn Fn(&mut Pair)) {
    let table = || {
        super::super::barrier2::table("G1:G3", |t| t.columns([crate::Col::new("Amount").total(crate::Total::Sum)]).totals_row(true))
    };
    for write_first in [false, true] {
        let mut p = Pair::new(&Fx::Group.bytes());
        hook(&mut p);
        if write_first {
            let input = Resolver::new(Fx::Group).resolve(&num_at(1, 0, 99.0));
            p.step(input).expect("dt2/add_table_array: the write");
        }
        let before = state_of_journal(&p.j);
        let e = p.step(table()).expect_err("dt2/add_table_array");
        let want = if write_first { "ArrayResultCell" } else { "TableRange" };
        assert_eq!(format!("{e:?}").split([' ', '(', '{']).next(), Some(want), "dt2/add_table_array (write first: {write_first})");
        assert_eq!(state_of_journal(&p.j), before, "dt2/add_table_array: a refusal leaves the Journal as it was (§9.3)");
        p.finish_live();
    }
}

/// DT-2 backs oracle 1 (i), (iii) and oracle 12 for the barrier ops (ADR-0024 §4.1 "Barrier
/// (ordered)", §4.5, §9.3): every `BarrierCall` is accepted or refused exactly as the sequential
/// call is (`Pair::step` compares the refusals' kinds), a refusal leaves the Journal untouched, an
/// accepted call is logged (`applied`), and the log replays to the same bytes with every op coming
/// back from `input_of` as given.
///
/// Axes: the 38 call names x its premise {absent, present, invalid} where the call has one
/// (a removal needs its target, a style or a selection needs a table or panes, a range may not
/// parse, a name may be taken) x a position {first, after a barrier of another kind}. The calls
/// are independent of each other, so the product is cut to one row per (call, premise) with the
/// premise built by the previous ops; the position axis is covered by the premises that use an
/// earlier barrier op. Fixtures: Oracle everywhere; Group where a shared group or an array is
/// the point; save mode alternates (`forced = i odd`). Each expectation is read against the
/// sequential API's own check (the comment on its row), not frozen from a run: a barrier op has no
/// R1 skip (§9.2 applies to keyed ops), so every accepted row is `Accepted`.
#[test]
fn dt2_barrier_kind_outcomes() {
    let rows = dt2_rows();
    assert_eq!(rows.len(), 82);
    // every barrier call name is attempted by some row (or by `dt2_direct`)
    let mut names = std::collections::BTreeSet::new();
    for row in &rows {
        let mut r = Resolver::new(row.fx);
        let last = row.ops.iter().map(|op| r.resolve(op)).last().unwrap();
        if let OpKind::Barrier { call, .. } = &last.ts_kind() {
            names.insert(barrier_name(call));
        }
    }
    names.insert("remove_comment_thread"); // `dt2_direct` accepts it on a workbook that has one
    assert_eq!(names.len(), 38, "{names:?}");
    for row in &rows {
        run_replayed(row, true, &|_| {});
    }
    dt2_direct(&|_| {});
    dt2_group_table(&|_| {});
}

/// A hand mutant is killed by the table when the named row fails under it.
fn assert_killed(rows: &[Row], inputs: bool, mutant: &str, row: &str, hook: &dyn Fn(&mut Pair)) {
    let row = rows.iter().find(|r| r.name == row).unwrap_or_else(|| panic!("no row {row}"));
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_replayed(row, inputs, hook))).is_err();
    assert!(failed, "{mutant} survives row {}", row.name);
}

/// The barrier hand mutants (`BarrierMutant`, ADR-0024 test-oracle table row 29), each of which a
/// DT-2 row (or `dt2_direct`) fails under. The row is the one whose premise the mutant breaks:
/// the targets of a `merge_clearing` and of `add_table` (§4.4: a barrier op's written cells are
/// targets), the anchor of a hyperlink's text, the `Key::Barrier(seq)` of every barrier op (§4.1),
/// the range text as given on replay (§3.2), the table projection a table add reads after a keyed
/// write (§4.5; `dt2_group_table`), and the salt a replayed protection needs (§3.2).
#[test]
fn dt2_rows_kill_every_barrier_mutant() {
    use crate::lib_journal::BarrierMutant as M;
    let rows = dt2_rows();
    for (m, row) in [
        (M::NoTargets, "dt2/merge_clearing/free"),
        (M::DropFirstHidden, "dt2/merge_clearing/free"),
        (M::LinkTargetLast, "dt2/hyperlink/text_on_range"),
        (M::NoKey, "dt2/merge/free"),
        (M::ReplayCanonical, "dt2/validation/lower_case_range"),
        (M::TableNoTargets, "dt2/add_table/free"),
    ] {
        assert_killed(&rows, true, &format!("{m:?}"), row, &move |p| *p.j.ts_barrier_mutant_mut() = Some(m));
    }
    let m = M::TableProjectionFails;
    assert!(std::panic::catch_unwind(|| dt2_group_table(&move |p| *p.j.ts_barrier_mutant_mut() = Some(m))).is_err(), "{m:?} survives dt2_group_table");
    let m = M::AllowUnsalted;
    assert!(std::panic::catch_unwind(|| dt2_direct(&move |p| *p.j.ts_barrier_mutant_mut() = Some(m))).is_err(), "{m:?} survives dt2_direct");
}

/// DT-3 backs oracle 1 (i)-(iii) and oracle 12 for the structural ops, sheet ops, name ops, table
/// renames and tab colour (ADR-0024 §4.1 "Structural", §4.2 `calc`, §9.2 no-ops; ADR-0031 §2-§6):
/// the Journal refuses exactly what the sequential call refuses (§2.1: no new refusal), a call the
/// sequential API takes as a no-op leaves no trace (§2.5; ADR-0024 §9.2), an accepted call is
/// logged, the record it logged (`calcs`, §2.4) and the shadow are the same after a replay, and
/// the save is what a replay saves.
///
/// Axes: op kind (row and column insert and delete; sheet Add, AddChart, Delete, Rename, Copy;
/// name Set, batch, print references; table Rename and RenameColumn; tab colour) x the state
/// just before it (nothing, an op that makes the target exist, an op of the same family, a keyed
/// write, a row insert) x fixture. The state axis only matters for the calls that read it: a
/// delete needs a session sheet, a copy inherits marks and recorded strips, a column rename needs
/// the table, a repeat is a no-op, so those get the rows; the other kinds get one or two states.
/// Fixture: Oracle by default, Group where an array or a shared group is the point, Position for
/// names (it has `MyRange`), Thread where a copy draws GUIDs, OutOfOrder for the strip refusal.
/// Save mode: `forced = i % 3 == 1`. Each refusal's variant is the sequential call's own (the
/// comment of `dt3_spec` names the check); `Pair::step` and `step_structural` assert the Journal's
/// is the same, and that `Err` leaves both sides' bytes as they were (§9.3).
#[test]
fn dt3_structural_and_sheet_ops() {
    use crate::lib_journal::op::{Op, SheetLogged};
    let rows = dt3_rows();
    assert_eq!(rows.len(), 89);
    let copies = || crate::lib_journal::copy::COPIES.with(std::cell::Cell::get);
    for row in &rows {
        let before = copies();
        run_replayed(row, false, &|_| {});
        let (pending, marks) = (copies().1 - before.1, copies().2 - before.2);
        // ADR-0031 §6.2: a copy takes the source's recorded strips and its changed set
        match row.name.as_str() {
            "dt3/sheet/copy_after_keyed_write" => assert!(marks >= 1, "{}: the copy inherits no mark", row.name),
            "dt3/sheet/copy_after_row_insert" => assert!(pending >= 1, "{}: the source's strips are not mapped", row.name),
            "dt3/sheet/copy" => assert_eq!((pending, marks), (0, 0), "{}: nothing to inherit", row.name),
            _ => {}
        }
    }
    // ADR-0031 §5: a column rename writes the header cell, which is a target and so carried (n2)
    let row = rows.iter().find(|r| r.name == "dt3/table/column_rename").unwrap();
    let (p, ..) = observe(row);
    assert!(
        p.j.ts_carried().keys().any(|k| p.j.cell_index(k).is_some_and(|(s, at)| s == 0 && at.row == 0 && at.col == 9)),
        "the renamed header J1 is not carried"
    );
    // §6.3: a copy of a sheet with a threaded comment draws GUIDs, and the log keeps them
    let row = rows.iter().find(|r| r.name == "dt3/sheet/copy_draws_guids").unwrap();
    let (p, ..) = observe(row);
    std::assert_matches!(&p.j.log().last().unwrap().ts_op(), Op::Sheet { call: SheetLogged::Copy { guids, .. }, .. } if !guids.is_empty());
}

/// The structural and sheet hand mutants (`StructuralMutant`, `SheetMutant`) that DT-3's fixtures
/// reach: each fails the named row. Left to other tests (they need a fixture, a move, a fault or
/// the View that this table has not): `NoRecover` (an injected apply failure), `EchoKeptOnDelete`, `EchoKeptOnTableRename`, `HeaderEchoKept` (read
/// the View's echoes), `NameScopeByIndex` (needs `move_sheet`), `AutofilterNoEpoch`, `TableRenameNoRecord`, `TableNoEpoch`, `HeaderNotTarget`
/// (need a Base with a formula over `_FilterDatabase` or a table), `CopySkipsResultCells` (needs an
/// array a name feeds).
#[test]
fn dt3_rows_kill_the_reachable_mutants() {
    use crate::lib_journal::structural::StructuralMutant as S;
    use crate::lib_journal::sheets::SheetMutant as M;
    let rows = dt3_rows();
    // §5.1 / §3.2: ids are issued once and a replay reuses the logged ones
    for (m, row) in [
        (S::ReplayDraws, "dt3/rows/insert_top"),
        (S::NoCounterAdvance, "dt3/rows/insert_twice"),
        // round 9 M1: a structural op closes every sheet's snapshots
        (S::OwnSheetOnly, "dt3/rows/other_sheet_written_back_across_insert"),
        // §4.4: a restored cell keeps its carried mark (the dimension predicate)
        (S::RestoreClearsCarried, "dt3/rows/far_cell_written_back_across_insert"),
        // §8.1: the log keeps formula text, the shadow's ADR-0018 op rewrites it
        (S::StepMapOnText, "dt3/rows/formula_written_before_insert"),
        (S::DropCarriedStyleSeeds, "dt3/rows/style_seed_across_insert"),
        // §4.2 `calc`: the op's record is logged
        (S::CalcDropped, "dt3/rows/insert_top"),
    ] {
        assert_killed(&rows, false, &format!("{m:?}"), row, &move |p| {
            *p.j.ts_structural_mutant_mut() = Some(m);
            p.struct_mutant = Some(m);
        });
    }
    for (m, row) in [
        (M::NoStrips, "dt3/names/redefine"),
        (M::NameCalcDropped, "dt3/names/redefine"),
        (M::NameNoEpoch, "dt3/names/write_back_across_redefine"),
        (M::DeleteKeepsChain, "dt3/sheet/delete_added_lenient"),
        (M::ReuseDeadId, "dt3/sheet/add_delete_add"),
        (M::TabColorByIndex, "dt3/tab_color/added_sheet"),
        (M::TabColorNoOpLogged, "dt3/tab_color/same_again"),
        (M::CopyRedrawsGuids, "dt3/sheet/copy_draws_guids"),
        (M::CopyStripsDropped, "dt3/sheet/copy_after_keyed_write"),
        (M::CopyFreshRedrawn, "dt3/sheet/copy"),
        (M::CopyNoEpoch, "dt3/sheet/copy_written_back_across_copy"),
        (M::CopyNoInheritance, "dt3/sheet/copy_after_writes_outside_dimension"),
        (M::CopyDropsPendingRecords, "dt3/sheet/copy_after_name_redefine"),
        (M::CopyMapsFutureStrips, "dt3/sheet/copy_then_row_insert"),
    ] {
        assert_killed(&rows, false, &format!("{m:?}"), row, &move |p| *p.j.ts_sheet_mutant_mut() = Some(m));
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

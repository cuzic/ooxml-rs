//! Oracle 11 across structural ops, all four variants (ADR-0024 oracle 11, J2e).
//!
//! F is a log with row and column inserts and deletes and splices among the
//! ordinary ops; L is F with noise. A noise cell is named by its **Base id**
//! and found at its position when its op runs (the Journal's own vectors give
//! the position; the test only asks for it), so a structural op in F moves it
//! and a cell F's ops kill is dropped. A noise block is a change and a
//! write-back (or a style round trip) that may be split across F ops, so it
//! may span a structural op. Outputs are byte-identical when every block lies
//! in one epoch (variants 1-3) and P-equal otherwise (and always for variant 4).
//!
//! Left out here: oracle 4's allowed-diff walk (its expectation is computed by
//! sequential calls, which have no structural family), and noise whose Base
//! text a structural op in F has rewritten (a formula cell's write-back is
//! only drawn before F's first structural op: after it the Base text is no
//! longer the cell's content).

use std::collections::{BTreeSet, HashMap};

use super::*;
use crate::lib_journal::ids::{Axis, SheetId, StepKind};
use crate::lib_journal::op::{BarrierCall, SheetCall};
use crate::lib_journal::sheets::SheetMutant;
use super::super::model::ProbeOp;
use super::super::barrier::barrier;
use super::super::oracle1::{NameG, TableG, name_g_s, table_g_s};
mod table;

#[derive(Clone, Debug)]
enum AOp {
    Plain(FOp),
    Struct { sheet2: bool, row: bool, insert: bool, at: u8, count: u8 },
    Splice { row: bool, at: u8, delete: u8, lines: Vec<Vec<(u8, u8)>> },
    /// A name op (ADR-0031 N): epoch-closing, it moves no cell and rewrites no formula text.
    Names(NameG),
    /// `set_autofilter` on one of [`FILTER_RANGES`]: epoch-closing when it stages (#626).
    Filter(u8),
    /// A table rename (ADR-0031 R), the table it renames or a formula naming it: the first of a
    /// case adds the table (`acase_s`). The fixtures' formulas name no table, so a rename
    /// rewrites no Base text.
    Table(TableG),
    /// `copy_sheet` of `Sheet1` to the end (ADR-0031 C1, #640): the case's `k`-th copy, `Cp{k}`
    /// at position `2 + k` (every fixture has two sheets), so no Base sheet changes position.
    /// Epoch-closing; noise may then address the copy's cells (`ANoise::copy`).
    Copy(u8),
}

const FILTER_RANGES: [&str; 3] = ["A1:C5", "A1:A5", "B2:C4"];

#[derive(Clone, Debug)]
struct ANoise {
    g: NoiseG,
    /// The write-back goes before F's op `slot2 % ...` (split blocks).
    slot2: u8,
    /// With copies in F, a `Sheet1` cell's block goes to the same cell of a copy unless
    /// `copy % 3 == 0` (the copy `copy / 3 % copies`).
    copy: u8,
}

#[derive(Clone, Debug)]
struct ACase {
    fx: Fx,
    variant: u8,
    f: Vec<AOp>,
    noise: Vec<ANoise>,
}

/// An op that moves cells (a formula's Base text is no longer its content after it).
fn is_structural(op: &AOp) -> bool {
    matches!(op, AOp::Struct { .. } | AOp::Splice { .. })
}

fn input_of(op: &AOp) -> Option<OpInput> {
    let axis = |b: bool| if b { Axis::Row } else { Axis::Col };
    match op {
        AOp::Plain(_) => None,
        AOp::Names(g) => Some(g.input()),
        AOp::Table(g) => Some(g.input()),
        AOp::Copy(k) => Some(super::super::copy::copy(0, &format!("Cp{k}"), 2 + usize::from(*k))),
        AOp::Filter(r) => Some(barrier(0, Some(FILTER_RANGES[usize::from(*r) % FILTER_RANGES.len()]), BarrierCall::SetAutofilter)),
        AOp::Struct { sheet2, row, insert, at, count } => Some(OpInput::ts_new(usize::from(*sheet2 && at % 3 == 0), OpKind::Structural {
                axis: axis(*row),
                kind: if *insert { StepKind::Insert } else { StepKind::Delete },
                at: u32::from(*at % 9),
                count: u32::from(count % 3 + 1),
            })),
        AOp::Splice { row, at, delete, lines } => Some(OpInput::ts_new(0, OpKind::Splice {
                axis: axis(*row),
                at: u32::from(*at % 9),
                delete: u32::from(delete % 3),
                values: lines
                    .iter()
                    .map(|l| l.iter().map(|(cross, v)| (u32::from(cross % 6), WriteValue::Number(f64::from(*v)))).collect())
                    .collect(),
            })),
    }
}

/// One step of a run.
#[derive(Clone, Debug)]
enum Step {
    /// An F item (F's op, variant 2's `Pre`, variant 3's round trip).
    It(It),
    /// Variant 2's write before F's op `i`, applied only when F's own run
    /// accepted that op (a refused batch leaves nothing for it to be replaced by).
    Pre(usize, OpInput),
    /// Calls `from..to` of noise block `blk`.
    Noise { blk: usize, from: usize, to: usize },
}

struct Block {
    sheet: usize,
    base: CellIndex,
    calls: Vec<CellCall>,
    /// On the copy F's op `i` made: the cell that was `base` of `Sheet1` when it ran.
    copy: Option<usize>,
}

struct APlan {
    base: Vec<u8>,
    steps: Vec<Step>,
    blocks: Vec<Block>,
    variant: u8,
    f_len: usize,
}

type CellId = (SheetId, RowId, ColId);

struct ARun {
    bytes: Vec<u8>,
    f_results: Vec<Refusal>,
    /// First F op (by index) after which the cell was touched, by Base id.
    first_touch: HashMap<CellId, usize>,
    /// Blocks whose parts ran in different epochs.
    spanning: u32,
    closed: u32,
    structural_ok: u32,
    /// Accepted name ops and `set_autofilter` calls of F.
    epoch_ops_ok: u32,
    /// L's record, id model and Base (with the copies, `Doc::with_copies`) for oracle 1's
    /// predicates (PR #270 round 1 m1); `None` when F holds an accepted splice (the naive model
    /// has no splice).
    rec: Option<(SideRecord, Model, predicates::Doc)>,
    /// Accepted copies of F.
    copies_ok: u32,
    /// The copy's cell of a `Sheet1` Base cell, by the copying F op (#640).
    copy_cells: HashMap<(usize, CellIndex), CellId>,
}

fn base_id(c: CellIndex) -> (RowId, ColId) {
    (RowId::Base(c.row + 1), ColId::Base(c.col + 1))
}

fn position(j: &Journal, sheet: usize, b: CellIndex) -> Option<CellIndex> {
    let (r, c) = base_id(b);
    locate(j, (j.sheet_id(sheet), r, c)).map(|(_, at)| at)
}

/// A cell by its ids: its sheet's position and its own.
fn locate(j: &Journal, (sid, r, c): CellId) -> Option<(usize, CellIndex)> {
    Some((j.sheet_index_of(sid)?, CellIndex { row: j.ts_rows()[&sid].index_of(r)?, col: j.ts_cols()[&sid].index_of(c)? }))
}

fn run(p: &APlan, with_noise: bool, strict: bool, f_ok: &[bool], m: Option<SaveMutant>, sm: Option<SheetMutant>) -> Result<ARun, String> {
    let mut j = Journal::open(p.base.clone()).map_err(|e| format!("open: {e:?}"))?;
    *j.ts_mutant_mut() = m;
    *j.ts_sheet_mutant_mut() = sm;
    let mut out = ARun { bytes: Vec::new(), f_results: Vec::new(), first_touch: HashMap::new(), spanning: 0, closed: 0, structural_ok: 0, epoch_ops_ok: 0, rec: None, copies_ok: 0, copy_cells: HashMap::new() };
    let mut refused_splice = false;
    let (mut model, mut model_ok, mut struct_ok) = (Model::identity(), true, false);
    let mut open_epoch: HashMap<usize, u32> = HashMap::new();
    let mut last_f = 0usize;
    // the cells of the noise blocks that spanned an epoch
    let mut spanned: Vec<CellId> = Vec::new();
    // the structural ops and copies, in order (the probe of `Doc::with_copies`)
    let mut probe_ops: Vec<ProbeOp> = Vec::new();
    // what a copy took from its source (ADR-0031 C1): the cells the log targeted there, and
    // the spanned blocks' cells, which may be carried (#653's rule, as `Pair::step` does)
    let (mut copy_targets, mut copy_may): (Vec<Cell>, Vec<Cell>) = (Vec::new(), Vec::new());
    for st in &p.steps {
        match st {
            Step::It(It::F(i, op)) => {
                let pre_copy = (with_noise && matches!(op.ts_kind(), OpKind::Sheet(SheetCall::Copy { .. })))
                    .then(|| (super::super::journal_record_in(&j, &model).targets, model.clone()));
                let names_before: Vec<String> = matches!(op.ts_kind(), OpKind::Sheet(_)).then(|| j.shadow().sheet_names().map(str::to_owned).collect()).unwrap_or_default();
                let r = match j.append(Api::Native, op.clone()) {
                    Ok(_) => {
                        out.structural_ok += u32::from(matches!(op.ts_kind(), OpKind::Structural { .. } | OpKind::Splice { .. }));
                        out.epoch_ops_ok += u32::from(matches!(op.ts_kind(), OpKind::Names(_) | OpKind::Table(_) | OpKind::Barrier { call: BarrierCall::SetAutofilter, .. }));
                        match op.ts_kind() {
                            OpKind::Structural { axis, kind, at, count } => {
                                struct_ok = true;
                                let sop = StructOp {
                                    sheet: op.ts_sheet(),
                                    axis: if *axis == Axis::Row { model::Axis::Row } else { model::Axis::Col },
                                    insert: matches!(kind, StepKind::Insert),
                                    at: *at,
                                    count: *count,
                                };
                                model.apply(&sop);
                                probe_ops.push(ProbeOp::Struct(sop));
                            }
                            OpKind::Splice { .. } => model_ok = false,
                            &OpKind::Sheet(SheetCall::Copy { source, position: to, .. }) => {
                                out.copies_ok += 1;
                                let (src, cp) = (j.sheet_id(source), j.sheet_id(to));
                                for b in (0..16).flat_map(|row| (0..8).map(move |col| CellIndex { row, col })) {
                                    if let Some(at) = position(&j, source, b) {
                                        out.copy_cells.insert((*i, b), (cp, j.ts_rows()[&cp].id_at(at.row), j.ts_cols()[&cp].id_at(at.col)));
                                    }
                                }
                                // a refused splice draws ids (never reused, ADR-0024 §5.1) that
                                // neither the model nor the probe sees: the copy's ids differ
                                model_ok &= !refused_splice;
                                model.apply_sheet(op, &names_before);
                                probe_ops.push(ProbeOp::Sheet(Box::new(op.clone())));
                                if let Some((targets, pre)) = pre_copy {
                                    let source_id = pre.sheet_id(source);
                                    let to_copy = |c: Cell| (c.0 == source_id).then(|| pre.pos_of(c)).flatten().map(|(_, at)| model.id_of((to, at)));
                                    copy_targets.extend(targets.into_iter().filter_map(to_copy));
                                    let spanned_here = spanned.iter().filter(|s| s.0 == src).map(|&(s, r, c)| log_test_id(&j, &pre, s, r, c));
                                    copy_may.extend(spanned_here.filter_map(to_copy));
                                }
                            }
                            _ => {}
                        }
                        None
                    }
                    Err(JournalError::Op(e)) => {
                        refused_splice |= matches!(op.ts_kind(), OpKind::Splice { .. });
                        Some((discriminant(&e), format!("{e:?}").split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_owned()))
                    }
                    Err(e) => return Err(format!("F op {i} {op:?}: {e:?}")),
                };
                out.f_results.push(r);
                last_f = *i;
                if !with_noise {
                    let keys = j
                        .tracked_differs()
                        .into_iter()
                        .map(|(k, _)| (k.ts_sheet(), k.ts_row(), k.ts_col()))
                        .chain(j.ts_carried().keys().map(|k| (k.ts_sheet(), k.ts_row(), k.ts_col())))
                        .chain(j.ts_keys().keys().filter_map(|k| match k {
                            Key::Cell { sheet, row, col, .. } => Some((*sheet, *row, *col)),
                            _ => None,
                        }))
                        .collect::<Vec<_>>();
                    for k in keys {
                        out.first_touch.entry(k).or_insert(*i);
                    }
                }
            }
            Step::Pre(i, op) if with_noise && f_ok.get(*i).copied().unwrap_or(false) => {
                let _ = j.append(Api::Native, op.clone());
            }
            Step::It(It::Rt { sheet, a1, patch }) if with_noise => {
                let snap = j.shadow_mut().snapshot_cell(*sheet, at(a1)).map_err(|e| format!("snapshot {a1}: {e:?}"))?;
                let Some(node) = snap.node() else { continue };
                let cur = node.attr(ooxml_core::QName::new("", "s")).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                for call in [patch.clone(), CellCall::StyleIndex(cur)] {
                    if let Err(e) = j.append(Api::Native, cell(*sheet, a1, call.clone()))
                        && strict
                    {
                        return Err(format!("round trip {a1} {call:?} refused: {e:?}"));
                    }
                }
            }
            Step::Noise { blk, from, to } if with_noise => {
                let b = &p.blocks[*blk];
                let id: CellId = match b.copy {
                    None => {
                        let (r, c) = base_id(b.base);
                        (j.sheet_id(b.sheet), r, c)
                    }
                    Some(i) => out.copy_cells[&(i, b.base)],
                };
                let (sheet, pos) = locate(&j, id).ok_or_else(|| format!("noise cell {:?} (copy {:?}) is dead (after F op {last_f})", b.base, b.copy))?;
                if *from == 0 {
                    open_epoch.insert(*blk, j.ts_epoch().get());
                }
                for call in &b.calls[*from..*to] {
                    if let Err(e) = j.append(Api::Native, cell(sheet, &pos.to_string(), call.clone()))
                        && strict
                    {
                        return Err(format!("noise {pos} {call:?} refused: {e:?}"));
                    }
                }
                if *to == b.calls.len() && *from != 0 {
                    if open_epoch.remove(blk) == Some(j.ts_epoch().get()) {
                        out.closed += 1;
                    } else {
                        out.spanning += 1;
                        spanned.push(id);
                    }
                } else if *from == 0 && *to == b.calls.len() {
                    out.closed += 1;
                }
            }
            _ => {}
        }
    }
    if with_noise && model_ok {
        // the record of L, as `Pair::journal_side_record` builds it from a Journal alone: the
        // strips are the log's own records
        let mut rec = super::super::journal_record_in(&j, &model);
        rec.structural_ops = struct_ok;
        rec.structural_sheets = j
            .log()
            .iter()
            .filter_map(|l| match &l.ts_op() {
                Op::Structural { sheet, .. } | Op::Splice { sheet, .. } => j.sheet_index_of(*sheet),
                _ => None,
            })
            .collect();
        let (chain, full, strips) = log_calc_flags(&j, &model);
        rec.structural_calc_chain = chain;
        rec.structural_full_calc = full;
        rec.structural_strips = strips.into_iter().collect();
        rec.dead_formula_changed = j.ts_dead_fx_changed();
        for (sheet, r, c) in spanned {
            rec.dimension_carries.may_carry(super::super::log_test_id(&j, &model, sheet, r, c));
        }
        for c in copy_may {
            rec.dimension_carries.may_carry(c);
        }
        rec.targets.extend(copy_targets);
        rec.carried_content = j
            .ts_carried()
            .iter()
            .filter(|(_, c)| c.ts_content_seq().is_some())
            .filter(|(k, _)| j.cell_index(k).is_some())
            .map(|(k, _)| log_test_id(&j, &model, k.ts_sheet(), k.ts_row(), k.ts_col()))
            .collect();
        let base = predicates::Doc::of(&p.base);
        // #722: the probe replays only the structural and sheet ops, so a structural op that an
        // earlier barrier of F made acceptable (a thread removed before a column delete) may be
        // refused there; with no probe there is no Base for the copies' cells: held to P
        let base = if probe_ops.iter().any(|o| matches!(o, ProbeOp::Sheet(_))) {
            model::probe_doc(&p.base, &probe_ops).map(|(probe, probe_model)| base.with_copies(&probe, &probe_model))
        } else {
            Some(base)
        };
        out.rec = base.map(|base| (rec, model, base));
    }
    out.bytes = j.save().map_err(|e| format!("save: {e:?}"))?;
    Ok(out)
}

/// The cells of F's run that are dead at its end, by Base id.
fn dead_at_end(p: &APlan) -> Result<BTreeSet<(usize, CellIndex)>, String> {
    let mut j = Journal::open(p.base.clone()).map_err(|e| format!("open: {e:?}"))?;
    for st in &p.steps {
        if let Step::It(It::F(_, op)) = st {
            match j.append(Api::Native, op.clone()) {
                Ok(_) | Err(JournalError::Op(_)) => {}
                Err(e) => return Err(format!("F op {op:?}: {e:?}")),
            }
        }
    }
    let mut dead = BTreeSet::new();
    for sheet in 0..2 {
        for c in 0..8 {
            for r in 0..16 {
                let b = CellIndex { row: r, col: c };
                if position(&j, sheet, b).is_none() {
                    dead.insert((sheet, b));
                }
            }
        }
    }
    Ok(dead)
}

/// F's steps by slot (the items of op `i`).
fn f_slots(case: &ACase) -> Vec<Vec<Step>> {
    let legacy = Case { fx: case.fx, variant: case.variant, f: Vec::new(), noise: Vec::new() };
    let targets = case.fx.targets(case.variant);
    let mut hidden = Vec::new();
    let mut slots = Vec::new();
    for (i, op) in case.f.iter().enumerate() {
        let (items, rt) = match (op, input_of(op)) {
            (AOp::Plain(fop), _) => {
                let (_, items, rt) = f_plan_of(&legacy, &targets, i, fop, &mut hidden);
                (items, rt)
            }
            (_, Some(inp)) => (vec![It::F(i, inp)], None),
            _ => unreachable!(),
        };
        let mut steps: Vec<Step> = items
            .into_iter()
            .map(|it| match it {
                It::Pre(_, op) => Step::Pre(i, op),
                it => Step::It(it),
            })
            .collect();
        if let Some((_, a1, k)) = rt {
            steps.push(Step::It(It::Rt { sheet: 0, a1, patch: patch(k, k / 6) }));
        }
        slots.push(steps);
    }
    slots
}

fn aplan(case: &ACase) -> Result<APlan, String> {
    let base = case.fx.bytes();
    let scan = scan_base(&base);
    let n = case.f.len();
    let slots = f_slots(case);
    let f_only = APlan {
        base: base.clone(),
        steps: slots.iter().flatten().filter(|s| matches!(s, Step::It(It::F(..)))).cloned().collect(),
        blocks: Vec::new(),
        variant: case.variant,
        f_len: n,
    };
    // F alone: what it touches, and what dies
    let fr = run(&f_only, false, true, &[], None, None)?;
    let dead = dead_at_end(&f_only)?;
    let first_struct = case.f.iter().position(is_structural).unwrap_or(n);
    let pool: Vec<NCell> = if case.variant == 4 { case.fx.excluded() } else { case.fx.table() };
    let probe = Journal::open(base.clone()).map_err(|e| format!("open: {e:?}"))?;
    let mut blocks = Vec::new();
    // (first part's slot, second part's slot, block)
    let mut placed: Vec<(usize, Option<usize>, usize)> = Vec::new();
    let copies: Vec<usize> = case.f.iter().enumerate().filter(|(_, op)| matches!(op, AOp::Copy(_))).map(|(i, _)| i).collect();
    for g in &case.noise {
        if pool.is_empty() {
            break;
        }
        let c = &pool[g.g.cell as usize % pool.len()];
        let b = at(c.a1);
        // a `Sheet1` cell's block on a copy: after the copy, on the cell the copy made of it
        let on_copy = (c.sheet == 0 && !copies.is_empty() && g.copy % 3 != 0).then(|| copies[usize::from(g.copy / 3) % copies.len()]);
        let id: CellId = match on_copy {
            Some(k) => match fr.copy_cells.get(&(k, b)) {
                Some(&id) => id,
                // refused, or the cell was dead when it ran
                None => continue,
            },
            None if dead.contains(&(c.sheet, b)) => continue,
            None => {
                let (r, cc) = base_id(b);
                (probe.sheet_id(c.sheet), r, cc)
            }
        };
        let mut limit = match (case.variant, fr.first_touch.get(&id)) {
            (1 | 3, Some(_)) => continue,
            (2 | 4, Some(i)) => *i,
            _ => n,
        };
        if matches!(c.put, Some(CellCall::Formula(_))) {
            match on_copy {
                // the copy holds the Base text only if no structural op ran before it; one after
                // it is on another sheet, and the copy's formulas name their own
                Some(k) if first_struct < k => continue,
                Some(_) => {}
                None => limit = limit.min(first_struct),
            }
        }
        let first = on_copy.map_or(0, |k| k + 1);
        if limit < first {
            continue;
        }
        let base_s = scan.s.get(&(c.sheet, c.a1.to_owned())).copied();
        let calls = block_calls(c, g.g.block, g.g.a, base_s);
        let a = first + g.g.slot as usize % (limit + 1 - first);
        let second = (calls.len() >= 2).then(|| a + g.slot2 as usize % (limit + 1 - a)).filter(|b2| *b2 != a)
            // a block on a copy's source does not span the copy (the copy would take its change)
            .filter(|b2| on_copy.is_some() || c.sheet != 0 || !copies.iter().any(|k| (a..*b2).contains(k)));
        blocks.push(Block { sheet: c.sheet, base: b, calls, copy: on_copy });
        placed.push((a, second, blocks.len() - 1));
    }
    let mut steps = Vec::new();
    for slot in 0..=n {
        for (a, second, blk) in &placed {
            if *a == slot {
                steps.push(Step::Noise { blk: *blk, from: 0, to: if second.is_some() { 1 } else { blocks[*blk].calls.len() } });
            }
        }
        for (_, second, blk) in &placed {
            if *second == Some(slot) {
                steps.push(Step::Noise { blk: *blk, from: 1, to: blocks[*blk].calls.len() });
            }
        }
        if let Some(s) = slots.get(slot) {
            steps.extend(s.iter().cloned());
        }
    }
    Ok(APlan { base, steps, blocks, variant: case.variant, f_len: n })
}

#[derive(Default, Debug, Clone)]
struct Counts {
    cases: u32,
    skipped: u32,
    byte_asserted: u32,
    p_only: u32,
    p_only_byte_equal: u32,
    blocks_closed: u32,
    blocks_spanning: u32,
    structural_ok: u32,
    epoch_ops_ok: u32,
    /// Spanning (P-only) cases that also ran oracle 1's predicates.
    predicates_checked: u32,
    /// Accepted copies of F, and the noise blocks on a copy's cells (#640).
    copies_ok: u32,
    copy_blocks: u32,
    /// P-only cases with a copy whose predicates ran.
    copy_predicates_checked: u32,
    by_variant: [u32; 5],
}

fn check(case: &ACase, counts: &mut Counts, m: Option<SaveMutant>) -> Result<(), String> {
    check_with(case, counts, m, None)
}

fn check_with(case: &ACase, counts: &mut Counts, m: Option<SaveMutant>, sm: Option<SheetMutant>) -> Result<(), String> {
    // F's run and L's are twins: a copy of a sheet with threads draws the same GUIDs in both
    // (ADR-0031 C1 `StateGuids`)
    let _twins = crate::comments::threads::StateGuids::on();
    let p = aplan(case)?;
    let strict = case.variant != 4;
    let fo = run(&APlan { steps: strip_noise(&p.steps), ..clone_plan(&p) }, false, strict, &[], m, sm)?;
    let f_ok: Vec<bool> = fo.f_results.iter().map(Option::is_none).collect();
    let lo = run(&p, true, strict, &f_ok, m, sm)?;
    if fo.f_results != lo.f_results {
        if !strict && group_storage_difference(&fo.f_results, &lo.f_results) {
            counts.skipped += 1;
            return Ok(());
        }
        return Err(format!("F's refusals differ: {:?} vs {:?}", fo.f_results, lo.f_results));
    }
    if let Some(d) = first_diff(&project(&fo.bytes), &project(&lo.bytes)) {
        return Err(format!("P differs at {}", d.chars().take(600).collect::<String>()));
    }
    counts.cases += 1;
    counts.by_variant[usize::from(case.variant)] += 1;
    counts.blocks_closed += lo.closed;
    counts.blocks_spanning += lo.spanning;
    counts.structural_ok += fo.structural_ok;
    counts.epoch_ops_ok += fo.epoch_ops_ok;
    counts.copies_ok += fo.copies_ok;
    counts.copy_blocks += p.blocks.iter().filter(|b| b.copy.is_some()).count() as u32;
    // a copy after L's noise on `Sheet1` is byte-asserted too: C7 canonicalizes the copy's
    // inherited cells as the source's (#660)
    if lo.spanning == 0 && strict {
        counts.byte_asserted += 1;
        if fo.bytes != lo.bytes {
            return Err(format!("every block is inside one epoch, but the outputs differ in bytes: {}", byte_diff(&fo.bytes, &lo.bytes)));
        }
    } else {
        counts.p_only += 1;
        counts.p_only_byte_equal += u32::from(fo.bytes == lo.bytes);
        // PR #270 round 1 m1: P skips the caches and `dimension`, so L's output also meets
        // oracle 1's predicates against the Base
        if let Some((rec, model, base)) = &lo.rec {
            counts.predicates_checked += 1;
            counts.copy_predicates_checked += u32::from(lo.copies_ok > 0);
            if let Err(e) = predicates::check_side_with(base, &lo.bytes, rec, model) {
                return Err(format!("L's output fails oracle 1's predicates: {e}"));
            }
        }
    }
    Ok(())
}

fn clone_plan(p: &APlan) -> APlan {
    APlan {
        base: p.base.clone(),
        steps: p.steps.clone(),
        blocks: p.blocks.iter().map(|b| Block { sheet: b.sheet, base: b.base, calls: b.calls.clone(), copy: b.copy }).collect(),
        variant: p.variant,
        f_len: p.f_len,
    }
}

fn strip_noise(steps: &[Step]) -> Vec<Step> {
    steps.iter().filter(|s| matches!(s, Step::It(It::F(..)))).cloned().collect()
}

// ---- strategies ----

fn aop_s() -> impl Strategy<Value = AOp> {
    prop_oneof![
        8 => fop_s().prop_map(AOp::Plain),
        3 => (any::<bool>(), any::<bool>(), any::<bool>(), any::<u8>(), any::<u8>())
            .prop_map(|(sheet2, row, insert, at, count)| AOp::Struct { sheet2, row, insert, at, count }),
        1 => (any::<bool>(), any::<u8>(), any::<u8>(), prop::collection::vec(prop::collection::vec((any::<u8>(), any::<u8>()), 0..3), 0..3))
            .prop_map(|(row, at, delete, lines)| AOp::Splice { row, at, delete, lines }),
        1 => name_g_s().prop_map(AOp::Names),
        1 => any::<u8>().prop_map(AOp::Filter),
        1 => table_g_s().prop_map(AOp::Table),
        1 => Just(AOp::Copy(0)),
    ]
}

fn anoise_s() -> impl Strategy<Value = ANoise> {
    (noise_s(), any::<u8>(), any::<u8>()).prop_map(|(g, slot2, copy)| ANoise { g, slot2, copy })
}

fn acase_s() -> impl Strategy<Value = ACase> {
    let fx = prop_oneof![
        3 => (Just(Fx::Oracle("A1:C5")), 1u8..=3),
        1 => (Just(Fx::Oracle("A1:A2")), 1u8..=3),
        4 => (Just(Fx::Group), 1u8..=4),
        1 => (Just(Fx::Thread), 1u8..=3),
    ];
    (fx, prop::collection::vec(aop_s(), 1..=9), prop::collection::vec(anoise_s(), 1..=6))
        .prop_map(|((fx, variant), mut f, noise)| {
            if let Some(first) = f.iter_mut().find(|op| matches!(op, AOp::Table(_))) {
                *first = AOp::Table(TableG::adding());
            }
            for (k, op) in f.iter_mut().filter(|op| matches!(op, AOp::Copy(_))).enumerate() {
                *op = AOp::Copy(k as u8);
            }
            ACase { fx, variant, f, noise }
        })
}

fn n_cases() -> u32 {
    crate::journal::case_count("OOXML_J2_CASES", 256)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(n_cases().min(256)))]

    /// Oracle 11 across structural ops, all variants, at the CI case count.
    #[test]
    fn history_independence_across_structural_ops(case in acase_s()) {
        check(&case, &mut Counts::default(), None).map_err(|e| TestCaseError::fail(format!("{e}\n{case:#?}")))?;
    }
}

/// The 20,000-case run, by hand (J2e):
/// `OOXML_J2_CASES=20000 cargo test --release -p ooxml-xlsx --all-features --lib history_across_structural_20k -- --ignored --nocapture`.
/// The counts are printed at the end.
#[test]
#[ignore = "20,000 cases: run by hand (OOXML_J2_CASES)"]
fn history_across_structural_20k() {
    use proptest::test_runner::{Config, TestRunner};
    let n = std::env::var("OOXML_J2_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let mut runner = TestRunner::new(Config { cases: n, failure_persistence: None, ..Config::default() });
    let counts = std::cell::RefCell::new(Counts::default());
    let r = runner.run(&acase_s(), |case| {
        check(&case, &mut counts.borrow_mut(), None).map_err(|e| TestCaseError::fail(format!("{e}\n{case:#?}")))
    });
    eprintln!("oracle 11 across structural ops: {:?}", counts.borrow());
    if let Err(e) = r {
        panic!("{e}");
    }
}

/// The generator reaches both kinds of case and every variant; counts are
/// printed (`--nocapture`).
#[test]
fn across_structural_ops_reaches_every_kind() {
    if crate::journal::skip_in_pr("across_structural_ops_reaches_every_kind") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let strat = acase_s();
    let mut counts = Counts::default();
    for _ in 0..600 {
        let case = strat.new_tree(&mut runner).unwrap().current();
        check(&case, &mut counts, None).unwrap_or_else(|e| panic!("{e}\n{case:#?}"));
    }
    eprintln!("oracle 11 across structural ops (600): {counts:?}");
    assert!(counts.byte_asserted > 50 && counts.p_only > 50, "{counts:?}");
    assert!(counts.blocks_closed > 50 && counts.blocks_spanning > 20, "{counts:?}");
    assert!(counts.structural_ok > 200, "{counts:?}");
    assert!(counts.epoch_ops_ok > 100, "{counts:?}");
    // #640: copies, noise on their cells, and the predicates over a copy's sheet
    assert!(counts.copies_ok > 100 && counts.copy_blocks > 100 && counts.copy_predicates_checked > 20, "{counts:?}");
    assert!(counts.by_variant[1..].iter().all(|&v| v > 20), "{counts:?}");
}

/// A hand mutant (R2 removed) fails the generated cases across epochs: a
/// block split over a structural op on another sheet.
#[test]
fn the_generated_cases_catch_no_r2_across_structural_ops() {
    if crate::journal::skip_in_pr("the_generated_cases_catch_no_r2_across_structural_ops") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let strat = acase_s();
    let mut killed = 0;
    for _ in 0..300 {
        let case = strat.new_tree(&mut runner).unwrap().current();
        let r = std::panic::catch_unwind(|| check(&case, &mut Counts::default(), Some(SaveMutant::NoR2)));
        killed += u32::from(!matches!(r, Ok(Ok(()))));
    }
    assert!(killed > 0, "NoR2 survives 300 generated cases across structural ops");
}


/// #640: a copy that inherits none of its source's marks (`CopyNoInheritance`) fails the generated
/// cases across epochs: the source's change, the copy, L's noise on the copy.
#[test]
fn the_generated_cases_catch_copy_no_inheritance() {
    if crate::journal::skip_in_pr("the_generated_cases_catch_copy_no_inheritance") {
        return;
    }
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let strat = acase_s();
    let mut killed = 0;
    for _ in 0..300 {
        let case = strat.new_tree(&mut runner).unwrap().current();
        let r = std::panic::catch_unwind(|| check_with(&case, &mut Counts::default(), None, Some(SheetMutant::CopyNoInheritance)));
        killed += u32::from(!matches!(r, Ok(Ok(()))));
    }
    assert!(killed > 0, "CopyNoInheritance survives 300 generated cases across epochs");
    eprintln!("CopyNoInheritance: {killed} of 300 killed");
}

/// #640: a refused splice draws ids the model does not see, so a copy after it is held to P, not
/// to the predicates by id (the shared member written back before the copy).
#[test]
fn a_copy_after_a_refused_splice_is_held_to_p() {
    let case = ACase { fx: Fx::Group, variant: 4, f: vec![
        AOp::Plain(FOp::Single { pos: 0, call: FCall::Num(0), rt: None }),
        AOp::Splice { row: false, at: 0, delete: 0, lines: vec![vec![(56, 0), (38, 0)]] },
        AOp::Copy(0),
    ], noise: vec![ANoise { g: NoiseG { cell: 0, block: 0, a: 0, slot: 0 }, slot2: 0, copy: 0 }] };
    let mut counts = Counts::default();
    check(&case, &mut counts, None).unwrap();
    assert_eq!((counts.copies_ok, counts.copy_predicates_checked), (1, 0), "{counts:?}");
}

/// #722: a copy, the thread's removal, then a column delete on `Sheet1`, with a block on the
/// copy spanning both. The probe (no barriers) refuses the delete on the thread, so the case is
/// held to P: a Base without the copy would call the copy's kept `A5` cache foreign.
#[test]
fn a_copy_whose_probe_refuses_a_later_structural_op_is_held_to_p() {
    let case = ACase { fx: Fx::Thread, variant: 1, f: vec![
        AOp::Copy(0),
        AOp::Plain(FOp::Barrier(230, 0, 0)),
        AOp::Struct { sheet2: false, row: false, insert: false, at: 54, count: 0 },
    ], noise: vec![ANoise { g: NoiseG { cell: 0, block: 0, a: 0, slot: 120 }, slot2: 47, copy: 124 }] };
    let mut counts = Counts::default();
    check(&case, &mut counts, None).unwrap();
    assert_eq!((counts.copies_ok, counts.p_only, counts.copy_predicates_checked), (1, 1, 0), "{counts:?}");
}

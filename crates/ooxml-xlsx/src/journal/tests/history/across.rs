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
use crate::journal::ids::{Axis, SheetId, StepKind};
use crate::journal::op::BarrierCall;
use super::super::barrier::barrier;
use super::super::oracle1::{NameG, TableG, name_g_s, table_g_s};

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
}

const FILTER_RANGES: [&str; 3] = ["A1:C5", "A1:A5", "B2:C4"];

#[derive(Clone, Debug)]
struct ANoise {
    g: NoiseG,
    /// The write-back goes before F's op `slot2 % ...` (split blocks).
    slot2: u8,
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
        AOp::Filter(r) => Some(barrier(0, Some(FILTER_RANGES[usize::from(*r) % FILTER_RANGES.len()]), BarrierCall::SetAutofilter)),
        AOp::Struct { sheet2, row, insert, at, count } => Some(OpInput {
            sheet: usize::from(*sheet2 && at % 3 == 0),
            kind: OpKind::Structural {
                axis: axis(*row),
                kind: if *insert { StepKind::Insert } else { StepKind::Delete },
                at: u32::from(*at % 9),
                count: u32::from(count % 3 + 1),
            },
        }),
        AOp::Splice { row, at, delete, lines } => Some(OpInput {
            sheet: 0,
            kind: OpKind::Splice {
                axis: axis(*row),
                at: u32::from(*at % 9),
                delete: u32::from(delete % 3),
                values: lines
                    .iter()
                    .map(|l| l.iter().map(|(cross, v)| (u32::from(cross % 6), WriteValue::Number(f64::from(*v)))).collect())
                    .collect(),
            },
        }),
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
    /// L's record and id model for oracle 1's predicates (PR #270 round 1 m1);
    /// `None` when F holds an accepted splice (the naive model has no splice).
    rec: Option<(SideRecord, Model)>,
}

fn base_id(c: CellIndex) -> (RowId, ColId) {
    (RowId::Base(c.row + 1), ColId::Base(c.col + 1))
}

fn position(j: &Journal, sheet: usize, b: CellIndex) -> Option<CellIndex> {
    let sid = j.sheet_id(sheet);
    let (r, c) = base_id(b);
    Some(CellIndex { row: j.rows[&sid].index_of(r)?, col: j.cols[&sid].index_of(c)? })
}

fn run(p: &APlan, with_noise: bool, strict: bool, f_ok: &[bool], m: Option<SaveMutant>) -> Result<ARun, String> {
    let mut j = Journal::open(p.base.clone()).map_err(|e| format!("open: {e:?}"))?;
    j.mutant = m;
    let mut out = ARun { bytes: Vec::new(), f_results: Vec::new(), first_touch: HashMap::new(), spanning: 0, closed: 0, structural_ok: 0, epoch_ops_ok: 0, rec: None };
    let (mut model, mut model_ok, mut struct_ok) = (Model::identity(), true, false);
    let mut open_epoch: HashMap<usize, u32> = HashMap::new();
    let mut last_f = 0usize;
    // the Base cells of the noise blocks that spanned an epoch
    let mut spanned: Vec<(usize, CellIndex)> = Vec::new();
    for st in &p.steps {
        match st {
            Step::It(It::F(i, op)) => {
                let r = match j.append(Api::Native, op.clone()) {
                    Ok(_) => {
                        out.structural_ok += u32::from(matches!(op.kind, OpKind::Structural { .. } | OpKind::Splice { .. }));
                        out.epoch_ops_ok += u32::from(matches!(op.kind, OpKind::Names(_) | OpKind::Table(_) | OpKind::Barrier { call: BarrierCall::SetAutofilter, .. }));
                        match &op.kind {
                            OpKind::Structural { axis, kind, at, count } => {
                                struct_ok = true;
                                model.apply(&StructOp {
                                    sheet: op.sheet,
                                    axis: if *axis == Axis::Row { model::Axis::Row } else { model::Axis::Col },
                                    insert: matches!(kind, StepKind::Insert),
                                    at: *at,
                                    count: *count,
                                });
                            }
                            OpKind::Splice { .. } => model_ok = false,
                            _ => {}
                        }
                        None
                    }
                    Err(JournalError::Op(e)) => Some((discriminant(&e), format!("{e:?}").split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_owned())),
                    Err(e) => return Err(format!("F op {i} {op:?}: {e:?}")),
                };
                out.f_results.push(r);
                last_f = *i;
                if !with_noise {
                    let keys = j
                        .tracked_differs()
                        .into_iter()
                        .map(|(k, _)| (k.sheet, k.row, k.col))
                        .chain(j.carried.keys().map(|k| (k.sheet, k.row, k.col)))
                        .chain(j.keys.keys().filter_map(|k| match k {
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
                let pos = position(&j, b.sheet, b.base).ok_or_else(|| format!("noise cell {:?} is dead (after F op {last_f})", b.base))?;
                if *from == 0 {
                    open_epoch.insert(*blk, j.epoch.0);
                }
                for call in &b.calls[*from..*to] {
                    if let Err(e) = j.append(Api::Native, cell(b.sheet, &pos.to_string(), call.clone()))
                        && strict
                    {
                        return Err(format!("noise {pos} {call:?} refused: {e:?}"));
                    }
                }
                if *to == b.calls.len() && *from != 0 {
                    if open_epoch.remove(blk) == Some(j.epoch.0) {
                        out.closed += 1;
                    } else {
                        out.spanning += 1;
                        spanned.push((b.sheet, b.base));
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
            .filter_map(|l| match &l.op {
                Op::Structural { sheet, .. } | Op::Splice { sheet, .. } => j.sheet_index_of(*sheet),
                _ => None,
            })
            .collect();
        let (chain, full, strips) = log_calc_flags(&j, &model);
        rec.structural_calc_chain = chain;
        rec.structural_full_calc = full;
        rec.structural_strips = strips.into_iter().collect();
        rec.dead_formula_changed = j.dead_fx_changed;
        for (sheet, b) in spanned {
            let (r, c) = base_id(b);
            rec.dimension_carries.may_carry(super::super::log_test_id(&j, &model, j.sheet_id(sheet), r, c));
        }
        rec.carried_content = j
            .carried
            .iter()
            .filter(|(_, c)| c.content_seq.is_some())
            .filter(|(k, _)| j.cell_index(k).is_some())
            .map(|(k, _)| log_test_id(&j, &model, k.sheet, k.row, k.col))
            .collect();
        out.rec = Some((rec, model));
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
                It::Pre(op) => Step::Pre(i, op),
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
    let fr = run(&f_only, false, true, &[], None)?;
    let dead = dead_at_end(&f_only)?;
    let first_struct = case.f.iter().position(is_structural).unwrap_or(n);
    let pool: Vec<NCell> = if case.variant == 4 { case.fx.excluded() } else { case.fx.table() };
    let probe = Journal::open(base.clone()).map_err(|e| format!("open: {e:?}"))?;
    let mut blocks = Vec::new();
    // (first part's slot, second part's slot, block)
    let mut placed: Vec<(usize, Option<usize>, usize)> = Vec::new();
    for g in &case.noise {
        if pool.is_empty() {
            break;
        }
        let c = &pool[g.g.cell as usize % pool.len()];
        let b = at(c.a1);
        if dead.contains(&(c.sheet, b)) {
            continue;
        }
        let (r, cc) = base_id(b);
        let id: CellId = (probe.sheet_id(c.sheet), r, cc);
        let mut limit = match (case.variant, fr.first_touch.get(&id)) {
            (1 | 3, Some(_)) => continue,
            (2 | 4, Some(i)) => *i,
            _ => n,
        };
        if matches!(c.put, Some(CellCall::Formula(_))) {
            limit = limit.min(first_struct);
        }
        let base_s = scan.s.get(&(c.sheet, c.a1.to_owned())).copied();
        let calls = block_calls(c, g.g.block, g.g.a, base_s);
        let a = g.g.slot as usize % (limit + 1);
        let second = (calls.len() >= 2).then(|| a + g.slot2 as usize % (limit + 1 - a)).filter(|b2| *b2 != a);
        blocks.push(Block { sheet: c.sheet, base: b, calls });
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
    by_variant: [u32; 5],
}

fn check(case: &ACase, counts: &mut Counts, m: Option<SaveMutant>) -> Result<(), String> {
    let p = aplan(case)?;
    let strict = case.variant != 4;
    let fo = run(&APlan { steps: strip_noise(&p.steps), ..clone_plan(&p) }, false, strict, &[], m)?;
    let f_ok: Vec<bool> = fo.f_results.iter().map(Option::is_none).collect();
    let lo = run(&p, true, strict, &f_ok, m)?;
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
        if let Some((rec, model)) = &lo.rec {
            counts.predicates_checked += 1;
            if let Err(e) = predicates::check_side_in(&p.base, &lo.bytes, rec, model) {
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
        blocks: p.blocks.iter().map(|b| Block { sheet: b.sheet, base: b.base, calls: b.calls.clone() }).collect(),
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
    ]
}

fn anoise_s() -> impl Strategy<Value = ANoise> {
    (noise_s(), any::<u8>()).prop_map(|(g, slot2)| ANoise { g, slot2 })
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
            ACase { fx, variant, f, noise }
        })
}

fn n_cases() -> u32 {
    std::env::var("OOXML_J2_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(256)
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
    assert!(counts.by_variant[1..].iter().all(|&v| v > 20), "{counts:?}");
}

/// A hand mutant (R2 removed) fails the generated cases across epochs: a
/// block split over a structural op on another sheet.
#[test]
fn the_generated_cases_catch_no_r2_across_structural_ops() {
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

//! The dependency graph (ADR-0003 §3.2): precedents of every formula cell,
//! indexed by row bucket so that a seed finds its readers without scanning
//! every formula, and the fixed-point search for dependents.

use std::collections::{BTreeMap, HashMap};

use crate::census::{Census, FCell, FKind};
use crate::formula::parse::{Expr, parse};
use crate::formula::precedents::{Env, Prec, Rect};
use crate::reference::{CellRange, MAX_COLS, MAX_ROWS};

const BUCKET_ROWS: u32 = 64;
/// Rectangles spanning more buckets than this go to the `wide` list.
const MAX_BUCKETS: u32 = 64;

#[derive(Clone, Debug, Default)]
pub(crate) struct Graph {
    /// The closure of the `Everything` formulas: the same for every edit, so
    /// it is computed once and reused until a formula is added (review
    /// R3-m4: a dependent spill anchor at the top-left otherwise makes every
    /// edit walk the whole sheet).
    everything_closure: std::cell::OnceCell<Dependents>,
    /// Formula ids whose precedents are `Everything`.
    everything: Vec<usize>,
    /// (sheet, row bucket) -> (rectangle, formula id).
    buckets: BTreeMap<(usize, u32), Vec<(Rect, usize)>>,
    wide: Vec<(Rect, usize)>,
}

/// The result of a dependents search.
#[derive(Clone, Debug, Default)]
pub(crate) struct Dependents {
    /// Formula cells (ids), in discovery order.
    pub(crate) formulas: Vec<usize>,
    /// Result ranges (array, data table, current spill) of dependent anchors,
    /// with the anchor's id.
    pub(crate) results: Vec<(usize, Rect)>,
}

fn rect_of(sheet: usize, r: CellRange) -> Rect {
    Rect { sheet, r1: r.first.row, c1: r.first.col, r2: r.last.row, c2: r.last.col }
}

/// The result rects of a dependent anchor, as recorded for stripping: the
/// array/data-table range plus, for a dynamic (or `#SPILL!`-cached) anchor,
/// its own range. The forward walk ([`mark`](mark())) and the per-cell
/// `would_strip` share this; the walk additionally queues the spill area
/// ([`spill_queue_rect`]), which is never stripped.
pub(crate) fn anchor_result_rects(c: &FCell) -> Vec<Rect> {
    let mut out = Vec::new();
    if let Some(r) = c.result_range() {
        out.push(rect_of(c.sheet, r));
    }
    if (c.dynamic || c.spill_error) && let Some(r) = c.range {
        out.push(rect_of(c.sheet, r));
    }
    out
}

/// The potential spill area a dynamic (or `#SPILL!`-cached) anchor makes
/// stale, to the sheet's end (R2-M1 (1)): queued by the forward walk so
/// that readers of a future spill are dependents, and consulted by the
/// per-cell `would_strip` for the same readers.
pub(crate) fn spill_queue_rect(c: &FCell) -> Option<Rect> {
    (c.dynamic || c.spill_error).then_some(Rect {
        sheet: c.sheet,
        r1: c.at.row,
        c1: c.at.col,
        r2: MAX_ROWS - 1,
        c2: MAX_COLS - 1,
    })
}

/// Precedents of one formula cell (§2.3: `ca`, data tables and `#SPILL!`
/// give `Everything`; shared members are their master's tree translated).
pub(crate) fn precedents_of(
    env: &Env,
    census: &Census,
    c: &FCell,
    master_of: &dyn Fn(usize, u32) -> Option<usize>,
    masters: &mut HashMap<usize, Option<Expr>>,
) -> Prec {
    if c.volatile || c.spill_error || c.ambiguous_group || c.kind == FKind::DataTable {
        return Prec::Everything;
    }
    match c.kind {
        FKind::Shared { si, master: false } => {
            let Some(mid) = master_of(c.sheet, si) else { return Prec::Everything };
            let m = census.get(mid).expect("alive");
            let expr = masters.entry(mid).or_insert_with(|| parse(&m.text).ok());
            match expr {
                Some(e) => env.precedents(
                    e,
                    c.sheet,
                    i64::from(c.at.row) - i64::from(m.at.row),
                    i64::from(c.at.col) - i64::from(m.at.col),
                ),
                None => Prec::Everything,
            }
        }
        _ => match parse(&c.text) {
            Ok(e) => env.precedents(&e, c.sheet, 0, 0),
            Err(_) => Prec::Everything,
        },
    }
}

impl Graph {
    pub(crate) fn build(env: &Env, census: &Census) -> Self {
        let mut g = Graph::default();
        let mut masters = HashMap::new();
        // The first master of an `si` wins, as in LibreOffice (groups with two
        // masters are `Everything` anyway).
        let mut by_si: HashMap<(usize, u32), usize> = HashMap::new();
        for (fid, c) in census.alive() {
            if let FKind::Shared { si, master: true } = c.kind {
                by_si.entry((c.sheet, si)).or_insert(fid);
            }
        }
        let lookup = |sheet: usize, si: u32| by_si.get(&(sheet, si)).copied();
        for (fid, c) in census.alive() {
            let p = precedents_of(env, census, c, &lookup, &mut masters);
            g.add(fid, p);
        }
        g
    }

    /// Drops the cached closure of the `Everything` formulas, which a removed
    /// formula may have been part of.
    pub(crate) fn forget_everything_closure(&mut self) {
        self.everything_closure = std::cell::OnceCell::new();
    }

    pub(crate) fn add(&mut self, fid: usize, p: Prec) {
        self.everything_closure = std::cell::OnceCell::new();
        match p {
            Prec::Everything => self.everything.push(fid),
            Prec::Cells(rects) => {
                for r in rects {
                    let (b1, b2) = (r.r1 / BUCKET_ROWS, r.r2 / BUCKET_ROWS);
                    if b2 - b1 >= MAX_BUCKETS {
                        self.wide.push((r, fid));
                    } else {
                        for b in b1..=b2 {
                            self.buckets.entry((r.sheet, b)).or_default().push((r, fid));
                        }
                    }
                }
            }
        }
    }

    /// Every formula (transitively) reading a seed, plus result ranges.
    /// Removed formulas (dead ids) are skipped.
    pub(crate) fn dependents(&self, census: &Census, seeds: Vec<Rect>) -> Dependents {
        let base = self.everything_closure.get_or_init(|| {
            let mut seen = vec![false; census.cells.len()];
            let mut out = Dependents::default();
            let mut queue = Vec::new();
            for &fid in &self.everything {
                mark(census, fid, &mut seen, &mut out, &mut queue);
            }
            self.walk(census, &mut seen, &mut out, queue);
            out
        });
        let mut seen = vec![false; census.cells.len()];
        for &fid in &base.formulas {
            seen[fid] = true;
        }
        let mut out = Dependents {
            formulas: base.formulas.iter().copied().filter(|f| census.get(*f).is_some()).collect(),
            results: base.results.iter().copied().filter(|(f, _)| census.get(*f).is_some()).collect(),
        };
        self.walk(census, &mut seen, &mut out, seeds);
        out
    }

    fn walk(&self, census: &Census, seen: &mut [bool], out: &mut Dependents, mut queue: Vec<Rect>) {
        while let Some(seed) = queue.pop() {
            let (b1, b2) = (seed.r1 / BUCKET_ROWS, seed.r2 / BUCKET_ROWS);
            let mut hits = Vec::new();
            for (_, v) in self.buckets.range((seed.sheet, b1)..=(seed.sheet, b2)) {
                hits.extend(v.iter().filter(|(r, fid)| !seen[*fid] && r.intersects(&seed)).map(|(_, f)| *f));
            }
            hits.extend(self.wide.iter().filter(|(r, fid)| !seen[*fid] && r.intersects(&seed)).map(|(_, f)| *f));
            for fid in hits {
                mark(census, fid, seen, out, &mut queue);
            }
        }
    }
}

/// Adds a dependent formula and seeds what it makes stale.
fn mark(census: &Census, fid: usize, seen: &mut [bool], out: &mut Dependents, queue: &mut Vec<Rect>) {
    if seen[fid] {
        return;
    }
    let Some(c) = census.get(fid) else { return };
    seen[fid] = true;
    out.formulas.push(fid);
    queue.push(Rect::cell(c.sheet, c.at.row, c.at.col));
    for r in anchor_result_rects(c) {
        out.results.push((fid, r));
    }
    if let Some(r) = c.result_range() {
        queue.push(rect_of(c.sheet, r));
    }
    // R2-M1 (1): the potential spill area, to the sheet's end.
    if let Some(r) = spill_queue_rect(c) {
        queue.push(r);
    }
}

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
    /// The writer index for backward walks (ADR-0024 C3b `would_strip`):
    /// built on first use and dropped whenever the census or the graph
    /// changes (with the `Everything` closure, and by
    /// [`forget_reverse`](Self::forget_reverse)).
    reverse: std::cell::OnceCell<Reverse>,
}

/// Where each formula writes, for walking precedents backwards: the
/// formula's own cell, its result range and, for a dynamic (or
/// `#SPILL!`-cached) anchor, its potential spill area — exactly the rects
/// [`mark`](mark()) queues, so that a precedent rect finds the formulas the
/// forward walk would reach it from. Indexed by row bucket like the
/// forward index; plus the first master of each shared `si`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Reverse {
    by_si: HashMap<(usize, u32), usize>,
    buckets: BTreeMap<(usize, u32), Vec<(Rect, usize)>>,
    wide: Vec<(Rect, usize)>,
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Test-only work counter for `would_strip` (C3b): formulas the
    /// backward walk visits, writer-index entries it examines, and formulas
    /// the forward walks mark.
    pub(crate) static CONE_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[inline]
fn count_work(_n: usize) {
    #[cfg(any(test, feature = "test-support"))]
    CONE_WORK.with(|w| w.set(w.get() + _n));
}

impl Reverse {
    fn build(census: &Census) -> Self {
        let mut rev = Reverse::default();
        for (fid, c) in census.alive() {
            if let FKind::Shared { si, master: true } = c.kind {
                rev.by_si.entry((c.sheet, si)).or_insert(fid);
            }
            let mut put = |r: Rect| {
                let (b1, b2) = (r.r1 / BUCKET_ROWS, r.r2 / BUCKET_ROWS);
                if b2 - b1 >= MAX_BUCKETS {
                    rev.wide.push((r, fid));
                } else {
                    for b in b1..=b2 {
                        rev.buckets.entry((r.sheet, b)).or_default().push((r, fid));
                    }
                }
            };
            put(Rect::cell(c.sheet, c.at.row, c.at.col));
            if let Some(r) = c.result_range() {
                put(rect_of(c.sheet, r));
            }
            if let Some(r) = spill_queue_rect(c) {
                put(r);
            }
        }
        rev
    }

    /// The first master of `si` on `sheet` (as in [`Graph::build`]).
    pub(crate) fn master_of(&self, sheet: usize, si: u32) -> Option<usize> {
        self.by_si.get(&(sheet, si)).copied()
    }

    /// Every formula writing into `r` (its cell, result range or spill
    /// area intersects `r`); may repeat an id.
    fn writers(&self, r: &Rect, mut f: impl FnMut(usize)) {
        let (b1, b2) = (r.r1 / BUCKET_ROWS, r.r2 / BUCKET_ROWS);
        for (_, v) in self.buckets.range((r.sheet, b1)..=(r.sheet, b2)) {
            count_work(v.len());
            v.iter().filter(|(w, _)| w.intersects(r)).for_each(|&(_, fid)| f(fid));
        }
        count_work(self.wide.len());
        self.wide.iter().filter(|(w, _)| w.intersects(r)).for_each(|&(_, fid)| f(fid));
    }

    /// [`writers`](Self::writers), collected.
    pub(crate) fn writers_of(&self, r: &Rect, out: &mut Vec<usize>) {
        self.writers(r, |f| out.push(f));
    }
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
    /// Every edge by the formula's position (dead formulas skipped), sorted:
    /// the dependency graph as oracle 13 compares it, whole.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn dump(&self, census: &Census) -> String {
        let at = |fid: usize| census.get(fid).map(|c| format!("{}!{}", c.sheet, c.at));
        let mut edges: Vec<String> = Vec::new();
        for (r, fid) in self.buckets.values().flatten().chain(self.wide.iter()) {
            if let Some(a) = at(*fid) {
                edges.push(format!("{r:?} <- {a}"));
            }
        }
        edges.sort();
        edges.dedup();
        let mut every: Vec<String> = self.everything.iter().filter_map(|f| at(*f)).collect();
        every.sort();
        every.dedup();
        format!("everything {every:?} edges {edges:?}")
    }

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
        self.forget_reverse();
    }

    /// Drops the writer index (C3b), which any change to a formula's
    /// position, kind or range makes stale.
    pub(crate) fn forget_reverse(&mut self) {
        self.reverse = std::cell::OnceCell::new();
    }

    /// The writer index, built on first use.
    pub(crate) fn reverse(&self, census: &Census) -> &Reverse {
        self.reverse.get_or_init(|| Reverse::build(census))
    }

    /// The backward cone of `starts` (ADR-0024 C3b): every formula some
    /// start reads transitively, through a cell, a result range or a spill
    /// area — the formulas a forward walk can pass through on its way to a
    /// start. An `Everything` formula is included but not expanded: it is
    /// a dependent of every walk whatever it reads. As a mask over formula
    /// ids for [`dependents_within`](Self::dependents_within). Cost is the
    /// cone's formulas, each parsed once, and one writer-index lookup per
    /// precedent rectangle.
    pub(crate) fn cone(&self, env: &Env, census: &Census, starts: &[usize]) -> Vec<bool> {
        let rev = self.reverse(census);
        let lookup = |sheet: usize, si: u32| rev.master_of(sheet, si);
        let mut masters = HashMap::new();
        let mut inside = vec![false; census.cells.len()];
        let mut stack = Vec::new();
        for &fid in starts {
            if census.get(fid).is_some() && !inside[fid] {
                inside[fid] = true;
                stack.push(fid);
            }
        }
        while let Some(fid) = stack.pop() {
            count_work(1);
            let c = census.get(fid).expect("alive");
            let Prec::Cells(rects) = precedents_of(env, census, c, &lookup, &mut masters) else { continue };
            for r in &rects {
                rev.writers(r, |w| {
                    if !inside[w] && census.get(w).is_some() {
                        inside[w] = true;
                        stack.push(w);
                    }
                });
            }
        }
        inside
    }

    /// [`dependents`](Self::dependents) restricted to the formulas in
    /// `scope` (a [`cone`](Self::cone)): equal to `dependents(seeds)` on
    /// every formula of the cone, since every forward path into the cone
    /// runs inside it (or starts at an `Everything` formula in it).
    pub(crate) fn dependents_within(&self, census: &Census, seeds: Vec<Rect>, scope: &[bool]) -> Dependents {
        // Out-of-scope formulas count as already seen, so the walk never
        // marks them.
        let mut seen: Vec<bool> = scope.iter().map(|s| !s).collect();
        let mut out = Dependents::default();
        let mut queue = Vec::new();
        for &fid in &self.everything {
            mark(census, fid, &mut seen, &mut out, &mut queue);
        }
        queue.extend(seeds);
        self.walk(census, &mut seen, &mut out, queue);
        out
    }

    /// Some formula depends on everything.
    pub(crate) fn has_everything(&self) -> bool {
        !self.everything.is_empty()
    }

    pub(crate) fn add(&mut self, fid: usize, p: Prec) {
        self.everything_closure = std::cell::OnceCell::new();
        self.forget_reverse();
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
    count_work(1);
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

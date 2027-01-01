//! `move_range` in the Journal (ADR-0041 § 3): an epoch-closing op.
//!
//! The shadow's own call validates and applies (a refusal is the sequential call's and changes
//! nothing). The Journal keeps the call's `StructuralCalc` by seq, ends the echoes of the cells of
//! `S ∪ D` and of the formulas the call rewrote, marks as written every position of `S ∪ D` that has
//! a cell before or after and every cell whose formula was rewritten (content and, when the workbook
//! is style-sensitive, style marks), and closes every open snapshot. Row and column ids do not change.

use std::collections::BTreeSet;

use super::ids::Epoch;
use super::op::{Key, Op, OpInput, OpKind};
use super::state::state_of;
use super::{Accepted, Carry, CellKey, Fast, Journal, JournalError};
use crate::error::Error;
use crate::reference::CellIndex;
use crate::CellRange;

fn inside(r: CellRange, at: CellIndex) -> bool {
    (r.first.row..=r.last.row).contains(&at.row) && (r.first.col..=r.last.col).contains(&at.col)
}

/// `at` moved by the offsets, `None` if it leaves the sheet.
fn shifted_at(at: CellIndex, rows: i32, cols: i32) -> Option<CellIndex> {
    let row = u32::try_from(i64::from(at.row) + i64::from(rows)).ok().filter(|r| *r < crate::reference::MAX_ROWS)?;
    let col = u32::try_from(i64::from(at.col) + i64::from(cols)).ok().filter(|c| *c < crate::reference::MAX_COLS)?;
    Some(CellIndex { row, col })
}

/// `range` moved by the offsets, `None` if it leaves the sheet.
fn shifted(range: CellRange, rows: i32, cols: i32) -> Option<CellRange> {
    Some(CellRange { first: shifted_at(range.first, rows, cols)?, last: shifted_at(range.last, rows, cols)? })
}

impl Journal {
    /// Runs a move on the shadow. `Ok(None)`: a zero offset, which the call takes as a no-op (not
    /// logged); `Err(Op)`: the call's refusal, nothing changed.
    pub(super) fn accept_move(&mut self, input: &OpInput, seq: u64) -> std::result::Result<Option<Accepted>, JournalError> {
        let OpKind::MoveRange { range, rows, cols, translate } = input.kind else {
            unreachable!("accept_move is called for move ops");
        };
        let internal = |source| JournalError::Internal { seq, source };
        // an inverted range is the caller's error: refuse before `cells_in_range` reads it (#907)
        crate::sheet_ops::grid::move_ref::MoveSpec::check_range(range).map_err(JournalError::Op)?;
        let sheet = input.sheet;
        // no-op, or a destination off the sheet (the call refuses it): the sequential call alone
        let moved_block = shifted(range, rows, cols).filter(|_| rows != 0 || cols != 0);
        let Some(d) = moved_block else {
            return match super::op::apply_seq(&mut self.shadow, input) {
                Ok(()) if rows == 0 && cols == 0 => {
                    self.shadow.take_structural_calc();
                    Ok(None)
                }
                Ok(()) => Err(internal(Error::Malformed("a move off the sheet was accepted".into()))),
                Err(e) if self.shadow.check_poisoned().is_err() => Err(internal(e)),
                Err(e) => Err(JournalError::Op(e)),
            };
        };
        // the positions of `S ∪ D` with a cell before, and where `S`'s cells will be after
        let existing: BTreeSet<CellIndex> = {
            let ws = self.shadow.worksheet_by_index(sheet).map_err(JournalError::Op)?;
            let mut set = BTreeSet::new();
            for block in [range, d] {
                for cell in ws.cells_in_range(block) {
                    set.insert(cell.map_err(JournalError::Op)?.index());
                }
            }
            set
        };
        let arriving = existing.iter().filter(|&&at| inside(range, at)).filter_map(|&at| shifted_at(at, rows, cols));
        let targets: Vec<CellIndex> = existing.iter().copied().chain(arriving).collect::<BTreeSet<_>>().into_iter().collect();
        let sid = self.sheets[sheet];
        let sensitive = self.shadow.style_sensitive().map_err(JournalError::Op)?;
        let fresh = self.target_snapshots(sheet, &targets, seq);
        let formula_before = self.formula_echo_texts().map_err(internal)?;
        // the call re-parses the sheets it rewrites: C7 keeps reading the Base tags (#665, #669)
        let tags = self.edited_cell_tags().map_err(internal)?;
        let axis_tags = self.edited_axis_tags().map_err(internal)?;
        let report = match self.shadow.worksheet_by_index(sheet).and_then(|mut ws| ws.move_range(range, rows, cols, translate)) {
            Ok(r) => r,
            Err(e) if self.shadow.check_poisoned().is_err() => return Err(internal(e)),
            Err(e) => return Err(JournalError::Op(e)),
        };
        let fresh = fresh.ok_or_else(|| internal(Error::Malformed("a move was accepted, its cells unread".into())))?;
        if let Some(c) = self.shadow.take_structural_calc() {
            let c = self.calc_by_id(c);
            self.calcs.insert(seq, c);
        }
        for (k, tag) in tags {
            self.rename_tags.entry(k).or_insert(tag);
        }
        for (s, a) in axis_tags {
            for (i, tag) in a.rows {
                self.rename_row_tags.entry((s, self.rows[&s].id_at(i))).or_insert(tag);
            }
            for (i, tag) in a.cols {
                self.rename_col_tags.entry((s, self.cols[&s].id_at(i))).or_insert(tag);
            }
        }
        // §6.1: the echoes of the cells of `S ∪ D` end at the move (moved content carries none), and
        // so do those of the session formulas the call rewrote
        let ended: Vec<Key> = self
            .keys
            .keys()
            .filter(|k| {
                let Key::Cell { sheet: s, row, col, .. } = k else { return false };
                let at = self.rows.get(s).and_then(|v| v.index_of(*row)).zip(self.cols.get(s).and_then(|v| v.index_of(*col)));
                *s == sid && at.is_some_and(|(row, col)| inside(range, CellIndex { row, col }) || inside(d, CellIndex { row, col }))
            })
            .copied()
            .collect();
        for k in ended {
            self.end_echo(&k, seq);
        }
        self.end_rewritten_echoes(&formula_before, seq).map_err(internal)?;
        // the changed set: `S ∪ D`'s positions with a cell before or after, then the rewritten cells
        self.tracked.extend(fresh);
        for &at in &targets {
            let key = self.cell_key(sheet, at);
            let t = self.tracked.get_mut(&key).expect("a target is tracked");
            t.differs = true;
            t.content_seq = Some(seq);
            if sensitive {
                t.style_seqs.push(seq);
            }
        }
        let mut untouched: Vec<(CellKey, Option<u32>)> = Vec::new();
        let rewritten: BTreeSet<(usize, CellIndex)> = report
            .rewritten
            .iter()
            .filter_map(|l| {
                let at = CellIndex::parse(l.location.strip_suffix(" formula")?).ok()?;
                let sheet = self.shadow.sheets.iter().position(|s| s.part.as_deref() == Some(l.part.as_str()))?;
                Some((sheet, at))
            })
            .collect();
        for (s, at) in rewritten {
            if s == sheet && targets.binary_search(&at).is_ok() {
                continue;
            }
            let key = self.cell_key(s, at);
            if let Some(t) = self.tracked.get_mut(&key) {
                t.differs = true;
                t.content_seq = Some(seq);
                if sensitive {
                    t.style_seqs.push(seq);
                }
            } else if let Some(c) = self.carried.get_mut(&key) {
                c.content_seq = Some(seq);
                if sensitive {
                    c.style_seq = Some(seq);
                }
            } else {
                // a Base cell: a rewrite changes neither its formula-ness nor its `s`
                let state = self
                    .shadow
                    .snapshot_cell(s, at)
                    .and_then(|snap| state_of(&mut self.shadow, s, at, snap.node()))
                    .map_err(internal)?;
                untouched.push((key, state.present.then_some(state.s)));
            }
        }
        self.close_epoch(sid);
        self.epoch = Epoch(self.epoch.0 + 1);
        for (key, base_s) in untouched {
            self.carried.insert(key, Carry { content_seq: Some(seq), base_formula: true, style_seq: sensitive.then_some(seq), base_s });
        }
        self.keys.entry(Key::Barrier(seq)).or_default().push(seq);
        let (rows_of, cols_of) = (&self.rows[&sid], &self.cols[&sid]);
        let id = |a: CellIndex| (rows_of.id_at(a.row), cols_of.id_at(a.col));
        Ok(Some(Accepted {
            fast: Fast::default(),
            op: Op::MoveRange { sheet: sid, first: id(range.first), last: id(range.last), rows, cols, translate },
            targets: Vec::new(),
            snapshot_failed: false,
            applied: true,
            style_sensitive: false,
        }))
    }
}

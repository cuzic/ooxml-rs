//! The Journal's View reads (ADR-0024 §6.1, §6.3, §4.3): echo, the F12
//! style reads and `dimension`.
//!
//! Echo bookkeeping: the key index (`keys`) lists the seqs that wrote a key;
//! `echo_ends` maps `(key, seq)` to the seq of the op that ended that op's
//! echo. A later write to the same key ends the earlier one's echo (per
//! style group, so a style patch ends no value echo and `set_fill` ends no
//! `font` echo). J2 ends echoes by id death and by structural ops through
//! [`Journal::end_echo`]; J3's `truncate(t)` clears every end with a seq
//! above `t`, which is why the ending op's seq is what is stored.

use std::collections::HashMap;

use super::op::{Api, CellCall, ColCall, Field, Key, Op, Origin, RowCall, SpliceStep, WriteValue};
use super::{CellKey, Journal, JournalError};
use crate::error::Result;
use crate::reference::{CellIndex, CellRange};
use crate::{Border, Fill, Font, Protection};

/// The index of a cell's style as the View may show it (F12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleRead {
    /// An `xf` of the Base, in the Base's numbering.
    Base(u32),
    /// An `xf` made in this session: it has no index until a save.
    Session,
}

/// A cell's style resolved to its parts (§6.1): all that an adapter needs.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedStyle {
    pub(crate) num_fmt: Option<String>,
    pub(crate) font: Option<Font>,
    pub(crate) fill: Option<Fill>,
    pub(crate) border: Option<Border>,
    pub(crate) alignment: Vec<(String, String)>,
    pub(crate) protection: Option<Protection>,
}

/// What an echo returns: the caller's input for that key, as given.
#[derive(Clone, Debug)]
pub enum Echo<'a> {
    Cell(&'a CellCall),
    Write(&'a WriteValue),
    Row(&'a RowCall),
    Col(&'a ColCall),
}

/// The caller's input for one key, owned (an [`Echo`] that outlives its op).
#[derive(Clone, Debug)]
pub(crate) enum EchoValue {
    Cell(Box<CellCall>),
    Write(WriteValue),
    Row(RowCall),
    Col(ColCall),
}

impl EchoValue {
    pub(crate) fn as_echo(&self) -> Echo<'_> {
        match self {
            EchoValue::Cell(c) => Echo::Cell(c.as_ref()),
            EchoValue::Write(w) => Echo::Write(w),
            EchoValue::Row(r) => Echo::Row(r),
            EchoValue::Col(c) => Echo::Col(c),
        }
    }
}

impl From<Echo<'_>> for EchoValue {
    fn from(e: Echo<'_>) -> Self {
        match e {
            Echo::Cell(c) => EchoValue::Cell(Box::new(c.clone())),
            Echo::Write(w) => EchoValue::Write(w.clone()),
            Echo::Row(r) => EchoValue::Row(r.clone()),
            Echo::Col(c) => EchoValue::Col(c.clone()),
        }
    }
}

/// An echo kept across a save (§10.1): `seq` is the op that wrote the key,
/// at or below the commit mark; the op itself is in the Base now.
#[derive(Clone, Debug)]
pub struct EchoRecord {
    pub(crate) seq: u64,
    pub(crate) api: Api,
    pub(crate) value: EchoValue,
}

impl Journal {
    /// The key index and the ends as the commit mark leaves them: each
    /// record's key lists the record's `seq`, nothing has ended.
    pub(super) fn seed_keys(&mut self, replay: bool) {
        self.keys.clear();
        self.echo_ends.clear();
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = replay;
        #[cfg(any(test, feature = "test-support"))]
        if replay && self.is_mutant(super::commit::SaveMutant::ReplayDropsRecords) {
            return;
        }
        for (key, r) in &self.records {
            self.keys.insert(*key, vec![r.seq]);
        }
    }

    /// §10.1: the records the save leaves. Each key whose echo is live
    /// keeps its input (an older record is carried over); an ended echo is
    /// dropped. Reads only: the save installs the result after it cannot fail.
    pub(super) fn compact_records(&self) -> HashMap<Key, EchoRecord> {
        #[cfg(any(test, feature = "test-support"))]
        if self.is_mutant(super::commit::SaveMutant::FoldOriginsAtCompaction) {
            return HashMap::new();
        }
        #[cfg(any(test, feature = "test-support"))]
        let keep_ended = self.is_mutant(super::commit::SaveMutant::SaveKeepsEndedRecord);
        #[cfg(not(any(test, feature = "test-support")))]
        let keep_ended = false;
        let mut out = HashMap::new();
        for (key, list) in &self.keys {
            let seq = if keep_ended { list.last().copied() } else { self.live_echo_seq(key) };
            let Some(seq) = seq else { continue };
            let rec = if seq <= self.commit_mark {
                #[cfg(any(test, feature = "test-support"))]
                let drop = self.is_mutant(super::commit::SaveMutant::DropRecordsAtCompaction);
                #[cfg(not(any(test, feature = "test-support")))]
                let drop = false;
                if drop { None } else { self.records.get(key).filter(|r| r.seq == seq).cloned() }
            } else {
                self.echo_at(key, seq).map(|e| EchoRecord {
                    seq,
                    api: self.log_api(seq).unwrap_or(Api::Native),
                    value: e.into(),
                })
            };
            if let Some(rec) = rec {
                out.insert(*key, rec);
            }
        }
        out
    }

    fn log_api(&self, seq: u64) -> Option<Api> {
        let i = self.log.binary_search_by_key(&seq, |o| o.seq).ok()?;
        let Origin::Session { api, .. } = self.log[i].origin;
        Some(api)
    }

    /// Appends `seq` to the key's list and ends the echo of the key's
    /// previous writer, if it was still live.
    pub(super) fn push_key(&mut self, key: Key, seq: u64) {
        if self.quiet_keys {
            return;
        }
        let list = self.keys.entry(key).or_default();
        if let Some(&prev) = list.last() {
            #[cfg(any(test, feature = "test-support"))]
            let per_cell = self.mutant_echo_per_cell;
            #[cfg(not(any(test, feature = "test-support")))]
            let per_cell = false;
            if !per_cell {
                self.echo_ends.entry((key, prev)).or_insert(seq);
            }
        }
        list.push(seq);
        #[cfg(any(test, feature = "test-support"))]
        if self.mutant_echo_per_cell
            && let Key::Cell { sheet, row, col, .. } = key
        {
            // mutant: a write ends the echo of every group of the cell
            for field in ALL_FIELDS {
                let k = Key::Cell { sheet, row, col, field };
                if let Some(prev) = self.keys.get(&k).and_then(|l| l.iter().rev().find(|&&q| q != seq)).copied() {
                    self.echo_ends.entry((k, prev)).or_insert(seq);
                }
            }
        }
    }

    /// The echo of `key`'s live writers ends with op `by`: a barrier op that
    /// changed the cell (`accept_barrier`); in J2, id death and a structural
    /// op rewriting a session formula (§6.1).
    pub(super) fn end_echo(&mut self, key: &Key, by: u64) {
        for &q in self.keys.get(key).map_or(&[][..], Vec::as_slice) {
            self.echo_ends.entry((*key, q)).or_insert(by);
        }
    }

    /// §6.1: the echoes of every key whose row or column id is in `dead` end
    /// with op `by` (the structural op that killed the id).
    pub(super) fn end_dead_echoes(
        &mut self,
        sheet: super::ids::SheetId,
        axis: super::ids::Axis,
        dead: &[super::ids::Run],
        by: u64,
    ) {
        use super::ids::Axis;
        #[cfg(any(test, feature = "test-support"))]
        if self.splice_mutant() == Some(super::splice::SpliceMutant::EchoKeptOnDeath) {
            return;
        }
        let killed: Vec<Key> = self
            .keys
            .keys()
            .filter(|k| match (k, axis) {
                (Key::Cell { sheet: s, row, .. }, Axis::Row) => *s == sheet && dead.iter().any(|r| r.has(*row)),
                (Key::Cell { sheet: s, col, .. }, Axis::Col) => *s == sheet && dead.iter().any(|r| r.has(*col)),
                (Key::Row { sheet: s, id, .. }, Axis::Row) => *s == sheet && dead.iter().any(|r| r.has(*id)),
                (Key::Col { sheet: s, id, .. }, Axis::Col) => *s == sheet && dead.iter().any(|r| r.has(*id)),
                _ => false,
            })
            .copied()
            .collect();
        for k in killed {
            self.end_echo(&k, by);
        }
    }

    /// The session formulas whose echo is live, with the shadow's formula
    /// text now: the keys whose live echo is a formula write, session ops and
    /// records alike (§6.1, owner decision 2).
    pub(super) fn formula_echo_texts(&mut self) -> Result<Vec<(Key, Option<String>)>> {
        let keys: Vec<Key> = self
            .keys
            .keys()
            .filter(|k| matches!(k, Key::Cell { field: Field::Content, .. }) && self.echoes_a_formula(k))
            .copied()
            .collect();
        let mut out = Vec::with_capacity(keys.len());
        for k in keys {
            let text = self.formula_text_of(&k)?;
            out.push((k, text));
        }
        Ok(out)
    }

    /// Does the live echo of `key` come from a formula write?
    pub(super) fn echoes_a_formula(&self, key: &Key) -> bool {
        matches!(
            self.echo_settled(key),
            Some(
                Echo::Cell(CellCall::Formula(_) | CellCall::DynamicFormula(_) | CellCall::ArrayFormula { .. } | CellCall::FormulaWithFormat(..))
                    | Echo::Write(WriteValue::Formula(_))
            )
        )
    }

    /// The formula text the shadow holds at the cell `key` names: `None` when
    /// the row, column or sheet is no longer on its axis.
    fn formula_text_of(&mut self, key: &Key) -> Result<Option<String>> {
        let Key::Cell { sheet, row, col, .. } = key else {
            return Ok(None);
        };
        let (Some(si), Some(r), Some(c)) = (
            self.sheet_index_of(*sheet),
            self.rows.get(sheet).and_then(|v| v.index_of(*row)),
            self.cols.get(sheet).and_then(|v| v.index_of(*col)),
        ) else {
            return Ok(None);
        };
        let ws = self.shadow.worksheet_by_index(si)?;
        Ok(ws.cell(r, c)?.and_then(|cell| cell.formula()))
    }

    /// §6.1: after a structural op, the echo of a session formula whose text
    /// in the shadow changed ends with op `by`.
    pub(super) fn end_rewritten_echoes(&mut self, before: &[(Key, Option<String>)], by: u64) -> Result<()> {
        #[cfg(any(test, feature = "test-support"))]
        if self.splice_mutant() == Some(super::splice::SpliceMutant::EchoKeptOnRewrite) {
            return Ok(());
        }
        for (key, was) in before {
            let now = self.formula_text_of(key)?;
            // an id that died ended with its death, not here
            if now.is_some() && now != *was {
                self.end_echo(key, by);
            }
        }
        Ok(())
    }

    /// Every View read's entry, as `read_normalized`'s (§10.3): refuse a
    /// broken Journal, then settle a stale or poisoned shadow by replay, so
    /// a read right after a panic part-way through a write is the pre-panic
    /// read (the key index included: an interrupted append may have pushed
    /// keys for a seq it never logged).
    fn enter_read(&mut self) -> std::result::Result<(), JournalError> {
        #[cfg(any(test, feature = "test-support"))]
        if self.mutant_view_no_settle {
            return Ok(());
        }
        if self.broken {
            return Err(JournalError::Broken { at: self.commit_mark });
        }
        self.settle()
    }

    /// The seq whose input `key` echoes: the newest writer whose echo has
    /// not ended (`None`: read the normalized form).
    pub fn echo_seq(&mut self, key: &Key) -> std::result::Result<Option<u64>, JournalError> {
        self.enter_read()?;
        Ok(self.live_echo_seq(key))
    }

    pub fn live_echo_seq(&self, key: &Key) -> Option<u64> {
        self.keys
            .get(key)?
            .iter()
            .rev()
            .find(|&&q| !self.echo_ends.contains_key(&(*key, q)))
            .copied()
    }

    /// The echo of `key`: the caller's input for that key (a `write_cells`
    /// item for its cell), as it gave it. An op R1 skipped echoes too.
    pub fn echo(&mut self, key: &Key) -> std::result::Result<Option<Echo<'_>>, JournalError> {
        self.enter_read()?;
        Ok(self.echo_settled(key))
    }

    fn echo_settled(&self, key: &Key) -> Option<Echo<'_>> {
        let seq = self.live_echo_seq(key)?;
        if seq <= self.commit_mark {
            // an echo record of the Base's session (§10.1)
            return self.records.get(key).filter(|r| r.seq == seq).map(|r| r.value.as_echo());
        }
        self.echo_at(key, seq)
    }

    /// The input `seq` gave `key`, from the live raw input.
    fn echo_at(&self, key: &Key, seq: u64) -> Option<Echo<'_>> {
        let raw = self.raw_input.get(&seq)?;
        let i = self.log.binary_search_by_key(&seq, |o| o.seq).ok()?;
        use super::op::OpKind;
        Some(match (&raw.kind, &self.log[i].op) {
            (OpKind::Cell { call, .. }, _) => Echo::Cell(call),
            (OpKind::WriteCells { cells: items, .. }, Op::WriteCells { cells, .. }) => {
                let Key::Cell { row, col, .. } = key else {
                    return None;
                };
                // one item per cell (a duplicate cell is rejected by the call)
                let at = cells.iter().rposition(|(r, c, _)| (r, c) == (row, col))?;
                Echo::Write(&items[at].1)
            }
            (OpKind::Splice { values, .. }, Op::Splice { steps, .. }) => {
                let Key::Cell { row, col, .. } = key else {
                    return None;
                };
                let cells = steps.iter().find_map(|s| match s {
                    SpliceStep::Write { cells, .. } => Some(cells),
                    SpliceStep::Structural { .. } => None,
                })?;
                let i = cells.iter().rposition(|(r, c, _)| (r, c) == (row, col))?;
                // the write cells are the input's values, row-major
                Echo::Write(&values.iter().flatten().nth(i)?.1)
            }
            (OpKind::Row { call, .. }, _) => Echo::Row(call),
            (OpKind::Cols { call, .. }, _) => Echo::Col(call),
            _ => return None,
        })
    }

    /// F12: the cell's `xf` index, only when it names a Base item. `None`
    /// for a missing cell.
    pub fn style_index(
        &mut self,
        sheet: usize,
        at: CellIndex,
    ) -> std::result::Result<Option<StyleRead>, JournalError> {
        self.enter_read()?;
        self.style_index_settled(sheet, at).map_err(JournalError::Op)
    }

    fn style_index_settled(&mut self, sheet: usize, at: CellIndex) -> Result<Option<StyleRead>> {
        let ws = self.shadow.worksheet_by_index(sheet)?;
        let Some(i) = ws.effective_cell_style_index(at.row, at.col)? else {
            return Ok(None);
        };
        #[cfg(any(test, feature = "test-support"))]
        if self.mutant_expose_session_xf {
            return Ok(Some(StyleRead::Base(i)));
        }
        Ok(Some(if i < self.base_counts.cell_xfs {
            StyleRead::Base(i)
        } else {
            StyleRead::Session
        }))
    }

    /// F12: the cell's style resolved to its parts, with no index. `None`
    /// for a missing cell.
    pub fn resolved_style(
        &mut self,
        sheet: usize,
        at: CellIndex,
    ) -> std::result::Result<Option<ResolvedStyle>, JournalError> {
        self.enter_read()?;
        self.resolved_style_settled(sheet, at).map_err(JournalError::Op)
    }

    fn resolved_style_settled(&mut self, sheet: usize, at: CellIndex) -> Result<Option<ResolvedStyle>> {
        let mut ws = self.shadow.worksheet_by_index(sheet)?;
        if ws.effective_cell_style_index(at.row, at.col)?.is_none() {
            return Ok(None);
        }
        Ok(Some(ResolvedStyle {
            num_fmt: ws.number_format(at.row, at.col)?,
            font: ws.cell_font(at.row, at.col)?,
            fill: ws.cell_fill(at.row, at.col)?,
            border: ws.cell_border(at.row, at.col)?,
            alignment: ws.cell_alignment(at.row, at.col)?,
            protection: ws.cell_protection(at.row, at.col)?,
        }))
    }

    /// ADR-0039 G-R1: the cells' styles per group, row-major; `None` for a
    /// missing cell. No index is exposed (F12).
    pub fn cell_styles(
        &mut self,
        sheet: usize,
        range: crate::CellRange,
    ) -> std::result::Result<Vec<Option<crate::CellStyleRead>>, JournalError> {
        self.enter_read()?;
        (|| {
            let Some(range) = crate::read_range::ordered(range)? else { return Ok(Vec::new()) };
            let area = u64::from(range.last.col - range.first.col + 1) * u64::from(range.last.row - range.first.row + 1);
            let limit = crate::ReadOptions::default().max_cells;
            if area > limit {
                return Err(crate::Error::RangeTooLarge { cells: area, limit });
            }
            let mut ws = self.shadow.worksheet_by_index(sheet)?;
            let mut out = Vec::with_capacity(area as usize);
            // one read per distinct `xf` (the index never leaves this function)
            let mut by_xf = std::collections::HashMap::new();
            for row in range.first.row..=range.last.row {
                for col in range.first.col..=range.last.col {
                    let Some(i) = ws.effective_cell_style_index(row, col)? else {
                        out.push(None);
                        continue;
                    };
                    if let std::collections::hash_map::Entry::Vacant(e) = by_xf.entry(i) {
                        e.insert(ws.style_read_of(i)?);
                    }
                    out.push(Some(by_xf[&i].clone()));
                }
            }
            Ok(out)
        })()
        .map_err(JournalError::Op)
    }

    /// ADR-0039 M2 S-R: the style of `cellXfs[0]`, what openpyxl gives a cell that
    /// is not stored (the index never leaves this function).
    pub(crate) fn default_cell_style(&mut self, sheet: usize) -> std::result::Result<crate::CellStyleRead, JournalError> {
        self.enter_read()?;
        (|| self.shadow.worksheet_by_index(sheet)?.style_read_of(0))().map_err(JournalError::Op)
    }

    /// ADR-0039 D: the row's default format per group; `None` without `customFormat`.
    pub(crate) fn row_style(&mut self, sheet: usize, row: u32) -> std::result::Result<Option<crate::CellStyleRead>, JournalError> {
        self.enter_read()?;
        (|| {
            let mut ws = self.shadow.worksheet_by_index(sheet)?;
            match ws.row_style_index(row)? {
                Some(i) => ws.style_read_of(i).map(Some),
                None => Ok(None),
            }
        })()
        .map_err(JournalError::Op)
    }

    /// ADR-0039 D: the column's default format per group; `None` without a `style`.
    pub(crate) fn column_style(&mut self, sheet: usize, col: u32) -> std::result::Result<Option<crate::CellStyleRead>, JournalError> {
        self.enter_read()?;
        (|| {
            let mut ws = self.shadow.worksheet_by_index(sheet)?;
            match ws.column_style_index(col)? {
                0 => Ok(None),
                i => ws.style_read_of(i).map(Some),
            }
        })()
        .map_err(JournalError::Op)
    }

    /// §6.1: the `dimension` the next save writes, by C5's own rule (the
    /// shadow's element grown by the changed set; a cell R1 skipped or R2
    /// restored is not in it). `None` for a sheet without `dimension`.
    pub fn dimension(
        &mut self,
        sheet: usize,
    ) -> std::result::Result<Option<CellRange>, JournalError> {
        self.enter_read()?;
        self.dimension_settled(sheet).map_err(JournalError::Op)
    }

    fn dimension_settled(&mut self, sheet: usize) -> Result<Option<CellRange>> {
        self.shadow.worksheet_by_index(sheet)?;
        let cells = self.dimension_cells(self.mutant_dimension_by_tracked()).remove(&sheet).unwrap_or_default();
        Ok(self
            .shadow
            .grown_dimension(sheet, cells)?
            .map(|(_, grown)| grown))
    }

    /// The `Key` of a cell field, through the id vectors.
    pub fn field_key(&self, sheet: usize, at: CellIndex, field: Field) -> Key {
        let CellKey { sheet, row, col } = self.cell_key(sheet, at);
        Key::Cell { sheet, row, col, field }
    }
}

#[cfg(any(test, feature = "test-support"))]
const ALL_FIELDS: [Field; 7] = {
    use super::op::StyleGroup::*;
    [
        Field::Content,
        Field::Style(NumFmt),
        Field::Style(Font),
        Field::Style(Fill),
        Field::Style(Border),
        Field::Style(Alignment),
        Field::Style(Protection),
    ]
};


impl Journal {
    fn mutant_dimension_by_tracked(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        return self.mutant_dimension_by_tracked;
        #[cfg(not(any(test, feature = "test-support")))]
        false
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl EchoRecord {
    #[doc(hidden)]
    pub fn ts_api(&self) -> Api {
        self.api
    }
    #[doc(hidden)]
    pub fn ts_api_mut(&mut self) -> &mut Api {
        &mut self.api
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl ResolvedStyle {
    #[doc(hidden)]
    pub fn ts_fill(&self) -> &Option<Fill> {
        &self.fill
    }
    #[doc(hidden)]
    pub fn ts_fill_mut(&mut self) -> &mut Option<Fill> {
        &mut self.fill
    }

    #[doc(hidden)]
    pub fn ts_font(&self) -> &Option<Font> {
        &self.font
    }
    #[doc(hidden)]
    pub fn ts_font_mut(&mut self) -> &mut Option<Font> {
        &mut self.font
    }

    #[doc(hidden)]
    pub fn ts_num_fmt(&self) -> &Option<String> {
        &self.num_fmt
    }
    #[doc(hidden)]
    pub fn ts_num_fmt_mut(&mut self) -> &mut Option<String> {
        &mut self.num_fmt
    }
}

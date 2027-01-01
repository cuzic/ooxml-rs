//! References under `move_range` (ADR-0041 § 2.1, § 2.3): rules F, X, U, E and I on one
//! formula text. Pure: no workbook, no package.

use crate::formula::lexer::{Area, Comp, Prefix, TokKind, lex, render_area};
use crate::formula::structural::reference_token;
use crate::reference::{MAX_COLS, MAX_ROWS};
use crate::{CellIndex, CellRange, Error, MoveReason, Result};

/// A block of cells, zero-based and inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Blk {
    pub(crate) r1: u32,
    pub(crate) c1: u32,
    pub(crate) r2: u32,
    pub(crate) c2: u32,
}

impl Blk {
    pub(crate) fn of(range: CellRange) -> Self {
        Self { r1: range.first.row, c1: range.first.col, r2: range.last.row, c2: range.last.col }
    }

    pub(crate) fn within(self, o: Blk) -> bool {
        o.r1 <= self.r1 && self.r2 <= o.r2 && o.c1 <= self.c1 && self.c2 <= o.c2
    }

    pub(crate) fn meets(self, o: Blk) -> bool {
        self.r1 <= o.r2 && o.r1 <= self.r2 && self.c1 <= o.c2 && o.c1 <= self.c2
    }

    pub(crate) fn has(self, at: CellIndex) -> bool {
        Blk { r1: at.row, c1: at.col, r2: at.row, c2: at.col }.within(self)
    }
}

/// What one reference becomes (ADR-0041 § 2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// U: unchanged.
    Unchanged,
    /// F: follows the move.
    Follow,
    /// X: overwritten, `#REF!`.
    Overwritten,
    /// E: partial with an edge inside; refused.
    Partial,
}

/// The source block `S`, the destination block `D = S + (dr, dc)`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MoveSpec {
    pub(crate) s: Blk,
    pub(crate) d: Blk,
    pub(crate) dr: i64,
    pub(crate) dc: i64,
}

impl MoveSpec {
    /// Refuses an inverted range (`first` after `last`): `Blk::of` does not normalise it (#907).
    pub(crate) fn check_range(range: CellRange) -> Result<()> {
        if range.first.row > range.last.row || range.first.col > range.last.col {
            return Err(Error::invalid_argument(None, format!("move_range: the range {range} is inverted")));
        }
        Ok(())
    }

    pub(crate) fn new(range: CellRange, rows: i32, cols: i32) -> Result<Self> {
        let s = Blk::of(range);
        let (dr, dc) = (i64::from(rows), i64::from(cols));
        let fit = |v: u32, d: i64, max: u32| u32::try_from(i64::from(v) + d).ok().filter(|&n| n < max);
        let d = (|| {
            Some(Blk {
                r1: fit(s.r1, dr, MAX_ROWS)?,
                r2: fit(s.r2, dr, MAX_ROWS)?,
                c1: fit(s.c1, dc, MAX_COLS)?,
                c2: fit(s.c2, dc, MAX_COLS)?,
            })
        })()
        .ok_or_else(|| Error::MoveRefused {
            reason: MoveReason::OutOfSheet(format!("{range} by ({rows}, {cols})")),
        })?;
        Ok(Self { s, d, dr, dc })
    }

    pub(crate) fn meets(&self, r: Blk) -> bool {
        r.meets(self.s) || r.meets(self.d)
    }

    /// Whether the line `[lo, hi]` at `fixed` (a row, along columns; or a column, along rows)
    /// lies wholly in `S ∪ D`.
    fn line_in(&self, along_cols: bool, fixed: u32, lo: u32, hi: u32) -> bool {
        let mut parts: Vec<(i64, i64)> = Vec::with_capacity(2);
        for b in [self.s, self.d] {
            let (f_lo, f_hi, a_lo, a_hi) = if along_cols { (b.r1, b.r2, b.c1, b.c2) } else { (b.c1, b.c2, b.r1, b.r2) };
            if (f_lo..=f_hi).contains(&fixed) {
                let (a, z) = (a_lo.max(lo), a_hi.min(hi));
                if a <= z {
                    parts.push((i64::from(a), i64::from(z)));
                }
            }
        }
        parts.sort_unstable();
        let mut next = i64::from(lo);
        for (a, z) in parts {
            if a <= next {
                next = next.max(z + 1);
            }
        }
        next > i64::from(hi)
    }

    /// The class of a reference block (rules F, X, U, E; rule I is the caller's).
    pub(crate) fn classify(&self, r: Blk) -> Class {
        if !self.meets(r) {
            return Class::Unchanged;
        }
        if r.within(self.s) {
            return Class::Follow;
        }
        if r.within(self.d) && !r.meets(self.s) {
            return Class::Overwritten;
        }
        // short edges at the sheet's border are no edge lines (§ 2.1)
        let whole_cols = r.r1 == 0 && r.r2 == MAX_ROWS - 1;
        let whole_rows = r.c1 == 0 && r.c2 == MAX_COLS - 1;
        let edge = (!whole_cols && (self.line_in(true, r.r1, r.c1, r.c2) || self.line_in(true, r.r2, r.c1, r.c2)))
            || (!whole_rows && (self.line_in(false, r.c1, r.r1, r.r2) || self.line_in(false, r.c2, r.r1, r.r2)));
        if edge { Class::Partial } else { Class::Unchanged }
    }
}

fn comps(a: &Area) -> Option<Blk> {
    Some(match *a {
        Area::Cell { col, row } => Blk { r1: row.idx, c1: col.idx, r2: row.idx, c2: col.idx },
        Area::Range { c1, r1, c2, r2 } => Blk {
            r1: r1.idx.min(r2.idx),
            c1: c1.idx.min(c2.idx),
            r2: r1.idx.max(r2.idx),
            c2: c1.idx.max(c2.idx),
        },
        Area::Cols { c1, c2 } => Blk { r1: 0, c1: c1.idx.min(c2.idx), r2: MAX_ROWS - 1, c2: c1.idx.max(c2.idx) },
        Area::Rows { r1, r2 } => Blk { r1: r1.idx.min(r2.idx), c1: 0, r2: r1.idx.max(r2.idx), c2: MAX_COLS - 1 },
        Area::RefError => return None,
    })
}

fn bump(c: Comp, d: i64) -> Comp {
    Comp { idx: u32::try_from(i64::from(c.idx) + d).expect("a followed reference stays on the sheet"), abs: c.abs }
}

/// `R + off`, `$` marks kept (rule F).
fn follow(a: &Area, spec: &MoveSpec) -> Area {
    let (r, c) = (spec.dr, spec.dc);
    match *a {
        Area::Cell { col, row } => Area::Cell { col: bump(col, c), row: bump(row, r) },
        Area::Range { c1, r1, c2, r2 } => Area::Range { c1: bump(c1, c), r1: bump(r1, r), c2: bump(c2, c), r2: bump(r2, r) },
        Area::Cols { c1, c2 } => Area::Cols { c1: bump(c1, c), c2: bump(c2, c) },
        Area::Rows { r1, r2 } => Area::Rows { r1: bump(r1, r), r2: bump(r2, r) },
        Area::RefError => Area::RefError,
    }
}

/// Relative on either axis of either endpoint (R-n leaves such a reference alone).
pub(crate) fn relative(a: &Area) -> bool {
    match *a {
        Area::Cell { col, row } => !col.abs || !row.abs,
        Area::Range { c1, r1, c2, r2 } => !c1.abs || !r1.abs || !c2.abs || !r2.abs,
        Area::Cols { c1, c2 } => !c1.abs || !c2.abs,
        Area::Rows { r1, r2 } => !r1.abs || !r2.abs,
        Area::RefError => false,
    }
}

fn multi(a: &Area, spill: bool) -> bool {
    spill || !matches!(a, Area::Cell { .. })
}

/// Why a rewrite refused.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MoveError {
    Partial(String),
    Implicit(String),
    Lex,
    OffSheet(String),
    NameCollision(String),
    /// A chart reference without a sheet that would change.
    Unqualified,
}

impl MoveError {
    /// The refusal, with the place (`row`, `part`, `where`) of the rewritten text.
    pub(crate) fn at(self, row: u8, part: &str, place: &str) -> Error {
        let here = |what: &str| format!("L{row} {part} {place}: {what}");
        if self == Self::Unqualified {
            return Error::UnrewritableReference { part: part.into(), location: place.into() };
        }
        Error::MoveRefused {
            reason: match self {
                Self::Partial(t) => MoveReason::PartialReference(here(&t)),
                Self::Implicit(t) => MoveReason::ImplicitIntersection(here(&t)),
                Self::Lex => MoveReason::Lex(here("")),
                Self::OffSheet(t) => MoveReason::OffSheet(here(&t)),
                Self::NameCollision(t) => MoveReason::NameCollision(here(&t)),
                Self::Unqualified => unreachable!("returned above"),
            },
        }
    }
}

/// How a formula that moves with its cell is translated (ADR-0041 § 2.3).
pub(crate) struct Moved<'a> {
    /// `translate == true`.
    pub(crate) translate: bool,
    pub(crate) is_name: &'a dyn Fn(&str) -> bool,
}

/// The range parameters whose whole-argument reference is not under implicit intersection
/// (ADR-0041 § 2.1 rule I): verified against Excel.
fn verified_parameter(function: &str, arg: usize) -> bool {
    matches!(
        (function, arg),
        ("SUM", _) | ("SUMPRODUCT", _) | ("INDEX", 0) | ("MATCH", 1) | ("VLOOKUP", 1) | ("ROWS", 0)
    )
}

/// For each token, whether it is a whole argument at a verified range parameter.
fn whole_arguments(tokens: &[crate::formula::lexer::Token]) -> Vec<bool> {
    struct Frame {
        function: Option<String>,
        arg: usize,
        /// Index of the token that opened the current argument (the function or a comma).
        opener: usize,
    }
    let mut out = vec![false; tokens.len()];
    let mut stack: Vec<Frame> = Vec::new();
    let skip = |i: usize, back: bool| -> Option<usize> {
        let mut j = i;
        loop {
            j = if back { j.checked_sub(1)? } else { j + 1 };
            match tokens.get(j)?.kind {
                TokKind::Space => continue,
                _ => return Some(j),
            }
        }
    };
    for (i, token) in tokens.iter().enumerate() {
        match &token.kind {
            TokKind::Func(name) => stack.push(Frame { function: Some(name.clone()), arg: 0, opener: i }),
            TokKind::LParen => stack.push(Frame { function: None, arg: 0, opener: i }),
            TokKind::RParen => {
                stack.pop();
            }
            TokKind::Comma => {
                if let Some(top) = stack.last_mut() {
                    top.arg += 1;
                    top.opener = i;
                }
            }
            TokKind::Ref(_) | TokKind::Opaque => {
                if let Some(top) = stack.last()
                    && let Some(function) = &top.function
                    && skip(i, true) == Some(top.opener)
                    && skip(i, false).is_some_and(|j| matches!(tokens[j].kind, TokKind::Comma | TokKind::RParen))
                {
                    out[i] = verified_parameter(function, top.arg);
                }
            }
            _ => {}
        }
    }
    out
}

/// Settings of one rewrite.
pub(crate) struct Rewriter<'a> {
    pub(crate) spec: &'a MoveSpec,
    /// Whether a prefix names the moved sheet (`None` prefix: the formula's own sheet).
    pub(crate) applies: &'a dyn Fn(&Prefix) -> bool,
    /// Rule I applies in this place (cell formulas that are not arrays, CF/DV formulas).
    pub(crate) intersection: bool,
    /// A chart formula: an unprefixed reference that would change cannot be written.
    pub(crate) chart: bool,
    /// A defined name (R-n): an unprefixed reference refuses, a relative one is unchanged.
    pub(crate) name: bool,
    pub(crate) moved: Option<Moved<'a>>,
}

impl Rewriter<'_> {
    /// The rewritten text, or `None` when it is unchanged.
    pub(crate) fn rewrite(&self, text: &str) -> Result<Option<String>, MoveError> {
        let tokens = lex(text).map_err(|_| MoveError::Lex)?;
        let whole = whole_arguments(&tokens);
        let mut out = String::new();
        let mut last = 0;
        for (i, token) in tokens.iter().enumerate() {
            let Some((reference, spill)) = reference_token(text, token) else { continue };
            let Some(block) = comps(&reference.area) else { continue };
            let spelled = &text[token.start..token.end];
            let applies = !matches!(reference.prefix, Prefix::External | Prefix::Sheets(..))
                && (self.applies)(&reference.prefix);
            if self.name {
                if reference.prefix == Prefix::None {
                    return Err(MoveError::Unqualified);
                }
                if relative(&reference.area) {
                    continue;
                }
            }
            let touches = applies && self.spec.meets(block);
            if touches && self.intersection && multi(&reference.area, spill) && !whole[i] {
                return Err(MoveError::Implicit(spelled.into()));
            }
            if touches && self.chart && reference.prefix == Prefix::None && self.spec.classify(block) != Class::Unchanged {
                return Err(MoveError::Unqualified);
            }
            let plain = |area: &Area| -> Result<Option<Area>, MoveError> {
                // rules F, X (as `None` area: `#REF!`), U, E on one reference
                Ok(match self.spec.classify(block) {
                    Class::Unchanged => Some(*area),
                    Class::Follow => Some(follow(area, self.spec)),
                    Class::Overwritten => None,
                    Class::Partial => return Err(MoveError::Partial(spelled.into())),
                })
            };
            let new: Option<Area> = match &self.moved {
                Some(m) if m.translate => {
                    if touches && self.spec.classify(block) == Class::Follow {
                        Some(follow(&reference.area, self.spec))
                    } else {
                        let shifted = translated(&reference.area, self.spec, m.is_name)
                            .map_err(|e| e.with(spelled))?;
                        if shifted != reference.area {
                            Some(shifted)
                        } else if touches {
                            plain(&reference.area)?
                        } else {
                            Some(reference.area)
                        }
                    }
                }
                _ if touches => plain(&reference.area)?,
                _ => Some(reference.area),
            };
            if new == Some(reference.area) {
                continue;
            }
            out.push_str(&text[last..token.start + reference.area_offset]);
            match new {
                Some(area) => out.push_str(&render_area(&area)),
                None => out.push_str("#REF!"),
            }
            if spill && new.is_some() {
                out.push('#');
            }
            last = token.end;
        }
        if last == 0 {
            return Ok(None);
        }
        out.push_str(&text[last..]);
        lex(&out).map_err(|_| MoveError::Lex)?;
        Ok(Some(out))
    }
}

enum Shift {
    Off,
    Name,
}

impl Shift {
    fn with(self, spelled: &str) -> MoveError {
        match self {
            Self::Off => MoveError::OffSheet(spelled.into()),
            Self::Name => MoveError::NameCollision(spelled.into()),
        }
    }
}

/// `Translator`'s shift of one area (relative parts move, `$` parts stay).
fn translated(a: &Area, spec: &MoveSpec, is_name: &dyn Fn(&str) -> bool) -> Result<Area, Shift> {
    if let Area::Cell { col, row } = a
        && !col.abs
        && !row.abs
        && is_name(&render_area(a))
    {
        return Err(Shift::Name);
    }
    crate::formula::translate::shift_area(a, spec.dr, spec.dc).ok_or(Shift::Off)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(s: &str, to: &str) -> MoveSpec {
        let s = CellRange::parse(s).unwrap();
        let to = CellIndex::parse(to).unwrap();
        MoveSpec::new(
            s,
            i32::try_from(i64::from(to.row) - i64::from(s.first.row)).unwrap(),
            i32::try_from(i64::from(to.col) - i64::from(s.first.col)).unwrap(),
        )
        .unwrap()
    }

    fn run(spec: &MoveSpec, text: &str, intersection: bool) -> Result<Option<String>, MoveError> {
        Rewriter { spec, applies: &|p| matches!(p, Prefix::None), intersection, chart: false, name: false, moved: None }.rewrite(text)
    }

    #[test]
    fn the_four_rules() {
        let s = spec("A1:B2", "C5");
        assert_eq!(run(&s, "SUM(A1:B2)", true), Ok(Some("SUM(C5:D6)".into())));
        assert_eq!(run(&s, "$A$1", true), Ok(Some("$C$5".into())));
        assert_eq!(run(&s, "C5", true), Ok(Some("#REF!".into())));
        assert_eq!(run(&s, "SUM(A1:A9)", true), Err(MoveError::Partial("A1:A9".into())));
        assert_eq!(run(&s, "SUM(F9:F10)", true), Ok(None));
        assert_eq!(run(&s, "A1:B1", true), Err(MoveError::Implicit("A1:B1".into())));
        assert_eq!(run(&s, "INDEX(A1:B1,1,2)", true), Ok(Some("INDEX(C5:D5,1,2)".into())));
        assert_eq!(run(&s, "ABS(A1:A2)", true), Err(MoveError::Implicit("A1:A2".into())));
        assert_eq!(run(&s, "ABS(A1:A2)", false), Ok(Some("ABS(C5:C6)".into())));
    }

    #[test]
    fn whole_row_and_column_border_edges_are_no_edge_lines() {
        let s = spec("A1:A3", "C1");
        assert_eq!(run(&s, "SUM(A:A)", true), Ok(None));
        assert_eq!(run(&s, "SUM(1:1)", true), Ok(None));
        let c = spec("A1:A1048576", "C1");
        assert_eq!(run(&c, "SUM(A:A)", true), Ok(Some("SUM(C:C)".into())));
        assert_eq!(run(&c, "SUM(C:C)", true), Ok(Some("SUM(#REF!)".into())));
        assert_eq!(run(&c, "SUM(A:C)", true), Err(MoveError::Partial("A:C".into())));
    }
}

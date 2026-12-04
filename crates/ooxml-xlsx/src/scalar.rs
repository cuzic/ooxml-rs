//! Scalar classification shared by worksheet and range reads.

use std::collections::HashMap;
use std::sync::Arc;

use ooxml_core::QName;

use crate::{CellIndex, CellRange, CellValue, Error, Result, Worksheet};

/// Which stored values can be read as scalars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScalarOptions {
    /// Include spreadsheet error values.
    pub allow_error: bool,
    /// How to handle numbers with date formats.
    pub dates: ScalarDates,
    /// Include the top-left cell of a merge if it is otherwise scalar.
    pub allow_merge_anchor: bool,
}

/// Treatment of date-formatted numbers. ISO date cells (`t="d"`) are always non-scalar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScalarDates {
    /// Return the stored serial.
    #[default]
    Serial,
    /// Exclude numbers with a date format.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RoleError {
    Census(crate::census::EditBlock),
    Malformed(String),
    UnresolvedSibling(QName),
}

impl RoleError {
    pub(crate) fn to_error(&self) -> Error {
        match self {
            Self::Census(block) => block.to_error(),
            Self::Malformed(message) => Error::Malformed(message.clone()),
            Self::UnresolvedSibling(parent) => ooxml_core::Error::UnresolvedSibling(*parent).into(),
        }
    }

    pub(crate) fn missing_result_range(part: &str, at: CellIndex) -> Self {
        Self::Malformed(format!(
            "{part}: formula at {at} has no recognized result range"
        ))
    }
}

impl From<RoleError> for Error {
    fn from(error: RoleError) -> Self {
        error.to_error()
    }
}

pub(crate) fn scalar_value(
    value: CellValue,
    opts: &ScalarOptions,
    is_date: impl FnOnce() -> Result<bool>,
) -> Result<Option<CellValue>> {
    match value {
        CellValue::Date(_) => return Ok(None),
        CellValue::Error(_) if !opts.allow_error => return Ok(None),
        CellValue::Number(n) if !n.is_finite() => return Ok(None),
        CellValue::Number(_) if opts.dates == ScalarDates::Unsupported && is_date()? => {
            return Ok(None);
        }
        _ => {}
    }
    Ok(Some(value))
}

#[derive(Debug, Default)]
pub(crate) struct ScalarGuardCache {
    generation: u64,
    sheets: HashMap<usize, ScalarGuards>,
}

/// A snapshot of the worksheet guards for adapter batch validation.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct ScalarGuards(Arc<GuardRanges>);

#[derive(Debug)]
struct GuardRanges {
    merges: Vec<CellRange>,
    formulas: Vec<CellRange>,
}

impl ScalarGuards {
    /// Whether the coordinate is guarded by a merge or a formula result range.
    pub fn contains(&self, at: CellIndex, allow_merge_anchor: bool) -> bool {
        let mut excluded = allow_merge_anchor
            .then(|| self.0.merges.iter().find(|range| range.first == at))
            .flatten();
        self.0
            .merges
            .iter()
            .any(|range| {
                if Some(range) == excluded {
                    excluded = None;
                    return false;
                }
                range.contains(at)
            })
            || self.0.formulas.iter().any(|range| range.contains(at))
    }
}

impl Worksheet<'_> {
    /// Merged and formula result ranges that guard scalar reads.
    ///
    /// Validates cell coordinates across the whole sheet and fails if the census
    /// is incomplete. [`crate::RangeRead::scalar`] reads cell contents only within
    /// its requested rectangle.
    pub fn scalar_guards(&mut self) -> Result<Vec<CellRange>> {
        let guards = self.scalar_guard_snapshot()?;
        Ok(guards
            .0
            .merges
            .iter()
            .chain(&guards.0.formulas)
            .copied()
            .collect())
    }

    /// Reads one scalar, returning `None` for guarded or complex values.
    ///
    /// Uses the same whole-sheet validation as [`Self::scalar_guards`].
    pub fn read_scalar(
        &mut self,
        at: CellIndex,
        opts: &ScalarOptions,
    ) -> Result<Option<CellValue>> {
        let guards = self.scalar_guard_snapshot()?;
        self.read_guarded_scalar(&guards, at, opts)
    }

    /// Gets the guards once for an adapter operation that validates multiple coordinates.
    #[doc(hidden)]
    pub fn scalar_guard_snapshot(&mut self) -> Result<ScalarGuards> {
        let generation = self.wb.pkg.generation();
        let cache = &mut self.wb.scalar_guard_cache;
        if cache.generation != generation {
            cache.sheets.clear();
            cache.generation = generation;
        }
        if let Some(guards) = cache.sheets.get(&self.sheet) {
            return Ok(guards.clone());
        }
        for cell in self.cells() {
            cell?;
        }
        if let Some(block) = &self.wb.census.block {
            return Err(block.to_error());
        }
        let guards = ScalarGuards(Arc::new(GuardRanges {
            merges: self.checked_merged_ranges()?,
            formulas: self.formula_result_ranges()?,
        }));
        self.wb
            .scalar_guard_cache
            .sheets
            .insert(self.sheet, guards.clone());
        Ok(guards)
    }

    /// Classifies using an adapter's guard snapshot.
    #[doc(hidden)]
    pub fn read_guarded_scalar(
        &mut self,
        guards: &ScalarGuards,
        at: CellIndex,
        opts: &ScalarOptions,
    ) -> Result<Option<CellValue>> {
        if guards.contains(at, opts.allow_merge_anchor) {
            return Ok(None);
        }
        let Some(cell) = self.cell(at.row, at.col)? else {
            return Ok(Some(CellValue::Empty));
        };
        if cell.has_complex_value(opts.allow_error)? {
            return Ok(None);
        }
        scalar_value(cell.value()?, opts, || self.is_date(at.row, at.col))
    }

    /// Checks a scalar edit, optionally permitting replacement of an ordinary formula.
    /// Returns true if clearing the cell would be a no-op.
    #[doc(hidden)]
    pub fn check_scalar_edit(
        &mut self,
        guards: &ScalarGuards,
        at: CellIndex,
        opts: &ScalarOptions,
        allow_ordinary_formula: bool,
    ) -> Result<bool> {
        if allow_ordinary_formula
            && !guards.contains(at, opts.allow_merge_anchor)
            && self
                .cell(at.row, at.col)?
                .is_some_and(|cell| cell.ordinary_formula().is_some())
        {
            return Ok(false);
        }
        Ok(matches!(
            self.read_guarded_scalar(guards, at, opts)?
                .ok_or_else(|| Error::non_scalar(at))?,
            CellValue::Empty
        ))
    }
}

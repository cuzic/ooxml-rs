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
    workbook: Arc<()>,
    sheets: HashMap<usize, Arc<GuardRanges>>,
}

impl ScalarGuardCache {
    pub(crate) fn has_current_guards(&self, generation: u64) -> bool {
        self.generation == generation && !self.sheets.is_empty()
    }

    /// Called only after an in-place cell write proven to preserve the guards.
    pub(crate) fn retain_after_cell_write(&mut self, generation: u64) {
        self.generation = generation;
    }
}

/// A snapshot of the worksheet guards for adapter batch validation.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct ScalarGuards {
    generation: u64,
    ranges: Arc<GuardRanges>,
}

#[derive(Debug)]
struct GuardRanges {
    workbook: Arc<()>,
    sheet: usize,
    merges: Vec<CellRange>,
    formulas: Vec<CellRange>,
}

impl ScalarGuards {
    /// Whether the coordinate is guarded by a merge or a formula result range.
    fn contains(&self, at: CellIndex, allow_merge_anchor: bool) -> bool {
        let mut excluded = allow_merge_anchor
            .then(|| self.ranges.merges.iter().find(|range| range.first == at))
            .flatten();
        self.ranges.merges.iter().any(|range| {
            if Some(range) == excluded {
                excluded = None;
                return false;
            }
            range.contains(at)
        }) || self.ranges.formulas.iter().any(|range| range.contains(at))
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
            .ranges
            .merges
            .iter()
            .chain(&guards.ranges.formulas)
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
            return Ok(ScalarGuards {
                generation,
                ranges: guards.clone(),
            });
        }
        for cell in self.cells() {
            cell?;
        }
        if let Some(block) = &self.wb.census.block {
            return Err(block.to_error());
        }
        let ranges = Arc::new(GuardRanges {
            workbook: self.wb.scalar_guard_cache.workbook.clone(),
            sheet: self.sheet,
            merges: self.checked_merged_ranges()?,
            formulas: self.formula_result_ranges()?,
        });
        self.wb
            .scalar_guard_cache
            .sheets
            .insert(self.sheet, ranges.clone());
        Ok(ScalarGuards { generation, ranges })
    }

    fn validate_scalar_guards(&self, guards: &ScalarGuards) -> Result<()> {
        let blocked = self.wb.census.block.as_ref();
        if let Some(block) = blocked {
            return Err(block.to_error());
        }
        let snapshot = &guards.ranges;
        if !Arc::ptr_eq(&snapshot.workbook, &self.wb.scalar_guard_cache.workbook)
            || snapshot.sheet != self.sheet
            || guards.generation != self.wb.pkg.generation()
        {
            return Err(Error::invalid_argument(
                None,
                "scalar guard snapshot does not match the current worksheet state".into(),
            ));
        }
        Ok(())
    }

    /// Checks whether a coordinate is guarded using a current snapshot.
    #[doc(hidden)]
    pub fn scalar_guard_contains(
        &self,
        guards: &ScalarGuards,
        at: CellIndex,
        allow_merge_anchor: bool,
    ) -> Result<bool> {
        self.validate_scalar_guards(guards)?;
        Ok(guards.contains(at, allow_merge_anchor))
    }

    /// Classifies using an adapter's guard snapshot.
    #[doc(hidden)]
    pub fn read_guarded_scalar(
        &mut self,
        guards: &ScalarGuards,
        at: CellIndex,
        opts: &ScalarOptions,
    ) -> Result<Option<CellValue>> {
        if self.scalar_guard_contains(guards, at, opts.allow_merge_anchor)? {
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
        let guarded = self.scalar_guard_contains(guards, at, opts.allow_merge_anchor)?;
        if allow_ordinary_formula
            && !guarded
            && self
                .cell(at.row, at.col)?
                .is_some_and(|cell| cell.ordinary_formula().is_some())
        {
            return Ok(false);
        }
        Ok(matches!(
            self.read_guarded_scalar(guards, at, opts)?
                .ok_or_else(|| Error::NonScalarCell {
                    cell: at.to_string(),
                    reason: "cell does not have an editable scalar representation",
                })?,
            CellValue::Empty
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workbook;

    #[test]
    fn in_place_writes_reuse_ranges_without_revalidating_old_snapshots() {
        let mut wb = Workbook::new().unwrap();
        let mut sheet = wb.worksheet().unwrap();
        let at = CellIndex::parse("A1").unwrap();
        let initial = sheet.scalar_guard_snapshot().unwrap();
        sheet.cell_mut(0, 0).unwrap().set_number(1.0).unwrap();
        sheet.cell_mut(0, 1).unwrap().set_formula("1+1").unwrap();
        sheet
            .cell_mut(0, 2)
            .unwrap()
            .set_num_format("mm-dd-yy")
            .unwrap();
        let current = sheet.scalar_guard_snapshot().unwrap();
        assert!(Arc::ptr_eq(&initial.ranges, &current.ranges));
        std::assert_matches!(
            sheet.read_guarded_scalar(&initial, at, &ScalarOptions::default()),
            Err(Error::InvalidArgument { .. })
        );
        assert_eq!(
            sheet
                .read_guarded_scalar(&current, at, &ScalarOptions::default())
                .unwrap(),
            Some(CellValue::Number(1.0))
        );

        let array = CellRange::parse("D1:D2").unwrap();
        sheet
            .cell_mut(0, 3)
            .unwrap()
            .set_array_formula("ROW(D1:D2)", array, false)
            .unwrap();
        let changed = sheet.scalar_guard_snapshot().unwrap();
        assert!(!Arc::ptr_eq(&current.ranges, &changed.ranges));
        assert!(
            sheet
                .scalar_guard_contains(&changed, array.last, false)
                .unwrap()
        );

        sheet.merge("E1:F1").unwrap();
        // Another safe write cannot carry the older cache across the merge.
        sheet.cell_mut(0, 0).unwrap().set_number(2.0).unwrap();
        let merged = sheet.scalar_guard_snapshot().unwrap();
        assert!(!Arc::ptr_eq(&changed.ranges, &merged.ranges));
        assert!(
            sheet
                .scalar_guard_contains(&merged, CellIndex::parse("F1").unwrap(), false)
                .unwrap()
        );
    }

    #[test]
    fn clearing_a_static_array_drops_its_range_from_a_warm_cache() {
        let mut wb = Workbook::new().unwrap();
        let mut sheet = wb.worksheet().unwrap();
        let array = CellRange::parse("A1:B1").unwrap();
        sheet
            .cell_mut(0, 0)
            .unwrap()
            .set_array_formula("{1,2}", array, false)
            .unwrap();
        let before = sheet.scalar_guard_snapshot().unwrap();
        assert!(sheet.scalar_guard_contains(&before, array.last, false).unwrap());
        sheet.clear_static_array_row(array).unwrap();
        let after = sheet.scalar_guard_snapshot().unwrap();
        // the write targets an array anchor: the old ranges must not carry over
        assert!(!sheet.scalar_guard_contains(&after, array.last, false).unwrap());
    }
}

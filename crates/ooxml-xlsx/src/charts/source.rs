//! Series reference parsing and cache reads (ADR-0017 §7.1).
//!
//! Every series reference is a single sheet-qualified A1 cell or range. It is
//! lexed with the Phase1 lexer, resolved against the workbook's sheets, and
//! rewritten absolute with ADR-0009's sheet-name quoting for `c:f`. Cache
//! points are read from the current cell values (Phase0 reads): numbers
//! as-is, strings into `strCache`, a formula cell with a cached value
//! contributing it, and an uncached formula cell or a non-numeric value in
//! a number series becoming a missing point (covered by `ptCount`, with no
//! `pt`), never 0.

use std::collections::HashSet;

use ooxml_core::value::first_invalid_xml_char;

use crate::edit::CalcInputs;

use crate::census::SheetKind;
use crate::error::{Error, Result};
use crate::formula::lexer::{Area, Prefix, TokKind, lex};
use crate::reference::{CellIndex, CellRange};
use crate::sheet_ops::quote_sheet;
use crate::workbook::Workbook;
use crate::worksheet::{CellValue, Worksheet};

/// A parsed series reference: the sheet, the cells to read (`None` for
/// a whole column or row on an empty sheet), and the normalized `c:f`
/// text (absolute, quoted).
pub(crate) struct SeriesRef {
    pub sheet: usize,
    pub range: Option<CellRange>,
    pub formula: String,
}

/// The last existing row and column (0-based) of a worksheet, or `None`
/// when it holds no cells. Read from the index; the dimension element is
/// not trusted (PR #193 round 1, m2).
fn used_range(wb: &mut Workbook, sheet: usize) -> Result<Option<(u32, u32)>> {
    wb.ensure_index(sheet)?;
    let part = wb.sheets[sheet].part.clone().expect("worksheet part");
    let index = wb.indexes.get(&sheet).expect("ensured");
    let mut used: Option<(u32, u32)> = None;
    for entry in index.target_rows(&part)? {
        let cells = index.target_cells(entry, &part)?;
        if cells.is_empty() {
            continue;
        }
        let col = cells.iter().map(|(col, _)| *col).max().expect("non-empty");
        used = Some(match used {
            None => (entry.row - 1, col),
            Some((row, prev)) => (row.max(entry.row - 1), prev.max(col)),
        });
    }
    Ok(used)
}

/// Parses `Sheet1!$B$2:$B$6` (relative `$` optional, corners unordered).
/// Whole columns and rows keep their compact form (`$A:$C`) in `c:f` and
/// read only the sheet's used range for the cache.
pub(crate) fn parse_ref(wb: &mut Workbook, text: &str) -> Result<SeriesRef> {
    parse_reference(wb, text, true)
}

/// Refresh supports only bounded A1 references, even when insertion accepts
/// a whole column or row. Check before reading the worksheet used range.
pub(super) fn parse_cache_ref(wb: &mut Workbook, text: &str) -> Result<SeriesRef> {
    parse_reference(wb, text, false)
}

fn parse_reference(wb: &mut Workbook, text: &str, allow_whole: bool) -> Result<SeriesRef> {
    let bad = || Error::InvalidFormula {
        text: text.to_owned(),
        reason: "expected a sheet-qualified A1 range".into(),
    };
    let trimmed = text.trim();
    let tokens = lex(trimmed).map_err(|_| bad())?;
    let [token] = tokens.as_slice() else {
        return Err(bad());
    };
    let TokKind::Ref(reference) = &token.kind else {
        return Err(bad());
    };
    if !allow_whole {
        let reason = match (&reference.prefix, &reference.area) {
            (Prefix::External, _) => Some("external workbook reference"),
            (_, Area::Cols { .. } | Area::Rows { .. }) => Some("whole-column or whole-row reference"),
            _ => None,
        };
        if let Some(reason) = reason {
            return Err(Error::InvalidFormula { text: text.to_owned(), reason: reason.into() });
        }
    }
    let Prefix::Sheet(name) = &reference.prefix else {
        return Err(bad());
    };
    let sheet = wb.sheet_index(name)?;
    if wb.sheets[sheet].kind != SheetKind::Worksheet {
        return Err(Error::NotAWorksheet(wb.sheets[sheet].name.clone()));
    }
    let cell = |col: u32, row: u32| CellIndex::new(row, col).map_err(|_| bad());
    let (range, area): (Option<CellRange>, String) = match reference.area {
        Area::Cell { col, row } => {
            let at = cell(col.idx, row.idx)?;
            let area = format!("${}${}", CellIndex::column_name(at.col), at.row + 1);
            (
                Some(CellRange {
                    first: at,
                    last: at,
                }),
                area,
            )
        }
        Area::Range { c1, r1, c2, r2 } => {
            let (r1, r2) = (r1.idx.min(r2.idx), r1.idx.max(r2.idx));
            let (c1, c2) = (c1.idx.min(c2.idx), c1.idx.max(c2.idx));
            let (first, last) = (cell(c1, r1)?, cell(c2, r2)?);
            let area = format!(
                "${}${}:${}${}",
                CellIndex::column_name(first.col),
                first.row + 1,
                CellIndex::column_name(last.col),
                last.row + 1
            );
            (Some(CellRange { first, last }), area)
        }
        Area::Cols { c1, c2 } => {
            let (c1, c2) = (c1.idx.min(c2.idx), c1.idx.max(c2.idx));
            cell(c2, 0)?;
            let area = format!(
                "${}:${}",
                CellIndex::column_name(c1),
                CellIndex::column_name(c2)
            );
            let range = used_range(wb, sheet)?.map(|(last_row, _)| CellRange {
                first: CellIndex { row: 0, col: c1 },
                last: CellIndex {
                    row: last_row,
                    col: c2,
                },
            });
            (range, area)
        }
        Area::Rows { r1, r2 } => {
            let (r1, r2) = (r1.idx.min(r2.idx), r1.idx.max(r2.idx));
            cell(0, r2)?;
            let area = format!("${}:${}", r1 + 1, r2 + 1);
            let range = used_range(wb, sheet)?.map(|(_, last_col)| CellRange {
                first: CellIndex { row: r1, col: 0 },
                last: CellIndex {
                    row: r2,
                    col: last_col,
                },
            });
            (range, area)
        }
        Area::RefError => return Err(bad()),
    };
    let formula = format!("{}!{area}", quote_sheet(&wb.sheets[sheet].name));
    if first_invalid_xml_char(&formula).is_some() {
        return Err(bad());
    }
    Ok(SeriesRef {
        sheet,
        range,
        formula,
    })
}

/// One cell read for a cache: its decoded value and whether it holds a
/// formula (an `f` without a cached `v` is a missing point).
pub(crate) struct Datum {
    pub value: CellValue,
    pub has_formula: bool,
}

/// A chart shares one pending strip plan across all series and text reads.
pub(super) enum CacheMask<'a> {
    None,
    Planned(HashSet<(usize, CellIndex)>),
    PerCell(CalcInputs<'a>, &'a std::cell::Cell<bool>),
}

impl<'a> CacheMask<'a> {
    pub(super) fn new(wb: &mut Workbook, inputs: Option<(CalcInputs<'a>, &'a std::cell::Cell<bool>)>) -> Self {
        let Some((inputs, projection_failed)) = inputs else {
            return Self::None;
        };
        if inputs.seeds.is_empty() && inputs.style_seeds.is_empty() && inputs.structural.is_empty() {
            return Self::None;
        }
        match wb.pending_strips(&inputs) {
            Ok(strips) => Self::Planned(strips),
            // A bad strip on another sheet does not make a source cell
            // unreadable. Ask only about referenced cells in this case.
            Err(_) => Self::PerCell(inputs, projection_failed),
        }
    }

    pub(super) fn read_range(
        &self,
        wb: &mut Workbook,
        sheet: usize,
        range: Option<CellRange>,
    ) -> Result<Vec<Datum>> {
        match self {
            Self::None => read_range(wb, sheet, range),
            _ => read_range_masked(wb, sheet, range, self),
        }
    }

    fn strips(&self, wb: &mut Workbook, sheet: usize, at: CellIndex) -> Result<bool> {
        match self {
            Self::None => Ok(false),
            Self::Planned(strips) => Ok(strips.contains(&(sheet, at))),
            Self::PerCell(inputs, failed) => wb.would_strip(inputs, sheet, at)
                .inspect_err(|_| failed.set(true)),
        }
    }
}

/// Reads `range` row by row. A missing cell reads as an empty value without
/// a formula. Corrupt cells refuse with the read error. A `None` range (a
/// whole column or row on an empty sheet) reads no cells.
pub(crate) fn read_range(
    wb: &mut Workbook,
    sheet: usize,
    range: Option<CellRange>,
) -> Result<Vec<Datum>> {
    read_range_masked(wb, sheet, range, &CacheMask::None)
}

fn read_range_masked(
    wb: &mut Workbook,
    sheet: usize,
    range: Option<CellRange>,
    mask: &CacheMask<'_>,
) -> Result<Vec<Datum>> {
    let Some(range) = range else {
        return Ok(Vec::new());
    };
    wb.load_context(sheet)?;
    let rows = range.last.row - range.first.row + 1;
    let cols = range.last.col - range.first.col + 1;
    let too_large = || Error::InvalidChart {
        reason: "series range is too large to cache".into(),
    };
    // The chart schema stores ptCount as an unsigned 32-bit integer.
    let count = rows.checked_mul(cols).ok_or_else(too_large)?;
    let mut out = Vec::new();
    out.try_reserve_exact(count as usize)
        .map_err(|_| too_large())?;
    for row in range.first.row..=range.last.row {
        for col in range.first.col..=range.last.col {
            let masked = mask.strips(wb, sheet, CellIndex { row, col })?;
            let ws = Worksheet::new(&mut *wb, sheet);
            let datum = match ws.cell(row, col)? {
                None => Datum { value: CellValue::Empty, has_formula: false },
                Some(found) => Datum {
                    value: if masked { CellValue::Empty } else { found.value()? },
                    has_formula: found.formula().is_some(),
                },
            };
            out.push(datum);
        }
    }
    Ok(out)
}

/// A number-cache point: `Some` writes `<c:pt>`, `None` omits it. Dates
/// contribute their serial in the workbook's date system; anything else is
/// a missing point, never 0.
pub(crate) fn num_point(datum: &Datum, date1904: bool) -> Option<String> {
    match &datum.value {
        CellValue::Number(n) => Some(ooxml_core::value::format_f64(*n)),
        CellValue::Date(iso) => crate::setters::parse_iso_date(iso)
            .and_then(|date| date.serial(date1904))
            .map(ooxml_core::value::format_f64),
        _ => None,
    }
}

/// A string-cache point. An uncached formula cell is a missing point; every
/// other cell writes a point, empty cells with an empty value.
pub(crate) fn str_point(datum: &Datum) -> Option<String> {
    if datum.has_formula && matches!(datum.value, CellValue::Empty) {
        return None;
    }
    Some(match &datum.value {
        CellValue::Empty => String::new(),
        CellValue::Number(n) => ooxml_core::value::format_f64(*n),
        CellValue::String(s) => s.clone(),
        CellValue::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).into(),
        CellValue::Error(e) => e.clone(),
        CellValue::Date(iso) => iso.clone(),
    })
}

/// The category-axis rule (ADR-0017 §7.1): every category cell a number or
/// a date selects `c:numRef`, anything else `c:strRef`.
pub(crate) fn is_numeric_or_date(datum: &Datum) -> bool {
    matches!(datum.value, CellValue::Number(_) | CellValue::Date(_))
}

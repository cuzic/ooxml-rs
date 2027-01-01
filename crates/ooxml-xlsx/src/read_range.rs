//! Dense worksheet reads (ADR-0023 §5).

use crate::{CellIndex, CellRange, DateKind, ExcelDateTime};

/// Options for one dense range read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadOptions {
    /// How to represent dates and times.
    pub dates: DateRead,
    /// Whether to include effective formula text.
    pub formulas: FormulaRead,
    /// Maximum number of requested coordinates.
    pub max_cells: u64,
}

impl Default for ReadOptions {
    fn default() -> Self {
        Self {
            dates: DateRead::Typed,
            formulas: FormulaRead::Omit,
            max_cells: 1_000_000,
        }
    }
}

/// Representation of dates, times and elapsed times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateRead {
    /// Interpret dates and times using the format and workbook date system.
    #[default]
    Typed,
    /// Return date and time serials as numbers.
    Serial,
}

/// Whether to return effective formula text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormulaRead {
    /// Skip text lookup and shared-formula translation.
    #[default]
    Omit,
    /// Return effective text where it is available.
    Text,
}

/// Every coordinate of a rectangle (none for an inverted range), in row-major order.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RangeRead {
    /// Rectangle read.
    pub range: CellRange,
    /// Number of columns in a row.
    pub width: u32,
    /// One entry per coordinate, including absent cells.
    pub cells: Vec<RangeCell>,
    /// Error kind when a role scan could not finish.
    pub roles_incomplete: Option<&'static str>,
    role_error: Option<RoleError>,
}

/// Value, formula and roles of one requested coordinate.
///
/// `PartialEq` and `Debug` also include the private scalar classification data.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct RangeCell {
    /// Stored value or cached formula result.
    pub value: ReadValue,
    /// Effective formula text, if requested.
    pub formula: FormulaText,
    /// Independent merge and formula roles.
    pub role: CellRole,
    /// An XML cell exists at this coordinate.
    pub stored: bool,
    /// The stored cell has a formula element.
    pub has_formula: bool,
    /// The stored cell carries a cell metadata attribute.
    pub cell_metadata: bool,
    /// The stored cell carries a rich value attribute.
    pub rich_value: bool,
    /// The value came from stored rich text runs.
    pub rich_text: bool,
    /// Date or time classification of the number format.
    pub date_kind: Option<DateKind>,
    /// Stored style index, or zero when absent.
    pub style: u32,
    scalar_serial: f64,
    scalar_date_format: bool,
    merge_overlap: bool,
    iso_date: bool,
    stored_error: bool,
}

/// Owned projection of a range cell's value.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ReadValue {
    /// No stored value or cached result.
    #[default]
    Blank,
    /// A number or date serial.
    Number(f64),
    /// A decoded shared, inline or plain string.
    Text(String),
    /// Boolean.
    Bool(bool),
    /// Spreadsheet error token.
    Error(String),
    /// A date or date and time.
    DateTime(ExcelDateTime),
    /// A time of day.
    Time(ExcelDateTime),
    /// Elapsed time measured in days.
    Duration(f64),
}

/// Effective formula text in file form, without a leading equals sign.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FormulaText {
    /// There is no formula text to return.
    #[default]
    None,
    /// The formula text, translated for shared members.
    Text(String),
    /// The stored formula could not be resolved.
    Unavailable(&'static str),
}

/// Independent classifications for a coordinate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CellRole {
    /// Membership in a merged rectangle.
    pub merge: Option<MergeRole>,
    /// Membership in a formula group or result rectangle.
    pub formula: Option<FormulaRole>,
}

/// Role in a merged rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeRole {
    /// Top-left cell and its full merged rectangle.
    Anchor(CellRange),
    /// Another coordinate of the merged rectangle.
    Member {
        /// Coordinate of the top-left cell.
        anchor: CellIndex,
    },
}

/// Role in a shared formula group or result rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormulaRole {
    /// Master of a shared formula group.
    SharedMaster(CellRange),
    /// Stored shared formula member.
    SharedMember {
        /// Coordinate of the verified master, if available.
        master: Option<CellIndex>,
    },
    /// Anchor of an array, dynamic spill or data table.
    ArrayAnchor {
        /// Full result rectangle.
        range: CellRange,
        /// The array has dynamic spill metadata.
        dynamic: bool,
        /// The array is a data table.
        data_table: bool,
    },
    /// Another coordinate of a formula result.
    ArrayMember {
        /// Coordinate of the anchor formula.
        anchor: CellIndex,
    },
}

use std::collections::{HashMap, HashSet};

use ooxml_core::{ElementSpec, EnumValue, QName, RawNode};
use ooxml_schema::sml;

use crate::census::{FCell, FKind};
use crate::edit::CalcInputs;
use crate::graph::anchor_result_rects;
use crate::registry::format::{date_kind, is_date_format};
use crate::scalar::{RoleError, ScalarOptions, scalar_value};
use crate::registry::styles::styles_part;
use crate::{CellValue, Error, Result, SheetRef, Workbook, Worksheet};

impl Workbook {
    /// The date classification of one `cellXfs` style, as `read_range`
    /// classifies it (reads only; ADR-0023 §6.2's `DateKind` rule).
    pub(crate) fn style_date_kind(&mut self, style: u32) -> Result<Option<DateKind>> {
        let style_part = if self.registries.styles.is_none() {
            let part = styles_part(self)?;
            if let Some(part) = &part {
                self.pkg.xml_part(part)?;
            }
            part
        } else {
            None
        };
        Ok(Formats::new(self, style_part.as_deref()).classify(style).0)
    }

    /// Reads a dense rectangle on a worksheet.
    pub fn read_range(
        &mut self,
        sheet: SheetRef<'_>,
        range: CellRange,
        opts: &ReadOptions,
    ) -> Result<RangeRead> {
        self.worksheet_ref(sheet)?.read_range(range, opts)
    }
}

/// One strip plan shared by the reads in a range or chart projection.
pub enum PendingCacheMask<'a> {
    None,
    Planned(HashSet<(usize, CellIndex)>),
    PerCell(CalcInputs<'a>),
}

impl<'a> PendingCacheMask<'a> {
    pub(crate) fn has_pending(inputs: &CalcInputs<'_>) -> bool {
        !(inputs.seeds.is_empty() && inputs.style_seeds.is_empty() && inputs.structural.is_empty())
    }

    pub fn for_range(wb: &mut Workbook, inputs: CalcInputs<'a>, candidates: usize) -> Self {
        // One backward-cone query avoids the workbook-wide plan without
        // repeating the cone walk for neighboring cells in a deep chain.
        if candidates == 1 {
            Self::PerCell(inputs)
        } else {
            Self::new(wb, inputs)
        }
    }

    pub fn new(wb: &mut Workbook, inputs: CalcInputs<'a>) -> Self {
        if !Self::has_pending(&inputs) {
            return Self::None;
        }
        match wb.pending_strips(&inputs) {
            Ok(strips) => Self::Planned(strips),
            // A bad strip elsewhere in the workbook need not affect this read.
            Err(_) => Self::PerCell(inputs),
        }
    }

    pub(crate) fn strips(&self, wb: &mut Workbook, sheet: usize, at: CellIndex) -> Result<bool> {
        match self {
            Self::None => Ok(false),
            Self::Planned(strips) => Ok(strips.contains(&(sheet, at))),
            Self::PerCell(inputs) => wb.would_strip(inputs, sheet, at),
        }
    }
}

// Receives the total number of deferred candidates and runs only for those cells.
type CacheMask<'a> = dyn FnMut(&mut Workbook, CellIndex, usize) -> Result<bool> + 'a;

impl Worksheet<'_> {
    /// Reads cached values, optional formula text and roles without editing the package.
    pub fn read_range(&mut self, range: CellRange, opts: &ReadOptions) -> Result<RangeRead> {
        self.read_range_with_cache_mask(range, opts, None)
    }

    pub(crate) fn read_range_with_cache_mask(
        &mut self,
        range: CellRange,
        opts: &ReadOptions,
        would_strip: Option<&mut CacheMask<'_>>,
    ) -> Result<RangeRead> {
        let Some(range) = ordered(range)? else {
            return Ok(RangeRead { range, width: 0, cells: Vec::new(), roles_incomplete: None, role_error: None });
        };
        let width = range.last.col - range.first.col + 1;
        let rows = range.last.row - range.first.row + 1;
        let area = u64::from(width) * u64::from(rows);
        let limit = opts
            .max_cells
            .min(isize::MAX as u64 / size_of::<RangeCell>() as u64);
        if area > limit {
            return Err(Error::RangeTooLarge { cells: area, limit });
        }
        self.wb.load_context(self.sheet)?;
        let date1904 = self.wb.date1904()?;
        // Parse the style part once before borrowing cells from the workbook.
        let style_part = if self.wb.registries.styles.is_none() {
            let part = styles_part(self.wb)?;
            if let Some(part) = &part {
                self.wb.pkg.xml_part(part)?;
            }
            part
        } else {
            None
        };
        let formats = Formats::new(self.wb, style_part.as_deref());
        let mut kinds = HashMap::new();
        let strings = self.wb.shared_string_items()?;
        let mut result = RangeRead {
            range,
            width,
            cells: vec![RangeCell::default(); area as usize],
            roles_incomplete: None,
            role_error: None,
        };

        match self.checked_merged_ranges() {
            Ok(merges) => {
                for merged in merges {
                    result.assign(merged, |cell, at| {
                        cell.merge_overlap |= cell.role.merge.is_some();
                        cell.role.merge = Some(if at == merged.first {
                            MergeRole::Anchor(merged)
                        } else {
                            MergeRole::Member {
                                anchor: merged.first,
                            }
                        });
                    });
                }
            }
            Err(error) => result.set_role_error(error),
        }

        let census = &self.wb.census;
        let formulas = || {
            census
                .alive()
                .map(|(_, cell)| cell)
                .filter(|cell| cell.sheet == self.sheet)
        };
        // Strip coverage includes spill-error rectangles and remains relevant
        // when the display roles are incomplete.
        let mut strip_results = Vec::new();
        if would_strip.is_some() {
            for rect in formulas().flat_map(anchor_result_rects) {
                let first_col = rect.c1.max(range.first.col);
                let last_col = rect.c2.min(range.last.col);
                let first_row = rect.r1.max(range.first.row);
                let last_row = rect.r2.min(range.last.row);
                if first_col <= last_col && first_row <= last_row {
                    strip_results.resize(result.cells.len(), false);
                    for row in first_row..=last_row {
                        let start = result.offset(CellIndex { row, col: first_col });
                        let end = result.offset(CellIndex { row, col: last_col });
                        strip_results[start..=end].fill(true);
                    }
                }
            }
        }
        let mut masters = HashMap::new();
        let mut shared = HashMap::new();
        let mut missing_census = false;
        if let Some(block) = &census.block {
            result.set_role_error(RoleError::Census(block.clone()));
            missing_census = true;
        } else {
            // A missing array range makes the array classification incomplete.
            // Its own formula text still comes from the stored formula.
            let missing_range = formulas().find(|cell| {
                matches!(cell.kind, FKind::Array | FKind::DataTable)
                    && cell.result_range().is_none()
            });
            let arrays_complete = missing_range.is_none();
            if let Some(cell) = missing_range
                && result.role_error.is_none()
            {
                result.set_role_error(RoleError::missing_result_range(self.part_name(), cell.at));
            }
            for cell in formulas() {
                if let FKind::Shared { si, master: true } = cell.kind {
                    masters.entry(si).or_insert(cell);
                }
                if matches!(cell.kind, FKind::Shared { .. }) && range.contains(cell.at) {
                    shared.insert(cell.at, cell);
                }
                if arrays_complete && let Some(result_range) = cell.result_range() {
                    result.assign(result_range, |target, at| {
                        target.role.formula = Some(if at == cell.at {
                            FormulaRole::ArrayAnchor {
                                range: result_range,
                                dynamic: cell.dynamic,
                                data_table: cell.kind == FKind::DataTable,
                            }
                        } else {
                            FormulaRole::ArrayMember { anchor: cell.at }
                        });
                    });
                }
            }
        }

        let formulas = FormulaReader {
            worksheet: self,
            masters,
            shared,
            mode: opts.formulas,
            missing_census,
        };
        let mut pending = Vec::new();
        for stored in self.cells_in_range(range) {
            let stored = stored?;
            let at = stored.index();
            let idx = result.offset(at);
            let cell = &mut result.cells[idx];
            let raw = stored.raw();
            let formula = raw.elements().find(|node| node.is(sml::CellFormula::QNAME));
            cell.stored = true;
            cell.has_formula = formula.is_some();
            cell.cell_metadata = raw.attr(QName::new("", "cm")).is_some();
            cell.rich_value = raw.attr(QName::new("", "vm")).is_some();
            cell.style = stored.style_index()?;
            (cell.date_kind, cell.scalar_date_format) = *kinds
                .entry(cell.style)
                .or_insert_with(|| formats.classify(cell.style));
            let data_type = stored.data_type();
            cell.iso_date = data_type == EnumValue::Known(sml::CellValues::Date);
            cell.stored_error = data_type == EnumValue::Known(sml::CellValues::Error);

            let array_member = matches!(cell.role.formula, Some(FormulaRole::ArrayMember { .. }));
            if let Some(formula) = formula.filter(|_| !array_member) {
                cell.formula = formulas.read(at, formula, cell);
            }
            let defer = would_strip.is_some()
                && (cell.has_formula || strip_results.get(idx) == Some(&true))
                && raw.elements().any(|node| {
                    node.is(sml::CellValue::QNAME) || node.is(sml::InlineString::QNAME)
                });
            let mut scalar_serial = 0.0;
            let value = stored.value().and_then(|value| {
                let number = match value {
                    CellValue::Number(number) => number,
                    _ => 0.0,
                };
                let projected = project_value(value, opts.dates, date1904, cell.date_kind, at)?;
                if matches!(projected, ReadValue::DateTime(_) | ReadValue::Time(_) | ReadValue::Duration(_)) {
                    scalar_serial = number;
                }
                Ok(projected)
            });
            let rich_text = if matches!(value, Ok(ReadValue::Text(_))) {
                let item = match stored.shared_string_index() {
                    Some(index) => strings.as_ref().and_then(|items| items.get(index)),
                    None => raw
                        .elements()
                        .find(|node| node.is(sml::InlineString::QNAME)),
                };
                item.is_some_and(|node| {
                    node.elements()
                        .any(|run| run.is(QName::new(crate::SML_NS, "r")))
                })
            } else {
                false
            };
            if defer {
                pending.push((idx, at, value, rich_text, scalar_serial));
            } else {
                cell.value = value?;
                cell.rich_text = rich_text;
                cell.scalar_serial = scalar_serial;
            }
        }
        // The cell views are gone, so the mask can consult the workbook's
        // mutable dependency state. A masked cache is ignored even if its
        // stored value could not be projected.
        if let Some(would_strip) = would_strip {
            let candidates = pending.len();
            for (idx, at, value, rich_text, scalar_serial) in pending {
                let cell = &mut result.cells[idx];
                if would_strip(self.wb, at, candidates)? {
                    // The sequential strip removes the cached value and its type.
                    cell.iso_date = false;
                    cell.stored_error = false;
                } else {
                    cell.value = value?;
                    cell.rich_text = rich_text;
                    cell.scalar_serial = scalar_serial;
                }
            }
        }
        Ok(result)
    }
}

/// The range with both corners checked on the sheet; `None` for an inverted one, which reads as
/// empty (openpyxl `ws["C3:A1"]` is `()`, #926).
pub(crate) fn ordered(range: CellRange) -> Result<Option<CellRange>> {
    CellIndex::new(range.first.row, range.first.col)?;
    CellIndex::new(range.last.row, range.last.col)?;
    Ok((!range.is_inverted()).then_some(range))
}

impl RangeRead {
    /// Classifies a row-major entry of this rectangle as a scalar.
    ///
    /// A blocked role scan returns its original error for every index. Cell
    /// contents are inspected only within this rectangle, whereas worksheet
    /// scalar reads validate cell coordinates across the whole sheet.
    /// If any value in the rectangle cannot be projected, `read_range` returns
    /// an error before classification. A single-cell scalar read may return
    /// `Ok(None)` for such a cell, for example a formula with an invalid cache
    /// or a cell with an invalid ISO date.
    /// An out-of-bounds index returns `InvalidArgument`.
    pub fn scalar(&self, index: usize, opts: &ScalarOptions) -> Result<Option<CellValue>> {
        if let Some(error) = &self.role_error {
            return Err(error.to_error());
        }
        let cell = self.cells.get(index).ok_or_else(|| {
            Error::invalid_argument(None, format!("scalar index {index} is outside the range read"))
        })?;
        if cell.has_formula
            || cell.cell_metadata
            || cell.rich_value
            || cell.rich_text
            || cell.iso_date
            || (cell.stored_error && !opts.allow_error)
            || cell.role.formula.is_some()
            || cell.merge_overlap
            || matches!(cell.role.merge, Some(MergeRole::Member { .. }))
            || (cell.role.merge.is_some() && !opts.allow_merge_anchor)
        {
            return Ok(None);
        }
        let value = match &cell.value {
            ReadValue::Blank => CellValue::Empty,
            ReadValue::Number(value) => CellValue::Number(*value),
            ReadValue::Text(value) => CellValue::String(value.clone()),
            ReadValue::Bool(value) => CellValue::Bool(*value),
            ReadValue::Error(value) => CellValue::Error(value.clone()),
            ReadValue::DateTime(_) | ReadValue::Time(_) | ReadValue::Duration(_) => {
                CellValue::Number(cell.scalar_serial)
            }
        };
        scalar_value(value, opts, || Ok(cell.scalar_date_format))
    }

    fn set_role_error(&mut self, error: RoleError) {
        self.roles_incomplete = Some(error.to_error().kind());
        self.role_error = Some(error);
    }

    fn offset(&self, pos: CellIndex) -> usize {
        ((pos.row - self.range.first.row) as usize * self.width as usize)
            + (pos.col - self.range.first.col) as usize
    }

    fn assign(&mut self, coverage: CellRange, mut apply: impl FnMut(&mut RangeCell, CellIndex)) {
        let overlap = CellRange {
            first: CellIndex {
                row: coverage.first.row.max(self.range.first.row),
                col: coverage.first.col.max(self.range.first.col),
            },
            last: CellIndex {
                row: coverage.last.row.min(self.range.last.row),
                col: coverage.last.col.min(self.range.last.col),
            },
        };
        for row in overlap.first.row..=overlap.last.row {
            for col in overlap.first.col..=overlap.last.col {
                let pos = CellIndex { row, col };
                let offset = self.offset(pos);
                apply(&mut self.cells[offset], pos);
            }
        }
    }
}

struct Formats<'a> {
    workbook: &'a Workbook,
    ids: Vec<Option<u32>>,
    codes: HashMap<u32, &'a str>,
}

impl<'a> Formats<'a> {
    fn new(workbook: &'a Workbook, part: Option<&str>) -> Self {
        let mut result = Self {
            workbook,
            ids: Vec::new(),
            codes: HashMap::new(),
        };
        let Some(root) = part
            .and_then(|part| workbook.pkg.parsed_part(part))
            .map(|doc| doc.root())
        else {
            return result;
        };
        if !root.is(sml::Stylesheet::QNAME) {
            return result;
        }
        let id = |node: &RawNode| {
            node.attr(QName::new("", "numFmtId"))
                .and_then(|value| value.trim().parse().ok())
        };
        for table in root.elements() {
            if table.is(sml::CellFormats::QNAME) && result.ids.is_empty() {
                result.ids.extend(
                    table
                        .elements()
                        .map(|node| node.is(sml::CellFormat::QNAME).then(|| id(node)).flatten()),
                );
            }
            if table.is(sml::NumberingFormats::QNAME) && result.codes.is_empty() {
                for node in table
                    .elements()
                    .filter(|node| node.is(sml::NumberingFormat::QNAME))
                {
                    if let (Some(id), Some(code)) =
                        (id(node), node.attr(QName::new("", "formatCode")))
                    {
                        result.codes.entry(id).or_insert(code);
                    }
                }
            }
        }
        result
    }

    fn classify(&self, style: u32) -> (Option<DateKind>, bool) {
        if let Some(styles) = &self.workbook.registries.styles {
            let (id, code) = styles.num_format_of(style);
            let custom = id.filter(|id| styles.codes.contains_key(id)).and(code);
            return (
                date_kind(id, custom.as_deref()),
                is_date_format(id, custom.as_deref()),
            );
        }
        let id = self.ids.get(style as usize).copied().flatten();
        let custom = id.and_then(|id| self.codes.get(&id).copied());
        (date_kind(id, custom), is_date_format(id, custom))
    }
}

struct FormulaReader<'a, 'wb> {
    worksheet: &'a Worksheet<'wb>,
    masters: HashMap<u32, &'a FCell>,
    shared: HashMap<CellIndex, &'a FCell>,
    mode: FormulaRead,
    missing_census: bool,
}

impl FormulaReader<'_, '_> {
    fn read(&self, at: CellIndex, formula: &RawNode, cell: &mut RangeCell) -> FormulaText {
        let ordinary = || {
            if self.mode == FormulaRead::Text {
                FormulaText::Text(formula.text().into_owned())
            } else {
                FormulaText::None
            }
        };
        if let Some(shared) = self.shared.get(&at)
            && let FKind::Shared { master, .. } = shared.kind
        {
            if master {
                cell.role.formula = shared.range.map(FormulaRole::SharedMaster);
                return ordinary();
            }
            let source = shared
                .shared_source(|si| self.masters.get(&si).copied())
                .map(|(source, _)| source);
            cell.role.formula = Some(FormulaRole::SharedMember {
                master: source.map(|master| master.at),
            });
            return match (self.mode, source) {
                (FormulaRead::Omit, _) => FormulaText::None,
                (FormulaRead::Text, None) => FormulaText::Unavailable("no shared master"),
                (FormulaRead::Text, Some(source)) => self
                    .worksheet
                    .translate_shared_formula(&source.text, source.at, at)
                    .map_or(
                        FormulaText::Unavailable("untranslatable"),
                        FormulaText::Text,
                    ),
            };
        }
        if self.mode == FormulaRead::Text
            && self.missing_census
            && formula
                .attr(QName::new("", "t"))
                .is_some_and(|kind| kind.trim() == "shared")
            && (formula.attr(QName::new("", "ref")).is_none() || formula.text().is_empty())
        {
            return FormulaText::Unavailable("census incomplete");
        }
        ordinary()
    }
}

fn project_value(
    value: CellValue,
    mode: DateRead,
    date1904: bool,
    kind: Option<DateKind>,
    at: CellIndex,
) -> Result<ReadValue> {
    Ok(match value {
        CellValue::Empty => ReadValue::Blank,
        CellValue::String(value) => ReadValue::Text(value),
        CellValue::Bool(value) => ReadValue::Bool(value),
        CellValue::Error(value) => ReadValue::Error(value),
        CellValue::Number(value) if mode == DateRead::Serial => ReadValue::Number(value),
        CellValue::Number(value) => match kind {
            Some(DateKind::Elapsed) if value.is_finite() && value >= 0.0 => {
                ReadValue::Duration(value)
            }
            Some(DateKind::Time) if (0.0..1.0).contains(&value) => {
                ExcelDateTime::from_serial(value, date1904)
                    .and_then(|date| {
                        ExcelDateTime::from_hms(date.hour(), date.minute(), date.second())
                    })
                    .map_or(ReadValue::Number(value), ReadValue::Time)
            }
            Some(DateKind::Date | DateKind::DateTime | DateKind::Time) => {
                ExcelDateTime::from_serial(value, date1904)
                    .map_or(ReadValue::Number(value), ReadValue::DateTime)
            }
            _ => ReadValue::Number(value),
        },
        CellValue::Date(value) => {
            let bad = || Error::InvalidValue {
                cell: at.to_string(),
                message: format!("invalid ISO date or time {value:?}"),
            };
            let parsed = read_iso_date(&value).ok_or_else(bad)?;
            match mode {
                DateRead::Serial => ReadValue::Number(parsed.serial(date1904).ok_or_else(bad)?),
                DateRead::Typed if parsed.year().is_none() => ReadValue::Time(parsed),
                DateRead::Typed => ReadValue::DateTime(parsed),
            }
        }
    })
}

fn read_iso_date(value: &str) -> Option<ExcelDateTime> {
    use crate::setters::parse_iso_date;

    if let Some(parsed) = parse_iso_date(value) {
        return Some(parsed);
    }
    if value.len() == 10 && value.as_bytes()[4] == b'-' && value.as_bytes()[7] == b'-' {
        return parse_iso_date(&format!("{value}T00:00:00.000Z"));
    }
    let (date, time) = value
        .split_once('T')
        .map_or((None, value), |(date, time)| (Some(date), time));
    let time = time.strip_suffix('Z').unwrap_or(time);
    let (seconds, fraction) = time.split_once('.').unwrap_or((time, "000"));
    if seconds.len() != 8 || fraction.is_empty() || fraction.len() > 3 {
        return None;
    }
    let fraction = format!("{fraction:0<3}");
    match date {
        Some(date) => parse_iso_date(&format!("{date}T{seconds}.{fraction}Z")),
        None => parse_iso_date(&format!("{seconds}.{fraction}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_read_keeps_the_package_generation_and_style_registry() {
        let mut workbook = Workbook::new().unwrap();
        let generation = workbook.pkg.generation();
        for _ in 0..2 {
            let result = workbook
                .read_range(
                    SheetRef::Index(0),
                    CellRange::parse("A1:B3").unwrap(),
                    &ReadOptions::default(),
                )
                .unwrap();
            assert!(result.cells.iter().all(|cell| !cell.stored));
        }
        assert_eq!(workbook.pkg.generation(), generation);
        assert!(workbook.registries.styles.is_none());
    }

    #[test]
    fn cache_mask_can_consult_the_workbook_and_hide_invalid_cached_values() {
        const PART: &str = "xl/worksheets/sheet1.xml";
        let bytes = Workbook::new().unwrap().to_bytes().unwrap();
        let mut package = ooxml_core::Package::from_bytes(bytes).unwrap();
        let original = String::from_utf8(package.read_part(PART).unwrap()).unwrap();
        let populated = original.replace("<sheetData/>", "<sheetData><row r='1'><c r='A1'><f>1</f><v>invalid</v></c><c r='B1'><f>2</f></c><c r='C1'><v>3</v></c></row></sheetData>");
        assert_ne!(original, populated);
        package.set_part(PART, populated.into_bytes()).unwrap();
        let bytes = package.to_bytes().unwrap();
        let mut workbook = Workbook::from_bytes(bytes).unwrap();
        let area = CellRange::parse("A1:C1").unwrap();
        let options = ReadOptions::default();
        let mut sheet = workbook.worksheet().unwrap();
        std::assert_matches!(
            sheet.read_range(area, &options),
            Err(Error::InvalidValue { .. })
        );
        let mut asked = Vec::new();
        let mut mask = |book: &mut Workbook, at, candidates| {
            asked.push((at, candidates));
            Ok(!book.date1904()?)
        };
        let read = sheet
            .read_range_with_cache_mask(area, &options, Some(&mut mask))
            .unwrap();
        assert_eq!(asked, [(CellIndex::parse("A1").unwrap(), 1)]);
        assert!(read.cells[0].has_formula && read.cells[1].has_formula);
        assert_eq!(read.cells[0].value, ReadValue::Blank);
        assert_eq!(read.cells[1].value, ReadValue::Blank);
        assert_eq!(read.cells[2].value, ReadValue::Number(3.0));
    }
}

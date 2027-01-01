//! An append-only writer for new workbooks (ADR-0042, W1). Rows are encoded
//! into a reused buffer and deflated group by group (ADR-0030 D1); everything
//! outside the rows comes from a private [`Workbook`].

use std::io::{Cursor, Seek, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use ooxml_core::{ChunkKey, ChunkedEntry};

use crate::streaming::{RowCell, RowLayout, SharedTextWriter, encode_row_into};
use crate::{CellIndex, CellValue, Error, Result, Workbook};

/// Rows per deflate group (ADR-0030 §0 item 2).
const GROUP_ROWS: u32 = 1024;
/// The room a sheet keeps for its header and footer and the compression overhead (ADR-0042 §8).
const RESERVE: u64 = 256 << 20;
const SST_PART: &str = "xl/sharedStrings.xml";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// How strings are stored (ADR-0042 §4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowStrings {
    /// One shared-string table, written at finish (what Excel writes).
    #[default]
    Shared,
    /// `t="inlineStr"` in the cell; no table is kept.
    Inline,
}

/// Settings of a [`RowWriter`].
#[derive(Clone, Copy, Debug)]
pub struct RowWriterOptions {
    pub strings: RowStrings,
    /// DEFLATE level 0-9 of the parts written fresh; 6 is `Package`'s default.
    pub deflate_level: u8,
    /// The creation time in `docProps/core.xml`; `None` reads the clock once, in `new`.
    pub created: Option<SystemTime>,
}

impl Default for RowWriterOptions {
    fn default() -> Self {
        Self { strings: RowStrings::Shared, deflate_level: 6, created: None }
    }
}

/// One value of a row. Formulas, rich text, dates and styles come in later units.
#[derive(Clone, Debug, PartialEq)]
pub struct RowValue(CellValue);

impl RowValue {
    /// A cell with nothing in it. Unstyled, it writes nothing.
    pub fn empty() -> Self {
        Self(CellValue::Empty)
    }

    /// An error value such as `#N/A`; any other text is refused when the row is written.
    pub fn error(text: &str) -> Self {
        Self(CellValue::Error(text.to_owned()))
    }
}

impl From<&str> for RowValue {
    fn from(text: &str) -> Self {
        Self(CellValue::String(text.to_owned()))
    }
}
impl From<String> for RowValue {
    fn from(text: String) -> Self {
        Self(CellValue::String(text))
    }
}
impl From<f64> for RowValue {
    fn from(number: f64) -> Self {
        Self(CellValue::Number(number))
    }
}
impl From<i32> for RowValue {
    fn from(number: i32) -> Self {
        Self(CellValue::Number(f64::from(number)))
    }
}
impl From<u32> for RowValue {
    fn from(number: u32) -> Self {
        Self(CellValue::Number(f64::from(number)))
    }
}
impl From<bool> for RowValue {
    fn from(value: bool) -> Self {
        Self(CellValue::Bool(value))
    }
}

/// Attributes of a row (ADR-0042 §2; the row style comes with W2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowOptions {
    /// Height in points, 0-409.
    pub height: Option<f64>,
    pub hidden: bool,
    /// Outline level, 0-7.
    pub outline_level: u8,
    pub collapsed: bool,
}

/// A sheet of the writer that made it; another writer refuses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SheetId {
    writer: u64,
    index: usize,
}

/// Why [`RowWriter::finish`] or [`RowWriter::finish_to`] did not write.
pub enum FinishError {
    /// Refused before anything was written; the writer is unchanged.
    Refused { error: Error, writer: Box<RowWriter> },
    /// The output failed or the private workbook did; the writer is gone and the output unspecified.
    Io(Error),
}

impl std::fmt::Debug for FinishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused { error, .. } => f.debug_struct("Refused").field("error", error).finish_non_exhaustive(),
            Self::Io(error) => f.debug_tuple("Io").field(error).finish(),
        }
    }
}

impl std::fmt::Display for FinishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused { error, .. } | Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for FinishError {}

struct SheetState {
    part: String,
    entry: ChunkedEntry,
    /// The rows of the current group, not yet handed to `entry`.
    group: String,
    current_group: Option<u32>,
    last_row: Option<u32>,
    /// First row, and first and last column, of the cells written.
    first_row: u32,
    last_cell_row: u32,
    columns: Option<(u32, u32)>,
}

/// A builder for a new workbook whose rows are written in order and cannot be read back.
pub struct RowWriter {
    id: u64,
    options: RowWriterOptions,
    book: Workbook,
    sheets: Vec<SheetState>,
    strings: SharedTextWriter,
    shared_refs: u64,
    row: String,
    limit: u64,
    in_call: bool,
    broken: bool,
}

impl std::fmt::Debug for RowWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowWriter").field("sheets", &self.sheets.len()).finish_non_exhaustive()
    }
}

impl RowWriter {
    /// A writer with [`RowWriterOptions::default`].
    pub fn new() -> Result<Self> {
        Self::with_options(RowWriterOptions::default())
    }

    /// A writer with no sheet yet.
    ///
    /// # Errors
    /// `InvalidArgument` for a level above 9.
    pub fn with_options(options: RowWriterOptions) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if options.deflate_level > 9 {
            return Err(Error::invalid_argument(None, format!("DEFLATE level {} is not in 0..=9", options.deflate_level)));
        }
        let mut book = Workbook::new_empty_at(options.created.unwrap_or_else(SystemTime::now))?;
        book.pkg.set_deflate_level(options.deflate_level)?;
        Ok(Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            options,
            book,
            sheets: Vec::new(),
            strings: SharedTextWriter::default(),
            shared_refs: 0,
            row: String::new(),
            limit: u64::from(u32::MAX) - RESERVE,
            in_call: false,
            broken: false,
        })
    }

    /// The row-text limit of ADR-0042 §8, for tests.
    #[cfg(test)]
    pub(crate) fn with_limit(mut self, limit: u64) -> Self {
        self.limit = limit;
        self
    }

    fn enter(&mut self) -> Result<()> {
        if self.in_call || self.broken {
            return Err(Error::Poisoned("the row writer was left in the middle of a call".into()));
        }
        self.in_call = true;
        Ok(())
    }

    fn sheet_index(&self, sheet: SheetId) -> Result<usize> {
        if sheet.writer != self.id || sheet.index >= self.sheets.len() {
            return Err(Error::invalid_argument(None, "sheet id from another row writer".into()));
        }
        Ok(sheet.index)
    }

    /// Adds a sheet after the last one. A bad or duplicate name is refused as `Workbook::add_sheet` refuses it.
    pub fn add_sheet(&mut self, name: &str) -> Result<SheetId> {
        self.enter()?;
        let result = self.add_sheet_inner(name);
        self.in_call = false;
        result
    }

    fn add_sheet_inner(&mut self, name: &str) -> Result<SheetId> {
        let position = self.sheets.len();
        if let Err(error) = self.book.add_sheet(name, position) {
            self.broken = matches!(self.book.edit_refusal(), Some(Error::Poisoned(_)));
            return Err(error);
        }
        let part = self.book.sheets[position].part.clone().expect("a worksheet has a part");
        self.sheets.push(SheetState {
            part,
            entry: ChunkedEntry::new(self.options.deflate_level),
            group: String::new(),
            current_group: None,
            last_row: None,
            first_row: 0,
            last_cell_row: 0,
            columns: None,
        });
        Ok(SheetId { writer: self.id, index: position })
    }

    /// Writes the row after the last one of `sheet` (row 0 first), cells from column 0.
    pub fn append_row(&mut self, sheet: SheetId, cells: impl IntoIterator<Item = RowValue>) -> Result<()> {
        let index = self.sheet_index(sheet)?;
        let row = self.sheets[index].last_row.map_or(0, |last| last.saturating_add(1));
        let cells = cells.into_iter().enumerate().map(|(i, v)| (u32::try_from(i).unwrap_or(u32::MAX), v));
        self.write_row(sheet, row, cells, RowOptions::default())
    }

    /// Writes row `row` (0-based, above the last one written) with cells at the given 0-based
    /// columns, which must increase. Rows between are left empty.
    pub fn write_row(
        &mut self, sheet: SheetId, row: u32, cells: impl IntoIterator<Item = (u32, RowValue)>, options: RowOptions,
    ) -> Result<()> {
        let index = self.sheet_index(sheet)?;
        self.enter()?;
        let result = self.write_row_inner(index, row, cells, options);
        self.in_call = false;
        result
    }

    fn write_row_inner(
        &mut self, index: usize, row: u32, cells: impl IntoIterator<Item = (u32, RowValue)>, options: RowOptions,
    ) -> Result<()> {
        if let Some(last) = self.sheets[index].last_row.filter(|&last| row <= last) {
            return Err(Error::invalid_argument(None, format!("row {} is not above the last row written, {}", row + 1, last + 1)));
        }
        let layout = RowLayout {
            style: None,
            height: options.height,
            hidden: options.hidden,
            outline_level: options.outline_level,
            collapsed: options.collapsed,
        };
        let cells = cells.into_iter().map(|(column, value)| (column, RowCell::from(value.0)));
        let shared = self.options.strings == RowStrings::Shared;
        let checkpoint = self.strings.checkpoint();
        self.row.clear();
        let strings = shared.then_some(&mut self.strings);
        let stats = match encode_row_into(&mut self.row, row, cells, layout, strings) {
            Ok(stats) => stats,
            Err(error) => {
                self.strings.rollback(checkpoint);
                return Err(error);
            }
        };
        let sheet = &mut self.sheets[index];
        if sheet.entry.rows_len() + (sheet.group.len() + self.row.len()) as u64 >= self.limit {
            self.strings.rollback(checkpoint);
            return Err(Error::invalid_argument(None, "the sheet's rows would pass the size limit of the writer".into()));
        }
        // commit
        let group = row / GROUP_ROWS;
        if let Some(current) = sheet.current_group.filter(|&current| current != group) {
            sheet.entry.push_group(ChunkKey::Group(current), sheet.group.as_bytes());
            sheet.group.clear();
        }
        sheet.current_group = Some(group);
        sheet.group.push_str(&self.row);
        sheet.last_row = Some(row);
        self.shared_refs += stats.shared_refs;
        if let Some((first, last)) = stats.columns {
            if sheet.columns.is_none() {
                sheet.first_row = row;
            }
            sheet.last_cell_row = row;
            sheet.columns = Some(sheet.columns.map_or((first, last), |(a, b)| (a.min(first), b.max(last))));
        }
        Ok(())
    }

    /// The workbook as bytes. See [`Self::finish_to`].
    pub fn finish(self) -> std::result::Result<Vec<u8>, FinishError> {
        Ok(self.finish_to(Cursor::new(Vec::new()))?.into_inner())
    }

    /// Writes the workbook to `out`.
    ///
    /// # Errors
    /// `Refused` with the writer unchanged when there is no sheet, the table of shared strings
    /// would pass the size limit, or the writer is poisoned; `Io` after that.
    pub fn finish_to<W: Write + Seek>(self, out: W) -> std::result::Result<W, FinishError> {
        let (headers, sst) = match self.prepare() {
            Ok(prepared) => prepared,
            Err(error) => return Err(FinishError::Refused { error, writer: Box::new(self) }),
        };
        self.write_all(out, headers, sst).map_err(FinishError::Io)
    }

    /// Everything `finish` can refuse, read-only: each sheet's header and footer, and the table's XML.
    fn prepare(&self) -> Result<(Vec<(String, String)>, Option<String>)> {
        if self.in_call || self.broken {
            return Err(Error::Poisoned("the row writer was left in the middle of a call".into()));
        }
        if self.sheets.is_empty() {
            return Err(Error::invalid_argument(None, "a workbook needs a sheet".into()));
        }
        let headers = self.sheets.iter().map(|sheet| self.header_footer(sheet)).collect::<Result<Vec<_>>>()?;
        let sst = (self.options.strings == RowStrings::Shared).then(|| {
            let items = self.strings.items_xml(0, self.strings.len());
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<sst xmlns=\"{MAIN_NS}\" count=\"{}\" uniqueCount=\"{}\">{items}</sst>",
                self.shared_refs,
                self.strings.len()
            )
        });
        if sst.as_ref().is_some_and(|sst| sst.len() as u64 >= self.limit) {
            return Err(Error::invalid_argument(None, "the table of shared strings would pass the size limit of the writer".into()));
        }
        Ok((headers, sst))
    }

    /// The text of the sheet's part before its rows (with `<sheetData>` opened and the dimension set)
    /// and after them (from `</sheetData>`), cut from the private workbook's serialized sheet.
    fn header_footer(&self, sheet: &SheetState) -> Result<(String, String)> {
        let bug = |what: &str| Error::Poisoned(format!("the private worksheet {}: {what}", sheet.part));
        let text = String::from_utf8(self.book.pkg.read_part(&sheet.part)?).map_err(|_| bug("is not UTF-8"))?;
        let at = text.find("<sheetData").ok_or_else(|| bug("has no sheetData"))?;
        let rest = &text[at..];
        let after = if let Some(rest) = rest.strip_prefix("<sheetData/>") {
            rest
        } else if let Some(rest) = rest.strip_prefix("<sheetData></sheetData>") {
            rest
        } else {
            return Err(bug("has a sheetData that is not empty"));
        };
        let mut header = text[..at].to_owned();
        let dimension = match sheet.columns {
            None => "A1".to_owned(),
            Some((first, last)) => {
                let a = CellIndex::new(sheet.first_row, first)?;
                let b = CellIndex::new(sheet.last_cell_row, last)?;
                if a == b { a.to_string() } else { format!("{a}:{b}") }
            }
        };
        let element = format!("<dimension ref=\"{dimension}\"/>");
        if let Some(start) = header.find("<dimension ") {
            let end = header[start..].find("/>").ok_or_else(|| bug("has a broken dimension"))? + start + 2;
            header.replace_range(start..end, &element);
        } else {
            let at = ["<sheetViews", "<sheetFormatPr", "<cols", "<sheetData"].iter().find_map(|tag| header.find(tag)).unwrap_or(header.len());
            header.insert_str(at, &element);
        }
        header.push_str("<sheetData>");
        Ok((header, format!("</sheetData>{after}")))
    }

    fn write_all<W: Write + Seek>(mut self, out: W, headers: Vec<(String, String)>, sst: Option<String>) -> Result<W> {
        match sst {
            Some(xml) => self.book.pkg.set_part(SST_PART, xml)?,
            None => {
                self.book.prune_empty_template_shared_strings()?;
            }
        }
        let mut entries = Vec::with_capacity(self.sheets.len());
        for (sheet, (header, footer)) in self.sheets.iter_mut().zip(headers) {
            if let Some(group) = sheet.current_group {
                sheet.entry.push_group(ChunkKey::Group(group), sheet.group.as_bytes());
            }
            let mut entry = std::mem::replace(&mut sheet.entry, ChunkedEntry::new(0));
            entry.set_header_footer(header.into_bytes(), footer.into_bytes());
            entries.push((sheet.part.clone(), entry));
        }
        Ok(self.book.pkg.write_to_with_entries(out, entries)?)
    }
}

#[cfg(test)]
mod tests;

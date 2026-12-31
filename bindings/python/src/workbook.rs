//! `Workbook`: an xlsx Journal session (ADR-0023 §11.1, §11.4, §12).
//!
//! Every method converts its arguments with the GIL held, then runs one call
//! on the locked Journal with the GIL released (`handles::run`), then
//! converts the owned result. Rows and columns are 1-based, sheets are a
//! name or a 0-based position.

use std::path::PathBuf;

use ooxml_xlsx::{
    Alignment, Border, CellIndex, CellRange, Color, DateWrite, DECLARED_FONT_NAME, DECLARED_FONT_SIZE, DeclaredFont, Fill, Font, Gradient, FontSize, Side, Tint, Underline, VertAlign, DECLARED_FONT_CONDENSE, DECLARED_FONT_EXTEND, DateRead, Error, FormulaRead, Journal, ReadOptions, ResolvedName, UsedRange,
};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyList, PyString, PyTuple};

use crate::errors::{CrateError, convert, convert_binding_at};
use crate::handles::{self, Handle, TxnOps, run, run_commit, run_labeled};
use crate::xlsx_map::{
    FormulaMode, ReadFailure, RefArg, SheetArg, Types, Val, cell_arg, cell_writes_arg, column_arg, count_arg, defined_name, header_text,
    list_of, read_rows, row_arg, rows_arg, used_mode, value_arg, writes_of,
};

/// An open workbook: a Journal session (edits are logged and applied at
/// `save`/`to_bytes`).
#[pyclass(frozen)]
pub struct Workbook {
    handle: Handle<Journal>,
}

fn journal_handle(journal: Journal) -> Handle<Journal> {
    Handle::with_transactions(
        journal,
        TxnOps { seq: |j| j.current_seq(), rollback: |j, entry| j.truncate(entry) },
    )
}

fn session(mut journal: Journal) -> Journal {
    journal.set_api_python();
    journal
}

/// The name for annotating an error: as given, or the name at a position.
fn sheet_label(journal: &mut Journal, sheet: &SheetArg) -> Option<String> {
    match sheet {
        SheetArg::Name(name) => Some(name.clone()),
        SheetArg::Index(i) => journal.sheet_names().ok().and_then(|names| names.get(*i).cloned()),
    }
}

/// `call` on the sheet's name. A position past the sheets is held, and the
/// call runs on `""` (no sheet's name): its own earlier checks (keys, guard)
/// refuse first, as in Rust; its missing-sheet refusal becomes the held one.
fn on_sheet_name(journal: &mut Journal, sheet: &SheetArg, call: impl FnOnce(&mut Journal, &str) -> Result<(), Error>) -> Result<(), Error> {
    let (name, held) = match sheet {
        SheetArg::Name(name) => (name.clone(), None),
        SheetArg::Index(_) => match sheet.name_in(&journal.sheet_names()?) {
            Ok(name) => (name, None),
            Err(e) => (String::new(), Some(e)),
        },
    };
    match (call(journal, &name), held) {
        (Err(Error::NoSuchSheet(_)), Some(held)) => Err(held),
        (result, _) => result,
    }
}

fn first_row(first: Option<u32>) -> Option<u32> {
    first.map(|row| row + 1)
}

#[pymethods]
impl Workbook {
    /// Opens a workbook file.
    #[staticmethod]
    fn open(py: Python<'_>, path: PathBuf) -> PyResult<Self> {
        let filename = path.to_string_lossy().into_owned();
        let value = py.detach(|| Journal::open(&path));
        match value {
            Ok(value) => Ok(Self { handle: journal_handle(session(value)) }),
            Err(error) => Err(convert(py, error, None, Some(&filename))),
        }
    }

    /// Opens a workbook from bytes.
    #[staticmethod]
    fn from_bytes(py: Python<'_>, bytes: Vec<u8>) -> PyResult<Self> {
        let value = py.detach(|| Journal::from_bytes(bytes));
        match value {
            Ok(value) => Ok(Self { handle: journal_handle(session(value)) }),
            Err(error) => Err(convert(py, error, None, None)),
        }
    }

    /// A new empty workbook.
    #[staticmethod]
    fn new(py: Python<'_>) -> PyResult<Self> {
        let value = py.detach(Journal::new);
        match value {
            Ok(value) => Ok(Self { handle: journal_handle(session(value)) }),
            Err(error) => Err(convert(py, error, None, None)),
        }
    }

    /// Commits the logged edits and saves to a path (temporary file and rename).
    fn save(&self, py: Python<'_>, path: PathBuf) -> PyResult<()> {
        let filename = path.to_string_lossy().into_owned();
        run_commit(py, &self.handle, Some(&filename), |j| j.save(&path))
    }

    /// Commits the logged edits and returns the workbook bytes.
    fn to_bytes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let bytes: Vec<u8> = run_commit(py, &self.handle, None, |j| j.to_bytes())?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Sheet names in workbook order (every kind of sheet).
    fn sheet_names(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        run(py, &self.handle, None, None, |j| j.sheet_names())
    }

    /// Whether the workbook uses the 1904 date system.
    #[getter]
    fn date1904(&self, py: Python<'_>) -> PyResult<bool> {
        run(py, &self.handle, None, None, |j| j.date1904())
    }

    /// Adds a sheet at a 0-based `position` (the end by default).
    #[pyo3(signature = (name, position=None))]
    fn add_sheet(&self, py: Python<'_>, name: String, position: Option<i64>) -> PyResult<()> {
        let position = position
            .map(|p| usize::try_from(p).map_err(|_| PyValueError::new_err("position is 0-based and must be >= 0")))
            .transpose()?;
        run(py, &self.handle, None, None, |j| {
            let at = match position {
                Some(p) => p,
                None => j.sheet_names()?.len(),
            };
            j.add_sheet(&name, at)
        })
    }

    /// Renames a sheet.
    fn rename_sheet(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, new: String) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        self.on_sheet(py, &sheet, |j| {
            let name = sheet.name_in(&j.sheet_names()?)?;
            j.rename_sheet(&name, &new)
        })
    }

    /// Deletes a sheet.
    fn delete_sheet(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        self.on_sheet(py, &sheet, |j| {
            let name = sheet.name_in(&j.sheet_names()?)?;
            j.delete_sheet(&name)
        })
    }

    /// Moves a sheet to a 0-based position.
    fn move_sheet(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, to: i64) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let to = usize::try_from(to).map_err(|_| PyValueError::new_err("`to` is a 0-based position and must be >= 0"))?;
        self.on_sheet(py, &sheet, |j| {
            let from = sheet.index_in(&j.sheet_names()?)?;
            j.move_sheet(from, to)
        })
    }

    /// The used range as an A1 string, or `None`. `mode` is `"values"` or `"stored"`.
    #[pyo3(signature = (sheet, mode="values"))]
    fn used_range(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, mode: &str) -> PyResult<Option<String>> {
        let (sheet, mode) = (SheetArg::parse(sheet)?, used_mode(mode)?);
        let range = self.on_sheet(py, &sheet, |j| j.used_range(sheet.as_ref(), mode))?;
        Ok(range.map(|r| r.to_string()))
    }

    /// The 1-based row where an append starts, or `None` when the sheet (or
    /// column) is full. `column` is letters or a 1-based int.
    #[pyo3(signature = (sheet, column=None, mode="values"))]
    fn first_free_row(
        &self, py: Python<'_>, sheet: &Bound<'_, PyAny>, column: Option<&Bound<'_, PyAny>>, mode: &str,
    ) -> PyResult<Option<u32>> {
        let (sheet, mode) = (SheetArg::parse(sheet)?, used_mode(mode)?);
        let column = column.map(|c| column_arg(py, c)).transpose()?;
        let row = self.on_sheet(py, &sheet, |j| j.first_free_row(sheet.as_ref(), column, mode))?;
        Ok(first_row(row))
    }

    /// Reads a rectangle as a list of rows.
    #[pyo3(signature = (sheet, r#ref, *, header=false, formulas="value", dates=true))]
    fn read_range<'py>(
        &self, py: Python<'py>, sheet: &Bound<'py, PyAny>, r#ref: &Bound<'py, PyAny>, header: bool, formulas: &str,
        dates: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let (sheet, rng, mode) = (SheetArg::parse(sheet)?, RefArg::parse(py, r#ref)?, FormulaMode::parse(formulas)?);
        let types = Types::new(py)?;
        let rows = self.read_rows(py, &types, &sheet, rng, mode, dates)?;
        if !header {
            return Ok(list_of(py, rows)?.into_any());
        }
        let mut rows = rows.into_iter();
        let head: Vec<String> = match rows.next() {
            Some(first) => first.iter().map(|c| header_text(c, mode)).collect::<PyResult<_>>()?,
            None => Vec::new(),
        };
        let rest = list_of(py, rows.collect())?;
        Ok(PyTuple::new(py, [PyList::new(py, head)?.into_any(), rest.into_any()])?.into_any())
    }

    /// The value of one cell.
    fn read_cell<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>, r#ref: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let (sheet, at) = (SheetArg::parse(sheet)?, cell_arg(py, r#ref)?);
        let types = Types::new(py)?;
        let rng = RefArg::Range(CellRange { first: at, last: at });
        let rows = self.read_rows(py, &types, &sheet, rng, FormulaMode::Value, true)?;
        Ok(rows.into_iter().next().and_then(|r| r.into_iter().next()).unwrap_or_else(|| py.None().into_bound(py)))
    }

    /// The `Formula` of one cell, or `None` when it has none.
    fn read_formula<'py>(
        &self, py: Python<'py>, sheet: &Bound<'py, PyAny>, r#ref: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let (sheet, at) = (SheetArg::parse(sheet)?, cell_arg(py, r#ref)?);
        let types = Types::new(py)?;
        let rng = RefArg::Range(CellRange { first: at, last: at });
        let rows = self.read_rows(py, &types, &sheet, rng, FormulaMode::Formula, true)?;
        match rows.into_iter().next().and_then(|r| r.into_iter().next()) {
            Some(cell) if cell.is_instance(&types.formula)? => Ok(cell),
            _ => Ok(py.None().into_bound(py)),
        }
    }

    /// Writes `(ref, value)` pairs as one batch; a `None` value writes nothing.
    fn write_cells(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let types = Types::new(py)?;
        let cells = cell_writes_arg(py, &types, cells)?;
        if cells.is_empty() {
            // Nothing to write; still resolve the sheet so a bad one raises.
            return self.on_sheet(py, &sheet, |j| j.used_range(sheet.as_ref(), UsedRange::Stored).map(drop));
        }
        self.on_sheet(py, &sheet, |j| j.write_cells(sheet.as_ref(), &writes_of(&cells)))
    }

    /// Writes rows from `top_left`, skipping unchanged cells and `None`
    /// values. Returns the number of cells written.
    fn write_range(
        &self, py: Python<'_>, sheet: &Bound<'_, PyAny>, top_left: &Bound<'_, PyAny>, rows: &Bound<'_, PyAny>,
    ) -> PyResult<usize> {
        let (sheet, at) = (SheetArg::parse(sheet)?, cell_arg(py, top_left)?);
        let types = Types::new(py)?;
        let cells = rows_arg(py, &types, at, rows)?;
        self.on_sheet(py, &sheet, |j| j.write_changed_cells(sheet.as_ref(), &writes_of(&cells)))
    }

    /// Appends rows below the last used row (of `key_column`, if given),
    /// from `start_column` (default `"A"`). Returns the 1-based row of the first appended row.
    #[pyo3(signature = (sheet, rows, start_column=None, key_column=None))]
    fn append_rows(
        &self, py: Python<'_>, sheet: &Bound<'_, PyAny>, rows: &Bound<'_, PyAny>, start_column: Option<&Bound<'_, PyAny>>,
        key_column: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<u32> {
        let sheet = SheetArg::parse(sheet)?;
        let start = start_column.map_or(Ok(0), |c| column_arg(py, c))?;
        let key = key_column.map(|c| column_arg(py, c)).transpose()?;
        let types = Types::new(py)?;
        // Relative to row 0; shifted to the free row under the lock.
        let cells = rows_arg(py, &types, CellIndex { row: 0, col: start }, rows)?;
        self.on_sheet(py, &sheet, |j| {
            let Some(row) = j.first_free_row(sheet.as_ref(), key, UsedRange::Values)? else {
                return Err(Error::OutOfRange { row: ooxml_xlsx::MAX_ROWS, col: start });
            };
            let shifted = cells
                .iter()
                .map(|(at, v)| CellIndex::new(at.row + row, at.col).map(|at| (at, v.clone())))
                .collect::<Result<Vec<_>, Error>>()?;
            j.write_changed_cells(sheet.as_ref(), &writes_of(&shifted))?;
            Ok(row + 1)
        })
    }

    /// Clears the values and formulas of a range, keeping styles. Returns the
    /// number of cells cleared.
    fn clear(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, r#ref: &Bound<'_, PyAny>) -> PyResult<usize> {
        let (sheet, rng) = (SheetArg::parse(sheet)?, RefArg::parse(py, r#ref)?);
        self.on_sheet(py, &sheet, |j| {
            let range = rng.clip(|| j.used_range(sheet.as_ref(), UsedRange::Stored))?;
            match range {
                Some(range) => j.clear_range(sheet.as_ref(), range),
                None => Ok(0),
            }
        })
    }

    /// Inserts `count` rows before the 1-based row `at`.
    #[pyo3(signature = (sheet, at, count=None))]
    fn insert_rows(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, at: &Bound<'_, PyAny>, count: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let (sheet, at, count) = (SheetArg::parse(sheet)?, row_arg(py, at)?, count_arg(count)?);
        self.on_sheet(py, &sheet, |j| j.insert_rows(sheet.as_ref(), at, count))
    }

    /// Deletes `count` rows from the 1-based row `at`.
    #[pyo3(signature = (sheet, at, count=None))]
    fn delete_rows(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, at: &Bound<'_, PyAny>, count: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let (sheet, at, count) = (SheetArg::parse(sheet)?, row_arg(py, at)?, count_arg(count)?);
        self.on_sheet(py, &sheet, |j| j.delete_rows(sheet.as_ref(), at, count))
    }

    /// Inserts `count` columns before `at` (letters or a 1-based int).
    #[pyo3(signature = (sheet, at, count=None))]
    fn insert_cols(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, at: &Bound<'_, PyAny>, count: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let (sheet, at, count) = (SheetArg::parse(sheet)?, column_arg(py, at)?, count_arg(count)?);
        self.on_sheet(py, &sheet, |j| j.insert_cols(sheet.as_ref(), at, count))
    }

    /// Deletes `count` columns from `at` (letters or a 1-based int).
    #[pyo3(signature = (sheet, at, count=None))]
    fn delete_cols(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, at: &Bound<'_, PyAny>, count: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let (sheet, at, count) = (SheetArg::parse(sheet)?, column_arg(py, at)?, count_arg(count)?);
        self.on_sheet(py, &sheet, |j| j.delete_cols(sheet.as_ref(), at, count))
    }

    /// ADR-0041 D4: moves the cells of `range` (an A1 range) by `rows` and `cols`.
    fn move_range(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, range: &str, rows: i32, cols: i32, translate: bool) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let range = CellRange::parse(range).map_err(|e| convert(py, e, None, None))?;
        self.on_sheet(py, &sheet, |j| j.move_range(sheet.as_ref(), range, rows, cols, translate))
    }

    /// The defined names, as stored.
    fn defined_names<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let types = Types::new(py)?;
        let (names, sheets) = run(py, &self.handle, None, None, |j| Ok::<_, Error>((j.defined_names()?, j.sheet_names()?)))?;
        let out = names.iter().map(|n| defined_name(&types, n, &sheets)).collect::<PyResult<Vec<_>>>()?;
        PyList::new(py, out)
    }

    /// Resolves a name to `(sheet_name, ref)`. Global names only unless `scope` is a sheet.
    #[pyo3(signature = (name, scope=None))]
    fn resolve_name<'py>(
        &self, py: Python<'py>, name: &str, scope: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let scope = scope.map(SheetArg::parse).transpose()?;
        let (resolved, sheets) = run_labeled(py, &self.handle, |j| scope.as_ref().and_then(|s| sheet_label(j, s)), None, |j| {
            let resolved = j.resolve_defined_name(name, scope.as_ref().map(SheetArg::as_ref))?;
            Ok::<_, Error>((resolved, j.sheet_names()?))
        })?;
        match resolved {
            ResolvedName::Range { sheet, range } => {
                PyTuple::new(py, [sheets.get(sheet).cloned().unwrap_or_default(), range.to_string()])
            }
            _ => Err(PyValueError::new_err("unsupported name target")),
        }
    }

    /// Sets a defined name, or removes it when `formula` is empty. `scope` is
    /// a sheet (the name is local to it) or `None` (workbook-wide).
    #[pyo3(signature = (name, formula, scope=None, comment=None))]
    fn set_defined_name(
        &self, py: Python<'_>, name: String, formula: String, scope: Option<&Bound<'_, PyAny>>, comment: Option<String>,
    ) -> PyResult<()> {
        let edits = vec![(name, formula, scope.map(SheetArg::parse).transpose()?, comment)];
        self.set_names(py, edits)
    }

    /// Applies `(name, formula[, scope[, comment]])` edits in order, as one
    /// atomic edit: a refused edit leaves every edit of the call undone.
    fn set_defined_names(&self, py: Python<'_>, edits: &Bound<'_, PyAny>) -> PyResult<()> {
        let mut out = Vec::new();
        for item in edits.try_iter()? {
            let item = item?;
            let t = item.cast::<PyTuple>().map_err(|_| PyTypeError::new_err("each edit is a tuple (name, formula[, scope[, comment]])"))?;
            if !(2..=4).contains(&t.len()) {
                return Err(PyTypeError::new_err("each edit is a tuple (name, formula[, scope[, comment]])"));
            }
            let scope = match t.get_item(2).ok().filter(|s| !s.is_none()) {
                Some(s) => Some(SheetArg::parse(&s)?),
                None => None,
            };
            let comment = t.get_item(3).ok().filter(|c| !c.is_none()).map(|c| c.extract::<String>()).transpose()?;
            out.push((t.get_item(0)?.extract()?, t.get_item(1)?.extract()?, scope, comment));
        }
        self.set_names(py, out)
    }

    /// Replaces a sheet's print titles (`titles=True`) or print area with
    /// `formulas` (an empty list removes them).
    fn set_print_references(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, titles: bool, formulas: Vec<String>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        self.on_sheet(py, &sheet, |j| j.set_print_references(sheet.as_ref(), titles, &formulas))
    }

    /// Sets a worksheet's tab colour to `rgb` (`0xRRGGBB`), or removes it
    /// (`None`, given explicitly).
    fn set_tab_color(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, rgb: Option<i64>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let rgb = rgb
            .map(|v| u32::try_from(v).ok().filter(|v| *v <= 0xFF_FFFF).ok_or_else(|| PyValueError::new_err(format!("rgb must be between 0 and 0xFFFFFF, got {v}"))))
            .transpose()?;
        self.on_sheet(py, &sheet, |j| on_sheet_name(j, &sheet, |j, name| j.set_tab_color(name, rgb)))
    }

    /// Writes a worksheet tab's colour attributes (`rgb`, `theme`, `tint`,
    /// `indexed`, `auto`) as `(key, value)` pairs; an empty list removes the colour.
    fn set_tab_color_attributes(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, attributes: Vec<(String, String)>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let attributes: Vec<(&str, String)> = attributes.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        self.on_sheet(py, &sheet, |j| on_sheet_name(j, &sheet, |j, name| j.set_tab_color_attributes(name, &attributes)))
    }

    /// Renames a table and the references to it.
    fn rename_table(&self, py: Python<'_>, old: String, new: String) -> PyResult<()> {
        run(py, &self.handle, None, None, |j| j.rename_table(&old, &new))
    }

    /// Renames a table column, its header cell and the references to it.
    fn rename_table_column(&self, py: Python<'_>, table: String, old: String, new: String) -> PyResult<()> {
        run(py, &self.handle, None, None, |j| j.rename_table_column(&table, &old, &new))
    }

    /// Copies a worksheet as `new_name` at a 0-based `position` (the end by default).
    #[pyo3(signature = (sheet, new_name, position=None))]
    fn copy_sheet(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, new_name: String, position: Option<i64>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let position = position
            .map(|p| usize::try_from(p).map_err(|_| PyValueError::new_err("position is 0-based and must be >= 0")))
            .transpose()?;
        self.on_sheet(py, &sheet, |j| {
            let at = match position {
                Some(p) => p,
                None => j.sheet_names()?.len(),
            };
            j.copy_sheet(sheet.as_ref(), &new_name, at)
        })
    }

    /// Sets the DEFLATE level (0–9; 6 until called) of the parts the next
    /// saves write afresh. Lower is faster and larger.
    fn set_deflate_level(&self, py: Python<'_>, level: i64) -> PyResult<()> {
        let level = u8::try_from(level).map_err(|_| PyValueError::new_err(format!("DEFLATE level {level} is not in 0..=9")))?;
        run(py, &self.handle, None, None, |j| j.set_deflate_level(level))
    }

    /// A transaction: `with wb.transaction(): ...` rolls every edit made in
    /// the block back if it raises.
    ///
    /// Enter and exit the block on one thread (the `with` statement does).
    /// The owner is the OS thread, not a coroutine: other asyncio tasks (or
    /// greenlets) on the same thread are not excluded, so their edits land
    /// inside the transaction. Do not `await` inside the block.
    /// While it is open only that thread can use the workbook: every call from
    /// another thread (reads too) waits, with the GIL released, until the block
    /// ends, so a transaction left open (a generator never closed) blocks the
    /// other threads, and `__del__` does not recover it. A second
    /// `transaction()` on the same thread is a `RuntimeError`. `save` and
    /// `to_bytes` inside the block are refused (`RefusedError`, kind
    /// `TransactionOpen`): leave the block first.
    fn transaction(slf: &Bound<'_, Self>) -> Transaction {
        Transaction { workbook: slf.clone().unbind() }
    }

    /// Arms a fault before an apply step (fault-injection test builds only).
    /// Returns whether a fault was already armed.
    #[cfg(feature = "fault-injection")]
    #[doc(hidden)]
    fn __inject_fault(&self, py: Python<'_>, step: &str, panic: bool) -> PyResult<bool> {
        use ooxml_xlsx::ApplyStep;
        let step = match step {
            "RemoveCalcChain" => ApplyStep::RemoveCalcChain,
            "CalcPr" => ApplyStep::CalcPr,
            "Strip" => ApplyStep::Strip,
            "HandOff" => ApplyStep::HandOff,
            "Registries" => ApplyStep::Registries,
            "Target" => ApplyStep::Target,
            "LaterTarget" => ApplyStep::LaterTarget,
            "Registry" => ApplyStep::Registry,
            "StaleRegistryPlan" => ApplyStep::StaleRegistryPlan,
            "Index" => ApplyStep::Index,
            "StructuralApply" => ApplyStep::StructuralApply,
            "StructuralRebuild" => ApplyStep::StructuralRebuild,
            _ => return Err(PyValueError::new_err(format!("unknown apply step {step:?}"))),
        };
        run(py, &self.handle, None, None, |j| Ok::<_, Error>(j.inject_fault(step, panic)))
    }

    /// Makes the next transaction rollback fail (`panic`: panic, else an `Err`)
    /// (fault-injection test builds only).
    #[cfg(feature = "fault-injection")]
    #[doc(hidden)]
    fn __inject_rollback_fault(&self, panic: bool) {
        self.handle.inject_rollback_fault(panic);
    }

    /// `(crate, kind)` of what refuses every edit of this workbook, or `None`.
    fn edit_refusal(&self, py: Python<'_>) -> PyResult<Option<(&'static str, &'static str)>> {
        run(py, &self.handle, None, None, |j| {
            Ok::<_, Error>(j.edit_refusal().map(|e| (e.crate_name(), e.error_kind())))
        })
    }

    // ADR-0039 G-W1..G-W4. Rows, columns and cells are 1-based; `cells` is an A1 string or range
    // ("A1:B3"), a `(row, col)` pair, or a list of cells.

    /// Sets the font of `cells`; `name` and `size` are required. Other fields: `bold`, `italic`,
    /// `strike`, `underline` (`"single"`, `"double"`, ...), `color` (`"RRGGBB"` or `"AARRGGBB"`).
    #[pyo3(signature = (sheet, cells, **fields))]
    fn set_font(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>, fields: Option<&Bound<'_, PyDict>>) -> PyResult<()> {
        let (sheet, cells, font) = (SheetArg::parse(sheet)?, cells_arg(py, cells)?, font_arg(fields)?);
        self.on_sheet(py, &sheet, |j| j.set_font(sheet.as_ref(), &cells, &font))
    }

    /// Sets the fill of `cells`: `pattern` (default `"solid"`, `"none"` clears), `fg`, `bg` colours.
    #[pyo3(signature = (sheet, cells, **fields))]
    fn set_fill(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>, fields: Option<&Bound<'_, PyDict>>) -> PyResult<()> {
        let (sheet, cells, fill) = (SheetArg::parse(sheet)?, cells_arg(py, cells)?, fill_arg(fields)?);
        self.on_sheet(py, &sheet, |j| j.set_fill(sheet.as_ref(), &cells, &fill))
    }

    /// Sets the border of `cells`: `left`, `right`, `top`, `bottom`, `diagonal` each a style
    /// string or a `(style, colour)` pair, and `diagonal_up`, `diagonal_down` flags.
    #[pyo3(signature = (sheet, cells, **fields))]
    fn set_border(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>, fields: Option<&Bound<'_, PyDict>>) -> PyResult<()> {
        let (sheet, cells, border) = (SheetArg::parse(sheet)?, cells_arg(py, cells)?, border_arg(fields)?);
        self.on_sheet(py, &sheet, |j| j.set_border(sheet.as_ref(), &cells, &border))
    }

    /// Sets the number format code of `cells`.
    fn set_number_format(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>, code: String) -> PyResult<()> {
        let (sheet, cells) = (SheetArg::parse(sheet)?, cells_arg(py, cells)?);
        self.on_sheet(py, &sheet, |j| j.set_num_format(sheet.as_ref(), &cells, &code))
    }

    /// Merges `range` ("A1:C1"); `clearing` clears the covered values, else a value there is refused.
    #[pyo3(signature = (sheet, range, clearing=true))]
    fn merge_cells(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, range: &Bound<'_, PyAny>, clearing: bool) -> PyResult<()> {
        let (sheet, range) = (SheetArg::parse(sheet)?, range_arg(py, range)?);
        self.on_sheet(py, &sheet, |j| j.merge(sheet.as_ref(), range, clearing))
    }

    /// Removes the merge equal to `range`.
    fn unmerge_cells(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, range: &Bound<'_, PyAny>) -> PyResult<()> {
        let (sheet, range) = (SheetArg::parse(sheet)?, range_arg(py, range)?);
        self.on_sheet(py, &sheet, |j| j.unmerge(sheet.as_ref(), range))
    }

    /// Sets the width (0-255) of columns `first..=last` (letters or 1-based ints).
    fn set_column_width(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, first: &Bound<'_, PyAny>, last: &Bound<'_, PyAny>, width: f64) -> PyResult<()> {
        let (sheet, first, last) = (SheetArg::parse(sheet)?, column_arg(py, first)?, column_arg(py, last)?);
        self.on_sheet(py, &sheet, |j| j.set_column_width(sheet.as_ref(), first, last, width))
    }

    /// Hides or shows columns `first..=last`.
    fn set_column_hidden(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, first: &Bound<'_, PyAny>, last: &Bound<'_, PyAny>, hidden: bool) -> PyResult<()> {
        let (sheet, first, last) = (SheetArg::parse(sheet)?, column_arg(py, first)?, column_arg(py, last)?);
        self.on_sheet(py, &sheet, |j| j.set_column_hidden(sheet.as_ref(), first, last, hidden))
    }

    /// Sets the height in points (0-409) of the 1-based `row`.
    fn set_row_height(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, height: f64) -> PyResult<()> {
        let (sheet, row) = (SheetArg::parse(sheet)?, row_arg(py, row)?);
        self.on_sheet(py, &sheet, |j| j.set_row_height(sheet.as_ref(), row, height))
    }

    /// Hides or shows the 1-based `row`.
    fn set_row_hidden(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, hidden: bool) -> PyResult<()> {
        let (sheet, row) = (SheetArg::parse(sheet)?, row_arg(py, row)?);
        self.on_sheet(py, &sheet, |j| j.set_row_hidden(sheet.as_ref(), row, hidden))
    }

    /// Freezes the first `rows` rows and `cols` columns.
    fn freeze_panes(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, rows: u32, cols: u32) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        self.on_sheet(py, &sheet, |j| j.freeze_panes(sheet.as_ref(), rows, cols))
    }

    /// Removes the frozen pane (nothing happens when there is none).
    fn unfreeze_panes(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        self.on_sheet(py, &sheet, |j| j.unfreeze(sheet.as_ref()))
    }

    // ADR-0039 G-R1
    /// Each cell's style as a list of rows of dicts (`None` for a missing cell);
    /// a group the Rust types cannot represent is the string `"not_expressible"`.
    fn cell_styles<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>, r#ref: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let (sheet, rng) = (SheetArg::parse(sheet)?, RefArg::parse(py, r#ref)?);
        let read = self.on_sheet(py, &sheet, |j| {
            let Some(range) = rng.clip(|| j.used_range(sheet.as_ref(), UsedRange::Stored))? else { return Ok(None) };
            j.cell_styles(sheet.as_ref(), range).map(|cells| Some((range, cells)))
        })?;
        let rows = PyList::empty(py);
        if let Some((range, cells)) = read {
            let width = (range.last.col - range.first.col + 1) as usize;
            for row in cells.chunks(width) {
                rows.append(PyList::new(py, row.iter().map(|c| crate::cell_styles::to_py(py, c)).collect::<PyResult<Vec<_>>>()?)?)?;
            }
        }
        Ok(rows.into_any())
    }

    // ADR-0039 M2 S-R: the style dict of `cellXfs[0]` (a cell with no stored element reads as this).
    fn default_cell_style<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let sheet = SheetArg::parse(sheet)?;
        let st = self.on_sheet(py, &sheet, |j| j.default_cell_style(sheet.as_ref()))?;
        crate::cell_styles::to_py(py, &Some(st))
    }

    // ADR-0039 G-R2: merged ranges as A1 refs.
    fn merged_ranges(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
        let sheet = SheetArg::parse(sheet)?;
        let ranges = self.on_sheet(py, &sheet, |j| j.merged_ranges(sheet.as_ref()))?;
        Ok(ranges.iter().map(ToString::to_string).collect())
    }

    // ADR-0039 G-R3: one dict per stored `<col>` (1-based min/max).
    fn column_dimensions<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let sheet = SheetArg::parse(sheet)?;
        let cols = self.on_sheet(py, &sheet, |j| j.column_ranges(sheet.as_ref()))?;
        cols.into_iter()
            .map(|c| {
                let d = PyDict::new(py);
                d.set_item("min", c.first + 1)?;
                d.set_item("max", c.last + 1)?;
                d.set_item("width", c.width)?;
                d.set_item("hidden", c.hidden)?;
                d.set_item("custom_width", c.custom_width)?;
                Ok(d)
            })
            .collect()
    }

    // ADR-0039 G-R3: rows with a height or hidden (1-based `row`).
    fn row_dimensions<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let sheet = SheetArg::parse(sheet)?;
        let rows = self.on_sheet(py, &sheet, |j| j.row_dimensions(sheet.as_ref()))?;
        rows.into_iter()
            .map(|r| {
                let d = PyDict::new(py);
                d.set_item("row", r.row + 1)?;
                d.set_item("height", r.height)?;
                d.set_item("hidden", r.hidden)?;
                Ok(d)
            })
            .collect()
    }

    // ADR-0039 G-R4: the pane, or `None`; the getter behind openpyxl's `freeze_panes`.
    fn pane<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>) -> PyResult<Option<Bound<'py, PyDict>>> {
        let sheet = SheetArg::parse(sheet)?;
        let Some(p) = self.on_sheet(py, &sheet, |j| j.pane(sheet.as_ref()))? else { return Ok(None) };
        let d = PyDict::new(py);
        d.set_item("frozen_rows", p.frozen_rows)?;
        d.set_item("frozen_cols", p.frozen_cols)?;
        d.set_item("top_left_cell", p.top_left_cell.map(|c| c.to_string()))?;
        let state = match p.state {
            ooxml_xlsx::PaneState::Frozen => "frozen",
            ooxml_xlsx::PaneState::FrozenSplit => "frozenSplit",
            ooxml_xlsx::PaneState::Split => "split",
        };
        d.set_item("state", state)?;
        Ok(Some(d))
    }

    // ADR-0039 C3
    /// The `workbookViewId` of every `sheetView` in file order (`None`: missing or invalid).
    fn sheet_view_ids(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>) -> PyResult<Vec<Option<u32>>> {
        let sheet = SheetArg::parse(sheet)?;
        self.on_sheet(py, &sheet, |j| j.sheet_view_ids(sheet.as_ref()))
    }

    // ADR-0039 G-W1b
    /// Sets only the alignment of each cell (all or nothing); the other style
    /// groups and the value are kept. An omitted option is the default.
    #[pyo3(signature = (sheet, cells, *, horizontal=None, vertical=None, wrap_text=None, shrink_to_fit=None, indent=None, text_rotation=None))]
    #[allow(clippy::too_many_arguments)]
    fn set_alignment(
        &self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>, horizontal: Option<String>, vertical: Option<String>,
        wrap_text: Option<bool>, shrink_to_fit: Option<bool>, indent: Option<u8>, text_rotation: Option<u16>,
    ) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let cells = cells_arg(py, cells)?;
        let alignment = Alignment {
            horizontal,
            vertical,
            rotation: text_rotation,
            wrap: wrap_text.unwrap_or(false),
            indent,
            shrink: shrink_to_fit.unwrap_or(false),
            reading_order: None,
        };
        self.on_sheet(py, &sheet, |j| j.set_alignment(sheet.as_ref(), &cells, &alignment))
    }

    // ADR-0039 P
    /// Sets only the protection of each cell (all or nothing); the other style groups and the value are kept.
    #[pyo3(signature = (sheet, cells, *, locked=true, hidden=false))]
    fn set_protection(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>, locked: bool, hidden: bool) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let cells = cells_arg(py, cells)?;
        self.on_sheet(py, &sheet, |j| j.set_protection(sheet.as_ref(), &cells, ooxml_xlsx::Protection { locked, hidden }))
    }

    // ADR-0039 G-W5

    /// As `set_font` for a font with declared fields only: `name` and `size` are optional and an
    /// omitted (or `None`) one is not written, so `bold=True` alone writes `<font><b/></font>`.
    #[pyo3(signature = (sheet, cells, **fields))]
    fn set_declared_font(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>, fields: Option<&Bound<'_, PyDict>>) -> PyResult<()> {
        let (sheet, cells) = (SheetArg::parse(sheet)?, cells_arg(py, cells)?);
        let (mut font, name, size) = font_parts(fields, true)?;
        // ADR-0039 M2 C: condense/extend are written only with their bit set
        let mut declared = if font.condense { DECLARED_FONT_CONDENSE } else { 0 } | if font.extend { DECLARED_FONT_EXTEND } else { 0 };
        if let Some(name) = name {
            (font.name, declared) = (name, declared | DECLARED_FONT_NAME);
        }
        if let Some(size) = size {
            (font.size, declared) = (font_size(size)?, declared | DECLARED_FONT_SIZE);
        }
        let font = DeclaredFont { font, fields: declared };
        self.on_sheet(py, &sheet, |j| j.set_declared_font(sheet.as_ref(), &cells, &font))
    }

    // ADR-0039 G-W6
    /// Writes a `datetime`, `date`, `time` or `timedelta` with `number_format`
    /// as the cell's number format; no other style group changes.
    fn write_date(
        &self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>,
        number_format: &str,
    ) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let at = CellIndex { row: row_arg(py, row)?, col: column_arg(py, column)? };
        let types = Types::new(py)?;
        let date = match value_arg(&types, value)? {
            Some(Val::DateTime(d, _)) => DateWrite::DateTime(d),
            Some(Val::Duration(days)) => DateWrite::Elapsed(days),
            _ => return Err(PyTypeError::new_err("a date value is a datetime, date, time or timedelta")),
        };
        self.on_sheet(py, &sheet, |j| j.write_date(sheet.as_ref(), at, date, number_format))
    }

    // ADR-0039 G-R6: 0-based `activeTab` of the first workbook view (0 when absent; not clamped).
    fn active_sheet(&self, py: Python<'_>) -> PyResult<usize> {
        run(py, &self.handle, None, None, |j| j.active_sheet())
    }

    // ADR-0039 G-W7: makes a visible sheet the active one (a hidden sheet is refused).
    fn set_active_sheet(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        self.on_sheet(py, &sheet, |j| j.set_active_sheet(sheet.as_ref()))
    }

    // ADR-0039 M2 L: the page setup as a dict (`None` for an absent attribute); orientation is "portrait"/"landscape".
    fn page_setup<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
        let sheet = SheetArg::parse(sheet)?;
        let p = self.on_sheet(py, &sheet, |j| j.page_setup(sheet.as_ref()))?;
        let d = PyDict::new(py);
        d.set_item("orientation", p.orientation.map(|o| match o {
            ooxml_xlsx::Orientation::Portrait => "portrait",
            ooxml_xlsx::Orientation::Landscape => "landscape",
        }))?;
        d.set_item("paper_size", p.paper_size)?;
        d.set_item("scale", p.scale)?;
        d.set_item("fit_to_width", p.fit_to_width)?;
        d.set_item("fit_to_height", p.fit_to_height)?;
        d.set_item("fit_to_page", p.fit_to_page)?;
        Ok(d)
    }

    // ADR-0039 M2 L: writes only the given attributes (the others, and an `r:id`, are kept).
    #[pyo3(signature = (sheet, *, orientation=None, paper_size=None, scale=None, fit_to_width=None, fit_to_height=None, fit_to_page=None))]
    #[allow(clippy::too_many_arguments)]
    fn set_page_setup(
        &self, py: Python<'_>, sheet: &Bound<'_, PyAny>, orientation: Option<String>, paper_size: Option<u32>, scale: Option<u32>,
        fit_to_width: Option<u32>, fit_to_height: Option<u32>, fit_to_page: Option<bool>,
    ) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let orientation = match orientation.as_deref() {
            None => None,
            Some("portrait") => Some(ooxml_xlsx::Orientation::Portrait),
            Some("landscape") => Some(ooxml_xlsx::Orientation::Landscape),
            Some(o) => return Err(PyValueError::new_err(format!("orientation {o:?} is not portrait or landscape"))),
        };
        let setup = ooxml_xlsx::PageSetup { orientation, paper_size, scale, fit_to_width, fit_to_height, fit_to_page };
        self.on_sheet(py, &sheet, |j| j.set_page_setup(sheet.as_ref(), &setup))
    }

    // ADR-0039 A-write
    /// Writes a static array formula `text` over `range` ("E2:E11") with `cell` as its
    /// anchor, which must be the range's first cell (else refused, nothing changed).
    fn set_array_formula(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cell: &Bound<'_, PyAny>, range: &Bound<'_, PyAny>, text: String) -> PyResult<()> {
        let (sheet, cell, range) = (SheetArg::parse(sheet)?, cell_arg(py, cell)?, range_arg(py, range)?);
        self.on_sheet(py, &sheet, |j| j.set_array_formula(sheet.as_ref(), cell, range, &text))
    }

    // ADR-0039 N
    /// Adds a named style: `font`, `fill`, `border`, `alignment` and `protection` take the keyword dicts of the
    /// matching cell setters (`None` = the group is not set); `number_format` a code. A refusal changes nothing.
    #[pyo3(signature = (name, builtin_id=None, hidden=false, number_format=None, font=None, fill=None, border=None, alignment=None, protection=None))]
    #[allow(clippy::too_many_arguments)]
    fn add_named_style(
        &self, py: Python<'_>, name: String, builtin_id: Option<u32>, hidden: bool, number_format: Option<String>,
        font: Option<&Bound<'_, PyDict>>, fill: Option<&Bound<'_, PyDict>>, border: Option<&Bound<'_, PyDict>>,
        alignment: Option<&Bound<'_, PyDict>>, protection: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        let font = match font {
            None => None,
            Some(d) => {
                let (mut f, fname, size) = font_parts(Some(d), true)?;
                let mut declared = if f.condense { DECLARED_FONT_CONDENSE } else { 0 } | if f.extend { DECLARED_FONT_EXTEND } else { 0 };
                if let Some(n) = fname {
                    (f.name, declared) = (n, declared | DECLARED_FONT_NAME);
                }
                if let Some(z) = size {
                    (f.size, declared) = (font_size(z)?, declared | DECLARED_FONT_SIZE);
                }
                Some(DeclaredFont { font: f, fields: declared })
            }
        };
        let alignment = alignment
            .map(|d| -> PyResult<Alignment> {
                let mut a = Alignment { wrap: false, shrink: false, ..Alignment::default() };
                for (k, v) in fields_of(Some(d), &["horizontal", "vertical", "wrap_text", "shrink_to_fit", "indent", "text_rotation"])? {
                    match k.as_str() {
                        "horizontal" => a.horizontal = v.extract()?,
                        "vertical" => a.vertical = v.extract()?,
                        "wrap_text" => a.wrap = v.extract::<Option<bool>>()?.unwrap_or(false),
                        "shrink_to_fit" => a.shrink = v.extract::<Option<bool>>()?.unwrap_or(false),
                        "indent" => a.indent = v.extract()?,
                        _ => a.rotation = v.extract()?,
                    }
                }
                Ok(a)
            })
            .transpose()?;
        let protection = protection
            .map(|d| -> PyResult<ooxml_xlsx::Protection> {
                let mut p = ooxml_xlsx::Protection { locked: true, hidden: false };
                for (k, v) in fields_of(Some(d), &["locked", "hidden"])? {
                    if k == "locked" { p.locked = v.extract()? } else { p.hidden = v.extract()? }
                }
                Ok(p)
            })
            .transpose()?;
        let spec = ooxml_xlsx::NamedStyleSpec {
            name,
            builtin_id,
            hidden,
            num_format: number_format.map(ooxml_xlsx::NumFormat::Code),
            font,
            fill: fill.map(|d| fill_arg(Some(d))).transpose()?,
            border: border.map(|d| border_arg(Some(d))).transpose()?,
            alignment,
            protection,
        };
        run(py, &self.handle, None, None, |j| j.add_named_style(&spec))
    }

    /// Applies the named style `name` to `cells`; an unknown name refuses and changes nothing.
    fn set_named_style(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cells: &Bound<'_, PyAny>, name: &str) -> PyResult<()> {
        let (sheet, cells) = (SheetArg::parse(sheet)?, cells_arg(py, cells)?);
        self.on_sheet(py, &sheet, |j| j.set_named_style(sheet.as_ref(), &cells, name))
    }

    /// The name of the cell style the cell is under, or `None`.
    fn cell_style_name(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
        let sheet = SheetArg::parse(sheet)?;
        let at = CellIndex { row: row_arg(py, row)?, col: column_arg(py, column)? };
        self.on_sheet(py, &sheet, |j| j.cell_style_name(sheet.as_ref(), at))
    }

    /// The names in `cellStyles`, in table order.
    fn named_style_names(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        run(py, &self.handle, None, None, |j| j.named_style_names())
    }

    // ADR-0039 D: row and column default styles from one group; `group` is font, fill, border,
    // alignment, protection or number_format (its code in `code`). 1-based rows and columns.
    #[pyo3(signature = (sheet, row, group, code=None, **fields))]
    fn set_row_style(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, group: &str, code: Option<String>, fields: Option<&Bound<'_, PyDict>>) -> PyResult<()> {
        let (sheet, row, style) = (SheetArg::parse(sheet)?, row_arg(py, row)?, line_style_arg(group, code, fields)?);
        self.on_sheet(py, &sheet, |j| j.set_row_style(sheet.as_ref(), row, &style))
    }

    // ADR-0039 D: as `set_row_style` for columns `first..=last`.
    #[pyo3(signature = (sheet, first, last, group, code=None, **fields))]
    #[allow(clippy::too_many_arguments)]
    fn set_column_style(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, first: &Bound<'_, PyAny>, last: &Bound<'_, PyAny>, group: &str, code: Option<String>, fields: Option<&Bound<'_, PyDict>>) -> PyResult<()> {
        let (sheet, first, last) = (SheetArg::parse(sheet)?, column_arg(py, first)?, column_arg(py, last)?);
        let style = line_style_arg(group, code, fields)?;
        self.on_sheet(py, &sheet, |j| j.set_column_style(sheet.as_ref(), first, last, &style))
    }

    // ADR-0039 D: the row's default style as a `cell_styles` dict, or None without one.
    fn row_style<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>, row: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let (sheet, row) = (SheetArg::parse(sheet)?, row_arg(py, row)?);
        let st = self.on_sheet(py, &sheet, |j| j.row_style(sheet.as_ref(), row))?;
        crate::cell_styles::to_py(py, &st)
    }

    // ADR-0039 D: the column's default style as a `cell_styles` dict, or None without one.
    fn column_style<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>, column: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let (sheet, col) = (SheetArg::parse(sheet)?, column_arg(py, column)?);
        let st = self.on_sheet(py, &sheet, |j| j.column_style(sheet.as_ref(), col))?;
        crate::cell_styles::to_py(py, &st)
    }

    // ADR-0039 M3 H: sets one cell's link (`kind` is "url", "file" or "location") and replaces its own link.
    #[pyo3(signature = (sheet, row, column, kind, text, display=None, tooltip=None, fill=None))]
    #[allow(clippy::too_many_arguments)]
    fn set_hyperlink(
        &self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>, kind: &str, text: String,
        display: Option<String>, tooltip: Option<String>, fill: Option<String>,
    ) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let at = CellIndex { row: row_arg(py, row)?, col: column_arg(py, column)? };
        let link = match kind {
            "url" => ooxml_xlsx::Link::Url(text),
            "file" => ooxml_xlsx::Link::File(text),
            "location" => ooxml_xlsx::Link::Location(text),
            _ => return Err(PyValueError::new_err("kind is url, file or location")),
        };
        self.on_sheet(py, &sheet, |j| j.set_hyperlink(sheet.as_ref(), at, &link, display.as_deref(), tooltip.as_deref(), fill.as_deref()))
    }

    // ADR-0039 M3 H: removes the link whose ref is exactly the cell (a no-op without one).
    fn remove_hyperlink(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let at = CellIndex { row: row_arg(py, row)?, col: column_arg(py, column)? };
        self.on_sheet(py, &sheet, |j| j.remove_hyperlink(sheet.as_ref(), at))
    }

    // ADR-0039 M3 H: one dict per link (`ref`, `target`, `location`, `display`, `tooltip`).
    fn hyperlinks<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let sheet = SheetArg::parse(sheet)?;
        let links = self.on_sheet(py, &sheet, |j| j.hyperlinks(sheet.as_ref()))?;
        links
            .into_iter()
            .map(|l| {
                let d = PyDict::new(py);
                d.set_item("ref", l.range)?;
                d.set_item("target", l.target)?;
                d.set_item("location", l.location)?;
                d.set_item("display", l.display)?;
                d.set_item("tooltip", l.tooltip)?;
                Ok(d)
            })
            .collect()
    }

    // ADR-0039 M3 RT
    /// Writes one cell as rich text: `runs` is a list of `(text, fields | None)`, a run's `fields`
    /// the keywords of `set_declared_font` (`None`: no run properties). One call, all or nothing.
    fn set_rich_text(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, cell: &Bound<'_, PyAny>, runs: &Bound<'_, PyAny>) -> PyResult<()> {
        let (sheet, at) = (SheetArg::parse(sheet)?, cell_arg(py, cell)?);
        let mut parsed = Vec::new();
        for run in runs.try_iter()? {
            let run = run?;
            let (text, fields): (String, Option<Bound<'_, PyDict>>) = run.extract()?;
            let font = fields.as_ref().map(|f| declared_font_arg(Some(f))).transpose()?;
            parsed.push((font, text));
        }
        self.on_sheet(py, &sheet, |j| j.set_rich_string_declared(sheet.as_ref(), at, &parsed))
    }

    /// The rich-text cells of `ref`: `{(row, column): [(text, fields | None)]}` (1-based); a plain
    /// string is not in it. `fields` holds what the run declares (`bold`, `italic`, ... as `True`).
    fn rich_text<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>, r#ref: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
        let (sheet, rng) = (SheetArg::parse(sheet)?, RefArg::parse(py, r#ref)?);
        let found = self.on_sheet(py, &sheet, |j| {
            let Some(range) = rng.clip(|| j.used_range(sheet.as_ref(), UsedRange::Stored))? else { return Ok(Vec::new()) };
            j.declared_rich_text(sheet.as_ref(), range)
        })?;
        let out = PyDict::new(py);
        for (at, runs) in found {
            let list = PyList::empty(py);
            for (text, font) in runs {
                let font = font.as_ref().map(|f| crate::cell_styles::declared_font_dict(py, f)).transpose()?;
                list.append((text, font))?;
            }
            out.set_item((at.row + 1, at.col + 1), list)?;
        }
        Ok(out)
    }

    // ADR-0039 M3 CM
    /// Replaces the cell's note with `text` by `author`, a box of `width` by `height` px; one call.
    #[expect(clippy::too_many_arguments)]
    fn set_comment(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>, text: String, author: String, width: u32, height: u32) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let at = CellIndex { row: row_arg(py, row)?, col: column_arg(py, column)? };
        self.on_sheet(py, &sheet, |j| j.set_comment(sheet.as_ref(), at, &text, &author, width, height))
    }

    // ADR-0039 M3 CM: removes the cell's note; a no-op without one.
    fn remove_comment(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let at = CellIndex { row: row_arg(py, row)?, col: column_arg(py, column)? };
        self.on_sheet(py, &sheet, |j| j.remove_comment(sheet.as_ref(), at))
    }

    // ADR-0039 M3 CM: `(author, text, width, height)` of the cell's note (the size `None` when its shape declares none), or None.
    #[expect(clippy::type_complexity)]
    fn comment(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>) -> PyResult<Option<(String, String, Option<u32>, Option<u32>)>> {
        let sheet = SheetArg::parse(sheet)?;
        let at = CellIndex { row: row_arg(py, row)?, col: column_arg(py, column)? };
        let n = self.on_sheet(py, &sheet, |j| j.comment(sheet.as_ref(), at))?;
        Ok(n.map(|(a, t, size)| (a, t, size.map(|s| s.0), size.map(|s| s.1))))
    }

    // ADR-0039 M3 DN: makes the name exactly `formula` with `comment` and `hidden`, as one op
    // (what the name had before is replaced); an equal name is not logged.
    #[pyo3(signature = (name, formula, scope=None, comment=None, hidden=false))]
    fn replace_defined_name(
        &self, py: Python<'_>, name: String, formula: String, scope: Option<&Bound<'_, PyAny>>, comment: Option<String>, hidden: bool,
    ) -> PyResult<()> {
        let scope = scope.map(SheetArg::parse).transpose()?;
        run(py, &self.handle, None, None, |j| {
            let scope = match &scope {
                None => None,
                Some(s) => Some(u32::try_from(s.index_in(&j.sheet_names()?)?).unwrap_or(u32::MAX)),
            };
            j.replace_defined_name(&name, &formula, scope, comment.as_deref(), hidden)
        })
    }

    // ADR-0039 M3 DN: removes a name of the scope; a name that is not there is a no-op.
    #[pyo3(signature = (name, scope=None))]
    fn remove_defined_name(&self, py: Python<'_>, name: String, scope: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let scope = scope.map(SheetArg::parse).transpose()?;
        run(py, &self.handle, None, None, |j| {
            let scope = match &scope {
                None => None,
                Some(s) => Some(u32::try_from(s.index_in(&j.sheet_names()?)?).unwrap_or(u32::MAX)),
            };
            j.remove_defined_name(&name, scope)
        })
    }

    // ADR-0039 M3 IM: `(format, (width, height) in pixels or None)` of a picture's header
    #[staticmethod]
    fn image_pixel_size(py: Python<'_>, data: &[u8]) -> PyResult<(&'static str, Option<(u32, u32)>)> {
        Journal::image_pixel_size(data).map_err(|e| convert(py, e, None, None))
    }

    // ADR-0039 M3 IM: a one-cell picture at the cell, `width` by `height` EMU; the bytes are stored as given.
    #[expect(clippy::too_many_arguments)]
    fn insert_image(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>, data: Vec<u8>, width: u64, height: u64) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let at = CellIndex { row: row_arg(py, row)?, col: column_arg(py, column)? };
        self.on_sheet(py, &sheet, |j| j.insert_image(sheet.as_ref(), at, &data, width, height))
    }

    // ADR-0039 M3 DV: removes the validation whose sqref is exactly `old` (if any) and adds `fields` on `new`, one call;
    // an empty `new` only removes. `fields`: type, operator, formula1, formula2, allow_blank, hide_dropdown, show_input,
    // show_error, error_style, error_title, error, prompt_title, prompt.
    #[pyo3(signature = (sheet, old, new, fields))]
    fn replace_validation(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>, old: Option<String>, new: String, fields: &Bound<'_, PyDict>) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let f = ValidationFields::extract(fields)?;
        self.on_sheet(py, &sheet, |j| {
            // deleting only (an empty `new`) needs no valid rule
            let v = if new.trim().is_empty() { ooxml_xlsx::Validation::any() } else { f.build()? };
            j.replace_validation(sheet.as_ref(), old.as_deref(), &new, &v)
        })
    }

    // ADR-0039 M3 DV: the sheet's validations as dicts (the `fields` keys plus sqref and `unsupported`: a reason or None).
    fn validations<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let sheet = SheetArg::parse(sheet)?;
        let rules = self.on_sheet(py, &sheet, |j| j.validations(sheet.as_ref()))?;
        rules.into_iter().map(|r| {
            use ooxml_xlsx::{ErrorStyle as E, ValidationOperator as O, ValidationType as T};
            let d = PyDict::new(py);
            d.set_item("sqref", r.sqref)?;
            d.set_item("type", r.kind.map(|k| match k {
                T::Any => "none", T::Whole => "whole", T::Decimal => "decimal", T::List => "list", T::Date => "date",
                T::Time => "time", T::TextLength => "textLength", T::Custom => "custom",
            }))?;
            d.set_item("operator", r.operator.map(|o| match o {
                O::Between => "between", O::NotBetween => "notBetween", O::Equal => "equal", O::NotEqual => "notEqual",
                O::LessThan => "lessThan", O::LessThanOrEqual => "lessThanOrEqual", O::GreaterThan => "greaterThan",
                O::GreaterThanOrEqual => "greaterThanOrEqual",
            }))?;
            d.set_item("formula1", r.formula1)?;
            d.set_item("formula2", r.formula2)?;
            d.set_item("allow_blank", r.allow_blank)?;
            d.set_item("hide_dropdown", r.hide_dropdown)?;
            d.set_item("show_input", r.show_input)?;
            d.set_item("show_error", r.show_error)?;
            d.set_item("error_style", r.error_style.map(|e| match e { E::Stop => "stop", E::Warning => "warning", E::Information => "information" }))?;
            d.set_item("ime_mode", r.ime_mode)?;
            d.set_item("error_title", r.error_title)?;
            d.set_item("error", r.error)?;
            d.set_item("prompt_title", r.prompt_title)?;
            d.set_item("prompt", r.prompt)?;
            d.set_item("unsupported", r.unsupported)?;
            Ok(d)
        }).collect()
    }

    // ADR-0039 M3 CF: one rule (the layer's dict, priority included) on `range` with an optional differential
    // format `{font, fill, border, num_format}`, in one call. No `dxfs` index crosses.
    #[pyo3(signature = (sheet, range, rule, dxf=None))]
    fn add_conditional_format(
        &self, py: Python<'_>, sheet: &Bound<'_, PyAny>, range: String, rule: &Bound<'_, PyDict>, dxf: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        let sheet = SheetArg::parse(sheet)?;
        let rule = crate::cf::rule_arg(rule)?;
        let dxf = dxf.map(crate::cf::dxf_arg).transpose()?;
        self.on_sheet(py, &sheet, |j| j.add_conditional_format(sheet.as_ref(), &range, &rule, dxf))
    }

    // ADR-0039 M3 CF: the sheet's standard conditional formats as `{blocks, used_priorities, standalone_x14}`.
    fn conditional_formats<'py>(&self, py: Python<'py>, sheet: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
        let sheet = SheetArg::parse(sheet)?;
        let read = self.on_sheet(py, &sheet, |j| j.conditional_formats(sheet.as_ref()))?;
        crate::cf::read_dict(py, &read)
    }

    // ADR-0039 M3 CF: `(used_priorities, rule_count)` of the sheet, without reading any rule or format.
    fn conditional_format_priorities(&self, py: Python<'_>, sheet: &Bound<'_, PyAny>) -> PyResult<(Vec<u32>, usize)> {
        let sheet = SheetArg::parse(sheet)?;
        self.on_sheet(py, &sheet, |j| j.conditional_format_priorities(sheet.as_ref()))
    }
}

// ADR-0039 M3 DV: the keyword fields of a data validation, as the layer sends them.
struct ValidationFields {
    kind: Option<String>,
    operator: Option<String>,
    formula1: Option<String>,
    formula2: Option<String>,
    flags: [bool; 4], // allow_blank, hide_dropdown, show_input, show_error
    error_style: Option<String>,
    texts: [Option<String>; 4], // error_title, error, prompt_title, prompt
}

impl ValidationFields {
    fn extract(d: &Bound<'_, PyDict>) -> PyResult<Self> {
        fn text(d: &Bound<'_, PyDict>, k: &str) -> PyResult<Option<String>> {
            match d.get_item(k)? {
                Some(v) if !v.is_none() => v.extract::<String>().map(Some),
                _ => Ok(None),
            }
        }
        fn flag(d: &Bound<'_, PyDict>, k: &str) -> PyResult<bool> {
            match d.get_item(k)? {
                Some(v) if !v.is_none() => v.extract::<bool>(),
                _ => Ok(false),
            }
        }
        Ok(ValidationFields {
            kind: text(d, "type")?,
            operator: text(d, "operator")?,
            formula1: text(d, "formula1")?,
            formula2: text(d, "formula2")?,
            flags: [flag(d, "allow_blank")?, flag(d, "hide_dropdown")?, flag(d, "show_input")?, flag(d, "show_error")?],
            error_style: text(d, "error_style")?,
            texts: [text(d, "error_title")?, text(d, "error")?, text(d, "prompt_title")?, text(d, "prompt")?],
        })
    }

    /// The native validation; a combination the native does not write is `InvalidSetting` (nothing changes).
    fn build(&self) -> Result<ooxml_xlsx::Validation, Error> {
        use ooxml_xlsx::{ErrorStyle, Validation, ValidationOperator as O, ValidationType as T};
        let bad = |what: &str, reason: &str| Error::InvalidSetting { what: what.into(), reason: reason.into() };
        let (f1, f2) = (self.formula1.as_deref(), self.formula2.as_deref());
        let operator = match self.operator.as_deref() {
            None => None,
            Some("between") => Some(O::Between),
            Some("notBetween") => Some(O::NotBetween),
            Some("equal") => Some(O::Equal),
            Some("notEqual") => Some(O::NotEqual),
            Some("lessThan") => Some(O::LessThan),
            Some("lessThanOrEqual") => Some(O::LessThanOrEqual),
            Some("greaterThan") => Some(O::GreaterThan),
            Some("greaterThanOrEqual") => Some(O::GreaterThanOrEqual),
            Some(_) => return Err(bad("validation operator", "unknown operator")),
        };
        let compared = |kind: T| match f1 {
            Some(f1) => Ok(Validation::compare(kind, operator.unwrap_or(O::Between), f1, f2)),
            None => Err(bad("validation formula1", "a comparison validation needs formula1")),
        };
        let mut v = match self.kind.as_deref() {
            None => {
                if f1.is_some() || f2.is_some() || operator.is_some() {
                    return Err(bad("validation", "a validation without a type has no operator or formulas"));
                }
                Validation::any()
            }
            Some("whole") => compared(T::Whole)?,
            Some("decimal") => compared(T::Decimal)?,
            Some("date") => compared(T::Date)?,
            Some("time") => compared(T::Time)?,
            Some("textLength") => compared(T::TextLength)?,
            Some(k @ ("list" | "custom")) => {
                if f2.is_some() || operator.is_some() {
                    return Err(bad("validation", "list and custom validations have no operator or formula2"));
                }
                let Some(f1) = f1 else { return Err(bad("validation formula1", "needs formula1")) };
                match f1.strip_circumfix('"', '"').filter(|_| k == "list") {
                    // an inline list `"a,b,c"` (a quote inside an item is doubled)
                    Some(inner) => {
                        let items: Vec<String> = inner.replace("\"\"", "\"").split(',').map(str::to_owned).collect();
                        Validation::list(&items.iter().map(String::as_str).collect::<Vec<_>>())
                    }
                    None if k == "list" => Validation::list_from(f1),
                    None => Validation::custom(f1),
                }
            }
            Some(_) => return Err(bad("validation type", "unknown type")),
        };
        let [allow_blank, hide, show_input, show_error] = self.flags;
        v = v.allow_blank(allow_blank).hide_dropdown(hide);
        let [error_title, error, prompt_title, prompt] = &self.texts;
        let style = match self.error_style.as_deref() {
            None | Some("stop") => ErrorStyle::Stop,
            Some("warning") => ErrorStyle::Warning,
            Some("information") => ErrorStyle::Information,
            Some(_) => return Err(bad("validation errorStyle", "unknown style")),
        };
        if error_title.is_some() || error.is_some() || self.error_style.is_some() {
            v = v.error_message(error_title.as_deref().unwrap_or(""), error.as_deref().unwrap_or(""), style);
        }
        if prompt_title.is_some() || prompt.is_some() {
            v = v.input_message(prompt_title.as_deref().unwrap_or(""), prompt.as_deref().unwrap_or(""));
        }
        Ok(v.show_messages(show_input, show_error))
    }
}

impl Workbook {
    /// `set_defined_names` with scopes as sheets: a name is resolved under the
    /// lock, a position is passed on (one past the sheets is the call's refusal).
    /// A name no sheet has is held and passed as a scope past the sheets: the
    /// call refuses in its own order, and its out-of-range refusal for that
    /// edit (the first edit out of range) becomes the held one.
    fn set_names(&self, py: Python<'_>, edits: Vec<(String, String, Option<SheetArg>, Option<String>)>) -> PyResult<()> {
        run(py, &self.handle, None, None, |j| {
            let names = j.sheet_names()?;
            let mut scopes: Vec<(Option<u32>, Option<Error>)> = edits
                .iter()
                .map(|(_, _, scope, _)| match scope {
                    None => (None, None),
                    Some(SheetArg::Index(i)) => (Some(u32::try_from(*i).unwrap_or(u32::MAX)), None),
                    Some(s @ SheetArg::Name(_)) => match s.index_in(&names) {
                        Ok(i) => (Some(u32::try_from(i).unwrap_or(u32::MAX)), None),
                        Err(e) => (Some(u32::MAX), Some(e)),
                    },
                })
                .collect();
            let result = j.set_defined_names(
                edits.iter().zip(&scopes).map(|((n, f, _, c), (s, _))| (n.as_str(), f.as_str(), *s, c.as_deref())),
            );
            match result {
                // by kind, not text: the call's only batch-level `InvalidArgument` is a scope past
                // the sheets (pinned by `a_refused_name_op_changes_nothing` in ooxml-xlsx)
                Err(Error::InvalidArgument { cell: None, .. }) => {
                    let first = scopes.iter_mut().find(|(s, _)| s.is_some_and(|s| s as usize >= names.len()));
                    match first.and_then(|(_, held)| held.take()) {
                        Some(held) => Err(held),
                        None => result,
                    }
                }
                result => result,
            }
        })
    }

    /// `run` on the sheet `sheet`: an error carries the sheet's name even when
    /// the sheet was given by position (resolved under the lock).
    fn on_sheet<R, E, F>(&self, py: Python<'_>, sheet: &SheetArg, f: F) -> PyResult<R>
    where
        F: FnOnce(&mut Journal) -> Result<R, E> + Send,
        R: Send,
        E: CrateError + Send,
    {
        run_labeled(py, &self.handle, |j| sheet_label(j, sheet), None, f)
    }

    /// A dense read as mapped rows; `[]` for a whole-column/row reference on a
    /// sheet that stores nothing.
    fn read_rows<'py>(
        &self, py: Python<'py>, types: &Types<'py>, sheet: &SheetArg, rng: RefArg, mode: FormulaMode, dates: bool,
    ) -> PyResult<Vec<Vec<Bound<'py, PyAny>>>> {
        let options = ReadOptions {
            dates: if dates { DateRead::Typed } else { DateRead::Serial },
            formulas: if mode == FormulaMode::Value { FormulaRead::Omit } else { FormulaRead::Text },
            ..ReadOptions::default()
        };
        let read = self.on_sheet(py, sheet, |j| {
            let Some(range) = rng.clip(|| j.used_range(sheet.as_ref(), UsedRange::Stored))? else {
                return Ok(None);
            };
            // the sheet's name even when it was given by position
            let label = sheet_label(j, sheet);
            j.read_range(sheet.as_ref(), range, &options).map(|read| Some((read, label)))
        })?;
        let Some((read, label)) = read else { return Ok(Vec::new()) };
        match read_rows(py, types, &read, mode) {
            Ok(rows) => Ok(rows),
            Err(ReadFailure::Py(error)) => Err(error),
            Err(ReadFailure::Unavailable(u)) => Err(convert_binding_at(
                py,
                "FormulaUnavailable",
                format!("the formula of {} cannot be read ({})", u.cell, u.reason),
                Some(&u.cell),
                label.as_deref(),
            )),
        }
    }
}

/// The context manager of [`Workbook::transaction`].
#[pyclass(frozen)]
pub struct Transaction {
    workbook: Py<Workbook>,
}

#[pymethods]
impl Transaction {
    /// Opens the transaction on this thread (waits while another thread's is open).
    fn __enter__<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, Self>> {
        let py = slf.py();
        handles::begin(py, &slf.get().workbook.get().handle)?;
        Ok(slf.clone())
    }

    /// Ends the transaction; rolls back when the block raised.
    #[pyo3(signature = (exc_type, exc_value, traceback))]
    fn __exit__(
        &self, py: Python<'_>, exc_type: &Bound<'_, PyAny>, exc_value: &Bound<'_, PyAny>, traceback: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let _ = traceback;
        let failed = !exc_type.is_none();
        match handles::end(py, &self.workbook.get().handle, failed) {
            Ok(()) => Ok(false),
            Err(error) => {
                // Chain the failure onto the exception that caused the rollback.
                if failed && let Ok(cause) = exc_value.clone().cast_into::<pyo3::exceptions::PyBaseException>() {
                    error.set_cause(py, Some(PyErr::from_value(cause.into_any())));
                }
                Err(error)
            }
        }
    }
}

// ---- ADR-0039 G-W1..G-W4 argument mapping ----

/// A range: an A1 string ("A1:C1", "B2") or a pair of cells; whole rows/columns are not ranges here.
fn range_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<CellRange> {
    match RefArg::parse(py, obj)? {
        RefArg::Range(r) => Ok(r),
        _ => Err(PyValueError::new_err("a cell range is required (\"A1:C3\")")),
    }
}

/// A range or pair of cells expanded, or a list of cells.
fn cells_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Vec<CellIndex>> {
    if let Ok(list) = obj.cast::<PyList>() {
        return list.iter().map(|c| cell_arg(py, &c)).collect();
    }
    let r = range_arg(py, obj)?;
    // the limit of a dense read, checked before anything is allocated
    let limit = ReadOptions::default().max_cells;
    let cells = u64::from(r.last.row - r.first.row + 1) * u64::from(r.last.col - r.first.col + 1);
    if cells > limit {
        return Err(convert(py, Error::RangeTooLarge { cells, limit }, None, None));
    }
    Ok((r.first.row..=r.last.row).flat_map(|row| (r.first.col..=r.last.col).map(move |col| CellIndex { row, col })).collect())
}

/// `"RRGGBB"` (opaque) or `"AARRGGBB"`; or (ADR-0039 M2 C) a dict `{"theme": n, "tint": t}`, `{"indexed": n}`
/// or `{"auto": True}`, the shape `cell_styles` reads.
pub(crate) fn color_arg(obj: &Bound<'_, PyAny>) -> PyResult<Color> {
    if let Ok(d) = obj.cast::<PyDict>() {
        let get = |k: &str| d.get_item(k);
        let byte = |v: Bound<'_, PyAny>| -> PyResult<u8> {
            v.extract().map_err(|_| PyValueError::new_err("a colour index must be an integer from 0 to 255"))
        };
        return if let Some(i) = get("theme")? {
            let t = get("tint")?.map_or(Ok(0.0), |t| t.extract::<f64>())?;
            let tint = Tint::new(t).ok_or_else(|| PyValueError::new_err(format!("tint must be between -1 and 1, got {t}")))?;
            Ok(Color::Theme { index: byte(i)?, tint })
        } else if let Some(i) = get("indexed")? {
            Ok(Color::Indexed(byte(i)?))
        } else if get("auto")?.is_some() {
            Ok(Color::Auto)
        } else {
            Err(PyValueError::new_err("a colour dict has theme, indexed or auto"))
        };
    }
    let text = obj.cast::<PyString>().map_err(|_| PyTypeError::new_err("a colour is a \"RRGGBB\" or \"AARRGGBB\" string or a theme/indexed/auto dict"))?.to_str()?;
    let hex = |t: &str| u32::from_str_radix(t, 16).ok().filter(|_| t.bytes().all(|b| b.is_ascii_hexdigit()));
    match (text.len(), hex(text)) {
        (6, Some(v)) => Ok(Color::Rgb(0xFF00_0000 | v)),
        (8, Some(v)) => Ok(Color::Rgb(v)),
        _ => Err(PyValueError::new_err(format!("colour must be RRGGBB or AARRGGBB hex, got {text:?}"))),
    }
}

/// The keyword fields with unknown names refused.
fn fields_of<'py>(fields: Option<&Bound<'py, PyDict>>, allowed: &[&str]) -> PyResult<Vec<(String, Bound<'py, PyAny>)>> {
    let mut out = Vec::new();
    for (k, v) in fields.into_iter().flat_map(|d| d.iter()) {
        let k: String = k.extract()?;
        if !allowed.contains(&k.as_str()) {
            return Err(PyTypeError::new_err(format!("unexpected field {k:?}; expected one of {allowed:?}")));
        }
        out.push((k, v));
    }
    Ok(out)
}

fn opt_color(v: &Bound<'_, PyAny>) -> PyResult<Option<Color>> {
    if v.is_none() { Ok(None) } else { color_arg(v).map(Some) }
}

fn font_arg(fields: Option<&Bound<'_, PyDict>>) -> PyResult<Font> {
    let (mut f, name, size) = font_parts(fields, false)?;
    f.name = name.ok_or_else(|| PyTypeError::new_err("set_font requires name"))?;
    f.size = font_size(size.ok_or_else(|| PyTypeError::new_err("set_font requires size"))?)?;
    Ok(f)
}

pub(crate) fn font_size(size: f64) -> PyResult<FontSize> {
    FontSize::new(size).ok_or_else(|| PyValueError::new_err(format!("size must be between 1 and 409, got {size}")))
}

pub(crate) fn font_parts(fields: Option<&Bound<'_, PyDict>>, declared: bool) -> PyResult<(Font, Option<String>, Option<f64>)> {
    let mut f = Font { color: None, family: None, scheme: None, ..Font::default() };
    let (mut name, mut size) = (None, None);
    // ADR-0039 M2 C: the fields of a font Excel made; condense/extend are for `set_declared_font` only
    let allowed: &[&str] = if declared {
        &["name", "size", "bold", "italic", "strike", "underline", "color", "family", "scheme", "charset", "vert_align", "condense", "extend"]
    } else {
        &["name", "size", "bold", "italic", "strike", "underline", "color"]
    };
    for (k, v) in fields_of(fields, allowed)? {
        match k.as_str() {
            "family" => f.family = v.extract()?,
            "scheme" => f.scheme = v.extract()?,
            "charset" => f.charset = v.extract()?,
            "condense" => f.condense = v.extract()?,
            "extend" => f.extend = v.extract()?,
            "vert_align" => {
                f.vert_align = match v.extract::<Option<String>>()?.as_deref() {
                    None => None,
                    Some("baseline") => Some(VertAlign::Baseline),
                    Some("superscript") => Some(VertAlign::Superscript),
                    Some("subscript") => Some(VertAlign::Subscript),
                    Some(other) => return Err(PyValueError::new_err(format!("unknown vert_align {other:?}"))),
                }
            }
            "name" => name = v.extract::<Option<String>>()?,
            "size" => size = v.extract::<Option<f64>>()?,
            "bold" => f.bold = v.extract()?,
            "italic" => f.italic = v.extract()?,
            "strike" => f.strike = v.extract()?,
            "color" => f.color = opt_color(&v)?,
            _ => {
                f.underline = if v.is_none() || v.is_exact_instance_of::<PyBool>() && !v.extract::<bool>()? {
                    None
                } else if v.is_exact_instance_of::<PyBool>() {
                    Some(Underline::Single)
                } else {
                    Some(match v.extract::<String>()?.as_str() {
                        "single" => Underline::Single,
                        "double" => Underline::Double,
                        "singleAccounting" => Underline::SingleAccounting,
                        "doubleAccounting" => Underline::DoubleAccounting,
                        other => return Err(PyValueError::new_err(format!("unknown underline {other:?}"))),
                    })
                }
            }
        }
    }
    Ok((f, name, size))
}

// ADR-0039 M3 RT: the declared font of `set_declared_font`'s keywords.
fn declared_font_arg(fields: Option<&Bound<'_, PyDict>>) -> PyResult<DeclaredFont> {
    let (mut font, name, size) = font_parts(fields, true)?;
    let mut declared = if font.condense { DECLARED_FONT_CONDENSE } else { 0 } | if font.extend { DECLARED_FONT_EXTEND } else { 0 };
    if let Some(name) = name {
        (font.name, declared) = (name, declared | DECLARED_FONT_NAME);
    }
    if let Some(size) = size {
        (font.size, declared) = (font_size(size)?, declared | DECLARED_FONT_SIZE);
    }
    Ok(DeclaredFont { font, fields: declared })
}

pub(crate) fn fill_arg(fields: Option<&Bound<'_, PyDict>>) -> PyResult<Fill> {
    let (mut pattern, mut fg, mut bg) = ("solid".to_owned(), None, None);
    for (k, v) in fields_of(fields, &["pattern", "fg", "bg", "gradient"])? {
        match k.as_str() {
            "gradient" => return gradient_arg(&v), // ADR-0039 G
            "pattern" => pattern = v.extract()?,
            "fg" => fg = opt_color(&v)?,
            _ => bg = opt_color(&v)?,
        }
    }
    Ok(if pattern == "none" { Fill::NoFill } else { Fill::Pattern { pattern, fg, bg } })
}

pub(crate) fn border_arg(fields: Option<&Bound<'_, PyDict>>) -> PyResult<Border> {
    let side = |v: &Bound<'_, PyAny>| -> PyResult<Option<Side>> {
        if v.is_none() {
            return Ok(None);
        }
        if let Ok(style) = v.extract::<String>() {
            return Ok(Some(Side { style, color: None }));
        }
        let (style, color): (String, Bound<'_, PyAny>) = v.extract().map_err(|_| PyTypeError::new_err("a side is a style string or a (style, colour) pair"))?;
        let color = opt_color(&color)?;
        Ok(Some(Side { style, color }))
    };
    let mut b = Border::default();
    for (k, v) in fields_of(fields, &["left", "right", "top", "bottom", "diagonal", "diagonal_up", "diagonal_down"])? {
        match k.as_str() {
            "left" => b.left = side(&v)?,
            "right" => b.right = side(&v)?,
            "top" => b.top = side(&v)?,
            "bottom" => b.bottom = side(&v)?,
            "diagonal" => b.diagonal = side(&v)?,
            "diagonal_up" => b.diagonal_up = v.extract()?,
            _ => b.diagonal_down = v.extract()?,
        }
    }
    Ok(b)
}

// ADR-0039 G: `{degree: int | path: (l, t, r, b), stops: [(position, colour)]}`; the Journal validates the geometry and stops.
fn gradient_arg(v: &Bound<'_, PyAny>) -> PyResult<Fill> {
    let d = v.cast::<PyDict>()?;
    let tint = |x: f64| Tint::new(x).ok_or_else(|| PyValueError::new_err(format!("gradient offset or position must be between -1 and 1, got {x}")));
    let geometry = if let Some(deg) = d.get_item("degree")? {
        Gradient::Angle(deg.extract()?)
    } else {
        let (l, t, r, b): (f64, f64, f64, f64) = d.get_item("path")?.ok_or_else(|| PyTypeError::new_err("a gradient has degree or path"))?.extract()?;
        Gradient::Path { left: tint(l)?, top: tint(t)?, right: tint(r)?, bottom: tint(b)? }
    };
    let stops = d.get_item("stops")?.ok_or_else(|| PyTypeError::new_err("a gradient has stops"))?
        .try_iter()?
        .map(|s| {
            let (pos, c): (f64, Bound<'_, PyAny>) = s?.extract()?;
            Ok((tint(pos)?, color_arg(&c)?))
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(Fill::Gradient { geometry, stops })
}

// ADR-0039 D: one style patch for a row or column from its group name and fields.
fn line_style_arg(group: &str, code: Option<String>, fields: Option<&Bound<'_, PyDict>>) -> PyResult<ooxml_xlsx::LineStyle> {
    use ooxml_xlsx::LineStyle as L;
    Ok(match group {
        "number_format" => L::NumFormat(code.ok_or_else(|| PyTypeError::new_err("number_format needs a code"))?),
        "font" => {
            let (mut font, name, size) = font_parts(fields, true)?;
            let mut declared = if font.condense { DECLARED_FONT_CONDENSE } else { 0 } | if font.extend { DECLARED_FONT_EXTEND } else { 0 };
            if let Some(name) = name {
                (font.name, declared) = (name, declared | DECLARED_FONT_NAME);
            }
            if let Some(size) = size {
                (font.size, declared) = (font_size(size)?, declared | DECLARED_FONT_SIZE);
            }
            L::DeclaredFont(DeclaredFont { font, fields: declared })
        }
        "fill" => L::Fill(fill_arg(fields)?),
        "border" => L::Border(border_arg(fields)?),
        "alignment" => {
            let mut a = Alignment { horizontal: None, vertical: None, rotation: None, wrap: false, indent: None, shrink: false, reading_order: None };
            for (k, v) in fields_of(fields, &["horizontal", "vertical", "wrap_text", "shrink_to_fit", "indent", "text_rotation"])? {
                match k.as_str() {
                    "horizontal" => a.horizontal = v.extract()?,
                    "vertical" => a.vertical = v.extract()?,
                    "wrap_text" => a.wrap = v.extract::<Option<bool>>()?.unwrap_or(false),
                    "shrink_to_fit" => a.shrink = v.extract::<Option<bool>>()?.unwrap_or(false),
                    "indent" => a.indent = v.extract()?,
                    _ => a.rotation = v.extract()?,
                }
            }
            L::Alignment(a)
        }
        "protection" => {
            let (mut locked, mut hidden) = (true, false);
            for (k, v) in fields_of(fields, &["locked", "hidden"])? {
                if k == "locked" { locked = v.extract()? } else { hidden = v.extract()? }
            }
            L::Protection(ooxml_xlsx::Protection { locked, hidden })
        }
        g => return Err(PyValueError::new_err(format!("unknown style group {g:?}"))),
    })
}

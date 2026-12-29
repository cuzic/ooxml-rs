//! xlsx argument parsing and the value mapping (ADR-0023 §11.4).
//!
//! Everything here runs with the GIL held, before or after the locked Rust
//! call: arguments are converted into owned Rust values first, results are
//! converted from owned Rust values last.

use ooxml_xlsx::{
    CellIndex, CellRange, CellWrite, DateKind, DefinedName, Error, ExcelDateTime, FormulaRole, FormulaText, MAX_COLS, MAX_ROWS,
    NameScope, RangeRead, ReadValue, SheetRef, UsedRange,
};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

use crate::errors::convert;

/// A sheet argument: a name or a 0-based position.
#[derive(Clone, Debug)]
pub enum SheetArg {
    Name(String),
    Index(usize),
}

impl SheetArg {
    pub fn parse(obj: &Bound<'_, PyAny>) -> PyResult<Self> {
        if obj.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err("sheet must be a str (name) or an int (0-based position), not bool"));
        }
        if let Ok(name) = obj.cast::<PyString>() {
            return Ok(Self::Name(name.to_str()?.to_owned()));
        }
        if obj.is_instance_of::<PyInt>() {
            let index = int_arg(obj, "sheet position")?;
            return usize::try_from(index)
                .map(Self::Index)
                .map_err(|_| PyValueError::new_err(format!("sheet position {index} is negative (positions are 0-based)")));
        }
        Err(PyTypeError::new_err("sheet must be a str (name) or an int (0-based position)"))
    }

    pub fn as_ref(&self) -> SheetRef<'_> {
        match self {
            Self::Name(name) => SheetRef::Name(name),
            Self::Index(index) => SheetRef::Index(*index),
        }
    }

    /// The name of the sheet in `names`, by the `SheetRef::Name` rules.
    pub fn name_in(&self, names: &[String]) -> Result<String, Error> {
        match self {
            Self::Index(i) => names.get(*i).cloned().ok_or_else(|| Error::NoSuchSheet(format!("#{i}"))),
            Self::Name(name) => position_in(names, name).map(|i| names[i].clone()),
        }
    }

    /// The 0-based position in `names`.
    pub fn index_in(&self, names: &[String]) -> Result<usize, Error> {
        match self {
            Self::Index(i) if *i < names.len() => Ok(*i),
            Self::Index(i) => Err(Error::NoSuchSheet(format!("#{i}"))),
            Self::Name(name) => position_in(names, name),
        }
    }
}

fn position_in(names: &[String], name: &str) -> Result<usize, Error> {
    if let Some(i) = names.iter().position(|n| n == name) {
        return Ok(i);
    }
    let folded = name.to_lowercase();
    let mut hits = names.iter().enumerate().filter(|(_, n)| n.to_lowercase() == folded).map(|(i, _)| i);
    match (hits.next(), hits.next()) {
        (Some(i), None) => Ok(i),
        (Some(_), Some(_)) => Err(Error::NoSuchSheet(format!("{name} (ambiguous: several sheet names fold alike)"))),
        _ => Err(Error::NoSuchSheet(name.to_owned())),
    }
}

/// `"values"` or `"stored"`.
pub fn used_mode(mode: &str) -> PyResult<UsedRange> {
    match mode {
        "values" => Ok(UsedRange::Values),
        "stored" => Ok(UsedRange::Stored),
        other => Err(PyValueError::new_err(format!("mode must be \"values\" or \"stored\", not {other:?}"))),
    }
}

fn invalid(py: Python<'_>, text: &str) -> PyErr {
    convert(py, Error::InvalidReference(text.to_owned()), None, None)
}

/// A Python int as `i64`; one that does not fit is a `ValueError` (§11.3), not
/// an `OverflowError`.
fn int_arg(obj: &Bound<'_, PyAny>, what: &str) -> PyResult<i64> {
    obj.extract::<i64>().map_err(|_| PyValueError::new_err(format!("{what} is out of range (does not fit a 64-bit int)")))
}

/// A row or column count: an int in `0..=u32::MAX`, default 1 when omitted.
pub fn count_arg(obj: Option<&Bound<'_, PyAny>>) -> PyResult<u32> {
    let Some(obj) = obj else { return Ok(1) };
    if !obj.is_instance_of::<PyInt>() || obj.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err("count must be an int"));
    }
    let count = int_arg(obj, "count")?;
    u32::try_from(count).map_err(|_| PyValueError::new_err(format!("count must be between 0 and {}, got {count}", u32::MAX)))
}

fn one_based(value: i64, what: &str) -> PyResult<u32> {
    match u32::try_from(value) {
        Ok(v) if v >= 1 => Ok(v - 1),
        _ => Err(PyValueError::new_err(format!("{what} must be >= 1 (1-based), got {value}"))),
    }
}

/// Column letters (with optional `$`) as a 0-based column.
fn letters(text: &str) -> Option<u32> {
    let t = text.strip_prefix('$').unwrap_or(text);
    if t.is_empty() || t.len() > 3 || !t.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let col = t.bytes().fold(0u32, |acc, b| acc * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1)) - 1;
    (col < MAX_COLS).then_some(col)
}

fn row_digits(text: &str) -> Option<u32> {
    let t = text.strip_prefix('$').unwrap_or(text);
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) || t.starts_with('0') {
        return None;
    }
    let row: u32 = t.parse().ok()?;
    (row <= MAX_ROWS).then_some(row - 1)
}

/// A cell: an A1 string or a `(row, col)` pair, both 1-based.
pub fn cell_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<CellIndex> {
    if let Ok(text) = obj.cast::<PyString>() {
        return CellIndex::parse(text.to_str()?).map_err(|e| convert(py, e, None, None));
    }
    if let Ok(pair) = obj.cast::<PyTuple>()
        && pair.len() == 2
        && !pair.get_item(0)?.is_instance_of::<PyBool>()
        && pair.get_item(0)?.is_instance_of::<PyInt>()
        && pair.get_item(1)?.is_instance_of::<PyInt>()
    {
        let row = one_based(int_arg(&pair.get_item(0)?, "row")?, "row")?;
        let col = one_based(int_arg(&pair.get_item(1)?, "column")?, "column")?;
        return CellIndex::new(row, col).map_err(|e| convert(py, e, None, None));
    }
    Err(PyTypeError::new_err("a cell is an A1 string or a (row, column) tuple of 1-based ints"))
}

/// A column: letters or a 1-based int.
pub fn column_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<u32> {
    if let Ok(text) = obj.cast::<PyString>() {
        let text = text.to_str()?;
        return letters(text).ok_or_else(|| invalid(py, text));
    }
    if obj.is_instance_of::<PyInt>() && !obj.is_instance_of::<PyBool>() {
        let col = one_based(int_arg(obj, "column")?, "column")?;
        return CellIndex::new(0, col).map(|c| c.col).map_err(|e| convert(py, e, None, None));
    }
    Err(PyTypeError::new_err("a column is letters (\"B\") or a 1-based int"))
}

/// A row number, 1-based, returned 0-based.
pub fn row_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<u32> {
    if obj.is_instance_of::<PyInt>() && !obj.is_instance_of::<PyBool>() {
        let row = one_based(int_arg(obj, "row")?, "row")?;
        return CellIndex::new(row, 0).map(|c| c.row).map_err(|e| convert(py, e, None, None));
    }
    Err(PyTypeError::new_err("a row is a 1-based int"))
}

/// A range argument. Whole columns and rows are clipped (to the stored
/// extent, on the unbounded axis) under the lock.
#[derive(Clone, Copy, Debug)]
pub enum RefArg {
    Range(CellRange),
    /// Whole columns `first..=last`.
    Cols(u32, u32),
    /// Whole rows `first..=last`.
    Rows(u32, u32),
}

impl RefArg {
    pub fn parse(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Self> {
        if let Ok(text) = obj.cast::<PyString>() {
            let text = text.to_str()?;
            let Some((a, b)) = text.split_once(':') else {
                let at = CellIndex::parse(text).map_err(|e| convert(py, e, None, None))?;
                return Ok(Self::Range(CellRange { first: at, last: at }));
            };
            if let (Some(x), Some(y)) = (letters(a), letters(b)) {
                return Ok(Self::Cols(x.min(y), x.max(y)));
            }
            if let (Some(x), Some(y)) = (row_digits(a), row_digits(b)) {
                return Ok(Self::Rows(x.min(y), x.max(y)));
            }
            return CellRange::parse(text).map(Self::Range).map_err(|e| convert(py, e, None, None));
        }
        if let Ok(pair) = obj.cast::<PyTuple>() {
            let single = pair.len() == 2 && pair.get_item(0)?.is_instance_of::<PyInt>();
            if !single && pair.len() == 2 {
                let (a, b) = (cell_arg(py, &pair.get_item(0)?)?, cell_arg(py, &pair.get_item(1)?)?);
                return Ok(Self::Range(CellRange {
                    first: CellIndex { row: a.row.min(b.row), col: a.col.min(b.col) },
                    last: CellIndex { row: a.row.max(b.row), col: a.col.max(b.col) },
                }));
            }
        }
        let at = cell_arg(py, obj)?;
        Ok(Self::Range(CellRange { first: at, last: at }))
    }

    /// The rectangle, or `None` when a whole-column/row reference meets a
    /// sheet that stores nothing.
    pub fn clip(self, stored: impl FnOnce() -> Result<Option<CellRange>, Error>) -> Result<Option<CellRange>, Error> {
        match self {
            Self::Range(r) => Ok(Some(r)),
            Self::Cols(a, b) => Ok(stored()?.map(|u| CellRange {
                first: CellIndex { row: u.first.row, col: a },
                last: CellIndex { row: u.last.row, col: b },
            })),
            Self::Rows(a, b) => Ok(stored()?.map(|u| CellRange {
                first: CellIndex { row: a, col: u.first.col },
                last: CellIndex { row: b, col: u.last.col },
            })),
        }
    }
}

/// The classes of `ooxml_rs._values` and the `datetime` module, imported once
/// per call.
pub struct Types<'py> {
    pub formula: Bound<'py, PyAny>,
    pub cell_error: Bound<'py, PyAny>,
    pub clear: Bound<'py, PyAny>,
    pub defined_name: Bound<'py, PyAny>,
    datetime: Bound<'py, PyAny>,
    date: Bound<'py, PyAny>,
    time: Bound<'py, PyAny>,
    timedelta: Bound<'py, PyAny>,
}

impl<'py> Types<'py> {
    pub fn new(py: Python<'py>) -> PyResult<Self> {
        let values = py.import("ooxml_rs._values")?;
        let dt = py.import("datetime")?;
        Ok(Self {
            formula: values.getattr("Formula")?,
            cell_error: values.getattr("CellError")?,
            clear: values.getattr("CLEAR")?,
            defined_name: values.getattr("DefinedName")?,
            datetime: dt.getattr("datetime")?,
            date: dt.getattr("date")?,
            time: dt.getattr("time")?,
            timedelta: dt.getattr("timedelta")?,
        })
    }
}

/// An owned cell write.
#[derive(Clone, Debug)]
pub enum Val {
    Number(f64),
    Str(String),
    Formula(String),
    Error(String),
    Bool(bool),
    DateTime(ExcelDateTime, DateKind),
    Duration(f64),
    Clear,
}

impl Val {
    pub fn as_write(&self) -> CellWrite<'_> {
        match self {
            Self::Number(v) => CellWrite::Number(*v),
            Self::Str(s) => CellWrite::String(s),
            Self::Formula(s) => CellWrite::Formula(s),
            Self::Error(s) => CellWrite::Error(s),
            Self::Bool(b) => CellWrite::Bool(*b),
            Self::DateTime(v, kind) => CellWrite::DateTime(*v, *kind),
            Self::Duration(days) => CellWrite::Duration(*days),
            Self::Clear => CellWrite::ClearValue,
        }
    }
}

/// Borrowed writes for a call, from owned ones.
pub fn writes_of(cells: &[(CellIndex, Val)]) -> Vec<(CellIndex, CellWrite<'_>)> {
    cells.iter().map(|(at, v)| (*at, v.as_write())).collect()
}

fn no_tz(obj: &Bound<'_, PyAny>, what: &str) -> PyResult<()> {
    if obj.getattr("tzinfo")?.is_none() {
        Ok(())
    } else {
        Err(PyValueError::new_err(format!("a timezone-aware {what} cannot be written; convert it to a naive local value")))
    }
}

/// Microseconds rounded to milliseconds, half up.
fn round_ms(micro: i64) -> i64 {
    (micro + 500) / 1000
}

/// The write for one Python value, in the order of ADR-0023 §11.4. `None`
/// writes nothing.
pub fn value_arg(types: &Types<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Option<Val>> {
    if obj.is_none() {
        return Ok(None);
    }
    if obj.is(&types.clear) {
        return Ok(Some(Val::Clear));
    }
    // bool before int: bool is an int subclass.
    if let Ok(b) = obj.cast::<PyBool>() {
        return Ok(Some(Val::Bool(b.is_true())));
    }
    if obj.is_instance_of::<PyInt>() || obj.is_instance_of::<PyFloat>() {
        let v: f64 = obj.extract().map_err(|_| PyValueError::new_err("number is out of range for a float"))?;
        return Ok(Some(Val::Number(v)));
    }
    if let Ok(s) = obj.cast::<PyString>() {
        return Ok(Some(Val::Str(s.to_str()?.to_owned())));
    }
    if obj.is_instance(&types.formula)? {
        return Ok(Some(Val::Formula(obj.getattr("text")?.extract()?)));
    }
    if obj.is_instance(&types.cell_error)? {
        return Ok(Some(Val::Error(obj.getattr("code")?.extract()?)));
    }
    let bad = |what: &str| PyValueError::new_err(format!("{what} is not a representable spreadsheet date or time"));
    if obj.is_instance(&types.datetime)? {
        no_tz(obj, "datetime")?;
        let get = |o: &Bound<'_, PyAny>, name: &str| -> PyResult<i64> { o.getattr(name)?.extract() };
        // Round to milliseconds with Python's own calendar arithmetic, so a
        // carry (23:59:59.9996) lands on the right date.
        let base = types.datetime.call1((
            get(obj, "year")?,
            get(obj, "month")?,
            get(obj, "day")?,
            get(obj, "hour")?,
            get(obj, "minute")?,
            get(obj, "second")?,
        ))?;
        let obj = base
            .call_method1("__add__", (types.timedelta.call1((0, 0, 0, round_ms(get(obj, "microsecond")?)))?,))
            .map_err(|_| bad("this datetime"))?;
        let get = |name: &str| get(&obj, name);
        let second = get("second")? as f64 + get("microsecond")? as f64 / 1_000_000.0;
        let value = ExcelDateTime::from_ymd_hms(
            u16::try_from(get("year")?).map_err(|_| bad("this datetime"))?,
            get("month")? as u8,
            get("day")? as u8,
            get("hour")? as u8,
            get("minute")? as u8,
            second,
        )
        .ok_or_else(|| bad("this datetime"))?;
        return Ok(Some(Val::DateTime(value, DateKind::DateTime)));
    }
    if obj.is_instance(&types.date)? {
        let get = |name: &str| -> PyResult<i64> { obj.getattr(name)?.extract() };
        let value = ExcelDateTime::from_ymd(
            u16::try_from(get("year")?).map_err(|_| bad("this date"))?,
            get("month")? as u8,
            get("day")? as u8,
        )
        .ok_or_else(|| bad("this date"))?;
        return Ok(Some(Val::DateTime(value, DateKind::Date)));
    }
    if obj.is_instance(&types.time)? {
        no_tz(obj, "time")?;
        let get = |name: &str| -> PyResult<i64> { obj.getattr(name)?.extract() };
        let ms = ((get("hour")? * 60 + get("minute")?) * 60 + get("second")?) * 1000 + round_ms(get("microsecond")?);
        let ms = ms % 86_400_000;
        let value = ExcelDateTime::from_hms(
            (ms / 3_600_000) as u8,
            (ms / 60_000 % 60) as u8,
            (ms % 60_000) as f64 / 1000.0,
        )
        .ok_or_else(|| bad("this time"))?;
        return Ok(Some(Val::DateTime(value, DateKind::Time)));
    }
    if obj.is_instance(&types.timedelta)? {
        let get = |name: &str| -> PyResult<i64> { obj.getattr(name)?.extract() };
        let (days, seconds, micro) = (get("days")?, get("seconds")?, get("microseconds")?);
        if days < 0 {
            return Err(PyValueError::new_err("a negative timedelta cannot be written as an elapsed time"));
        }
        let ms = (days * 86_400 + seconds) * 1000 + round_ms(micro);
        return Ok(Some(Val::Duration(ms as f64 / 86_400_000.0)));
    }
    let name = obj.get_type().name()?;
    Err(PyTypeError::new_err(format!("cannot write a value of type {name} to a cell")))
}

/// `[(ref, value), ...]` for `write_cells`; `None` values are skipped.
pub fn cell_writes_arg(py: Python<'_>, types: &Types<'_>, items: &Bound<'_, PyAny>) -> PyResult<Vec<(CellIndex, Val)>> {
    let mut out = Vec::new();
    for item in items.try_iter()? {
        let item = item?;
        let pair = item
            .cast::<PyTuple>()
            .ok()
            .filter(|p| p.len() == 2)
            .ok_or_else(|| PyTypeError::new_err("write_cells takes (ref, value) pairs"))?;
        let at = cell_arg(py, &pair.get_item(0)?)?;
        if let Some(v) = value_arg(types, &pair.get_item(1)?)? {
            out.push((at, v));
        }
    }
    Ok(out)
}

/// A row of values: any iterable but `str` and `bytes`.
pub fn rows_arg(
    py: Python<'_>, types: &Types<'_>, top_left: CellIndex, rows: &Bound<'_, PyAny>,
) -> PyResult<Vec<(CellIndex, Val)>> {
    let mut out = Vec::new();
    for (i, row) in rows.try_iter()?.enumerate() {
        let row = row?;
        if row.is_instance_of::<PyString>() || row.is_instance_of::<pyo3::types::PyBytes>() {
            return Err(PyTypeError::new_err("each row must be a list or tuple of values, not a str"));
        }
        for (j, value) in row.try_iter().map_err(|_| PyTypeError::new_err("each row must be a list or tuple of values"))?.enumerate() {
            let Some(v) = value_arg(types, &value?)? else { continue };
            let (r, c) = (top_left.row as usize + i, top_left.col as usize + j);
            let at = u32::try_from(r)
                .ok()
                .zip(u32::try_from(c).ok())
                .map_or_else(|| Err(Error::OutOfRange { row: u32::MAX, col: u32::MAX }), |(r, c)| CellIndex::new(r, c))
                .map_err(|e| convert(py, e, None, None))?;
            out.push((at, v));
        }
    }
    Ok(out)
}

/// `ReadValue` to a Python value.
pub fn read_value<'py>(py: Python<'py>, types: &Types<'py>, value: &ReadValue) -> PyResult<Bound<'py, PyAny>> {
    match value {
        ReadValue::Blank => Ok(py.None().into_bound(py)),
        ReadValue::Number(x) => {
            if x.fract() == 0.0 && x.abs() <= 9_007_199_254_740_992.0 {
                Ok((*x as i64).into_pyobject(py)?.into_any())
            } else {
                Ok(x.into_pyobject(py)?.into_any())
            }
        }
        ReadValue::Text(s) => Ok(PyString::new(py, s).into_any()),
        ReadValue::Bool(b) => Ok(PyBool::new(py, *b).to_owned().into_any()),
        ReadValue::Error(code) => types.cell_error.call1((code.as_str(),)),
        ReadValue::DateTime(v) => {
            let (y, m, d) = (v.year().unwrap_or(1899), v.month(), v.day());
            let base = types.datetime.call1((y, m, d, v.hour(), v.minute(), 0))?;
            let ms = (v.second() * 1000.0).round() as i64;
            if ms == 0 {
                return Ok(base);
            }
            base.call_method1("__add__", (types.timedelta.call1((0, 0, 0, ms))?,))
        }
        ReadValue::Time(v) => {
            let ms = ((i64::from(v.hour()) * 60 + i64::from(v.minute())) * 60) * 1000 + (v.second() * 1000.0).round() as i64;
            let ms = ms % 86_400_000;
            types.time.call1((ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000 * 1000))
        }
        ReadValue::Duration(days) => {
            // `timedelta` holds at most 999_999_999 days; a larger (or
            // non-finite) value is returned as the float of days instead.
            if days.is_finite() && days.abs() < 999_999_999.0 {
                types.timedelta.call1((0, 0, 0, (days * 86_400_000.0).round() as i64))
            } else {
                Ok(PyFloat::new(py, *days).into_any())
            }
        }
    }
}

/// How a read returns formulas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormulaMode {
    Value,
    Formula,
    Both,
    // ADR-0039 A-read: `Formula`, but an array or data-table anchor is a tuple `("array", ref, text)` / `("datatable", ref)`
    FormulaArray,
}

impl FormulaMode {
    pub fn parse(text: &str) -> PyResult<Self> {
        match text {
            "value" => Ok(Self::Value),
            "formula" => Ok(Self::Formula),
            "both" => Ok(Self::Both),
            "formula_array" => Ok(Self::FormulaArray),
            other => Err(PyValueError::new_err(format!("formulas must be \"value\", \"formula\", \"both\" or \"formula_array\", not {other:?}"))),
        }
    }
}

/// Raised for an `Unavailable` formula in `"formula"` mode: names the cell.
pub struct FormulaUnavailable {
    pub cell: String,
    pub reason: &'static str,
}

/// The rows of a read, mapped (one list per row).
pub fn read_rows<'py>(
    py: Python<'py>, types: &Types<'py>, read: &RangeRead, mode: FormulaMode,
) -> Result<Vec<Vec<Bound<'py, PyAny>>>, ReadFailure> {
    let width = read.width.max(1) as usize;
    let mut rows = Vec::new();
    for (r, chunk) in read.cells.chunks(width).enumerate() {
        let mut row = Vec::with_capacity(width);
        for (c, cell) in chunk.iter().enumerate() {
            let value = read_value(py, types, &cell.value)?;
            let formula = match &cell.formula {
                FormulaText::None => None,
                FormulaText::Text(text) => Some(types.formula.call1((text.as_str(),))?),
                FormulaText::Unavailable(reason) => {
                    if matches!(mode, FormulaMode::Formula | FormulaMode::FormulaArray) {
                        let at = CellIndex { row: read.range.first.row + r as u32, col: read.range.first.col + c as u32 };
                        return Err(ReadFailure::Unavailable(FormulaUnavailable { cell: at.to_string(), reason }));
                    }
                    None
                }
            };
            row.push(match mode {
                FormulaMode::Value => value,
                FormulaMode::Formula => formula.unwrap_or(value),
                // ADR-0039 A-read
                FormulaMode::FormulaArray => match (cell.role.formula, &cell.formula) {
                    (Some(FormulaRole::ArrayAnchor { data_table: true, range, .. }), _) => {
                        PyTuple::new(py, ["datatable".to_owned(), range.to_string()])?.into_any()
                    }
                    (Some(FormulaRole::ArrayAnchor { range, .. }), FormulaText::Text(text)) => {
                        PyTuple::new(py, ["array".to_owned(), range.to_string(), text.clone()])?.into_any()
                    }
                    _ => formula.unwrap_or(value),
                },
                FormulaMode::Both => PyTuple::new(py, [value, formula.unwrap_or_else(|| py.None().into_bound(py))])?.into_any(),
            });
        }
        rows.push(row);
    }
    Ok(rows)
}

pub enum ReadFailure {
    Py(PyErr),
    Unavailable(FormulaUnavailable),
}

impl From<PyErr> for ReadFailure {
    fn from(e: PyErr) -> Self {
        Self::Py(e)
    }
}

/// `str()` of a cell value for a header; `None` is `""`.
pub fn header_text(cell: &Bound<'_, PyAny>, mode: FormulaMode) -> PyResult<String> {
    let value = if mode == FormulaMode::Both { cell.cast::<PyTuple>()?.get_item(0)? } else { cell.clone() };
    if value.is_none() { Ok(String::new()) } else { Ok(value.str()?.to_string()) }
}

pub fn list_of<'py>(py: Python<'py>, rows: Vec<Vec<Bound<'py, PyAny>>>) -> PyResult<Bound<'py, PyList>> {
    let lists = rows.into_iter().map(|row| PyList::new(py, row)).collect::<PyResult<Vec<_>>>()?;
    PyList::new(py, lists)
}

/// A `DefinedName` value object.
pub fn defined_name<'py>(
    types: &Types<'py>, name: &DefinedName, sheet_names: &[String],
) -> PyResult<Bound<'py, PyAny>> {
    let (scope, invalid_scope) = match &name.scope {
        NameScope::Workbook => (None, None),
        NameScope::Sheet(i) => (sheet_names.get(*i as usize).cloned(), None),
        NameScope::Invalid(text) => (None, Some(text.clone())),
    };
    let kwargs = PyDict::new(types.defined_name.py());
    kwargs.set_item("name", &name.name)?;
    kwargs.set_item("formula", &name.formula)?;
    kwargs.set_item("scope", scope)?;
    kwargs.set_item("comment", name.comment.as_deref())?;
    kwargs.set_item("hidden", name.hidden)?;
    kwargs.set_item("builtin", name.builtin)?;
    kwargs.set_item("invalid_scope", invalid_scope)?;
    types.defined_name.call((), Some(&kwargs))
}

//! ADR-0039 G-R1: `CellStyleRead` as plain dicts. A group the Rust types cannot
//! represent is the string `"not_expressible"`; a missing cell is `None`.

use ooxml_xlsx::{
    Alignment, Border, CellStyleRead, Color, DeclaredFlags, DECLARED_FONT_NAME, DECLARED_FONT_OUTLINE, DECLARED_FONT_SHADOW, DECLARED_FONT_SIZE, DeclaredFont, Fill, Gradient, GroupRead, Side,
    Underline, VertAlign,
};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

const NOT_EXPRESSIBLE: &str = "not_expressible";

pub(crate) fn color<'py>(py: Python<'py>, c: &Option<Color>) -> PyResult<Option<Bound<'py, PyDict>>> {
    let Some(c) = c else { return Ok(None) };
    let d = PyDict::new(py);
    match c {
        Color::Rgb(v) => d.set_item("rgb", format!("{v:08X}"))?,
        Color::Theme { index, tint } => {
            d.set_item("theme", index)?;
            d.set_item("tint", tint.get())?;
        }
        Color::Indexed(i) => d.set_item("indexed", i)?,
        _ => d.set_item("auto", true)?,
    }
    Ok(Some(d))
}

pub(crate) fn group<'py, T>(
    py: Python<'py>, g: &GroupRead<T>, f: impl FnOnce(Python<'py>, &T) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    match g {
        GroupRead::Value(v) => f(py, v),
        _ => Ok(NOT_EXPRESSIBLE.into_pyobject(py)?.into_any()),
    }
}

pub(crate) fn font<'py>(py: Python<'py>, f: &DeclaredFont, fl: &DeclaredFlags) -> PyResult<Bound<'py, PyAny>> {
    let (d, x, has) = (PyDict::new(py), &f.font, |bit| f.fields & bit != 0);
    d.set_item("name", has(DECLARED_FONT_NAME).then_some(&x.name))?;
    d.set_item("size", has(DECLARED_FONT_SIZE).then(|| x.size.get()))?;
    d.set_item("bold", fl.bold)?;
    d.set_item("italic", fl.italic)?;
    d.set_item("strike", fl.strike)?;
    d.set_item("underline", x.underline.map(|u| match u {
        Underline::Single => "single",
        Underline::Double => "double",
        Underline::SingleAccounting => "singleAccounting",
        _ => "doubleAccounting",
    }))?;
    d.set_item("color", color(py, &x.color)?)?;
    d.set_item("family", x.family)?;
    d.set_item("scheme", &x.scheme)?;
    d.set_item("charset", x.charset)?;
    d.set_item("vert_align", x.vert_align.map(|v| match v {
        VertAlign::Baseline => "baseline",
        VertAlign::Superscript => "superscript",
        _ => "subscript",
    }))?;
    d.set_item("outline", fl.outline)?;
    d.set_item("shadow", fl.shadow)?;
    d.set_item("condense", fl.condense)?;
    d.set_item("extend", fl.extend)?;
    Ok(d.into_any())
}

pub(crate) fn fill<'py>(py: Python<'py>, f: &Fill) -> PyResult<Bound<'py, PyAny>> {
    let d = PyDict::new(py);
    match f {
        Fill::Pattern { pattern, fg, bg } => {
            d.set_item("type", "pattern")?;
            d.set_item("pattern", pattern)?;
            d.set_item("fg", color(py, fg)?)?;
            d.set_item("bg", color(py, bg)?)?;
        }
        Fill::Gradient { geometry, stops } => {
            d.set_item("type", "gradient")?;
            match geometry {
                Gradient::Angle(a) => d.set_item("degree", a)?,
                Gradient::Path { left, top, right, bottom } => {
                    d.set_item("path", (left.get(), top.get(), right.get(), bottom.get()))?
                }
            }
            let list = PyList::empty(py);
            for (pos, c) in stops {
                list.append((pos.get(), color(py, &Some(*c))?))?;
            }
            d.set_item("stops", list)?;
        }
        _ => d.set_item("type", "none")?,
    }
    Ok(d.into_any())
}

pub(crate) fn border<'py>(py: Python<'py>, b: &Border) -> PyResult<Bound<'py, PyAny>> {
    let d = PyDict::new(py);
    let side = |s: &Option<Side>| -> PyResult<Option<Bound<'py, PyDict>>> {
        let Some(s) = s else { return Ok(None) };
        let d = PyDict::new(py);
        d.set_item("style", &s.style)?;
        d.set_item("color", color(py, &s.color)?)?;
        Ok(Some(d))
    };
    d.set_item("left", side(&b.left)?)?;
    d.set_item("right", side(&b.right)?)?;
    d.set_item("top", side(&b.top)?)?;
    d.set_item("bottom", side(&b.bottom)?)?;
    d.set_item("diagonal", side(&b.diagonal)?)?;
    d.set_item("vertical", side(&b.vertical)?)?;
    d.set_item("horizontal", side(&b.horizontal)?)?;
    d.set_item("diagonal_up", b.diagonal_up)?;
    d.set_item("diagonal_down", b.diagonal_down)?;
    Ok(d.into_any())
}

fn alignment<'py>(py: Python<'py>, a: &Alignment, fl: &DeclaredFlags) -> PyResult<Bound<'py, PyAny>> {
    let d = PyDict::new(py);
    d.set_item("horizontal", &a.horizontal)?;
    d.set_item("vertical", &a.vertical)?;
    d.set_item("text_rotation", a.rotation)?;
    d.set_item("wrap_text", fl.wrap_text)?;
    d.set_item("indent", a.indent)?;
    d.set_item("shrink_to_fit", fl.shrink_to_fit)?;
    d.set_item("reading_order", a.reading_order)?;
    Ok(d.into_any())
}

pub fn to_py<'py>(py: Python<'py>, s: &Option<CellStyleRead>) -> PyResult<Bound<'py, PyAny>> {
    let Some(s) = s else { return Ok(py.None().into_bound(py)) };
    let d = PyDict::new(py);
    d.set_item("number_format", group(py, &s.num_fmt, |_, c| Ok(c.into_pyobject(py)?.into_any()))?)?;
    let fl = &s.flags;
    d.set_item("font", group(py, &s.font, |py, f| font(py, f, fl))?)?;
    d.set_item("fill", group(py, &s.fill, fill)?)?;
    d.set_item("border", group(py, &s.border, border)?)?;
    d.set_item("alignment", group(py, &s.alignment, |py, a| alignment(py, a, fl))?)?;
    // ADR-0039 P
    d.set_item("protection", group(py, &s.protection, |py, p| {
        let d = PyDict::new(py);
        d.set_item("locked", p.locked)?;
        d.set_item("hidden", p.hidden)?;
        Ok(d.into_any())
    })?)?;
    Ok(d.into_any())
}

// ADR-0039 M3 RT: a rich-text run's font as written: what it declares, as `cell_styles`' font dict
// (a boolean the run does not declare is `None`; one it declares is `True`, as `DeclaredFont` cannot say `val="0"`).
pub(crate) fn declared_font_dict<'py>(py: Python<'py>, f: &DeclaredFont) -> PyResult<Bound<'py, PyAny>> {
    let on = |b: bool| b.then_some(true);
    let mut flags = DeclaredFlags::default();
    (flags.bold, flags.italic, flags.strike) = (on(f.font.bold), on(f.font.italic), on(f.font.strike));
    (flags.condense, flags.extend) = (on(f.font.condense), on(f.font.extend));
    (flags.outline, flags.shadow) = (on(f.fields & DECLARED_FONT_OUTLINE != 0), on(f.fields & DECLARED_FONT_SHADOW != 0));
    font(py, f, &flags)
}

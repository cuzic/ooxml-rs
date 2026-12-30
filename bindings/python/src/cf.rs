//! ADR-0039 M3 CF: conditional-format rules and differential formats between Python dicts and the Rust types.
//! No `dxfs` index crosses: a rule read carries its format as a dict.

use ooxml_xlsx::{
    CfBlockRead, CfOperator, CfRead, CfRuleRead, CfvoRead, Cfvo, DxfFont, DxfFormat, DxfRead, NumFormat, Rule, RuleKind,
};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

use crate::cell_styles::{border, color, fill, font, group};

fn item<'py, T>(d: &Bound<'py, PyDict>, key: &str) -> PyResult<Option<T>>
where
    T: for<'a> FromPyObject<'a, 'py>,
    for<'a> <T as FromPyObject<'a, 'py>>::Error: Into<PyErr>,
{
    match d.get_item(key)? {
        Some(v) if !v.is_none() => Ok(Some(v.extract::<T>().map_err(Into::into)?)),
        _ => Ok(None),
    }
}

fn need<'py, T>(d: &Bound<'py, PyDict>, key: &str) -> PyResult<T>
where
    T: for<'a> FromPyObject<'a, 'py>,
    for<'a> <T as FromPyObject<'a, 'py>>::Error: Into<PyErr>,
{
    item(d, key)?.ok_or_else(|| PyTypeError::new_err(format!("a conditional-format rule needs {key:?}")))
}

fn sub<'py>(d: &Bound<'py, PyDict>, key: &str) -> PyResult<Option<Bound<'py, PyDict>>> {
    Ok(match d.get_item(key)? {
        Some(v) if !v.is_none() => Some(v.cast_into::<PyDict>().map_err(PyErr::from)?),
        _ => None,
    })
}

/// `(type, val)` pairs of the `cfvo` key as thresholds.
fn cfvos(d: &Bound<'_, PyDict>) -> PyResult<Vec<Cfvo>> {
    let list: Vec<(String, Option<Bound<'_, PyAny>>)> = need(d, "cfvo")?;
    list.into_iter()
        .map(|(kind, val)| {
            let num = |v: &Option<Bound<'_, PyAny>>| -> PyResult<f64> {
                v.as_ref().ok_or_else(|| PyValueError::new_err(format!("a {kind} threshold needs a value")))?.extract()
            };
            Ok(match kind.as_str() {
                "min" => Cfvo::Min,
                "max" => Cfvo::Max,
                "num" => Cfvo::Num(num(&val)?),
                "percent" => Cfvo::Percent(num(&val)?),
                "percentile" => Cfvo::Percentile(num(&val)?),
                "formula" => Cfvo::Formula(val.as_ref().ok_or_else(|| PyValueError::new_err("a formula threshold needs a value"))?.extract()?),
                other => return Err(PyValueError::new_err(format!("unknown threshold type {other:?}"))),
            })
        })
        .collect()
}

fn operator(name: &str) -> PyResult<CfOperator> {
    Ok(match name {
        "between" => CfOperator::Between,
        "notBetween" => CfOperator::NotBetween,
        "equal" => CfOperator::Equal,
        "notEqual" => CfOperator::NotEqual,
        "greaterThan" => CfOperator::GreaterThan,
        "lessThan" => CfOperator::LessThan,
        "greaterThanOrEqual" => CfOperator::GreaterThanOrEqual,
        "lessThanOrEqual" => CfOperator::LessThanOrEqual,
        other => return Err(PyValueError::new_err(format!("unknown cellIs operator {other:?}"))),
    })
}

fn color_of(v: &Bound<'_, PyAny>) -> PyResult<ooxml_xlsx::Color> {
    crate::workbook::color_arg(v)
}

/// A rule from the layer's dict (its keys are `type`, `priority`, `stop_if_true`, the rule's own attributes, `formula`
/// and one of `color_scale`, `data_bar`, `icon_set`).
pub(crate) fn rule_arg(d: &Bound<'_, PyDict>) -> PyResult<Rule> {
    let kind: String = need(d, "type")?;
    let formulas: Vec<String> = item(d, "formula")?.unwrap_or_default();
    let one = || -> PyResult<String> {
        match formulas.as_slice() {
            [f] => Ok(f.clone()),
            _ => Err(PyValueError::new_err(format!("a {kind} rule needs exactly one formula"))),
        }
    };
    let mut rule = match kind.as_str() {
        "cellIs" => {
            let op = operator(&need::<String>(d, "operator")?)?;
            match formulas.as_slice() {
                [a] => Rule::new(RuleKind::CellIs(op, a.clone(), None)),
                [a, b] => Rule::new(RuleKind::CellIs(op, a.clone(), Some(b.clone()))),
                _ => return Err(PyValueError::new_err("a cellIs rule needs one or two formulas")),
            }
        }
        "expression" => Rule::new(RuleKind::Expression(one()?)),
        "colorScale" => {
            let cs = sub(d, "color_scale")?.ok_or_else(|| PyTypeError::new_err("a colorScale rule needs color_scale"))?;
            let colors: Vec<Bound<'_, PyAny>> = need(&cs, "colors")?;
            let thresholds = cfvos(&cs)?;
            if thresholds.len() != colors.len() {
                return Err(PyValueError::new_err("a colour scale needs one colour per threshold"));
            }
            Rule::color_scale(thresholds.into_iter().zip(colors.iter().map(color_of).collect::<PyResult<Vec<_>>>()?).collect())
        }
        "dataBar" => {
            let db = sub(d, "data_bar")?.ok_or_else(|| PyTypeError::new_err("a dataBar rule needs data_bar"))?;
            let [low, high]: [Cfvo; 2] = cfvos(&db)?.try_into().map_err(|_| PyValueError::new_err("a data bar needs two thresholds"))?;
            let c = db.get_item("color")?.filter(|c| !c.is_none()).ok_or_else(|| PyTypeError::new_err("a data bar needs a colour"))?;
            Rule::data_bar_declared(low, high, color_of(&c)?, item(&db, "min_length")?, item(&db, "max_length")?, item(&db, "show_value")?)
                .map_err(|e| PyValueError::new_err(e.to_string()))?
        }
        "iconSet" => {
            let is = sub(d, "icon_set")?.ok_or_else(|| PyTypeError::new_err("an iconSet rule needs icon_set"))?;
            Rule::icon_set(&need::<String>(&is, "name")?, cfvos(&is)?, item(&is, "reverse")?.unwrap_or(false), item(&is, "show_value")?.unwrap_or(true))
                .map_err(|e| PyValueError::new_err(e.to_string()))?
        }
        "top10" => Rule::new(RuleKind::Top10 {
            rank: need(d, "rank")?,
            percent: item(d, "percent")?.unwrap_or(false),
            bottom: item(d, "bottom")?.unwrap_or(false),
        }),
        "aboveAverage" => Rule::above_average(item(d, "above_average")?.unwrap_or(true), item(d, "equal_average")?, item(d, "std_dev")?)
            .map_err(|e| PyValueError::new_err(e.to_string()))?,
        "duplicateValues" => Rule::new(RuleKind::DuplicateValues),
        "uniqueValues" => Rule::new(RuleKind::UniqueValues),
        "timePeriod" => Rule::time_period(&need::<String>(d, "time_period")?, formulas.first().cloned()).map_err(|e| PyValueError::new_err(e.to_string()))?,
        "containsText" | "notContainsText" | "beginsWith" | "endsWith" | "containsBlanks" | "notContainsBlanks" | "containsErrors" | "notContainsErrors" => {
            let text: Option<String> = item(d, "text")?;
            let k = match kind.as_str() {
                "containsText" => RuleKind::ContainsText(text.clone().unwrap_or_default()),
                "notContainsText" => RuleKind::NotContainsText(text.clone().unwrap_or_default()),
                "beginsWith" => RuleKind::BeginsWith(text.clone().unwrap_or_default()),
                "endsWith" => RuleKind::EndsWith(text.clone().unwrap_or_default()),
                "containsBlanks" => RuleKind::ContainsBlanks(true),
                "notContainsBlanks" => RuleKind::ContainsBlanks(false),
                "containsErrors" => RuleKind::ContainsErrors(true),
                _ => RuleKind::ContainsErrors(false),
            };
            let has_text = matches!(k, RuleKind::ContainsText(_) | RuleKind::NotContainsText(_) | RuleKind::BeginsWith(_) | RuleKind::EndsWith(_));
            Rule::new(k)
                .text_formula(one()?, !has_text || text.is_none(), !has_text || item::<String>(d, "operator")?.is_none())
                .map_err(|e| PyValueError::new_err(e.to_string()))?
        }
        other => return Err(PyValueError::new_err(format!("unknown rule type {other:?}"))),
    };
    rule = rule.stop_if_true(item(d, "stop_if_true")?.unwrap_or(false));
    Ok(rule.with_priority(Some(need(d, "priority")?), 0))
}

/// A differential format from `{font, fill, border, num_format}` (each a group's fields or `None`).
pub(crate) fn dxf_arg(d: &Bound<'_, PyDict>) -> PyResult<DxfFormat> {
    let mut out = DxfFormat::new();
    if let Some(f) = sub(d, "font")? {
        let (font, name, size) = crate::workbook::font_parts(Some(&f), true)?;
        if font.condense || font.extend {
            return Err(PyValueError::new_err("a differential font cannot carry condense or extend"));
        }
        out.font = Some(DxfFont {
            bold: font.bold,
            italic: font.italic,
            strike: font.strike,
            underline: font.underline,
            color: font.color,
            size: size.map(crate::workbook::font_size).transpose()?,
            name,
            vert_align: font.vert_align,
            scheme: font.scheme,
            family: font.family,
            charset: font.charset,
        });
    }
    if let Some(f) = sub(d, "fill")? {
        out.fill = Some(crate::workbook::fill_arg(Some(&f))?);
    }
    if let Some(b) = sub(d, "border")? {
        out.border = Some(crate::workbook::border_arg(Some(&b))?);
    }
    out.num_format = item::<String>(d, "num_format")?.map(NumFormat::Code);
    Ok(out)
}

fn cfvo_list<'py>(py: Python<'py>, v: &[CfvoRead]) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(py);
    for c in v {
        out.append((&c.kind, &c.val, c.gte))?;
    }
    Ok(out)
}

fn dxf_dict<'py>(py: Python<'py>, x: &DxfRead) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    if let Some(g) = &x.num_fmt {
        d.set_item("number_format", group(py, g, |_, c| Ok(c.into_pyobject(py)?.into_any()))?)?;
    }
    if let Some(g) = &x.font {
        d.set_item("font", group(py, g, |py, f| font(py, f, &x.flags))?)?;
    }
    if let Some(g) = &x.fill {
        d.set_item("fill", group(py, g, fill)?)?;
    }
    if let Some(g) = &x.border {
        d.set_item("border", group(py, g, border)?)?;
    }
    d.set_item("other", x.other)?;
    Ok(d)
}

fn rule_dict<'py>(py: Python<'py>, r: &CfRuleRead) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("type", &r.kind)?;
    d.set_item("priority", r.priority)?;
    d.set_item("dxf_missing", r.dxf_missing)?;
    d.set_item("operator", &r.operator)?;
    d.set_item("text", &r.text)?;
    d.set_item("time_period", &r.time_period)?;
    d.set_item("formula", &r.formulas)?;
    d.set_item("stop_if_true", r.stop_if_true)?;
    d.set_item("above_average", r.above_average)?;
    d.set_item("percent", r.percent)?;
    d.set_item("bottom", r.bottom)?;
    d.set_item("rank", r.rank)?;
    d.set_item("std_dev", r.std_dev)?;
    d.set_item("equal_average", r.equal_average)?;
    d.set_item("dxf", r.dxf.as_ref().map(|x| dxf_dict(py, x)).transpose()?)?;
    d.set_item("color_scale", match &r.color_scale {
        Some(c) => {
            let cs = PyDict::new(py);
            cs.set_item("cfvo", cfvo_list(py, &c.cfvo)?)?;
            let colors = PyList::empty(py);
            for c in &c.colors {
                colors.append(color(py, c)?)?;
            }
            cs.set_item("colors", colors)?;
            Some(cs)
        }
        None => None,
    })?;
    d.set_item("data_bar", match &r.data_bar {
        Some(b) => {
            let db = PyDict::new(py);
            db.set_item("cfvo", cfvo_list(py, &b.cfvo)?)?;
            db.set_item("color", color(py, &b.color)?)?;
            db.set_item("show_value", b.show_value)?;
            db.set_item("min_length", b.min_length)?;
            db.set_item("max_length", b.max_length)?;
            Some(db)
        }
        None => None,
    })?;
    d.set_item("icon_set", match &r.icon_set {
        Some(i) => {
            let is = PyDict::new(py);
            is.set_item("name", &i.name)?;
            is.set_item("cfvo", cfvo_list(py, &i.cfvo)?)?;
            is.set_item("show_value", i.show_value)?;
            is.set_item("percent", i.percent)?;
            is.set_item("reverse", i.reverse)?;
            Some(is)
        }
        None => None,
    })?;
    Ok(d)
}

pub(crate) fn read_dict<'py>(py: Python<'py>, r: &CfRead) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    let blocks = PyList::empty(py);
    for CfBlockRead { sqref, pivot, rules, .. } in &r.blocks {
        let b = PyDict::new(py);
        b.set_item("sqref", sqref)?;
        b.set_item("pivot", pivot)?;
        let rs = PyList::empty(py);
        for rule in rules {
            rs.append(rule_dict(py, rule)?)?;
        }
        b.set_item("rules", rs)?;
        blocks.append(b)?;
    }
    out.set_item("blocks", blocks)?;
    out.set_item("used_priorities", &r.used_priorities)?;
    out.set_item("standalone_x14", r.standalone_x14)?;
    Ok(out)
}

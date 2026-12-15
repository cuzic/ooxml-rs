//! Span-local refresh of existing chart caches (ADR-0017 §7.2).

use std::ops::Range;

use ooxml_core::{QName, RawNode, RegistryPlan, name::MC_ALTERNATE_CONTENT};

use super::source::{num_point, parse_cache_ref, read_range, str_point};
use super::template::{CHART_NS, CHART_TYPE, cache_points};
use crate::error::{Error, Result};
use crate::images::part_error;
use crate::workbook::Workbook;

const C15: &str = "http://schemas.microsoft.com/office/drawing/2012/chart";
const LABEL_RANGE: QName = QName::new(C15, "datalabelsRange");

fn chart(local: &'static str) -> QName {
    QName::new(CHART_NS, local)
}

impl Workbook {
    /// Refreshes existing series caches from current worksheet values.
    ///
    /// Returns the number of classic chart parts whose bytes changed.
    /// Only caches for series roles `val`, `cat`, `xVal`, `yVal`, and `tx` are
    /// updated. Bubble sizes, error bars, cell-linked chart titles, and data
    /// labels keep their existing caches.
    ///
    /// If any chart refuses refresh, no chart is changed. A whole-column or
    /// whole-row reference in a single classic chart blocks refresh for the
    /// entire workbook, even if the chart was created with `insert_chart`.
    /// A range too large to cache also returns [`Error::ChartNotRefreshable`].
    pub fn refresh_chart_caches(&mut self) -> Result<usize> {
        self.check_editable()?;
        let mut parts: Vec<_> = self
            .pkg
            .part_names()
            .filter(|part| {
                self.pkg.content_type(part).is_some_and(|ct| {
                    ct.split(';')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .eq_ignore_ascii_case(CHART_TYPE)
                })
            })
            .map(str::to_owned)
            .collect();
        parts.sort_unstable();

        let mut changed = Vec::new();
        for part in parts {
            let doc = self
                .pkg
                .parse_part(&part)
                .map_err(|error| part_error(&part, error))?;
            if !doc.root().is(chart("chartSpace")) {
                return Err(part_error(&part, "expected chartSpace"));
            }
            let mut refresh = Refresh {
                wb: self,
                part: &part,
                source: doc.source(),
                edits: Vec::new(),
            };
            refresh.scan(doc.root(), &mut Vec::new())?;
            if let Some(bytes) = refresh.finish()? {
                changed.push((part, bytes));
            }
        }
        let count = changed.len();
        if count != 0 {
            let mut plan = RegistryPlan::new(&self.pkg);
            for (part, bytes) in changed {
                plan.stage_part(&self.pkg, &part, bytes)?;
            }
            self.apply_registry_edit(plan, |_| Ok(()))?;
        }
        Ok(count)
    }
}

struct Refresh<'a> {
    wb: &'a mut Workbook,
    part: &'a str,
    source: &'a str,
    edits: Vec<(Range<usize>, String)>,
}

impl Refresh<'_> {
    fn refuse(&self, reason: impl Into<String>) -> Error {
        Error::ChartNotRefreshable {
            part: self.part.to_owned(),
            reason: reason.into(),
        }
    }

    fn scan<'node>(
        &mut self,
        node: &'node RawNode,
        ancestors: &mut Vec<&'node RawNode>,
    ) -> Result<()> {
        let reason = match (node.name().ns(), node.name().local()) {
            (CHART_NS, "externalData") => Some("externalData"),
            (CHART_NS, "pivotSource") => Some("pivotSource"),
            (CHART_NS, "multiLvlStrRef") => Some("multiLvlStrRef"),
            (C15, local) if local.starts_with("filtered") && local.ends_with("Series") => {
                Some("filtered series")
            }
            (C15, "dlblRangeCache") if ancestors.iter().any(|node| node.is(LABEL_RANGE)) => {
                Some("data label range cache")
            }
            (CHART_NS, "numCache" | "strCache" | "multiLvlStrCache") => {
                if ancestors.iter().any(|node| node.is(MC_ALTERNATE_CONTENT)) {
                    Some("cache in AlternateContent")
                } else if ancestors.iter().any(|node| node.is(LABEL_RANGE)) {
                    Some("data label range cache")
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(reason) = reason {
            return Err(self.refuse(reason));
        }
        ancestors.push(node);
        for child in node.elements() {
            self.scan(child, ancestors)?;
        }
        ancestors.pop();

        if node.is(chart("f")) {
            self.refresh_formula(node, ancestors)?;
        } else if (node.is(chart("numRef")) || node.is(chart("strRef")))
            && node
                .elements()
                .any(|n| n.is(chart("numCache")) || n.is(chart("strCache")))
            && !node.elements().any(|n| n.is(chart("f")))
        {
            return Err(part_error(self.part, "missing chart cache formula"));
        }
        Ok(())
    }

    fn refresh_formula(&mut self, formula: &RawNode, ancestors: &[&RawNode]) -> Result<()> {
        if formula.elements().next().is_some() {
            return Err(part_error(self.part, "unexpected markup in chart formula"));
        }
        let parsed = parse_cache_ref(self.wb, &formula.text()).map_err(|error| match error {
            Error::InvalidFormula { reason, .. } => self.refuse(reason),
            Error::NoSuchSheet(_) => self.refuse("missing worksheet"),
            Error::NotAWorksheet(_) => self.refuse("reference to a non-worksheet sheet"),
            other => other,
        })?;

        let [.., series, role, reference] = ancestors else {
            return Ok(());
        };
        if !series.is(chart("ser"))
            || role.name().ns() != CHART_NS
            || !matches!(role.name().local(), "val" | "cat" | "xVal" | "yVal" | "tx")
        {
            return Ok(());
        }
        let (numeric, cache_name) = match (reference.name().ns(), reference.name().local()) {
            (CHART_NS, "numRef") => (true, chart("numCache")),
            (CHART_NS, "strRef") => (false, chart("strCache")),
            _ => return Ok(()),
        };
        let mut caches = reference.elements().filter(|child| child.is(cache_name));
        let Some(cache) = caches.next() else {
            return Ok(());
        };
        if caches.next().is_some() || reference.elements().filter(|n| n.is(chart("f"))).count() != 1
        {
            return Err(part_error(self.part, "duplicate chart cache or formula"));
        }
        let date1904 = numeric && self.wb.date1904()?;
        let data =
            read_range(self.wb, parsed.sheet, parsed.range).map_err(|error| match error {
                Error::InvalidChart { reason } => self.refuse(reason),
                other => other,
            })?;
        let points: Vec<_> = data
            .iter()
            .map(|datum| {
                if numeric {
                    num_point(datum, date1904)
                } else {
                    str_point(datum)
                }
            })
            .collect();
        self.replace_points(cache, &points);
        Ok(())
    }

    fn replace_points(&mut self, cache: &RawNode, points: &[Option<String>]) {
        let prefix = cache
            .name()
            .prefix()
            .map_or_else(String::new, |p| format!("{p}:"));
        let mut replacement = String::new();
        cache_points(&mut replacement, &prefix, points);

        let span = cache.span().expect("parsed cache");
        let Some((close, _)) = span.close else {
            let replacement = format!(">{replacement}</{}>", cache.name().display());
            self.edits
                .push((span.open_end - 2..span.open_end, replacement));
            return;
        };
        let spans: Vec<_> = cache
            .elements()
            .filter(|node| node.is(chart("ptCount")) || node.is(chart("pt")))
            .map(|node| {
                let span = node.span().expect("parsed cache child");
                span.start..span.end()
            })
            .collect();
        let [first, rest @ ..] = spans.as_slice() else {
            let at = cache
                .elements()
                .find(|node| node.is(chart("extLst")))
                .map_or(close, |node| {
                    node.span().expect("parsed extension list").start
                });
            self.edits.push((at..at, replacement));
            return;
        };
        let remainder = spans
            .iter()
            .try_fold(replacement.as_str(), |remaining, span| {
                remaining.strip_prefix(&self.source[span.clone()])
            });
        if remainder != Some("") {
            self.edits.push((first.clone(), replacement));
            self.edits
                .extend(rest.iter().cloned().map(|span| (span, String::new())));
        }
    }

    fn finish(mut self) -> Result<Option<Vec<u8>>> {
        if self.edits.is_empty() {
            return Ok(None);
        }
        self.edits.sort_by_key(|(span, _)| span.start);
        let mut output = String::with_capacity(self.source.len());
        let mut cursor = 0;
        for (span, replacement) in self.edits {
            if span.start < cursor {
                return Err(part_error(self.part, "overlapping chart caches"));
            }
            output.push_str(&self.source[cursor..span.start]);
            output.push_str(&replacement);
            cursor = span.end;
        }
        output.push_str(&self.source[cursor..]);
        Ok(Some(output.into_bytes()))
    }
}

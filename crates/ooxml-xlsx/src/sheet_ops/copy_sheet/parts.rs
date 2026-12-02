//! The closed relationship graph of a worksheet copy (ADR-0018 §4.1).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ooxml_core::opc::TargetMode;
use ooxml_core::{Package, QName, RawNode, XmlDocument};

use crate::error::{Error, Result};
use crate::locations::CHART_NS;

use super::super::R_NS;

const MS_CHART_RELS: &str = "http://schemas.microsoft.com/office/2011/relationships/";
const THREADED_COMMENT: &str =
    "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const SHEET_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Worksheet,
    Drawing,
    Chart,
    ChartDrawing,
    Vml,
    Comments,
    Thread,
    Table,
    PrinterSettings,
    CustomProperty,
    ChartStyle,
    ChartColorStyle,
    ThemeOverride,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CopyTarget {
    Clone(Kind),
    Shared,
    External,
}

fn copy_target(from: Kind, rel_type: &str, target_mode: TargetMode) -> Option<CopyTarget> {
    use CopyTarget::{Clone, External, Shared};

    if rel_type == THREADED_COMMENT
        && from == Kind::Worksheet
        && target_mode == TargetMode::Internal
    {
        return Some(Clone(Kind::Thread));
    }
    let standard = rel_type
        .strip_prefix(R_NS)
        .and_then(|suffix| suffix.strip_prefix('/'));
    if target_mode == TargetMode::External {
        return match (from, standard) {
            (Kind::Worksheet | Kind::Drawing, Some("hyperlink")) => Some(External),
            _ => None,
        };
    }
    if from == Kind::Chart {
        match rel_type.strip_prefix(MS_CHART_RELS) {
            Some("chartStyle") => return Some(Clone(Kind::ChartStyle)),
            Some("chartColorStyle") => return Some(Clone(Kind::ChartColorStyle)),
            _ => {}
        }
    }
    match (from, standard?) {
        (Kind::Worksheet | Kind::Drawing | Kind::ChartDrawing | Kind::Vml, "image") => Some(Shared),
        (Kind::Worksheet, "drawing") => Some(Clone(Kind::Drawing)),
        (Kind::Worksheet, "vmlDrawing") => Some(Clone(Kind::Vml)),
        (Kind::Worksheet, "comments") => Some(Clone(Kind::Comments)),
        (Kind::Worksheet, "table") => Some(Clone(Kind::Table)),
        (Kind::Worksheet, "printerSettings") => Some(Clone(Kind::PrinterSettings)),
        (Kind::Worksheet, "customProperty") => Some(Clone(Kind::CustomProperty)),
        (Kind::Drawing, "chart") => Some(Clone(Kind::Chart)),
        (Kind::Chart, "chartUserShapes") => Some(Clone(Kind::ChartDrawing)),
        (Kind::Chart, "themeOverride") => Some(Clone(Kind::ThemeOverride)),
        _ => None,
    }
}

fn blocked(part: &str, reason: &str) -> Error {
    Error::PartNotEditable {
        part: part.to_owned(),
        reason: reason.to_owned(),
    }
}

fn has_element(node: &RawNode, q: QName) -> bool {
    node.is(q) || node.elements().any(|child| has_element(child, q))
}

fn validate_content(pkg: &Package, part: &str, kind: Kind) -> Result<()> {
    let read = || -> Result<XmlDocument> {
        Ok(XmlDocument::parse_with(
            &pkg.read_part(part)?,
            &pkg.parse_options(),
        )?)
    };
    match kind {
        Kind::Worksheet => {
            let doc = read()?;
            let root = doc.root();
            for child in root.elements() {
                for q in [
                    QName::new(MC_NS, "AlternateContent"),
                    QName::new(SHEET_NS, "scenarios"),
                    QName::new(SHEET_NS, "dataConsolidate"),
                    QName::new(SHEET_NS, "webPublishItems"),
                ] {
                    if child.is(q) {
                        return Err(Error::StructureBlocked {
                            part: part.to_owned(),
                            place: q.local.to_owned(),
                        });
                    }
                }
            }
        }
        Kind::Chart => {
            if has_element(read()?.root(), QName::new(CHART_NS, "externalData")) {
                return Err(blocked(part, "chart refers to an embedded workbook"));
            }
        }
        Kind::Vml => {
            read()?;
        }
        _ => {}
    }
    Ok(())
}

/// Finds the parts to clone, once per canonical OPC name. Shared media and
/// external hyperlinks are validated but do not become nodes in this graph.
pub(super) fn collect(pkg: &Package, source: &str) -> Result<BTreeMap<String, Kind>> {
    let source = pkg
        .part_name(source)
        .ok_or_else(|| blocked(source, "worksheet part is missing"))?
        .to_owned();
    let mut copied = BTreeMap::from([(source.clone(), Kind::Worksheet)]);
    let mut pending = vec![(source, Kind::Worksheet)];
    let mut unsupported = BTreeSet::new();
    let mut shared = HashSet::new();
    while let Some((part, kind)) = pending.pop() {
        validate_content(pkg, &part, kind)?;
        let rels = pkg.relationships(&part)?;
        let mut ids = HashSet::new();
        for rel in rels.iter() {
            if rel.id.trim().is_empty() || !ids.insert(rel.id.trim()) {
                return Err(blocked(&part, "empty or duplicate relationship id"));
            }
            let Some(edge) = copy_target(kind, &rel.rel_type, rel.target_mode) else {
                unsupported.insert(rel.rel_type.clone());
                continue;
            };
            if edge == CopyTarget::External {
                continue;
            }
            let Some(target) = rels.resolve(rel).and_then(|p| pkg.part_name(&p)) else {
                return Err(blocked(
                    &part,
                    &format!("relationship {} has no target part", rel.id),
                ));
            };
            if edge == CopyTarget::Shared {
                shared.insert(target.to_owned());
            }
            if let CopyTarget::Clone(next) = edge {
                match copied.entry(target.to_owned()) {
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(next);
                        pending.push((target.to_owned(), next));
                    }
                    std::collections::btree_map::Entry::Occupied(entry) if *entry.get() == next => {
                    }
                    _ => {
                        return Err(blocked(
                            &part,
                            &format!("relationship {} gives a part conflicting roles", rel.id),
                        ));
                    }
                }
            }
        }
    }
    if let Some(part) = copied.keys().find(|p| shared.contains(*p)) {
        return Err(blocked(part, "part is both shared and cloned"));
    }
    if unsupported.is_empty() {
        Ok(copied)
    } else {
        Err(Error::SheetHasUnsupportedParts {
            rel_types: unsupported.into_iter().collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workbook;
    use ooxml_core::{PartNameRequest, RegistryPlan, Target};

    const WORKSHEET: &str = "xl/worksheets/sheet1.xml";
    const DRAWING: &str = "xl/drawings/drawing1.xml";
    const CHART: &str = "xl/charts/chart1.xml";
    const IMAGE: &str = "xl/media/image1.png";

    fn graph(extra: Option<&str>) -> Workbook {
        let mut workbook = Workbook::new().unwrap();
        let mut plan = RegistryPlan::new(&workbook.pkg);
        for (path, ty, contents) in [
            (DRAWING, "application/xml", b"<drawing/>".as_slice()),
            (CHART, "application/xml", b"<chart/>".as_slice()),
            (IMAGE, "image/png", b"image".as_slice()),
        ] {
            plan.add_part(
                &workbook.pkg,
                PartNameRequest::Exact(path.into()),
                ty,
                contents.to_vec(),
            )
            .unwrap();
        }
        for (source, kind, destination) in [
            (WORKSHEET, "drawing", DRAWING),
            (WORKSHEET, "image", IMAGE),
            (DRAWING, "image", IMAGE),
            (DRAWING, "chart", CHART),
        ] {
            plan.add_relationship(
                &workbook.pkg,
                Some(source),
                &format!("{R_NS}/{kind}"),
                Target::Part(destination.into()),
            )
            .unwrap();
        }
        plan.add_relationship(
            &workbook.pkg,
            Some(DRAWING),
            &format!("{R_NS}/hyperlink"),
            Target::External("https://example.org/".into()),
        )
        .unwrap();
        if let Some(kind) = extra {
            plan.add_relationship(&workbook.pkg, Some(CHART), kind, Target::Part(IMAGE.into()))
                .unwrap();
        }
        workbook.pkg.apply(plan).unwrap();
        workbook
    }

    #[test]
    fn clones_drawing_and_chart_but_shares_images() {
        let workbook = graph(None);
        assert_eq!(
            collect(&workbook.pkg, WORKSHEET).unwrap(),
            BTreeMap::from([
                (WORKSHEET.into(), Kind::Worksheet),
                (DRAWING.into(), Kind::Drawing),
                (CHART.into(), Kind::Chart),
            ])
        );
    }

    #[test]
    fn refuses_unknown_recursive_relationship_without_changes() {
        let rel = "http://example.org/relationships/image";
        let workbook = graph(Some(rel));
        let before = workbook.pkg.to_bytes().unwrap();
        let error = collect(&workbook.pkg, WORKSHEET).unwrap_err();
        std::assert_matches!(&error, Error::SheetHasUnsupportedParts { rel_types } if rel_types == &[rel]);
        assert_eq!(workbook.pkg.to_bytes().unwrap(), before);
    }
}

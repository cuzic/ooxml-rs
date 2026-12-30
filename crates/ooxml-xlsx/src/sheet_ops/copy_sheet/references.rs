//! Retarget only formula-bearing fields listed in ADR-0018 §4.4.

use ooxml_core::{ElementSpec, QName, RawNode, XmlDocument};
use ooxml_schema::sml;

use crate::error::{Error, Result};
use crate::formula::precedents::fold;
use crate::formula::structured::{self, Rename};
use crate::locations::{self, PartKind, Syntax};

use super::super::{PrefixEdit, RewrittenLocation, names, table_rename::value_span};
use super::parts::Kind;

#[derive(Clone)]
pub(super) struct TableCopy {
    pub aliases: Vec<String>,
    pub name: String,
    pub id: u32,
}

pub(super) struct References<'a> {
    pub source_name: &'a str,
    pub new_name: &'a str,
    pub tables: &'a [TableCopy],
}

impl References<'_> {
    pub(super) fn rewrite(
        &self,
        part: &str,
        formula: &str,
        label: &str,
        prefixes: bool,
    ) -> Result<Option<String>> {
        let mut result = None;
        let refusal = || Error::UnrewritableReference {
            part: part.to_owned(),
            location: label.to_owned(),
        };
        if prefixes {
            let old = fold(self.source_name);
            let edit = PrefixEdit::Copy {
                old: old.clone(),
                new: self.new_name,
            };
            result = names::rewrite_formula(formula, &edit, &|text| fold(text).contains(&old))
                .map_err(|_| refusal())?;
        }
        for table in self.tables {
            let input = result.as_deref().unwrap_or(formula);
            if !table.aliases.iter().any(|name| fold(input).contains(name)) {
                continue;
            }
            let change = structured::rewrite_formula(
                input,
                Rename::Table {
                    names: &table.aliases,
                    new: &table.name,
                },
            )
            .map_err(|_| refusal())?;
            if change.is_some() {
                result = change;
            }
        }
        Ok(result.filter(|s| s != formula))
    }

    pub(super) fn apply(
        &self,
        doc: &XmlDocument,
        part: &str,
        kind: Kind,
        patches: &mut Patches,
        rewritten: &mut Vec<RewrittenLocation>,
    ) -> Result<()> {
        let part_kind = match kind {
            Kind::Worksheet => PartKind::Worksheet,
            Kind::Chart => PartKind::Chart,
            Kind::Table => PartKind::Table,
            Kind::Drawing => PartKind::Drawing,
            Kind::ChartDrawing => PartKind::ChartShapes,
            _ => return Ok(()),
        };
        // ADR-0031 §8 item 1: the whole walk (the old one) in tests, compared with the fast one
        #[cfg(any(test, feature = "test-support"))]
        if VERIFY_FAST_WALK.get() && !FULL_WALK.get() {
            let (mut p, mut r) = (Patches::default(), Vec::new());
            FULL_WALK.set(true);
            let full = self.apply(doc, part, kind, &mut p, &mut r);
            FULL_WALK.set(false);
            let (mut fp, mut fr) = (Patches::default(), Vec::new());
            let fast = FormulaScan { doc, part, kind: part_kind, refs: self, patches: &mut fp, rewritten: &mut fr }
                .visit(doc.root(), &mut Vec::new(), None);
            assert_eq!(full.is_ok(), fast.is_ok(), "{part}: the fast walk refuses as the whole one does");
            assert_eq!(p.0, fp.0, "{part}: the fast walk patches as the whole one does");
            assert_eq!(
                r.iter().map(|l| (&l.location, &l.before, &l.after)).collect::<Vec<_>>(),
                fr.iter().map(|l| (&l.location, &l.before, &l.after)).collect::<Vec<_>>(),
                "{part}: the fast walk rewrites as the whole one does"
            );
        }
        FormulaScan {
            doc,
            part,
            kind: part_kind,
            refs: self,
            patches,
            rewritten,
        }
        .visit(doc.root(), &mut Vec::new(), None)
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// ADR-0031 §8 item 1: every copy's walk is compared with the whole walk (the measurements
    /// turn it off).
    pub(crate) static VERIFY_FAST_WALK: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// The whole walk: every node of `sheetData` visited (the old walk, and the verification;
    /// `OOXML_C2_OFF=1` in the measurements).
    pub(crate) static FULL_WALK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct FormulaScan<'a, 'b> {
    doc: &'a XmlDocument,
    part: &'a str,
    kind: PartKind,
    refs: &'a References<'b>,
    patches: &'a mut Patches,
    rewritten: &'a mut Vec<RewrittenLocation>,
}

impl<'a> FormulaScan<'a, '_> {
    fn visit(
        &mut self,
        node: &'a RawNode,
        path: &mut Vec<(&'a str, &'a str)>,
        extension: Option<&'a str>,
    ) -> Result<()> {
        path.push((node.name().ns(), node.name().local()));
        // ADR-0031 §8 item 1: in a worksheet's `sheetData` the only formula location is a cell's
        // `f` text (row 4, which takes no sheet prefix), rewritten only for a copied table
        // (`sheet_data_holds_only_cell_formulas`): without one the subtree is skipped, with one
        // only the `f` children of the cells are visited
        #[cfg(any(test, feature = "test-support"))]
        let full = FULL_WALK.get();
        #[cfg(not(any(test, feature = "test-support")))]
        let full = false;
        if !full && self.kind == PartKind::Worksheet && path.len() == 2 && node.is(sml::SheetData::QNAME) {
            #[cfg(any(test, feature = "test-support"))]
            let skip_tables = crate::mutant_hooks::on(crate::mutant_hooks::Hook::CopyWalkSkipsTables);
            #[cfg(not(any(test, feature = "test-support")))]
            let skip_tables = false;
            if !self.refs.tables.is_empty() && !skip_tables {
                for row in node.elements() {
                    path.push((row.name().ns(), row.name().local()));
                    for cell in row.elements() {
                        path.push((cell.name().ns(), cell.name().local()));
                        for f in cell.elements().filter(|f| f.is(sml::CellFormula::QNAME)) {
                            self.visit(f, path, extension)?;
                        }
                        path.pop();
                    }
                    path.pop();
                }
            }
            path.pop();
            return Ok(());
        }
        let extension = if node.is(QName::new(crate::SML_NS, "ext")) {
            node.attr(QName::new("", "uri"))
        } else {
            extension
        };
        self.value(node, path, extension, None)?;
        if node.attr(QName::new("", "type")) == Some("formula") {
            self.value(node, path, extension, Some("val"))?;
        }
        if node.attr(QName::new("", "textlink")).is_some() {
            self.value(node, path, extension, Some("textlink"))?;
        }
        for child in node.elements() {
            self.visit(child, path, extension)?;
        }
        path.pop();
        Ok(())
    }

    fn value(
        &mut self,
        node: &RawNode,
        path: &[(&str, &str)],
        extension: Option<&str>,
        attribute: Option<&'static str>,
    ) -> Result<()> {
        let Some(row) = locations::find(self.kind, path, attribute, extension)
            .filter(|row| row.syntax == Syntax::Formula)
        else {
            return Ok(());
        };
        let before = match attribute {
            None => node.text(),
            Some(attr) => node.attr(QName::new("", attr)).unwrap_or_default().into(),
        };
        if before.is_empty() {
            return Ok(());
        }
        let mut location = path
            .iter()
            .map(|(_, local)| *local)
            .collect::<Vec<_>>()
            .join("/");
        if let Some(attr) = attribute {
            location.push('@');
            location.push_str(attr);
        }
        let prefixes = matches!(row.id, 21 | 46 | 47);
        if let Some(after) = self.refs.rewrite(self.part, &before, &location, prefixes)? {
            self.patches
                .value(self.doc, node, attribute, &after, self.part)?;
            self.rewritten.push(RewrittenLocation {
                part: self.part.to_owned(),
                location,
                before: before.into_owned(),
                after,
            });
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Patches(pub Vec<(std::ops::Range<usize>, String)>);

impl Patches {
    pub(super) fn value(
        &mut self,
        doc: &XmlDocument,
        node: &RawNode,
        attr: Option<&str>,
        value: &str,
        part: &str,
    ) -> Result<()> {
        let range =
            value_span(doc.source(), node, attr).ok_or_else(|| Error::UnrewritableReference {
                part: part.to_owned(),
                location: format!("{} {}", node.name().local(), attr.unwrap_or("text")),
            })?;
        let encoded = if attr.is_some() {
            quick_xml::escape::escape(value)
                .replace('\r', "&#13;")
                .replace('\n', "&#10;")
                .replace('\t', "&#9;")
        } else {
            quick_xml::escape::partial_escape(value).replace('\r', "&#13;")
        };
        self.0.push((range, encoded));
        Ok(())
    }

    pub(super) fn apply(mut self, source: &str) -> String {
        self.0.sort_by_key(|(range, _)| range.start);
        let mut result = source.to_owned();
        for (range, text) in self.0.into_iter().rev() {
            result.replace_range(range, &text);
        }
        result
    }
}

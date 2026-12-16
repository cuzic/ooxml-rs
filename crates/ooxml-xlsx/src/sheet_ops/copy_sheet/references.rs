//! Retarget only formula-bearing fields listed in ADR-0018 §4.4.

use ooxml_core::{QName, RawNode, XmlDocument};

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
        path: &mut Vec<(String, String)>,
        extension: Option<&'a str>,
    ) -> Result<()> {
        path.push((node.name().ns().to_owned(), node.name().local().to_owned()));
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
        path: &[(String, String)],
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
            .map(|(_, local)| local.as_str())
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

//! Refusals from the copy column of the ADR-0018 reference registry.

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{QName, RawNode, XmlDocument};

use crate::formula::lexer::{Prefix, TokKind, lex};
use crate::formula::precedents::fold;
use crate::images::{part_error, walk};
use crate::locations::{self, CHART_NS, PartKind};
use crate::{Error, Result, Workbook};

use super::super::{CT_ACTIVEX, names::mentions_prefix, scan::guid_shaped};
use super::parts::Kind;

const X15: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
const VOLATILE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/volatileDependencies";

const fn tag(local: &'static str) -> QName {
    QName::new(crate::SML_NS, local)
}

const fn attr(local: &'static str) -> QName {
    QName::new("", local)
}

fn blocked(part: &str, place: &str) -> Error {
    Error::StructureBlocked {
        part: part.to_owned(),
        place: place.to_owned(),
    }
}

pub(super) fn workbook(wb: &mut Workbook, index: usize, source: &str) -> Result<()> {
    if wb.pkg.part_names().any(|part| {
        wb.pkg
            .content_type(part)
            .is_some_and(|ct| ct.starts_with(CT_ACTIVEX))
    }) {
        return Err(Error::BinaryReferencesPossible);
    }
    let doc = wb.pkg.xml_part(&wb.workbook_part)?;
    for node in doc
        .root()
        .elements()
        .filter(|n| n.is(tag("webPublishObjects")))
        .flat_map(RawNode::elements)
    {
        if node.is(tag("webPublishObject"))
            && node.attr(attr("sourceObject")).is_some_and(|text| {
                fold(text.trim()) == fold(source) || mentions_prefix(text, source)
            })
        {
            return Err(blocked(&wb.workbook_part, "webPublishObject/@sourceObject"));
        }
    }
    let relationships = wb.pkg.relationships(&wb.workbook_part)?;
    for rel in relationships.by_type(VOLATILE) {
        let part = relationships
            .resolve(rel)
            .filter(|part| wb.pkg.contains(part))
            .ok_or_else(|| part_error(&wb.workbook_part, "unresolved volatile dependencies"))?;
        let bytes = wb.pkg.read_part(&part)?;
        let doc = XmlDocument::parse_with(&bytes, &wb.pkg.parse_options())
            .map_err(|err| part_error(&part, err))?;
        for entry in walk(doc.root()).filter(|node| node.is(tag("tr"))) {
            let id = entry
                .attr(attr("s"))
                .and_then(|s| s.trim().parse::<u32>().ok());
            if id.is_none() || id == wb.sheets[index].sheet_id {
                return Err(blocked(&part, "volatile dependency on copied sheet"));
            }
        }
    }
    Ok(())
}

pub(super) fn markup(doc: &XmlDocument, part: &str, kind: Kind, source: &str) -> Result<()> {
    if kind == Kind::Worksheet {
        for node in doc.root().elements() {
            if [
                "scenarios",
                "dataConsolidate",
                "webPublishItems",
                "controls",
                "oleObjects",
            ]
            .into_iter()
            .any(|name| node.is(tag(name)))
            {
                return Err(blocked(part, node.name().local()));
            }
        }
        if !doc.source().contains("AlternateContent")
            && !doc.source().contains("ext")
            && !doc.source().contains("webExtensions")
        {
            return Ok(());
        }
    }
    if kind == Kind::Chart && walk(doc.root()).any(|n| n.is(QName::new(CHART_NS, "externalData"))) {
        return Err(part_error(part, "chart refers to an embedded workbook"));
    }
    GuardScan {
        part,
        kind: kind.locations(),
        source,
        has_alternate_content: doc.source().contains("AlternateContent"),
    }
    .visit(doc.root(), &mut Vec::new(), None, false)
}

struct GuardScan<'a> {
    part: &'a str,
    kind: PartKind,
    source: &'a str,
    has_alternate_content: bool,
}

impl GuardScan<'_> {
    fn visit<'a>(
        &self,
        node: &'a RawNode,
        path: &mut Vec<(String, String)>,
        extension: Option<&'a str>,
        inside_registry: bool,
    ) -> Result<()> {
        let is_extension = node.name().local() == "ext"
            && (node.name().ns() == crate::SML_NS || node.attr(attr("uri")).is_some());
        let uri = if is_extension {
            Some(node.attr(attr("uri")).unwrap_or_default())
        } else {
            extension
        };
        path.push((node.name().ns().to_owned(), node.name().local().to_owned()));
        if locations::copy_blocker(self.kind, path, uri, node)
            || node.is(QName::new(X15, "webExtensions"))
        {
            return Err(blocked(self.part, node.name().local()));
        }
        if node.is(MC_ALTERNATE_CONTENT) && inside_registry {
            return Err(blocked(
                self.part,
                "AlternateContent inside a reference-bearing element",
            ));
        }
        let inside_registry = inside_registry
            || (self.has_alternate_content
                && locations::registered_element(self.kind, path, uri, node));
        if let Some(uri) = uri {
            self.extension(path, None, &node.text(), uri)?;
            for attr in node.attrs() {
                if attr.name().ns() != "http://www.w3.org/2000/xmlns/" {
                    self.extension(path, Some(attr.name().local()), attr.value(), uri)?;
                }
            }
        }
        for child in node.elements() {
            self.visit(child, path, uri, inside_registry)?;
        }
        path.pop();
        Ok(())
    }

    fn extension(
        &self,
        path: &[(String, String)],
        attr: Option<&str>,
        value: &str,
        uri: &str,
    ) -> Result<()> {
        // Relationship IDs and formula-looking GUIDs are not cell positions.
        if value.trim().is_empty() || guid_shaped(value) {
            return Ok(());
        }
        let field = attr.or_else(|| path.last().map(|(_, local)| local.as_str()));
        let position = field.is_some_and(|name| matches!(name, "f" | "sqref" | "ref" | "r"))
            && lex(value).is_ok_and(|tokens| {
                tokens.iter().any(|token| {
                matches!(&token.kind, TokKind::Ref(reference) if reference.prefix == Prefix::None)
            })
            });
        if (position || (value.contains('!') && mentions_prefix(value, self.source)))
            && !locations::registered_extension_field(self.kind, path, attr, uri)
        {
            let mut location = path
                .iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>()
                .join("/");
            if let Some(attr) = attr {
                location.push('@');
                location.push_str(attr);
            }
            return Err(Error::UnrewritableReference {
                part: self.part.to_owned(),
                location: format!("{uri} {location}"),
            });
        }
        Ok(())
    }
}

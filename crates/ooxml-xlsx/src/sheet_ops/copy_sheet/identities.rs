//! Workbook-global identities in cloned worksheet parts (ADR-0018 §4.2–4.3).

use std::collections::{BTreeMap, HashMap, HashSet};

use ooxml_core::{ElementSpec, QName, RawAttr, RawNode, XmlDocument};
use ooxml_schema::sml;

use crate::comments::{threads, vml};
use crate::formula::precedents::fold;
use crate::images::{OFFICE, part_error, walk};
use crate::{Result, Workbook};

use super::super::table_rename::value_span;
use super::parts::Kind;
use super::references::{Patches, TableCopy};

const XR: &str = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";
const VML: &str = "urn:schemas-microsoft-com:vml";
const REL_XML_MAPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/xmlMaps";
const MAP_INFO: QName = QName::new(crate::SML_NS, "MapInfo");
const MAP: QName = QName::new(crate::SML_NS, "Map");
const XML_COLUMN: QName = QName::new(crate::SML_NS, "xmlColumnPr");

const fn attr(local: &'static str) -> QName {
    QName::new("", local)
}

pub(super) struct Identities {
    pub tables: BTreeMap<String, TableCopy>,
    thread_ids: HashMap<String, String>,
    vml_block: Option<u32>,
}

impl Identities {
    pub(super) fn prepare(wb: &mut Workbook, parts: &BTreeMap<String, Kind>) -> Result<Self> {
        let mut tables = BTreeMap::new();
        let mut thread_ids = HashMap::new();
        if parts.values().any(|kind| *kind == Kind::Table) {
            wb.load_table_names()?;
            let mut id = wb.table_high_water;
            let mut map_ids = None;
            let mut used: HashSet<_> = wb
                .table_names
                .as_ref()
                .expect("loaded")
                .1
                .values()
                .flatten()
                .cloned()
                .collect();
            for (part, _) in parts.iter().filter(|(_, kind)| **kind == Kind::Table) {
                let bytes = wb.pkg.read_part(part)?;
                let doc = XmlDocument::parse_with(&bytes, &wb.pkg.parse_options())?;
                let table = doc.lens::<sml::Table>()?;
                match table.raw().attr(attr("tableType")).map(str::trim) {
                    None | Some("worksheet") => {}
                    Some("xml") => {
                        if map_ids.is_none() {
                            map_ids = Some(workbook_xml_maps(wb)?);
                        }
                        validate_table_maps(table.raw(), part, map_ids.as_ref().expect("loaded"))?;
                    }
                    Some(kind) => {
                        return Err(part_error(part, format!("cannot copy table type {kind}")));
                    }
                }
                let old = table
                    .raw()
                    .attr(attr("name"))
                    .or_else(|| table.raw().attr(attr("displayName")))
                    .ok_or_else(|| part_error(part, "table without a name"))?;
                let base = old.trim_end_matches(|c: char| c.is_ascii_digit());
                let aliases = crate::tables::table_names(&table);
                let name = (2..=u32::MAX)
                    .map(|n| {
                        let candidate = format!("{base}{n}");
                        if crate::tables::reference_like_name(&candidate) {
                            format!("{base}_{n}")
                        } else {
                            candidate
                        }
                    })
                    .find(|name| !used.contains(&fold(name)) && !wb.env.is_name(name))
                    .ok_or_else(|| part_error(part, "table name space exhausted"))?;
                crate::tables::valid_name(&name)?;
                used.insert(fold(&name));
                id = id
                    .checked_add(1)
                    .ok_or_else(|| part_error(part, "table id exhausted"))?;
                tables.insert(part.clone(), TableCopy { aliases, name, id });
            }
        }
        for (part, _) in parts.iter().filter(|(_, kind)| **kind == Kind::Thread) {
            let bytes = wb.pkg.read_part(part)?;
            let doc = XmlDocument::parse_with(&bytes, &wb.pkg.parse_options())?;
            if !doc.root().is(sml::ThreadedComments::QNAME) {
                return Err(part_error(part, "expected a threaded comments part"));
            }
            for node in doc
                .root()
                .elements()
                .filter(|n| n.is(sml::ThreadedComment::QNAME))
            {
                let id = node
                    .attr(attr("id"))
                    .ok_or_else(|| part_error(part, "thread comment without an id"))?;
                let new = fresh(wb)?;
                if thread_ids.insert(id.to_ascii_uppercase(), new).is_some() {
                    return Err(part_error(part, "duplicate thread comment id"));
                }
            }
        }
        let vml_block = parts
            .values()
            .any(|kind| *kind == Kind::Vml)
            .then(|| vml::all_blocks(&wb.pkg))
            .transpose()?;
        Ok(Self {
            tables,
            thread_ids,
            vml_block: vml_block.max(wb.vml_block_high),
        })
    }

    pub(super) fn apply(
        &mut self,
        wb: &mut Workbook,
        doc: &XmlDocument,
        part: &str,
        kind: Kind,
        patches: &mut Patches,
    ) -> Result<()> {
        match kind {
            Kind::Worksheet | Kind::Table => {
                self.sheet_or_table(wb, doc, part, kind, patches)?;
            }
            Kind::Thread | Kind::Comments => {
                self.comments(doc, part, kind, patches)?;
            }
            Kind::Vml => self.vml(doc, part, patches)?,
            _ => {}
        }
        Ok(())
    }

    fn sheet_or_table(
        &self,
        wb: &mut Workbook,
        doc: &XmlDocument,
        part: &str,
        kind: Kind,
        patches: &mut Patches,
    ) -> Result<()> {
        if let Some(table) = self.tables.get(part) {
            patches.value(doc, doc.root(), Some("id"), &table.id.to_string(), part)?;
            for name in ["name", "displayName"] {
                if doc.root().attr(attr(name)).is_some() {
                    patches.value(doc, doc.root(), Some(name), &table.name, part)?;
                }
            }
        }
        for node in walk(doc.root()) {
            for attribute in node
                .attrs()
                .iter()
                .filter(|a| a.name().ns() == XR && a.name().local() == "uid")
            {
                let name = qualified(attribute);
                patches.value(doc, node, Some(&name), &fresh(wb)?, part)?;
            }
        }
        if kind == Kind::Worksheet {
            for child in doc.root().elements() {
                if child.is(QName::new(crate::SML_NS, "sheetPr")) {
                    remove_attribute(doc, child, "codeName", part, patches)?;
                }
                if child.is(QName::new(crate::SML_NS, "sheetViews")) {
                    for view in child
                        .elements()
                        .filter(|n| n.is(QName::new(crate::SML_NS, "sheetView")))
                    {
                        remove_attribute(doc, view, "tabSelected", part, patches)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn comments(
        &self,
        doc: &XmlDocument,
        part: &str,
        kind: Kind,
        patches: &mut Patches,
    ) -> Result<()> {
        let root = match kind {
            Kind::Thread => sml::ThreadedComments::QNAME,
            _ => sml::Comments::QNAME,
        };
        if !doc.root().is(root) {
            return Err(part_error(part, format!("expected {}", root.local)));
        }
        for node in walk(doc.root()) {
            if node.is(sml::ThreadedComment::QNAME) {
                for key in ["id", "parentId"] {
                    if let Some(old) = node.attr(attr(key)) {
                        let new = self
                            .thread_ids
                            .get(&old.to_ascii_uppercase())
                            .ok_or_else(|| part_error(part, format!("unresolved thread {key}")))?;
                        patches.value(doc, node, Some(key), new, part)?;
                    }
                }
            }
            if node.is(sml::Author::QNAME) {
                let author = node.text();
                if let Some(old) = author.strip_prefix("tc=")
                    && let Some(new) = self.thread_ids.get(&old.to_ascii_uppercase())
                {
                    patches.value(doc, node, None, &format!("tc={new}"), part)?;
                }
            }
            if node.is(sml::Comment::QNAME) {
                for uid in node
                    .attrs()
                    .iter()
                    .filter(|a| a.name().ns() == XR && a.name().local() == "uid")
                {
                    if let Some(new) = self.thread_ids.get(&uid.value().to_ascii_uppercase()) {
                        patches.value(doc, node, Some(&qualified(uid)), new, part)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn vml(&mut self, doc: &XmlDocument, part: &str, patches: &mut Patches) -> Result<()> {
        let next = self
            .vml_block
            .unwrap_or_default()
            .checked_add(1)
            .ok_or_else(|| part_error(part, "VML shape id exhausted"))?;
        let start = next
            .checked_mul(1024)
            .ok_or_else(|| part_error(part, "VML shape id exhausted"))?;
        let mut count = 0;
        let mut idmap = None;
        for node in walk(doc.root()) {
            if node.is(QName::new(OFFICE, "idmap")) && idmap.replace(node).is_some() {
                return Err(part_error(part, "multiple VML id maps"));
            }
            if node.name().ns() != VML {
                continue;
            }
            let encoded_id = node.attr(attr("id")).filter(|s| s.starts_with("_x0000_s"));
            let spid = node
                .attrs()
                .iter()
                .find(|a| a.name().ns() == OFFICE && a.name().local() == "spid");
            if encoded_id.is_none() && spid.is_none() {
                continue;
            }
            if let (Some(id), Some(spid)) = (encoded_id, spid)
                && id != spid.value()
            {
                return Err(part_error(part, "VML shape id and spid disagree"));
            }
            count += 1;
            let number = start
                .checked_add(count)
                .filter(|_| count < 1024)
                .ok_or_else(|| part_error(part, "copied VML shapes do not fit in one block"))?;
            let value = format!("_x0000_s{number}");
            if encoded_id.is_some() {
                patches.value(doc, node, Some("id"), &value, part)?;
            }
            if let Some(spid) = spid {
                patches.value(doc, node, Some(&qualified(spid)), &value, part)?;
            }
        }
        if let Some(idmap) = idmap {
            patches.value(doc, idmap, Some("data"), &next.to_string(), part)?;
        } else if count > 0 {
            return Err(part_error(part, "VML shape identities have no id map"));
        } else {
            return Ok(());
        }
        self.vml_block = Some(next);
        Ok(())
    }

    pub(super) fn vml_block(&self) -> Option<u32> {
        self.vml_block
    }
}

fn workbook_xml_maps(wb: &Workbook) -> Result<HashSet<u32>> {
    let rels = wb.pkg.relationships(&wb.workbook_part)?;
    let mut links = rels.by_type(REL_XML_MAPS);
    let part = links
        .next()
        .and_then(|link| rels.resolve(link))
        .filter(|part| wb.pkg.contains(part))
        .ok_or_else(|| part_error(&wb.workbook_part, "missing workbook XML maps"))?;
    if links.next().is_some() {
        return Err(part_error(
            &wb.workbook_part,
            "ambiguous workbook XML map relationships",
        ));
    }
    let xml = wb.pkg.read_part(&part)?;
    let doc = XmlDocument::parse_with(&xml, &wb.pkg.parse_options())?;
    if !doc.root().is(MAP_INFO) {
        return Err(part_error(&part, "expected workbook MapInfo"));
    }
    let mut result = HashSet::new();
    for map in doc.root().elements().filter(|node| node.is(MAP)) {
        let id = map
            .attr(attr("ID"))
            .and_then(|id| id.trim().parse().ok())
            .ok_or_else(|| part_error(&part, "invalid workbook XML map ID"))?;
        if !result.insert(id) {
            return Err(part_error(&part, "duplicate workbook XML map ID"));
        }
    }
    Ok(result)
}

fn validate_table_maps(table: &RawNode, part: &str, map_ids: &HashSet<u32>) -> Result<()> {
    let mut found = false;
    for column in walk(table).filter(|node| node.is(XML_COLUMN)) {
        let id = column
            .attr(attr("mapId"))
            .and_then(|id| id.trim().parse().ok());
        if id.is_none_or(|id| !map_ids.contains(&id)) {
            return Err(part_error(part, "mapped column has no workbook XML map"));
        }
        found = true;
    }
    if !found {
        return Err(part_error(part, "XML table has no mapped columns"));
    }
    Ok(())
}

fn fresh(wb: &mut Workbook) -> Result<String> {
    let guid = threads::guid(wb)?;
    wb.comment_guids.insert(guid.clone());
    Ok(guid)
}

fn qualified(attr: &RawAttr) -> String {
    let name = attr.name();
    name.prefix().map_or_else(
        || name.local().to_owned(),
        |p| format!("{p}:{}", name.local()),
    )
}

fn remove_attribute(
    doc: &XmlDocument,
    node: &RawNode,
    name: &'static str,
    part: &str,
    patches: &mut Patches,
) -> Result<()> {
    if node.attr(attr(name)).is_none() {
        return Ok(());
    }
    let range = value_span(doc.source(), node, Some(name)).ok_or_else(|| {
        part_error(
            part,
            format!("cannot remove {name} from {}", node.name().local()),
        )
    })?;
    let node_start = node.span().expect("parsed node").start;
    let start = doc.source()[node_start..range.start]
        .rfind(name)
        .expect("located attribute")
        + node_start;
    let start = doc.source()[node_start..start].trim_end().len() + node_start;
    patches.0.push((start..range.end + 1, String::new()));
    Ok(())
}

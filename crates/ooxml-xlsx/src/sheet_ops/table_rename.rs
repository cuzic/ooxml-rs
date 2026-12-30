//! ADR-0018 §§5–6: workbook-wide table and structured reference names.

use std::collections::HashSet;
use std::ops::Range;

use ooxml_core::{ElementSpec, QName, RawNode, RegistryPlan, XmlDocument, xml::RawItem};
use ooxml_schema::sml;

use super::{CT_ACTIVEX, CT_CHART, Change, Keep, R_NS, REL_REVISIONS, RewrittenLocation};
use crate::census::SheetKind;
use crate::edit::{RegistryApply, WriteIndexMap};
use crate::formula::lexer::is_name_char;
use crate::formula::precedents::{Rect, fold};
use crate::formula::structural::{Axis, Shift};
use crate::formula::structured::{self, Rename, RewriteError};
use crate::locations::{self, PartKind, Rule, Syntax};
use crate::tables::{column_name, range_error, table_names, valid_name, worksheet_table};
use crate::workbook::{TableHeader, Workbook};
use crate::{CellIndex, CellRange, Error, Result};

const DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const CHART_EX_NS: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const TABLE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
const PIVOT_CACHE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotcachedefinition+xml";
const PIVOT_RECORDS: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotcacherecords+xml";

impl Workbook {
    /// Renames a worksheet table and its supported workbook references.
    ///
    /// Formula strings and external references retain their original spelling.
    /// An unhandled reference, query or XML table, or data-model connection
    /// refuses the operation before changing the package.
    pub fn rename_table(&mut self, old: &str, new: &str) -> Result<Vec<RewrittenLocation>> {
        // a refused call leaves no record (ADR-0024 C3c; ADR-0031 §5, round 1 n1)
        self.structural_calc = None;
        self.check_table_rename_editable()?;
        valid_name(new)?;
        let (_, table) = self.table_for_rename(old)?;
        let table_doc = self.pkg.xml_part(&table.part)?;
        let root = table_doc.lens::<sml::Table>()?;
        if !worksheet_table(&root) {
            return Err(Error::TableInUse(table.name));
        }

        let new_key = fold(new);
        let tables = &self.table_names.as_ref().expect("table names loaded").1;
        if self.env.is_name(new)
            || tables
                .iter()
                .any(|(part, names)| part != &table.part && names.contains(&new_key))
        {
            return Err(Error::NameInUse {
                name: new.to_owned(),
                cell: "table or defined name".into(),
            });
        }
        let root = self
            .pkg
            .parsed_part(&table.part)
            .expect("parsed")
            .lens::<sml::Table>()?;
        if root.attr(attr("name")) == Some(new) && root.attr(attr("displayName")) == Some(new) {
            return Ok(Vec::new());
        }
        let aliases = table_names(&root);
        if aliases.iter().any(|alias| {
            self.env.is_name(alias)
                || tables
                    .iter()
                    .any(|(part, names)| part != &table.part && names.contains(alias))
        }) {
            return Err(Error::NameInUse {
                name: table.name,
                cell: "ambiguous table alias".into(),
            });
        }
        let mut change = self.rewrite_table_references(
            &table.part,
            Rename::Table {
                names: &aliases,
                new,
            },
            None,
        )?;
        let doc = change.doc(&mut self.pkg, &table.part)?;
        let mut root = doc.lens_mut::<sml::Table>()?;
        root.preserve_attribute_spelling();
        root.set_attr(attr("name"), new)?;
        root.set_attr(attr("displayName"), new)?;
        let inv = self.invalidate(&mut change, &[], Vec::new(), &[])?;
        // names and formula text change, no cell, string or style (the strip, if any, is
        // `keep_effective`'s); a name with a style-scan name drops the style registry
        let texts: Vec<&str> = aliases.iter().map(String::as_str).chain([new]).collect();
        change.keep = Keep::ALL.unless_style_scan_text(&texts);
        let rewritten = self.commit_table_rename(change, inv)?;
        Ok(rewritten)
    }

    /// Renames a table column, its header cell, and resolved structured
    /// references in the workbook. A table without a header row has no cell edit.
    pub fn rename_table_column(
        &mut self,
        table: &str,
        old: &str,
        new: &str,
    ) -> Result<Vec<RewrittenLocation>> {
        // a refused call leaves no record (ADR-0024 C3c; ADR-0031 §5, round 1 n1)
        self.structural_calc = None;
        self.check_table_rename_editable()?;
        let encoded = column_name(new)?;
        let (sheet, table) = self.table_for_rename(table)?;
        let table_doc = self.pkg.xml_part(&table.part)?;
        let root = table_doc.lens::<sml::Table>()?;
        let (index, existing, duplicate_new) = column_by_name(&root, old, Some(new))?;
        if duplicate_new {
            return Err(Error::DuplicateColumnName(new.to_owned()));
        }
        let at = header_cell(&table, index)?;
        let refused = || Error::TableHeaderCell {
            cell: at.to_string(),
            table: table.name.clone(),
        };
        if !worksheet_table(&root)
            || table
                .rows
                .is_some_and(|rows| rows.first.row != rows.last.row)
        {
            return Err(refused());
        }
        let aliases = table_names(&root);
        let table_doc = table_doc.clone();
        if self.table_is_source(&table, &table_doc)? {
            return Err(refused());
        }
        if existing == new {
            return Ok(Vec::new());
        }
        let sheet_part = self.sheets[sheet].part.clone().expect("worksheet part");
        let header_changed = if table.rows.is_some() {
            let worksheet = self.worksheet_by_index(sheet)?;
            let protected = worksheet
                .sheet_protection_attributes()?
                .is_some_and(|attributes| {
                    attributes.iter().any(|(name, value)| {
                        name == "sheet" && matches!(value.trim(), "1" | "true")
                    })
                });
            let value_changes = match worksheet.cell(at.row, at.col)? {
                Some(cell) if cell.formula().is_none() => {
                    !matches!(cell.value()?, crate::CellValue::String(value) if value == new)
                }
                _ => true,
            };
            if value_changes && protected {
                let unlocked = match worksheet.effective_cell_style_index(at.row, at.col)? {
                    Some(index) => worksheet.wb.styles()?.directly_unlocked(index)?,
                    None => false,
                };
                if !unlocked {
                    return Err(Error::Protected {
                        scope: "worksheet",
                        operation: "rename_table_column",
                    });
                }
            }
            value_changes
        } else {
            false
        };

        let mut change = self.rewrite_table_references(
            &table.part,
            Rename::Column {
                tables: &aliases,
                old,
                new,
                implicit: false,
            },
            Some((&sheet_part, table.range)),
        )?;
        let doc = change.doc(&mut self.pkg, &table.part)?;
        let mut root = doc.lens_mut::<sml::Table>()?;
        let mut columns = root
            .child_mut::<sml::TableColumns>()
            .expect("planned table columns");
        let mut column = columns
            .nth_child_mut::<sml::TableColumn>(index)
            .expect("planned table column");
        column.preserve_attribute_spelling();
        column.set_attr(attr("name"), &encoded)?;
        let header = header_changed.then_some(Rect::cell(sheet, at.row, at.col));
        let inv = self.invalidate(&mut change, &[], header.into_iter().collect(), &[])?;
        if !header_changed {
            // as `rename_table`: the table part and formula text change, no cell
            let texts: Vec<&str> = aliases.iter().map(String::as_str).chain([old, new, existing.as_str()]).collect();
            change.keep = Keep::ALL.unless_style_scan_text(&texts);
            return self.commit_table_rename(change, inv);
        }

        let (op, extra) = self.plan_string_write(new)?;
        let mut registries = RegistryApply::default();
        registries.refs_delta = -change.removed_shared_refs;
        registries.refs_changed = change.removed_shared_refs != 0;
        let worksheet = change.doc(&mut self.pkg, &sheet_part)?;
        let mut plan = self.plan_writes_after(
            Some(WriteIndexMap {
                sheet,
                axis: Axis::Row,
                shift: Shift::Insert { at: 0, count: 0 },
                worksheet,
            }),
            vec![(sheet, at, op, extra)],
            &HashSet::from([(sheet, at)]),
            registries,
        )?;
        // the identity map (ADR-0031 §5 "Rebuild"): the staged parts and the workbook part are
        // read again; no sheet moves. The shared strings part is redundant here (PR 634 n1):
        // `StringRegistry::apply` pushes the new item to the cache itself, so re-reading it
        // costs only the reload; kept as a belt-and-braces guard
        let mut touched: HashSet<String> = change.docs.keys().chain(change.bytes.keys()).cloned().collect();
        touched.insert(self.workbook_part.clone());
        touched.extend(self.registries.strings.as_ref().map(|r| r.part.clone()));
        plan.narrow_touched = Some(touched);
        let mut registry = RegistryPlan::new(&self.pkg);
        let staged_workbook = change.docs.remove(&self.workbook_part);
        for (part, doc) in change.docs {
            registry.stage_part(&self.pkg, &part, doc)?;
        }
        for (part, bytes) in change.bytes {
            registry.stage_part(&self.pkg, &part, bytes)?;
        }
        self.apply_writes_with_insertion(plan, registry, staged_workbook, |_| Ok(()))?;
        // ADR-0031 §5: the record, as `commit_name_edit` keeps one (no calcChain removal, no
        // deleted cell; a formula header's removal the Journal's save finds from the formula set,
        // #636); only `Deferred` (the Journal's shadow) reads it
        self.record_structural(inv, false, 0);
        Ok(change.rewritten)
    }

    /// The header cell `rename_table_column(table, old, _)` writes, found as the call finds it
    /// (ADR-0031 §5, round 1 m5): `None` when the call has no header to write (no such table or
    /// column, no header row) or would refuse before it. Loads the table names and the sheet's
    /// context, as the call does next; changes no byte.
    pub(crate) fn table_header_target(&mut self, table: &str, old: &str) -> Option<(usize, CellIndex)> {
        let (sheet, table) = self.table_for_rename(table).ok()?;
        table.rows?;
        let doc = self.pkg.xml_part(&table.part).ok()?;
        let root = doc.lens::<sml::Table>().ok()?;
        let (index, _, _) = column_by_name(&root, old, None).ok()?;
        Some((sheet, header_cell(&table, index).ok()?))
    }

    fn check_table_rename_editable(&self) -> Result<()> {
        self.check_editable()?;
        if self
            .pkg
            .relationships(&self.workbook_part)?
            .by_type(REL_REVISIONS)
            .next()
            .is_some()
        {
            return Err(Error::SharedWorkbook);
        }
        Ok(())
    }

    fn commit_table_rename(&mut self, mut change: Change, inv: super::Invalidated) -> Result<Vec<RewrittenLocation>> {
        self.stage_shared_string_count(&mut change)?;
        let keep = change.keep_effective(self.registries.styles.as_ref());
        let by = change.refs_to_lower();
        // the identity map (ADR-0031 §5 "Rebuild"): no sheet moves; the staged parts (the table
        // part, every part whose formulas were rewritten) are read again, and a staged table part
        // drops the contexts (`carry_sheet_state`)
        #[cfg(any(test, feature = "test-support"))]
        let docs_untouched = crate::workbook::NARROW_MUTANT.get() == crate::workbook::NarrowMutant::RenameDocsUntouched;
        #[cfg(not(any(test, feature = "test-support")))]
        let docs_untouched = false;
        let narrow = Change {
            narrow: Some((0..self.sheets.len()).map(Some).collect()),
            touched: change.docs.keys().filter(|_| !docs_untouched).chain(change.bytes.keys()).cloned().collect(),
            #[cfg(any(test, feature = "test-support"))]
            revs_before: Some(self.census_revs()),
            ..Change::default()
        };
        let mut plan = RegistryPlan::new(&self.pkg);
        for (part, doc) in change.docs {
            plan.stage_part(&self.pkg, &part, doc)?;
        }
        for (part, bytes) in change.bytes {
            plan.stage_part(&self.pkg, &part, bytes)?;
        }
        self.apply_registry_edit(plan, |book| {
            book.fault_point(crate::workbook::ApplyStepHook::StructuralRebuild)?;
            book.rebuild_keeping_narrow(book.sheets.is_empty(), keep, Some(&narrow))
        })?;
        self.lower_kept_refs(by, keep);
        // ADR-0031 §5: the record, as `commit_name_edit` keeps one (no calcChain removal, no
        // deleted cell); only `Deferred` (the Journal's shadow) reads it
        self.record_structural(inv, false, 0);
        Ok(change.rewritten)
    }

    fn table_for_rename(&mut self, name: &str) -> Result<(usize, TableHeader)> {
        let key = fold(name);
        self.load_table_names()?;
        let mut candidates = Vec::new();
        for sheet in 0..self.sheets.len() {
            if self.sheets[sheet].kind == SheetKind::Worksheet {
                self.load_context(sheet)?;
                candidates.extend(
                    self.contexts[&sheet]
                        .tables
                        .iter()
                        .filter(|table| {
                            self.table_names
                                .as_ref()
                                .expect("table names loaded")
                                .1
                                .get(&table.part)
                                .is_some_and(|aliases| aliases.contains(&key))
                        })
                        .cloned()
                        .map(|table| (sheet, table)),
                );
            }
        }
        match candidates.as_slice() {
            [table] => Ok(table.clone()),
            [] => Err(Error::NoSuchTable(name.to_owned())),
            _ => Err(Error::NameInUse {
                name: name.to_owned(),
                cell: "ambiguous table name".into(),
            }),
        }
    }

    fn rewrite_table_references(
        &self,
        table: &str,
        edit: Rename<'_>,
        own_range: Option<(&str, CellRange)>,
    ) -> Result<Change> {
        let mut change = Change::default();
        for part in self.pkg.part_names() {
            let content_type = self.pkg.content_type(part).unwrap_or_default();
            if content_type.starts_with(CT_ACTIVEX) {
                return Err(Error::BinaryReferencesPossible);
            }
            let ct = content_type
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if !(ct.ends_with("/xml")
                || ct.ends_with("+xml")
                || ct.ends_with("vmldrawing")
                || part.ends_with(".rels"))
                || part.starts_with("docProps/")
                || ct.contains("sharedstrings")
                || ct.contains("comments")
                || ct.ends_with("person+xml")
                || ct.ends_with("externallink+xml")
                || self.calc_chain.as_deref() == Some(part)
            {
                continue;
            }

            let kind = if part == self.workbook_part {
                PartKind::Workbook
            } else if self.sheets.iter().any(|sheet| {
                sheet.kind == SheetKind::Worksheet && sheet.part.as_deref() == Some(part)
            }) {
                PartKind::Worksheet
            } else {
                match ct.as_str() {
                    CT_CHART => PartKind::Chart,
                    TABLE => PartKind::Table,
                    PIVOT_CACHE | PIVOT_RECORDS => PartKind::PivotCache,
                    _ => locations::additional_part(&ct),
                }
            };
            let bytes = self.pkg.read_part(part)?;
            let doc = match XmlDocument::parse_with(&bytes, &self.pkg.parse_options()) {
                Ok(doc) => doc,
                Err(_) if mentions_unparsed(&bytes, edit) => {
                    return Err(refuse(part, "a part that cannot be parsed".into()));
                }
                Err(_) => continue,
            };
            let mut scanner = Scan {
                part,
                kind,
                source: doc.source(),
                edit,
                own_table: part == table,
                own_range: own_range
                    .filter(|(name, _)| *name == part)
                    .map(|(_, range)| range),
                patches: Vec::new(),
            };
            scanner.visit(doc.root(), &mut Vec::new(), None, false)?;
            if scanner.patches.is_empty() {
                continue;
            }
            let mut out = String::with_capacity(doc.source().len());
            let mut cursor = 0;
            scanner.patches.sort_by_key(|patch| patch.range.start);
            for patch in scanner.patches {
                out.push_str(&doc.source()[cursor..patch.range.start]);
                out.push_str(&patch.encoded);
                cursor = patch.range.end;
                change.rewritten.push(patch.report);
            }
            out.push_str(&doc.source()[cursor..]);
            if matches!(
                kind,
                PartKind::Worksheet | PartKind::Workbook | PartKind::Table
            ) {
                let mut parsed = XmlDocument::parse_with(out.as_bytes(), &self.pkg.parse_options())?;
                // #674: the Journal's shadow keeps the Base spelling of the nodes it re-rendered
                if kind == PartKind::Worksheet
                    && self.policy == crate::CalcPolicy::Deferred
                    && let Some(live) = self.pkg.parsed_part(part)
                {
                    parsed = super::rename_spelling::restore_base_spelling(live, parsed, &self.pkg.parse_options());
                }
                change.docs.insert(part.to_owned(), parsed);
            } else {
                change.bytes.insert(part.to_owned(), out.into_bytes());
            }
        }
        Ok(change)
    }
}

fn attr(local: &'static str) -> QName {
    QName::new("", local)
}

fn refuse(part: &str, location: String) -> Error {
    Error::UnrewritableReference {
        part: part.to_owned(),
        location,
    }
}

fn mentions(text: &str, edit: Rename<'_>) -> bool {
    match edit {
        Rename::Table { names, .. } => text
            .split(|ch| !is_name_char(ch))
            .any(|word| names.contains(&fold(word))),
        Rename::Column {
            tables, implicit, ..
        } => {
            text.contains('[')
                && (implicit
                    || text
                        .split(|ch| !is_name_char(ch))
                        .any(|word| tables.contains(&fold(word))))
        }
    }
}

fn mentions_unparsed(bytes: &[u8], edit: Rename<'_>) -> bool {
    match bytes {
        [first, second, rest @ ..] if matches!((*first, *second), (0xff, 0xfe) | (0xfe, 0xff)) => {
            let units: Vec<_> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| {
                    if *first == 0xff {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    }
                })
                .collect();
            mentions(&String::from_utf16_lossy(&units), edit)
        }
        _ => mentions(&String::from_utf8_lossy(bytes), edit),
    }
}

struct Patch {
    range: Range<usize>,
    encoded: String,
    report: RewrittenLocation,
}

struct Scan<'a> {
    part: &'a str,
    kind: PartKind,
    source: &'a str,
    edit: Rename<'a>,
    own_table: bool,
    own_range: Option<CellRange>,
    patches: Vec<Patch>,
}

impl Scan<'_> {
    fn visit(
        &mut self,
        node: &RawNode,
        path: &mut Vec<(String, String)>,
        extension: Option<&str>,
        implicit: bool,
    ) -> Result<()> {
        let implicit = implicit
            || (node.is(sml::Cell::QNAME)
                && self.own_range.is_some_and(|range| {
                    node.attr(sml::Cell::ATTR_R)
                        .and_then(|reference| CellIndex::parse(reference).ok())
                        .is_some_and(|cell| range.contains(cell))
                }));
        let edit = match self.edit {
            Rename::Column {
                tables, old, new, ..
            } => Rename::Column {
                tables,
                old,
                new,
                implicit,
            },
            edit => edit,
        };
        path.push((node.name().ns().to_owned(), node.name().local().to_owned()));
        let extension = if node.is(QName::new(crate::SML_NS, "ext")) {
            node.attr(attr("uri"))
        } else {
            extension
        };
        for attribute in node.attrs() {
            if attribute.name().ns().is_empty() {
                self.value(
                    node,
                    path,
                    extension,
                    Some(attribute.name().local()),
                    attribute.value(),
                    edit,
                )?;
            } else if attribute.name().ns() != "http://www.w3.org/2000/xmlns/"
                && mentions(attribute.value(), edit)
            {
                return Err(refuse(
                    self.part,
                    format!(
                        "<{}> attribute {}",
                        node.name().local(),
                        attribute.name().local()
                    ),
                ));
            }
        }
        let text = node.text();
        if !text.is_empty() {
            self.value(node, path, extension, None, &text, edit)?;
        }
        for child in node.elements() {
            self.visit(child, path, extension, implicit)?;
        }
        path.pop();
        Ok(())
    }

    /// Schema fields carrying labels or cached values. Formula-bearing
    /// fields on the same parts still go through the location registry.
    fn is_display_data(
        &self,
        node: &RawNode,
        path: &[(String, String)],
        attribute: Option<&str>,
    ) -> bool {
        let name = node.name();
        match (self.kind, name.ns(), name.local(), attribute) {
            (
                PartKind::Chart | PartKind::ChartEx | PartKind::Drawing | PartKind::ChartShapes,
                DRAWING_NS,
                "t",
                None,
            )
            | (PartKind::Chart, CHART_NS, "v", None)
            | (PartKind::ChartEx, CHART_EX_NS, "v", None)
            | (PartKind::PivotCache, crate::SML_NS, "cacheField", Some("name"))
            | (PartKind::PivotCache, crate::SML_NS, "s", Some("v")) => true,
            (PartKind::ChartEx, CHART_EX_NS, "pt", None) => {
                matches!(
                    path,
                    [.., (dimension_ns, dimension), (level_ns, level), _]
                        if dimension_ns == CHART_EX_NS && dimension == "strDim"
                            && level_ns == CHART_EX_NS && level == "lvl"
                )
            }
            (PartKind::Worksheet | PartKind::Other, crate::SML_NS, header, None) => {
                matches!(
                    header,
                    "oddHeader"
                        | "oddFooter"
                        | "evenHeader"
                        | "evenFooter"
                        | "firstHeader"
                        | "firstFooter"
                ) && path.first().is_some_and(|(namespace, root)| {
                    namespace == crate::SML_NS
                        && matches!(root.as_str(), "worksheet" | "chartsheet")
                }) && path.iter().rev().nth(1).is_some_and(|(namespace, local)| {
                    namespace == crate::SML_NS && local == "headerFooter"
                })
            }
            _ => false,
        }
    }

    fn value(
        &mut self,
        node: &RawNode,
        path: &[(String, String)],
        extension: Option<&str>,
        attribute: Option<&str>,
        text: &str,
        edit: Rename<'_>,
    ) -> Result<()> {
        if self.kind == PartKind::Worksheet
            && attribute.is_none()
            && matches!(
                path.last().map(|(_, local)| local.as_str()),
                Some("v" | "t")
            )
            && path
                .iter()
                .any(|(namespace, local)| namespace == crate::SML_NS && local == "c")
        {
            return Ok(());
        }

        if self.is_display_data(node, path, attribute) {
            return Ok(());
        }

        let row = locations::find(self.kind, path, attribute, extension);
        let error = || {
            refuse(
                self.part,
                format!(
                    "<{}> {}",
                    node.name().local(),
                    attribute.map_or_else(|| "text".to_owned(), |name| format!("attribute {name}"))
                ),
            )
        };
        let after = match row.map(|row| (row.id, row.syntax, row.table_rename_rule())) {
            Some((38, Syntax::RawName, _)) if self.own_table => return Ok(()),
            Some((51, Syntax::RawName, Rule::Rewrite)) => {
                let Rename::Table { names, new } = edit else {
                    return Ok(());
                };
                if node.attr(QName::new(R_NS, "id")).is_some() || !names.contains(&fold(text)) {
                    return Ok(());
                }
                Some(new.to_owned())
            }
            Some((64, Syntax::RawName, Rule::Refuse)) => {
                let Rename::Table { names, .. } = edit else {
                    return Ok(());
                };
                let name = fold(text);
                let candidate = name.strip_prefix("worksheetconnection_").unwrap_or(&name);
                if names.contains(&candidate.to_owned()) {
                    return Err(error());
                }
                return Ok(());
            }
            Some((id, Syntax::Formula, policy)) => {
                let edit = match edit {
                    Rename::Column {
                        tables,
                        old,
                        new,
                        implicit: false,
                    } if id == 37 && self.own_table => Rename::Column {
                        tables,
                        old,
                        new,
                        implicit: true,
                    },
                    edit => edit,
                };
                if !mentions(text, edit) {
                    return Ok(());
                }
                if attribute == Some("val") && node.attr(attr("type")) != Some("formula") {
                    return Ok(());
                }
                let replacement = match structured::rewrite_formula(text, edit) {
                    Ok(replacement) => replacement,
                    Err(RewriteError::Lex | RewriteError::Qualified) => return Err(error()),
                    Err(RewriteError::Column) => {
                        let Rename::Column { old, .. } = edit else {
                            unreachable!()
                        };
                        return Err(Error::ColumnInUse(old.to_owned()));
                    }
                };
                if replacement.is_some() && policy != Rule::Rewrite {
                    return Err(error());
                }
                replacement
            }
            _ if mentions(text, edit) => return Err(error()),
            _ => return Ok(()),
        };
        let Some(after) = after.filter(|after| after != text) else {
            return Ok(());
        };
        let range = value_span(self.source, node, attribute).ok_or_else(error)?;
        // The decoded formula text keeps its spacing and untouched tokens.
        // This XML value can use different entity spellings when re-escaped.
        let escaped = quick_xml::escape::partial_escape(&after).replace('\r', "&#13;");
        let encoded = match attribute.map(|_| self.source.as_bytes()[range.start - 1]) {
            Some(quote) => {
                let escaped = escaped.replace('\t', "&#9;").replace('\n', "&#10;");
                if quote == b'\'' {
                    escaped.replace('\'', "&apos;")
                } else {
                    escaped.replace('"', "&quot;")
                }
            }
            None => escaped,
        };
        let mut location = path
            .iter()
            .map(|(_, local)| local.as_str())
            .collect::<Vec<_>>()
            .join("/");
        if let Some(attribute) = attribute {
            location.push('@');
            location.push_str(attribute);
        }
        self.patches.push(Patch {
            range,
            encoded,
            report: RewrittenLocation {
                part: self.part.to_owned(),
                location,
                before: text.to_owned(),
                after,
            },
        });
        Ok(())
    }
}

pub(super) fn value_span(source: &str, node: &RawNode, attribute: Option<&str>) -> Option<Range<usize>> {
    let span = node.span()?;
    if let Some(attribute) = attribute {
        let mut reader = quick_xml::Reader::from_str(&source[span.start..span.open_end]);
        let (quick_xml::events::Event::Start(start) | quick_xml::events::Event::Empty(start)) =
            reader.read_event().ok()?
        else {
            return None;
        };
        return start
            .attributes()
            .flatten()
            .find(|value| value.key.0 == attribute)
            .and_then(|value| match value.value {
                std::borrow::Cow::Borrowed(value) => source.substr_range(value).map(Into::into),
                std::borrow::Cow::Owned(_) => None,
            });
    }
    let (close, _) = span.close?;
    node.children()
        .iter()
        .all(|item| matches!(item, RawItem::Text(_)))
        .then_some(span.open_end..close)
}

/// The column of `root` named `old` as `rename_table_column` matches it (folded, entities
/// decoded): its index, its name, and whether another column is named `new`.
fn column_by_name(root: &ooxml_core::Lens<'_, sml::Table>, old: &str, new: Option<&str>) -> Result<(usize, String, bool)> {
    let columns = root
        .child::<sml::TableColumns>()
        .ok_or_else(|| range_error("missing table columns"))?;
    let old_key = fold(old);
    let new_key = new.map(fold);
    let mut target = None;
    let mut duplicate_new = false;
    for (index, column) in columns.children::<sml::TableColumn>().enumerate() {
        let name = column
            .attr(attr("name"))
            .ok_or_else(|| range_error("missing table column name"))?;
        let name = crate::escape::decode(name);
        let key = fold(&name);
        if key == old_key {
            if target.replace((index, name.into_owned())).is_some() {
                return Err(Error::DuplicateColumnName(old.to_owned()));
            }
        } else if new_key.as_ref() == Some(&key) {
            duplicate_new = true;
        }
    }
    let (index, existing) = target.ok_or_else(|| range_error("unknown table column name"))?;
    Ok((index, existing, duplicate_new))
}

/// The header cell of column `index` of `table` (its first row).
fn header_cell(table: &TableHeader, index: usize) -> Result<CellIndex> {
    let column = u32::try_from(index)
        .ok()
        .and_then(|index| table.range.first.col.checked_add(index))
        .filter(|column| *column <= table.range.last.col)
        .ok_or_else(|| range_error("table column outside the table range"))?;
    Ok(CellIndex {
        row: table.range.first.row,
        col: column,
    })
}

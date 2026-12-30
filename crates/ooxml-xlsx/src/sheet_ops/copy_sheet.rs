//! Worksheet copying within a workbook (ADR-0018 §4).

mod guards;
mod identities;
mod parts;
mod references;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use references::{FULL_WALK, VERIFY_FAST_WALK};

use std::collections::BTreeMap;

use ooxml_core::{
    ElementSpec, PartContent, PartNameRequest, QName, RegistryPlan, Target, XmlDocument,
};
use ooxml_schema::sml;

use crate::census::SheetKind;
use crate::formula::precedents::Rect;
use crate::images::{OFFICE, part_error, walk};
use crate::{Error, MAX_COLS, MAX_ROWS, Result, SheetRef, StructuralEditReport, Workbook};

use super::{Change, Keep, R_NS, REL_CALC_CHAIN, REL_WORKSHEET};
use identities::Identities;
use parts::Kind;
use references::{Patches, References, TableCopy};

#[derive(Clone)]
struct PartCopy {
    source: String,
    name: String,
    content_type: String,
    content: PartContent,
}

impl Workbook {
    /// Copies a worksheet and its owned parts within this workbook, inserting
    /// the visible, unselected result at the zero-based workbook position.
    /// Sheet-qualified cell formulas and internal hyperlinks keep their
    /// targets. See ADR-0018 §4 for supported contents and cache handling.
    pub fn copy_sheet(
        &mut self,
        source: SheetRef<'_>,
        new_name: &str,
        position: usize,
    ) -> Result<StructuralEditReport> {
        self.structural_calc = None;
        self.sheet_structure_guard("copy_sheet")?;
        self.check_new_name(new_name, None)?;
        if position > self.sheets.len() {
            return Err(Error::NoSuchSheet(format!("#{position}")));
        }
        let source_index = self.worksheet_ref(source)?.sheet;
        let source_name = self.sheets[source_index].name.clone();
        let source_part = self.sheets[source_index]
            .part
            .clone()
            .ok_or_else(|| Error::NoSuchSheet(source_name.clone()))?;
        let source_part = self
            .pkg
            .part_name(&source_part)
            .ok_or_else(|| Error::NoSuchSheet(source_name.clone()))?
            .to_owned();
        let t = crate::workbook::tick();
        let mut shadow = self.fork();
        crate::workbook::prof("copy: fork", t);
        // the GUIDs are drawn on the fork: the live source moves there and back on every
        // path out (ADR-0031 §6.3 (1)); `fork` itself copies `Draw`
        #[cfg(any(test, feature = "test-support"))]
        let consume = crate::mutant_hooks::on(crate::mutant_hooks::Hook::CopyForkConsumesQueue);
        #[cfg(not(any(test, feature = "test-support")))]
        let consume = false;
        shadow.guid_source = if consume { self.guid_source.clone() } else { std::mem::take(&mut self.guid_source) };
        #[cfg(any(test, feature = "test-support"))]
        let styles_before = self.registries.styles.as_ref().filter(|_| VERIFY_COPY_KEEP.get()).map(|s| s.dump()).map(|kept| (kept, fresh_style_dump(self)));
        let copied = self.copy_sheet_on(&mut shadow, source_index, &source_name, &source_part, new_name, position);
        if !consume {
            self.guid_source = std::mem::take(&mut shadow.guid_source);
        }
        #[cfg(any(test, feature = "test-support"))]
        if copied.is_ok() && VERIFY_COPY_KEEP.get() {
            self.verify_copy_keep(styles_before);
        }
        copied
    }

    fn copy_sheet_on(
        &mut self,
        shadow: &mut Workbook,
        source_index: usize,
        source_name: &str,
        source_part: &str,
        new_name: &str,
        position: usize,
    ) -> Result<StructuralEditReport> {
        let (source_name, source_part) = (source_name.to_owned(), source_part.to_owned());
        #[cfg(feature = "fault-injection")]
        {
            shadow.fault = None;
        }
        guards::workbook(shadow, source_index, &source_name)?;
        let sheet_id = shadow
            .reserved_sheet_ids()?
            .into_iter()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| Error::Malformed("sheetId exhausted".into()))?;
        let graph = parts::collect(&shadow.pkg, &source_part)?;
        let t = crate::workbook::tick();
        let mut ids = Identities::prepare(shadow, &graph)?;
        let tables: Vec<TableCopy> = ids.tables.values().cloned().collect();
        let refs = References {
            source_name: &source_name,
            new_name,
            tables: &tables,
        };
        let mut change = Change {
            preserve_cache_attr_spelling: true,
            ..Change::default()
        };
        crate::workbook::prof("copy: ids prepare", t);
        let mut copies = Vec::new();
        for (part, kind) in graph {
            let content_type = shadow
                .pkg
                .content_type(&part)
                .ok_or_else(|| part_error(&part, "part lacks a content type"))?
                .to_owned();
            let bytes = if matches!(kind, Kind::PrinterSettings | Kind::CustomProperty) {
                shadow.pkg.read_part(&part)?
            } else {
                let t = crate::workbook::tick();
                // ADR-0031 §8 item 2 (#654): an unedited tree's source is the text `read_part`
                // returns, so the patches land on the same spans; the clone frees the borrow of
                // `shadow` that `ids.apply` needs
                let doc = match unedited_tree(&shadow.pkg, &part) {
                    Some(doc) => doc.clone(),
                    None => {
                        let original = shadow.pkg.read_part(&part)?;
                        XmlDocument::parse_with(&original, &shadow.pkg.parse_options())
                            .map_err(|error| part_error(&part, error))?
                    }
                };
                crate::workbook::prof("copy: parse", t);
                let t = crate::workbook::tick();
                guards::markup(&doc, &part, kind, &source_name)?;
                check_relationship_ids(shadow, &doc, &part)?;
                crate::workbook::prof("copy: guards+rids", t);
                let t = crate::workbook::tick();
                let mut patches = Patches::default();
                ids.apply(shadow, &doc, &part, kind, &mut patches)?;
                crate::workbook::prof("copy: ids apply", t);
                let t = crate::workbook::tick();
                refs.apply(&doc, &part, kind, &mut patches, &mut change.rewritten)?;
                crate::workbook::prof("copy: references", t);
                let t = crate::workbook::tick();
                let out = patches.apply(doc.source()).into_bytes();
                crate::workbook::prof("copy: patches", t);
                out
            };
            let t = crate::workbook::tick();
            let content = if matches!(kind, Kind::PrinterSettings | Kind::CustomProperty) {
                PartContent::Bytes(bytes)
            } else {
                PartContent::Xml(XmlDocument::parse_with(
                    &bytes,
                    &shadow.pkg.parse_options(),
                )?)
            };
            crate::workbook::prof("copy: reparse", t);
            let name = if kind == Kind::Worksheet {
                let PartContent::Xml(doc) = &content else {
                    unreachable!("worksheet XML")
                };
                let t = crate::workbook::tick();
                // ADR-0031 §8 item 3: counted on the copy's tree, not by a scan of its text
                change.added_shared_refs = crate::registry::shared_in_tree(doc)? as i64;
                crate::workbook::prof("copy: scan_sheet", t);
                format!("{}/sheet{{}}.xml", self.worksheet_dir())
            } else {
                numbered(&part)
            };
            copies.push(PartCopy {
                source: part,
                name,
                content_type,
                content,
            });
        }
        let t = crate::workbook::tick();
        let mut preview = RegistryPlan::new(&shadow.pkg);
        let (_, rid) = stage_copies(shadow, &mut preview, &source_part, copies.iter().cloned())?;
        shadow.stage_sheet_insertion(
            &mut change,
            new_name,
            position,
            sheet_id,
            SheetKind::Worksheet,
            &rid,
        )?;
        let book = shadow.workbook_part.clone();
        copy_local_names(
            &mut change,
            shadow,
            &book,
            source_index,
            position,
            &refs,
        )?;

        // Resolve copied local names and newly resolving references in the
        // post-insertion workbook. Previewing on a fork keeps ordinary
        // refusals on the live package byte-identical.
        for (part, doc) in &change.docs {
            preview.stage_part(&shadow.pkg, part, doc.clone())?;
        }
        for (part, bytes) in &change.bytes {
            preview.stage_part(&shadow.pkg, part, bytes.clone())?;
        }
        crate::workbook::prof("copy: stage preview+names", t);
        let t = crate::workbook::tick();
        // An unresolved reference can cease to be Everything after insertion,
        // including when a copied local name resolves to a constant.
        let formerly_everything: Vec<_> = shadow
            .dependents_of_seeds(&[], Vec::new())
            .formulas
            .into_iter()
            .filter_map(|id| shadow.census.get(id))
            .map(|cell| (cell.sheet + usize::from(cell.sheet >= position), cell.at))
            .collect();
        crate::workbook::prof("copy: formerly_everything", t);
        // ADR-0031 §8 item 4: the old sheets stay in place, shifted past the copy, which is new;
        // the fork and the live workbook take the narrowed rebuild with this map
        let old_of: Vec<Option<usize>> = (0..=shadow.sheets.len())
            .map(|i| match i.cmp(&position) {
                std::cmp::Ordering::Less => Some(i),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(i - 1),
            })
            .collect();
        // the mutant forgets the shift: the sheets past the copy keep their old index
        #[cfg(any(test, feature = "test-support"))]
        let old_of: Vec<Option<usize>> = if crate::mutant_hooks::on(crate::mutant_hooks::Hook::CopyNarrowUnshifted) {
            old_of.iter().enumerate().map(|(i, o)| o.map(|_| i.min(shadow.sheets.len() - 1))).collect()
        } else {
            old_of
        };
        // the preview's own parts (the workbook part): the copies are new parts, read as the
        // copy's sheet (`None` in the map) or by no census
        let preview_touched: std::collections::HashSet<String> =
            change.docs.keys().chain(change.bytes.keys()).cloned().collect();
        #[cfg(any(test, feature = "test-support"))]
        let (revs_before, no_views) = (shadow.census_revs(), std::collections::HashSet::new());
        let t = crate::workbook::tick();
        shadow.pkg.apply(preview)?;
        crate::workbook::prof("copy: preview apply", t);
        let t = crate::workbook::tick();
        shadow.rebuild_narrow(
            shadow.sheets.is_empty(),
            Some(crate::workbook::Narrow {
                old_of: &old_of,
                touched: &preview_touched,
                #[cfg(any(test, feature = "test-support"))]
                before: Some((&revs_before, &no_views)),
                rows: None,
            }),
        )?;
        crate::workbook::prof("copy: fork rebuild", t);
        let t = crate::workbook::tick();
        // #656 U6a: `invalidate` strips on the copy through its row index; it is the source's
        let source_now = source_index + usize::from(source_index >= position);
        if let Some(index) = copy_index(shadow, source_now, &source_part) {
            #[cfg(any(test, feature = "test-support"))]
            if VERIFY_COPY_INDEX.get() {
                let part = shadow.sheets[position].part.clone().expect("the copy is a worksheet");
                let built = crate::index::SheetIndex::build(shadow.pkg.xml_part(&part)?);
                assert_eq!(index.dump(), built.dump(), "#656 U6a: the copy's index taken from the source's is a fresh build");
            }
            shadow.indexes.insert(position, index);
        }
        crate::workbook::prof("copy: index", t);
        let t = crate::workbook::tick();
        let chain_changed = shadow
            .census
            .alive()
            .any(|(_, cell)| cell.sheet == position);
        let mut seeds = shadow.three_d_and_sheet_callers();
        seeds.extend(
            shadow
                .formulas_where(&super::grid::position_dependent)
                .into_iter()
                .filter(|id| {
                    shadow
                        .census
                        .get(*id)
                        .is_some_and(|cell| cell.sheet == position)
                }),
        );
        seeds.extend(
            formerly_everything
                .into_iter()
                .filter_map(|(sheet, at)| shadow.census.at(sheet, at)),
        );
        seeds.sort_unstable();
        seeds.dedup();
        let sheet_rect = Rect {
            sheet: position,
            r1: 0,
            c1: 0,
            r2: MAX_ROWS - 1,
            c2: MAX_COLS - 1,
        };
        crate::workbook::prof("copy: seeds", t);
        let t = crate::workbook::tick();
        let mut invalidated = shadow.invalidate(&mut change, &seeds, vec![sheet_rect], &[])?;
        crate::workbook::prof("copy: invalidate", t);
        // #656 U3: the copy adds no `si` or `xf` and only repeats ids the package already holds, so
        // both registries equal a fresh activation; the string registry's `refs` goes up by the
        // copy's `t="s"` cells less the stripped ones (`Change::refs_to_lower`). The new name and the
        // rewritten formulas are new text a style scan may read (`numFmtId='9'!A1`)
        let mut texts = vec![new_name];
        texts.extend(change.rewritten.iter().flat_map(|r| [r.before.as_str(), r.after.as_str()]));
        change.keep = Keep::ALL.unless_style_scan_text(&texts);
        let t = crate::workbook::tick();
        self.stage_shared_string_count(&mut change)?;
        crate::workbook::prof("copy: sst count", t);
        let t = crate::workbook::tick();

        let mut plan = RegistryPlan::new(&self.pkg);
        // #656 U4: the live plan is the copies' last use, so their trees move in
        let (copied, live_rid) = stage_copies(self, &mut plan, &source_part, copies)?;
        debug_assert_eq!(live_rid, rid);
        for rewrite in &mut change.rewritten {
            if let Some(destination) = copied.get(&rewrite.part) {
                rewrite.part = destination.clone();
            }
        }
        change.narrow = Some(old_of);
        let change = change.stage(&self.pkg, &mut plan)?;
        if chain_changed
            && self.policy != crate::CalcPolicy::Deferred
            && let Some(part) = &self.calc_chain
        {
            plan.remove_parts(&self.pkg, &[part.as_str()], &[REL_CALC_CHAIN])?;
        }
        crate::workbook::prof("copy: stage live plan", t);
        let t = crate::workbook::tick();
        let rewritten = self.finish(plan, change)?;
        crate::workbook::prof("copy: finish", t);
        self.comment_guids = std::mem::take(&mut shadow.comment_guids);
        self.comment_guids_scanned = shadow.comment_guids_scanned;
        self.vml_block_high = ids.vml_block();
        // StructuralCalc reports the surviving old sheets in pre-copy
        // coordinates, and the copy's own strips apart, in the new sheet's
        // coordinates (ADR-0031 §6.2): the copy plan strips them itself except
        // under `Deferred`, where only the record carries them.
        let mut copy_strips = Vec::new();
        invalidated.strips.retain_mut(|(sheet, at)| {
            if *sheet == position {
                copy_strips.push(*at);
                return false;
            }
            *sheet -= usize::from(*sheet > position);
            true
        });
        self.record_structural(invalidated, chain_changed, 0);
        if let Some(calc) = &mut self.structural_calc {
            calc.copy_strips = copy_strips;
        }
        Ok(StructuralEditReport {
            rewritten,
            removed: Vec::new(),
        })
    }
}

fn stage_copies(
    wb: &Workbook,
    plan: &mut RegistryPlan,
    worksheet: &str,
    copies: impl IntoIterator<Item = PartCopy>,
) -> Result<(BTreeMap<String, String>, String)> {
    let mut map = BTreeMap::new();
    for copy in copies {
        let name = plan.add_part(
            &wb.pkg,
            PartNameRequest::Numbered(copy.name),
            &copy.content_type,
            copy.content,
        )?;
        map.insert(copy.source, name);
    }
    // Relationship IDs are scoped to a source part. The original lexical
    // ID names map to the same names in the new relationship domains.
    let targets: Vec<_> = map
        .iter()
        .map(|(old, new)| (old.as_str(), new.as_str()))
        .collect();
    for (from, to) in &targets {
        plan.copy_relationships(&wb.pkg, from, to, &targets, &[])?;
    }
    let rid = plan.add_relationship(
        &wb.pkg,
        Some(&wb.workbook_part),
        REL_WORKSHEET,
        Target::Part(map[worksheet].clone()),
    )?;
    Ok((map, rid))
}

/// #656 U6a: the copy's row index, a clone of the source's. The copy's tree is a parse of the
/// source's current text with only attribute values and formula text patched, so its `sheetData`
/// and rows hold their items where the source tree does, unless an edit (or a rebase) left an
/// empty or two adjacent text items there, which the reparse drops or merges: `None` then (and
/// without a source index), and `ensure_index` builds it.
fn copy_index(wb: &Workbook, source: usize, part: &str) -> Option<crate::index::SheetIndex> {
    let index = wb.indexes.get(&source)?;
    let doc = wb.pkg.parsed_part(part)?;
    if let Some(sd) = crate::index::sheet_data(doc)
        && (!reparses_alike(sd) || !sd.elements().filter(|n| n.is(sml::Row::QNAME)).all(reparses_alike))
    {
        return None;
    }
    Some(index.clone())
}

/// No empty text item and no two text items in a row among the node's children: a reparse of its
/// text gives the same items.
fn reparses_alike(node: &ooxml_core::RawNode) -> bool {
    let mut after_text = false;
    node.children().iter().all(|item| {
        let ooxml_core::RawItem::Text(text) = item else {
            after_text = false;
            return true;
        };
        let alike = !after_text && !text.value().is_empty();
        after_text = true;
        alike
    })
}

/// The part's parsed tree when it is the package's original entry unedited: not dirty, not
/// detached, and parsed from this archive's entry (its source id is the part's `Original`
/// revision). Otherwise `None`, and the copy parses the current text (ADR-0031 §8 item 2, #654).
pub(crate) fn unedited_tree<'a>(pkg: &'a ooxml_core::Package, part: &str) -> Option<&'a XmlDocument> {
    #[cfg(any(test, feature = "test-support"))]
    if REUSE_TREE_OFF.get() {
        return None;
    }
    let doc = pkg.parsed_part(part)?;
    #[cfg(any(test, feature = "test-support"))]
    if crate::mutant_hooks::on(crate::mutant_hooks::Hook::CopyReusesEditedTree) {
        return Some(doc);
    }
    #[cfg(any(test, feature = "test-support"))]
    if crate::mutant_hooks::on(crate::mutant_hooks::Hook::CopyReusesCleanTree) {
        return (!doc.is_dirty()).then_some(doc);
    }
    let unedited = pkg.part_rev(part) == Some(ooxml_core::PartRev::Original(doc.source_id()));
    #[cfg(any(test, feature = "test-support"))]
    if unedited {
        REUSED_TREES.set(REUSED_TREES.get() + 1);
    }
    unedited.then_some(doc)
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// The old path: every copied part is parsed from its text (`OOXML_C2_OFF=1`).
    pub(crate) static REUSE_TREE_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How many parts the copies on this thread read from an unedited tree.
    pub(crate) static REUSED_TREES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// #656 U3: after every copy, the registries it kept are compared with a fresh activation
    /// (the measurements turn it off).
    pub(crate) static VERIFY_COPY_KEEP: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// #656 U6a: the copy's row index taken from the source's is compared with a fresh build (the
    /// measurements turn it off).
    pub(crate) static VERIFY_COPY_INDEX: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// A fresh activation's style registry, the workbook's own left in place.
#[cfg(any(test, feature = "test-support"))]
fn fresh_style_dump(wb: &mut Workbook) -> Option<String> {
    let kept = wb.registries.styles.take();
    let fresh = crate::registry::styles::Styles::activate(wb).ok().map(|s| s.dump());
    wb.registries.styles = kept;
    fresh
}

#[cfg(any(test, feature = "test-support"))]
impl Workbook {
    /// #656 U3: a kept string registry equals a fresh activation in full. A kept style registry's
    /// `max_ref` is a memo once writes used it (writes do not raise it), so the copy must leave a
    /// fresh activation as it was before; a registry that equalled one then equals one now.
    fn verify_copy_keep(&mut self, styles_before: Option<(String, Option<String>)>) {
        use crate::registry::strings::SharedStrings;
        if let Some(kept) = self.registries.strings.take() {
            let fresh = SharedStrings::activate(self).expect("a fresh string activation");
            assert_eq!(Some(kept.lookup_dump()), fresh.as_ref().map(SharedStrings::lookup_dump), "#656 U3: the kept string registry is a fresh activation's");
            self.registries.strings = Some(kept);
        }
        if let Some(kept) = self.registries.styles.as_ref().map(|s| s.dump()) {
            let (kept_before, fresh_before) = styles_before.expect("a kept style registry was active before the copy");
            assert_eq!(kept, kept_before, "#656 U3: the kept style registry is the one before the copy");
            let fresh = fresh_style_dump(self);
            assert_eq!(fresh, fresh_before, "#656 U3: the copy kept the style registry and changed what an activation finds");
            if fresh_before.as_ref() == Some(&kept_before) {
                assert_eq!(Some(kept), fresh, "#656 U3: the kept style registry is a fresh activation's");
            }
        }
    }
}

fn numbered(part: &str) -> String {
    let (dir, file) = part
        .rsplit_once('/')
        .map_or(("", part), |(dir, file)| (dir, file));
    let (stem, extension) = file
        .rsplit_once('.')
        .map_or((file, ""), |(stem, extension)| (stem, extension));
    let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let stem = if stem.is_empty() { "copy" } else { stem };
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    if extension.is_empty() {
        format!("{prefix}{stem}{{}}")
    } else {
        format!("{prefix}{stem}{{}}.{extension}")
    }
}

fn check_relationship_ids(wb: &Workbook, doc: &XmlDocument, part: &str) -> Result<()> {
    let rels = wb.pkg.relationships(part)?;
    for node in walk(doc.root()) {
        for attr in node.attrs() {
            let name = attr.name();
            if (name.ns() == R_NS || (name.ns() == OFFICE && name.local() == "relid"))
                && !attr.value().is_empty()
                && rels.by_id(attr.value()).is_none()
            {
                return Err(part_error(
                    part,
                    format!("unresolved relationship id {}", attr.value()),
                ));
            }
        }
    }
    Ok(())
}

fn copy_local_names(
    change: &mut Change,
    wb: &mut Workbook,
    part: &str,
    source: usize,
    destination: usize,
    refs: &References<'_>,
) -> Result<()> {
    let doc = change.doc(&mut wb.pkg, part)?;
    let serialized = doc.serialize();
    let parsed = XmlDocument::parse_with(serialized.as_bytes(), &wb.pkg.parse_options())?;
    let Some(names) = parsed
        .root()
        .elements()
        .find(|n| n.is(sml::DefinedNames::QNAME))
    else {
        return Ok(());
    };
    let from = if source >= destination {
        source + 1
    } else {
        source
    };
    let mut insert = String::new();
    for node in names
        .elements()
        .filter(|node| node.is(sml::DefinedName::QNAME))
    {
        if node
            .attr(QName::new("", "localSheetId"))
            .and_then(|s| s.trim().parse::<usize>().ok())
            != Some(from)
        {
            continue;
        }
        let before = node.text();
        let label = format!(
            "defined name {}",
            node.attr(QName::new("", "name")).unwrap_or_default()
        );
        let mut patches = Patches::default();
        patches.value(
            &parsed,
            node,
            Some("localSheetId"),
            &destination.to_string(),
            part,
        )?;
        if let Some(after) = refs.rewrite(part, &before, &label, true)? {
            patches.value(&parsed, node, None, &after, part)?;
            change.rewritten.push(super::RewrittenLocation {
                part: part.to_owned(),
                location: label,
                before: before.into_owned(),
                after,
            });
        }
        let span = node.span().expect("parsed child");
        for (range, _) in &mut patches.0 {
            range.start -= span.start;
            range.end -= span.start;
        }
        insert.push_str(&patches.apply(&serialized[span.start..span.end()]));
    }
    if !insert.is_empty() {
        let end = names
            .span()
            .and_then(|span| span.close)
            .expect("nonempty names")
            .0;
        let mut patched = serialized;
        patched.insert_str(end, &insert);
        change.docs.insert(
            part.to_owned(),
            XmlDocument::parse_with(patched.as_bytes(), &wb.pkg.parse_options())?,
        );
    }
    Ok(())
}

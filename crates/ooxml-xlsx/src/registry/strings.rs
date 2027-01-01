//! The shared-string registry (ADR-0006 §4).
//!
//! - Activated by the first shared-string write in a workbook that has a
//!   `sharedStrings.xml` part; without one, strings stay inline (§4.6).
//! - Append-only: a new string is a new last `si`.
//! - Exact-form reuse: an existing `si` whose bytes are exactly what would
//!   be appended is reused; rich and phonetic items never match.
//! - `uniqueCount` = entries; `count` = `t="s"` cells in every sheet part
//!   the census scans (worksheets, macro sheets, dialog sheets; review n1),
//!   counted at activation and kept current by every later write. An
//!   absent attribute stays absent.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use ooxml_core::{ChildOf, ElementSpec, LensMut, Package, PartNameRequest, QName, RawItem, RawNode, RegistryPlan, Target, XmlDocument, value::{parse_i64, parse_u32}};
use ooxml_core::name::{XMLNS_NS, XML_SPACE};
use ooxml_schema::sml;

use super::format::{Font, Underline};
use super::{Table, census_sheet_parts, current_document, render, scan_sheet};
use crate::error::{Error, Result};
use crate::registry::text_memo::TextMemo;
use crate::workbook::Workbook;

/// The registry state.
#[derive(Clone, Debug)]
pub struct SharedStrings {
    pub(crate) part: String,
    prefix: Option<String>,
    entries: u32,
    reuse: HashMap<String, u32>,
    /// `t="s"` cells in the workbook.
    pub(crate) refs: i64,
    has_count: bool,
    has_unique: bool,
    /// `check_insertable` passed for this table; apply only appends `si`, so it stays true (#984).
    pub(crate) insertable: std::cell::Cell<bool>,
}

#[cfg(any(test, feature = "test-support"))]
impl SharedStrings {
    /// A reverse-lookup entry no item has (oracle 13's mutant).
    pub(crate) fn poison_lookup(&mut self) {
        self.reuse.insert("<si><t>poison</t></si>".to_owned(), self.entries + 7);
    }

    /// The whole state, the reverse lookup sorted (oracle 13 compares it directly).
    pub fn lookup_dump(&self) -> String {
        let mut reuse: Vec<_> = self.reuse.iter().collect();
        reuse.sort();
        format!(
            "{} {:?} {} {} {} {} {reuse:?}",
            self.part, self.prefix, self.entries, self.refs, self.has_count, self.has_unique
        )
    }
}

/// One run of a rich string: its font (`None` = no `rPr`) and its text,
/// already `_xHHHH_`-escaped.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RichRun {
    pub(crate) font: Option<Font>,
    pub(crate) escaped: String,
    /// The [`crate::DeclaredFont::fields`] bits that decide which of `font`'s `name`, `size`,
    /// `condense` and `extend` are written (`u8::MAX`: all, as a full [`Font`]; ADR-0039 RT).
    pub(crate) fields: u8,
}

/// The content of a new `si` (ADR-0006 §4.2): plain text or runs. The two
/// never collide: their canonical bytes differ (`si/t` against `si/r`).
#[derive(Clone, Debug)]
pub(crate) enum SiContent {
    Plain(String),
    Rich(Vec<RichRun>),
}

/// What one string write does to the registry.
#[derive(Clone, Debug)]
pub(crate) struct StringPlan {
    pub(crate) index: u32,
    /// The canonical bytes, when a new `si` is appended.
    append: Option<String>,
    content: SiContent,
    pub(crate) decoded: String,
}

impl StringPlan {
    pub(crate) fn reservation(&self) -> Option<(String, u32)> {
        self.append.as_ref().map(|key| (key.clone(), self.index))
    }

    pub(crate) fn will_append(&self) -> bool {
        self.append.is_some()
    }
}

// (full insertability checks, tail appends) on this thread, to pin the #984 speed-up in tests.
#[cfg(test)]
thread_local!(pub(crate) static COUNTS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) });

/// Where `insert::<si>()` would place a new `si`, found from the tail (the first listed child
/// after the last `si`), or `None` when the tail is not simple (then the lens scans).
fn append_index(table: &RawNode) -> Option<usize> {
    use ooxml_core::Content;
    let Content::Slots(slots) = <sml::SharedStringTable as ElementSpec>::CONTENT else { return None };
    let slot = slots.iter().position(|s| s.names.contains(&sml::SharedStringItem::QNAME))?;
    let mut at = table.children().len();
    for (i, item) in table.children().iter().enumerate().rev() {
        let Some(n) = item.as_element() else { continue };
        let mut ranks = slots.iter().enumerate().filter(|(_, s)| s.names.iter().any(|x| n.is(*x))).map(|(i, _)| i);
        match (ranks.next(), ranks.next()) {
            (Some(r), None) if r == slot => return Some(at),
            (Some(r), None) if r > slot => at = i,
            (None, _) if slots.iter().all(|s| s.wildcard.is_none()) => {}
            _ => return None,
        }
    }
    Some(at)
}

fn build_si(parent: &mut LensMut<'_, sml::SharedStringTable>, content: &SiContent) -> Result<()> {
    let mut si = match append_index(parent.node()) {
        Some(at) => {
            #[cfg(test)]
            COUNTS.with(|c| c.set((c.get().0, c.get().1 + 1)));
            parent.insert_at::<sml::SharedStringItem>(at)?
        }
        None => parent.insert::<sml::SharedStringItem>()?,
    };
    match content {
        SiContent::Plain(escaped) => {
            si.insert::<sml::Text>()?.set_text(escaped)?;
        }
        SiContent::Rich(runs) => {
            for r in runs {
                build_run(&mut si, r)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn render_rich_item(runs: Vec<RichRun>) -> Result<String> {
    render::<sml::SharedStringTable>(None, |parent| build_si(parent, &SiContent::Rich(runs)))
}

pub(crate) fn render_inline_rich(runs: &[RichRun]) -> Result<String> {
    render::<sml::Cell>(None, |parent| {
        let mut inline = parent.insert::<sml::InlineString>()?;
        for run in runs {
            build_run(&mut inline, run)?;
        }
        Ok(())
    })
}

/// Appends one `r` (with `rPr` when the run has a font, then `t`) under
/// `si` or `is`.
pub(crate) fn build_run<P>(parent: &mut LensMut<'_, P>, run: &RichRun) -> Result<()>
where
    P: ElementSpec,
    sml::Run: ChildOf<P>,
{
    let mut r = parent.insert::<sml::Run>()?;
    if let Some(f) = &run.font {
        build_rpr(&mut r, f, run.fields)?;
    }
    r.insert::<sml::Text>()?.set_text(&run.escaped)?;
    Ok(())
}

/// The run properties of a font (`CT_RPrElt`), in Excel's and
/// rust_xlsxwriter's order: `b`, `i`, `strike`, `condense`, `extend`, `u`,
/// `vertAlign`, `sz`, `color`, `rFont`, `family`, `charset`, `scheme`.
fn build_rpr(r: &mut LensMut<'_, sml::Run>, f: &Font, fields: u8) -> Result<()> {
    use super::read::{DECLARED_FONT_CONDENSE, DECLARED_FONT_EXTEND, DECLARED_FONT_NAME, DECLARED_FONT_SIZE};
    let mut p = r.insert::<sml::RunProperties>()?;
    let val = QName::new("", "val");
    if f.bold {
        p.insert::<sml::Bold>()?;
    }
    if f.italic {
        p.insert::<sml::Italic>()?;
    }
    if f.strike {
        p.insert::<sml::Strike>()?;
    }
    if f.condense && fields & DECLARED_FONT_CONDENSE != 0 {
        p.insert::<sml::Condense>()?;
    }
    if f.extend && fields & DECLARED_FONT_EXTEND != 0 {
        p.insert::<sml::Extend>()?;
    }
    if let Some(u) = f.underline {
        let mut e = p.insert::<sml::Underline>()?;
        match u {
            Underline::Single => {}
            Underline::Double => e.set_attr(val, "double")?,
            Underline::SingleAccounting => e.set_attr(val, "singleAccounting")?,
            Underline::DoubleAccounting => e.set_attr(val, "doubleAccounting")?,
        }
    }
    if let Some(v) = f.vert_align {
        p.insert::<sml::VerticalTextAlignment>()?.set_attr(val, v.as_str())?;
    }
    if fields & DECLARED_FONT_SIZE != 0 {
        p.insert::<sml::FontSize>()?.set_attr(val, &f.size.to_string())?;
    }
    if let Some(c) = &f.color {
        let mut e = p.insert::<sml::Color>()?;
        for (k, v) in c.attrs() {
            e.set_attr(QName::new("", k), &v)?;
        }
    }
    if fields & DECLARED_FONT_NAME != 0 {
        p.insert::<sml::RunFont>()?.set_attr(val, &f.name)?;
    }
    if let Some(fam) = f.family {
        p.insert::<sml::FontFamily>()?.set_attr(val, &fam.to_string())?;
    }
    if let Some(cs) = f.charset {
        p.insert::<sml::RunPropertyCharSet>()?.set_attr(val, &cs.to_string())?;
    }
    if let Some(sc) = &f.scheme {
        p.insert::<sml::FontScheme>()?.set_attr(val, sc)?;
    }
    Ok(())
}

impl SharedStrings {
    pub(crate) fn is_empty(&self) -> bool {
        self.entries == 0 && self.refs == 0
    }

    /// Activates the registry if the workbook has a shared-string part, reading every sheet.
    #[cfg(any(test, feature = "test-support"))]
    pub fn activate(wb: &mut Workbook) -> Result<Option<SharedStrings>> {
        Self::activate_with(wb, false)
    }

    /// [`Self::activate`]; with `memo`, a census sheet takes its `t="s"` count from the
    /// workbook's text memo ([`shared_now`]); any other sheet is read as before. In tests
    /// (`VERIFY_SST_SCAN`, on by default) a result that used a non-empty memo is compared with an
    /// activation that reads every sheet.
    pub fn activate_with(wb: &mut Workbook, memo: bool) -> Result<Option<SharedStrings>> {
        let m = memo.then(|| std::mem::take(&mut wb.text_memo));
        let out = Self::activate_inner(wb, m.as_ref());
        #[cfg(any(test, feature = "test-support"))]
        let verify = m.as_ref().is_some_and(|m| !m.is_empty());
        if let Some(m) = m {
            wb.text_memo = m;
        }
        #[cfg(any(test, feature = "test-support"))]
        if verify && VERIFY_SST_SCAN.get() {
            let full = Self::activate_inner(wb, None);
            let dump = |r: &Result<Option<SharedStrings>>| match r {
                Ok(reg) => Ok(reg.as_ref().map(SharedStrings::lookup_dump)),
                Err(e) => Err(format!("{e:?}")),
            };
            assert_eq!(dump(&out), dump(&full), "the sst registry from the open's counts differs from a scan of every sheet");
        }
        out
    }

    fn activate_inner(wb: &mut Workbook, memo: Option<&TextMemo>) -> Result<Option<SharedStrings>> {
        let rels = wb.pkg.relationships(&wb.workbook_part)?;
        let Some(part) = rels
            .by_type(crate::workbook::REL_SHARED_STRINGS)
            .next()
            .and_then(|r| rels.resolve(r))
            .filter(|p| wb.pkg.contains(p))
        else {
            return Ok(None);
        };
        let mut refs = 0i64;
        for p in census_sheet_parts(wb) {
            refs += match memo.and_then(|m| shared_now(m, wb, &p)) {
                Some(n) => {
                    #[cfg(any(test, feature = "test-support"))]
                    SST_SCAN_HITS.set(SST_SCAN_HITS.get() + 1);
                    n
                }
                None => {
                    // #656 U1: a tree the census walks is walked here too; nothing goes into the memo
                    let (n, _walked) = super::shared_in_part(&wb.pkg, &p)?;
                    #[cfg(any(test, feature = "test-support"))]
                    if !_walked {
                        crate::read_counts::note(crate::read_counts::Read::SstSheet);
                    }
                    n
                }
            } as i64;
        }
        let doc = current_document(wb.pkg.xml_part(&part)?)?;
        let root = doc.root();
        if !root.is(sml::SharedStringTable::QNAME) {
            return Err(Error::Malformed(format!("{part}: root is not sst")));
        }
        let t = Table::read(&doc, Some(root), sml::SharedStringItem::QNAME);
        if t.has_ac {
            // indices behind an mc:AlternateContent depend on the reader
            return Err(ooxml_core::Error::UnresolvedSibling(sml::SharedStringTable::QNAME).into());
        }
        Ok(Some(SharedStrings {
            prefix: root.name().prefix().map(str::to_owned),
            entries: t.count,
            reuse: std::sync::Arc::unwrap_or_clone(t.reuse),
            refs,
            has_count: root.attr(QName::new("", "count")).is_some(),
            has_unique: root.attr(QName::new("", "uniqueCount")).is_some(),
            insertable: std::cell::Cell::new(false),
            part,
        }))
    }

    /// Plans one plain string (already `_xHHHH_`-escaped).
    pub(crate) fn plan(&self, escaped: &str, decoded: &str) -> Result<StringPlan> {
        self.plan_content(SiContent::Plain(escaped.into()), decoded)
    }

    /// Plans one string, plain or rich. An existing `si` is reused only if
    /// its bytes are exactly the canonical form of `content` (§4.3).
    pub(crate) fn plan_content(&self, content: SiContent, decoded: &str) -> Result<StringPlan> {
        let key = render::<sml::SharedStringTable>(self.prefix.as_deref(), |p| build_si(p, &content))?;
        if let Some(&i) = self.reuse.get(&key) {
            return Ok(StringPlan { index: i, append: None, content, decoded: decoded.into() });
        }
        Ok(StringPlan { index: self.entries, append: Some(key), content, decoded: decoded.into() })
    }

    /// Assigns new slots in write order and reuses earlier batch appends.
    pub(crate) fn reserve(&self, plan: &mut StringPlan, appends: &mut HashMap<String, u32>) {
        if let Some(key) = &plan.append {
            if let Some(&index) = appends.get(key) {
                plan.index = index;
                plan.append = None;
            } else {
                plan.index = self.entries + appends.len() as u32;
                appends.insert(key.clone(), plan.index);
            }
        }
    }

    /// Applies a plan and a change in the number of `t="s"` cells. Called
    /// from the apply phase; a failure poisons the workbook.
    pub(crate) fn apply(wb: &mut Workbook, plans: &[StringPlan], refs_delta: i64, refs_changed: bool) -> Result<()> {
        if plans.is_empty() && !refs_changed {
            return Ok(());
        }
        let Some(mut reg) = wb.registries.strings.take() else { return Ok(()) };
        let result = (|| -> Result<()> {
            let doc = wb.pkg.xml_part_mut(&reg.part)?;
            let mut sst = doc.lens_mut::<sml::SharedStringTable>()?;
            for p in plans {
                let key = p.append.as_ref().expect("new shared string");
                debug_assert_eq!(p.index, reg.entries);
                build_si(&mut sst, &p.content)?;
                reg.reuse.insert(key.clone(), reg.entries);
                reg.entries += 1;
                if let Some(cache) = wb.shared_strings.as_mut() {
                    cache.push(p.decoded.clone());
                }
            }
            if !plans.is_empty() && reg.has_unique {
                sst.set_attr(QName::new("", "uniqueCount"), &reg.entries.to_string())?;
            }
            reg.refs += refs_delta;
            if reg.has_count {
                sst.set_attr(QName::new("", "count"), &reg.refs.max(0).to_string())?;
            }
            Ok(())
        })();
        wb.registries.strings = Some(reg);
        result
    }
}

/// The `t="s"` count `scan_sheet` would read of census sheet `name` now, from the text memo
/// (ADR-0032 §5): the entry's count when the part's current text has one (a raw part or a clean
/// tree), the count from the edits when it is a dirty tree whose source has one; `None` (read the
/// part) otherwise.
pub(crate) fn shared_now(memo: &TextMemo, wb: &Workbook, name: &str) -> Option<u64> {
    if let Some(e) = memo.current(&wb.pkg, name) {
        return e.shared;
    }
    let doc = wb.pkg.parsed_part(name)?;
    let n = memo.source(&wb.pkg, name)?.shared?;
    #[cfg(any(test, feature = "test-support"))]
    if crate::mutant_hooks::on(crate::mutant_hooks::Hook::SstScanReusesEdited) {
        return Some(n);
    }
    edited_shared(doc, n)
}

/// The `t="s"` count a `scan_sheet` of an edited tree's serialization reads, from `source_count`
/// (that scan of the tree's source) and the edits, as the style delta follows the serializer
/// (ADR-0024, "the style refresh of an edited sheet"): the output is the source's verbatim spans
/// and the re-rendered nodes, so its count is the source's, minus what the source had in the text
/// the serializer no longer writes (a re-rendered node's old tag, the gaps of a dirty node's
/// content), plus the re-rendered SML `c` nodes with `t="s"`; only cells at `sheetData/row/c`
/// count, as in `scan_sheet` (#721). `None` (read the whole part) when a
/// namespace binding could differ or cannot be told without a reader (a declaration on a
/// re-rendered tag or in removed text, a prefixed `c` in removed text), a child is out of source
/// order, outside its parent's content or under a created parent (a copy or a move), or the
/// removed text cannot be read.
pub(crate) fn edited_shared(doc: &XmlDocument, source_count: u64) -> Option<u64> {
    let mut d = SharedDelta::default();
    d.walk(doc.source(), doc.root(), "", Some(0));
    #[cfg(any(test, feature = "test-support"))]
    if crate::mutant_hooks::on(crate::mutant_hooks::Hook::SstDeltaIgnoresRemoved) {
        d.removed = 0;
    }
    if d.opaque {
        return None;
    }
    (source_count + d.added).checked_sub(d.removed)
}

/// What [`edited_shared`] collects.
#[derive(Default)]
struct SharedDelta {
    added: u64,
    removed: u64,
    opaque: bool,
}

/// Whether `node` is an SML `c` with an unprefixed `t` that trims to `s`, as `scan_sheet` reads it.
fn is_shared_cell(node: &RawNode) -> bool {
    node.name().ns() == crate::SML_NS && node.name().local() == "c" && node.attr(QName::new("", "t")).is_some_and(|t| t.trim() == "s")
}

/// The level on the root/`sheetData`/`row`/`c` path of an element at `level + 1` named `ns`
/// `local` (`None`: off the path, where no `t="s"` counts).
fn path_level(level: Option<u8>, ns: &str, local: &str) -> Option<u8> {
    // the mutant: every SML `c` is a cell, wherever it is
    #[cfg(any(test, feature = "test-support"))]
    if crate::mutant_hooks::on(crate::mutant_hooks::Hook::SstDeltaAnyDepth) {
        return Some(if ns == crate::SML_NS && local == "c" { 3 } else { 2 });
    }
    let next = match level? {
        0 => "sheetData",
        1 => "row",
        2 => "c",
        _ => return None,
    };
    (ns == crate::SML_NS && local == next).then_some(level? + 1)
}

impl SharedDelta {
    /// `node` is written by the serializer and is not a verbatim span; `outer` is the default
    /// namespace in scope at its tag; `level` is its place on the root/`sheetData`/`row`/`c`
    /// path (`Some(3)`: a cell that counts).
    fn walk(&mut self, src: &str, node: &RawNode, outer: &str, level: Option<u8>) {
        let cell = level == Some(3);
        let span = node.span();
        let rerender = node.own_dirty() || span.is_none_or(|s| s.close.is_none() && !node.children().is_empty());
        if rerender {
            self.opaque |= node.attrs().iter().any(|a| a.name().is_namespace_declaration());
            self.added += u64::from(cell && is_shared_cell(node));
            if let Some(s) = span {
                let tag = &src[s.start..s.open_end];
                self.opaque |= tag.contains("xmlns");
                self.old_tag(tag, node, cell);
            }
        }
        if node.is_deferred() {
            return;
        }
        // the default namespace of the content: the node's own declaration (the source's: a
        // re-rendered tag with one is opaque) or the one it is in
        let inner = node
            .attrs()
            .iter()
            .find(|a| a.name().is_namespace_declaration() && a.name().declared_prefix().is_none())
            .map_or(outer, |a| a.value());
        let content = node.content_span();
        let mut at = content.as_ref().map_or(0, |c| c.start);
        let mut keep = |this: &mut Self, r: Range<usize>| {
            let Some(c) = &content else {
                // source text under a created parent: a copy or a move
                this.opaque = true;
                return;
            };
            if r.start < at || r.end > c.end {
                this.opaque = true;
                return;
            }
            if r.start > at {
                this.removed_text(&src[at..r.start], inner, level);
            }
            at = r.end;
        };
        for item in node.children() {
            match item {
                RawItem::Element(c) => match c.span() {
                    Some(cs) if !c.subtree_dirty() => keep(self, cs.start..cs.end()),
                    cs => {
                        if let Some(cs) = cs {
                            keep(self, cs.start..cs.end());
                        }
                        self.walk(src, c, inner, path_level(level, c.name().ns(), c.name().local()));
                    }
                },
                RawItem::Text(t) => {
                    if let Some(r) = t.span() {
                        keep(self, r);
                    }
                }
                _ => {}
            }
        }
        if let Some(c) = content
            && at < c.end
        {
            self.removed_text(&src[at..c.end], inner, level);
        }
    }

    /// The source tag of a re-rendered node: the same element (its qualified name, bound as now).
    fn old_tag(&mut self, tag: &str, node: &RawNode, cell: bool) {
        use quick_xml::events::Event;
        let mut reader = quick_xml::Reader::from_str(tag);
        reader.config_mut().check_end_names = false;
        let Ok(Event::Start(e) | Event::Empty(e)) = reader.read_event() else {
            self.opaque = true;
            return;
        };
        let name = node.name();
        let qname = e.name().into_inner();
        let same = match name.prefix() {
            Some(p) => qname.strip_prefix(p).and_then(|r| r.strip_prefix(':')) == Some(name.local()),
            None => qname == name.local(),
        };
        if !same {
            self.opaque = true;
        } else if cell {
            self.count_t(&e);
        }
    }

    /// Source content the serializer no longer writes, in default namespace `default`, of a node
    /// at `level` on the root/`sheetData`/`row`/`c` path: only the cells on that path count.
    fn removed_text(&mut self, text: &str, default: &str, level: Option<u8>) {
        use quick_xml::events::Event;
        // off the path (or in a cell) no `c` counts, and a declaration binds only inside it
        if level.is_none_or(|l| l >= 3) || !text.contains('<') {
            return;
        }
        // a declaration in removed text could have bound what it held
        if text.contains("xmlns") {
            self.opaque = true;
            return;
        }
        let mut reader = quick_xml::Reader::from_str(text);
        reader.config_mut().check_end_names = false;
        // the path levels of the open elements of `text`
        let mut open: Vec<Option<u8>> = Vec::new();
        loop {
            let ev = reader.read_event();
            match ev {
                Ok(Event::Start(ref e) | Event::Empty(ref e)) => {
                    let parent = open.last().copied().unwrap_or(level);
                    let local = e.local_name().into_inner();
                    // what the element would be on the path, were it SML
                    let candidate = path_level(parent, crate::SML_NS, local);
                    if candidate.is_some() && e.name().prefix().is_some() {
                        self.opaque = true;
                        return;
                    }
                    let at = candidate.filter(|_| default == crate::SML_NS);
                    if at == Some(3) {
                        self.count_t(e);
                    }
                    if matches!(ev, Ok(Event::Start(_))) {
                        open.push(at);
                    }
                }
                Ok(Event::End(_)) => {
                    if open.pop().is_none() {
                        self.opaque = true;
                        return;
                    }
                }
                Ok(Event::Eof) => return,
                Ok(_) => {}
                Err(_) => {
                    self.opaque = true;
                    return;
                }
            }
        }
    }

    /// Counts a removed SML `c` tag whose unprefixed `t` trims to `s`, as `scan_sheet` does.
    fn count_t(&mut self, e: &quick_xml::events::BytesStart<'_>) {
        for a in e.attributes().with_checks(true) {
            let Ok(a) = a else {
                self.opaque = true;
                return;
            };
            if a.key.prefix().is_some() || a.key.local_name().into_inner() != "t" {
                continue;
            }
            match a.normalized_value(quick_xml::XmlVersion::Implicit1_0) {
                Ok(v) => self.removed += u64::from(v.trim() == "s"),
                Err(_) => self.opaque = true,
            }
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Tests: [`SharedStrings::activate_with`] compares an activation that took the open's
    /// counts with one that reads every sheet and panics on a difference.
    pub static VERIFY_SST_SCAN: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Census sheets whose `t="s"` count an activation took from the open's counts, on this thread.
    pub static SST_SCAN_HITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Tests: [`Workbook::base_counts`] compares the counts it took from the style scan with
    /// [`Workbook::base_sst_counts`] (a scan of every sheet) and panics on a difference.
    pub static VERIFY_OPEN_COUNTS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Census sheets whose `t="s"` count was taken from the style scan, on this thread.
    pub static SHARED_HITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The Base `sst` counts for R4 compaction, taken at Journal open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseSstCounts {
    /// `si` items in the Base: session items start at this index.
    pub(crate) entries: u32,
    /// `t="s"` cells in the Base: the base of the running delta.
    pub(crate) refs: i64,
    /// The Base's `@count` value. `None` iff the Base's `sst` has no
    /// `@count`; an unparsable value reads as `refs` (as if well-formed:
    /// the sequential side repairs it to the counted refs on write).
    pub(crate) count: Option<i64>,
    /// Whether the Base's `uniqueCount` agrees with its item count (or is
    /// absent): `uniqueCount` is truth-anchored, so only an accurate Base
    /// goes back to its node. An unparsable value counts as inaccurate.
    pub(crate) unique_accurate: bool,
}

impl Workbook {
    /// Counts the Base `sst` without activating the registry: the `si`
    /// items, the `t="s"` cells over every census sheet part, and the
    /// `@count` value. `None` when the workbook has no shared-string part.
    /// Parsing alone never changes the saved output.
    // Tests only: the Journal takes these counts through `base_counts`, which compares with this.
    #[cfg(any(test, feature = "test-support"))]
    pub fn base_sst_counts(&mut self) -> Result<Option<BaseSstCounts>> {
        self.sst_counts_with(None)
    }

    /// [`Self::base_style_counts`] then [`Self::base_sst_counts`], reading each census sheet
    /// once (ADR-0024, "the open reads each census sheet once for both registries"): an inactive
    /// style registry is activated with the text memo, which records the `t="s"` count its
    /// `scan_sheet` read of each census sheet, and the counts are taken from the memo
    /// ([`shared_now`]) instead of reading and scanning the sheet again. The values, and the error
    /// of the first failing step, are those of the two calls.
    pub fn base_counts(&mut self) -> Result<(crate::registry::styles::BaseStyleCounts, Option<BaseSstCounts>)> {
        // what `styles()` does first, so a poisoned workbook fails as `base_style_counts` would
        self.check_poisoned()?;
        if self.registries.styles.is_none() {
            let (st, _) = crate::registry::styles::Styles::activate_with(self, true)?;
            self.registries.styles = Some(st);
        }
        let styles = self.base_style_counts()?;
        let memo = std::mem::take(&mut self.text_memo);
        let sst = self.sst_counts_with(Some(&memo));
        #[cfg(any(test, feature = "test-support"))]
        let verify = !memo.is_empty() && VERIFY_OPEN_COUNTS.get();
        self.text_memo = memo;
        let sst = sst?;
        #[cfg(any(test, feature = "test-support"))]
        if verify {
            assert_eq!(sst, self.base_sst_counts()?, "the sst counts from the style scan differ from a scan of every sheet");
        }
        Ok((styles, sst))
    }

    /// [`Self::base_sst_counts`]; a census sheet takes its count from `memo` ([`shared_now`]).
    fn sst_counts_with(&mut self, memo: Option<&TextMemo>) -> Result<Option<BaseSstCounts>> {
        let rels = self.pkg.relationships(&self.workbook_part)?;
        let Some(part) = rels
            .by_type(crate::workbook::REL_SHARED_STRINGS)
            .next()
            .and_then(|r| rels.resolve(r))
            .filter(|p| self.pkg.contains(p))
        else {
            return Ok(None);
        };
        let mut refs = 0i64;
        for p in census_sheet_parts(self) {
            refs += match memo.and_then(|m| shared_now(m, self, &p)) {
                Some(n) => {
                    #[cfg(any(test, feature = "test-support"))]
                    SHARED_HITS.set(SHARED_HITS.get() + 1);
                    n
                }
                None => {
                    // #656 U1: a tree the census walks is walked here too; nothing goes into the memo
                    let (n, _walked) = super::shared_in_part(&self.pkg, &p)?;
                    #[cfg(any(test, feature = "test-support"))]
                    if !_walked {
                        crate::read_counts::note(crate::read_counts::Read::SstSheet);
                    }
                    n
                }
            } as i64;
        }
        let doc = self.pkg.xml_part(&part)?;
        let root = doc.root();
        if !root.is(sml::SharedStringTable::QNAME) {
            return Err(Error::Malformed(format!("{part}: root is not sst")));
        }
        let entries = root.elements().filter(|e| e.is(sml::SharedStringItem::QNAME)).count() as u32;
        let count = root.attr(QName::new("", "count")).map(|v| parse_i64(v).unwrap_or(refs));
        let unique_accurate =
            root.attr(QName::new("", "uniqueCount")).is_none_or(|v| parse_i64(v) == Some(entries as i64));
        Ok(Some(BaseSstCounts { entries, refs, count, unique_accurate }))
    }

    /// The Base counts of the output the shadow is about to write, right after
    /// [`Self::compact_sst`]: what [`Self::base_sst_counts`] would read from
    /// the output, taken from the registry's running count of `t="s"` cells
    /// instead of a scan of every sheet (ADR-0024 C6c, decision 1). `before` is
    /// the Base's own counts, which stand when no registry was activated (no
    /// session write could have used the part).
    pub(crate) fn sst_counts_after_compaction(&mut self, before: &BaseSstCounts) -> Result<BaseSstCounts> {
        let Some(reg) = self.registries.strings.as_ref() else { return Ok(*before) };
        let (part, refs) = (reg.part.clone(), reg.refs);
        let doc = self.pkg.xml_part(&part)?;
        let root = doc.root();
        if !root.is(sml::SharedStringTable::QNAME) {
            return Err(Error::Malformed(format!("{part}: root is not sst")));
        }
        let entries = root.elements().filter(|e| e.is(sml::SharedStringItem::QNAME)).count() as u32;
        let count = root.attr(QName::new("", "count")).map(|v| parse_i64(v).unwrap_or(refs));
        let unique_accurate =
            root.attr(QName::new("", "uniqueCount")).is_none_or(|v| parse_i64(v) == Some(entries as i64));
        Ok(BaseSstCounts { entries, refs, count, unique_accurate })
    }

    /// R4 `sst` compaction (ADR-0024 C4) on the shadow: drops the session
    /// `si` items no `t="s"` cell references and renumbers the survivors
    /// canonically — appended after the Base's items in first-reference
    /// order over the sheets in workbook order — rewriting the `v` of the
    /// cells that use them and rebuilding the reverse lookup, so the shadow
    /// keeps the output's numbering after the save. Base items keep their
    /// numbers and are never dropped, referenced or not; only `v` at or
    /// above the Base's item count is ever rewritten. `uniqueCount` is the
    /// item count (an absent attribute stays absent, as on `main`);
    /// `@count` is the Base's count plus the change in `t="s"` cells,
    /// counted over every sheet (the oracle's own formula; the running
    /// `refs` is cross-checked, not trusted). When no session item
    /// survives and the change is back to zero, the part goes back to its
    /// Base node, clean, and raw-copies on save.
    ///
    /// A structural op resets the registries, so an inactive registry is
    /// re-activated here: session items cannot survive it. Activation fails
    /// only on a part no session write could have used (then nothing
    /// compacts, and the part keeps its bytes). Cells with an unparsable or
    /// out-of-range `v` reference nothing and keep their bytes. The element
    /// and lens ops below cannot fail: paths and indices come from the live
    /// tree in this call, and attribute and text values are writer-produced
    /// digits.
    // The Journal's Commit (J1) is the first caller.
    #[cfg(any(test, feature = "test-support"))]
    #[cfg_attr(not(test), expect(dead_code, reason = "only the library's own unit tests call it"))]
    pub(crate) fn compact_sst(&mut self, base: &BaseSstCounts) -> Result<()> {
        self.compact_sst_with(base, false)
    }

    /// [`Self::compact_sst`]; with `memo`, an activation it runs takes the text memo's
    /// per-sheet `t="s"` counts ([`SharedStrings::activate_with`]).
    pub(crate) fn compact_sst_with(&mut self, base: &BaseSstCounts, memo: bool) -> Result<()> {
        if self.registries.strings.is_none() {
            match SharedStrings::activate_with(self, memo) {
                Ok(reg) => self.registries.strings = reg,
                Err(_) => {
                    // No session write could have used this part (any string
                    // write would have activated it first and hit the same
                    // error), so when it parses it holds no session item.
                    debug_assert!({
                        let part = self
                            .pkg
                            .relationships(&self.workbook_part)
                            .ok()
                            .and_then(|rels| {
                                rels.by_type(crate::workbook::REL_SHARED_STRINGS)
                                    .next()
                                    .and_then(|r| rels.resolve(r))
                            })
                            .filter(|p| self.pkg.contains(p));
                        part.is_none_or(|part| {
                            self.pkg.xml_part(&part).map_or(true, |doc| {
                                doc.root().elements().filter(|e| e.is(sml::SharedStringItem::QNAME)).count()
                                    <= base.entries as usize
                            })
                        })
                    });
                    return Ok(());
                }
            }
        }
        let Some(mut reg) = self.registries.strings.take() else { return Ok(()) };
        let t = crate::workbook::tick();
        let result = self.compact_sst_inner(base, &mut reg);
        crate::workbook::prof("R4: sst walk", t);
        self.registries.strings = Some(reg);
        result
    }

    /// The `t="s"` cells of every sheet, counted directly (R4's own count;
    /// ADR-0024 §7.1: `sst_cells_removed` is cross-checked against it).
    #[cfg(any(test, feature = "test-support"))]
    pub fn count_shared_cells(&mut self) -> Result<i64> {
        let mut n = 0;
        for part in census_sheet_parts(self) {
            let doc = self.pkg.xml_part(&part)?;
            for data in doc.root().elements().filter(|d| d.is(sml::SheetData::QNAME)) {
                for row in data.elements().filter(|r| r.is(sml::Row::QNAME)) {
                    n += row
                        .elements()
                        .filter(|c| c.is(sml::Cell::QNAME))
                        .filter(|c| c.attr(sml::Cell::ATTR_T).is_some_and(|t| t.trim() == "s"))
                        .count() as i64;
                }
            }
        }
        Ok(n)
    }

    fn compact_sst_inner(&mut self, base: &BaseSstCounts, reg: &mut SharedStrings) -> Result<()> {
        // Session items only append, and nothing adds `@count`.
        debug_assert!(base.entries <= reg.entries, "the Base cannot hold more items");
        debug_assert_eq!(reg.has_count, base.count.is_some(), "the Base decides `@count`");
        // Referenced session items in first-reference order, with the cells
        // to rewrite per part. Base items keep their numbers whatever they
        // reference, so only `v` at or above the Base's count is recorded.
        let mut order: Vec<u32> = Vec::new();
        let mut seen: HashSet<u32> = HashSet::new();
        let mut counted = 0i64;
        // A sheet part with the `v` cells to rewrite: child paths and old indices.
        type Rewrites = Vec<(String, Vec<([usize; 3], u32)>)>;
        let mut rewrites: Rewrites = Vec::new();
        for part in census_sheet_parts(self) {
            let mut cells: Vec<([usize; 3], u32)> = Vec::new();
            {
                let doc = self.pkg.xml_part(&part)?;
                for (di, data) in doc.root().indexed_elements().filter(|(_, d)| d.is(sml::SheetData::QNAME)) {
                    for (ri, row) in data.indexed_elements().filter(|(_, r)| r.is(sml::Row::QNAME)) {
                        for (ci, cell) in row.indexed_elements().filter(|(_, c)| c.is(sml::Cell::QNAME)) {
                            if !cell.attr(sml::Cell::ATTR_T).is_some_and(|t| t.trim() == "s") {
                                continue;
                            }
                            counted += 1;
                            let v = cell.elements().find(|e| e.is(sml::CellValue::QNAME)).map(|v| v.text());
                            if let Some(v) = v.as_deref().and_then(parse_u32)
                                && v >= base.entries
                                && v < reg.entries
                            {
                                if seen.insert(v) {
                                    order.push(v);
                                }
                                cells.push(([di, ri, ci], v));
                            }
                        }
                    }
                }
            }
            if !cells.is_empty() {
                rewrites.push((part, cells));
            }
        }
        // The running `refs` must agree with the fresh recount; the recount
        // is what ships (F2).
        debug_assert_eq!(counted, reg.refs, "the counted `t=\"s\"` cells are the running refs");
        // Whether the session appended: `main` rewrites `uniqueCount` only
        // then, and so does this (K1/K3).
        let appended = reg.entries > base.entries;
        // No surviving session item and no change: back to the Base node,
        // unless the session appended on a Base whose `uniqueCount`
        // disagrees with its item count (`uniqueCount` is truth-anchored,
        // so that Base must re-render repaired). Nothing above mutates, so
        // a refusal here changes nothing.
        #[cfg(any(test, feature = "test-support"))]
        let no_reset = crate::mutant_hooks::on(crate::mutant_hooks::Hook::NoSstReset);
        #[cfg(not(any(test, feature = "test-support")))]
        let no_reset = false;
        // A detached part (a sheet op's registry plan re-registered it) has no
        // Base node to go back to: it takes the compaction below instead, which
        // leaves the same items (J2c, review round 1 M1).
        if !no_reset
            && order.is_empty()
            && counted == base.refs
            && (!appended || base.unique_accurate)
            && !self.pkg.is_detached(&reg.part)
        {
            self.pkg.reset_part(&reg.part)?;
            reg.entries = base.entries;
            reg.reuse.retain(|_, &mut i| i < base.entries);
            if let Some(cache) = self.shared_strings.as_mut() {
                cache.truncate(base.entries as usize);
            }
            return Ok(());
        }
        let mut new_index: HashMap<u32, u32> = HashMap::with_capacity(order.len());
        for (pos, &old) in order.iter().enumerate() {
            new_index.insert(old, base.entries + pos as u32);
        }
        // Drop the unreferenced session items and put the survivors in
        // canonical order, unless they already are. `si` ordinals (not child
        // positions: an `extLst` may sit anywhere) decide.
        let pre_entries = reg.entries;
        {
            let doc = self.pkg.xml_part(&reg.part)?;
            let si_at: Vec<usize> = doc
                .root()
                .children()
                .iter()
                .enumerate()
                .filter(|(_, c)| c.as_element().is_some_and(|n| n.is(sml::SharedStringItem::QNAME)))
                .map(|(i, _)| i)
                .collect();
            debug_assert_eq!(si_at.len() as u32, reg.entries, "one child per item");
            let canonical = si_at.len() == base.entries as usize + order.len()
                && order.iter().enumerate().all(|(pos, &old)| old == base.entries + pos as u32);
            if !canonical {
                let survivors: Vec<RawNode> = order
                    .iter()
                    .map(|&old| {
                        si_at
                            .get(old as usize)
                            .and_then(|&i| doc.root().children()[i].as_element().cloned())
                            .ok_or_else(|| Error::Malformed(format!("{}: `si` {old} is gone", reg.part)))
                    })
                    .collect::<Result<_>>()?;
                let doc = self.pkg.xml_part_mut(&reg.part)?;
                for &i in si_at[base.entries as usize..].iter().rev() {
                    doc.remove_element_at(&[i], |_, _| false)
                        .ok_or_else(|| Error::Malformed(format!("{}: `si` child {i} is gone", reg.part)))?;
                }
                let mut pos = 0;
                for (i, c) in doc.root().children().iter().enumerate() {
                    if c.as_element().is_some_and(|n| n.is(sml::SharedStringItem::QNAME)) {
                        pos = i + 1;
                    }
                }
                for (k, node) in survivors.into_iter().enumerate() {
                    if !doc.insert_element_at(&[], pos + k, node) {
                        return Err(Error::Malformed(format!("{}: cannot insert `si` survivor", reg.part)));
                    }
                }
            }
        }
        reg.entries = base.entries + order.len() as u32;
        // Rewrite the survivors' `v` (`set_text` skips identical values).
        for (part, cells) in &rewrites {
            let doc = self.pkg.xml_part_mut(part)?;
            for (path, old) in cells {
                let new = new_index[old];
                if new == *old {
                    continue;
                }
                let ws = doc.lens_mut::<sml::Worksheet>()?;
                let sd = ws.into_child_at::<sml::SheetData>(path[0]).ok_or_else(|| Error::Malformed(format!("{part}: sheetData is gone")))?;
                let row = sd.into_child_at::<sml::Row>(path[1]).ok_or_else(|| Error::Malformed(format!("{part}: row is gone")))?;
                let cell = row.into_child_at::<sml::Cell>(path[2]).ok_or_else(|| Error::Malformed(format!("{part}: cell is gone")))?;
                let mut c = sml::CellViewMut(cell);
                let mut v = c.cell_value_mut().ok_or_else(|| Error::Malformed(format!("{part}: `v` is gone")))?;
                v.0.set_text(new.format_into(&mut core::fmt::NumBuffer::new()))?;
            }
        }
        // Counts: the item count, and the Base's count plus the running change.
        {
            let doc = self.pkg.xml_part_mut(&reg.part)?;
            let mut sst = doc.lens_mut::<sml::SharedStringTable>()?;
            if reg.has_unique && appended {
                sst.set_attr(QName::new("", "uniqueCount"), reg.entries.format_into(&mut core::fmt::NumBuffer::new()))?;
            }
            if let Some(base_count) = base.count {
                let count = base_count + (counted - base.refs);
                sst.set_attr(QName::new("", "count"), count.max(0).format_into(&mut core::fmt::NumBuffer::new()))?;
            }
        }
        // The reverse lookup and the decoded cache follow the new numbering.
        // Every session item has exactly one key: appends dedupe by bytes.
        let mut old_key: HashMap<u32, String> = HashMap::with_capacity(reg.reuse.len());
        for (bytes, &i) in reg.reuse.iter() {
            old_key.entry(i).or_insert_with(|| bytes.clone());
        }
        reg.reuse.retain(|_, &mut i| i < base.entries);
        for (pos, &old) in order.iter().enumerate() {
            if let Some(key) = old_key.remove(&old) {
                reg.reuse.insert(key, base.entries + pos as u32);
            }
        }
        if let Some(cache) = self.shared_strings.as_mut() {
            debug_assert_eq!(cache.len() as u32, pre_entries, "the cache covers every item");
            let mut swapped: Vec<String> = Vec::with_capacity(reg.entries as usize);
            swapped.extend(cache.iter().take(base.entries as usize).cloned());
            for &old in &order {
                swapped.push(cache.get(old as usize).expect("cache covers every item").clone());
            }
            *cache = swapped;
        }
        Ok(())
    }
}

fn sheet_cell_paths(doc: &XmlDocument, predicate: impl Fn(&RawNode) -> bool) -> Vec<[usize; 3]> {
    let mut paths = Vec::new();
    for (data_index, data) in doc.root().indexed_elements().filter(|(_, data)| data.is(sml::SheetData::QNAME)) {
        for (row_index, row) in data.indexed_elements().filter(|(_, row)| row.is(sml::Row::QNAME)) {
            paths.extend(row.indexed_elements()
                .filter(|(_, cell)| cell.is(sml::Cell::QNAME) && predicate(cell))
                .map(|(cell_index, _)| [data_index, row_index, cell_index]));
        }
    }
    paths
}

fn shared_string_part(package: &Package, workbook_part: &str) -> Result<Option<String>> {
    let rels = package.relationships(workbook_part)?;
    let mut matches = rels.by_type(crate::workbook::REL_SHARED_STRINGS);
    let Some(relationship) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(Error::Malformed("multiple shared string relationships".into()));
    }
    rels.resolve(relationship).map(Some)
        .ok_or_else(|| Error::Malformed("invalid shared string relationship".into()))
}

/// Returns the text node only when a scalar value can carry the item's
/// content. The inline path otherwise preserves it or refuses to detach it.
fn plain_shared_string(item: &RawNode) -> Option<&RawNode> {
    if !item.attrs().is_empty() {
        return None;
    }
    let mut content = item.children().iter().filter(|child| {
        !matches!(child, RawItem::Text(text) if text.is_whitespace() && !text.is_cdata())
    });
    let text = content.next()?.as_element()?;
    (text.is(sml::Text::QNAME)
        && content.next().is_none()
        && text.attrs().iter().all(|attr| attr.name().is(XML_SPACE) || attr.name().ns() == XMLNS_NS)
        && text.children().iter().all(|child| matches!(child, RawItem::Text(_))))
    .then_some(text)
}

/// Exports shared strings as cell-local values in a separate package.
pub(crate) fn unshare(
    wb: &Workbook,
    package: &Package,
    plain_as_value: bool,
) -> Result<Option<Package>> {
    let Some(part) = shared_string_part(package, &wb.workbook_part)? else {
        return Ok(None);
    };
    wb.check_editable()?;
    let strings = XmlDocument::parse(&package.read_part(&part)?)?;
    strings.lens::<sml::SharedStringTable>()?;
    let table = Table::read(&strings, Some(strings.root()), sml::SharedStringItem::QNAME);
    if table.has_ac {
        return Err(ooxml_core::Error::UnresolvedSibling(sml::SharedStringTable::QNAME).into());
    }
    let items: Vec<_> = strings.root().indexed_elements()
        .filter(|(_, item)| item.is(sml::SharedStringItem::QNAME))
        .map(|(index, _)| strings.lens_at::<sml::SharedStringItem>(&[index]))
        .collect::<std::result::Result<_, _>>()?;
    let mut output = package.fork();
    for sheet in census_sheet_parts(wb) {
        let bytes = package.read_part(&sheet)?;
        let scan = scan_sheet(&bytes)?;
        if scan.shared + scan.shared_elsewhere == 0 {
            continue;
        }
        let mut doc = XmlDocument::parse(&bytes)?;
        let paths = sheet_cell_paths(&doc, |cell| cell.attr(sml::Cell::ATTR_T) == Some("s"));
        if scan.shared_elsewhere > 0 || paths.len() as u64 != scan.shared {
            return Err(Error::Malformed(format!("{sheet}: shared string cell outside sheetData/row")));
        }
        for path in paths {
            let cell = doc.lens_at::<sml::Cell>(&path)?;
            let index = cell.child::<sml::CellValue>()
                .and_then(|value| value.text().trim().parse::<usize>().ok())
                .filter(|index| *index < items.len())
                .ok_or_else(|| Error::Malformed(format!("{sheet}: invalid shared string index")))?;
            let item = &items[index];
            let mut cell = sml::CellViewMut(doc.lens_mut_at::<sml::Cell>(&path)?);
            if plain_as_value && let Some(child) = plain_shared_string(item.raw())
            {
                cell.set_data_type(sml::CellValues::String)?;
                cell.get_or_insert_cell_value()?.0.set_text(&child.text())?;
            } else {
                let inline = item.detach_as::<sml::InlineString>(&[])?;
                cell.remove_cell_value();
                cell.set_data_type(sml::CellValues::InlineString)?;
                cell.0.insert_detached(&inline)?;
            }
        }
        output.set_part(&sheet, doc.serialize().into_bytes())?;
    }
    let mut plan = RegistryPlan::new(&output);
    plan.remove_parts(&output, &[&part], &[crate::workbook::REL_SHARED_STRINGS])?;
    output.apply(plan)?;
    Ok(Some(output))
}

const CT_SHARED_STRINGS: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml";

/// Exports cell-local strings as workbook-wide shared strings.
pub(crate) fn share(wb: &Workbook, package: &Package) -> Result<Option<Package>> {
    wb.check_editable()?;
    let part = shared_string_part(package, &wb.workbook_part)?;
    let mut strings = match &part {
        Some(part) => XmlDocument::parse(&package.read_part(part)?)?,
        None => XmlDocument::parse(format!("<sst xmlns=\"{}\"/>", crate::SML_NS).as_bytes())?,
    };
    strings.lens::<sml::SharedStringTable>()?;
    let table = Table::read(&strings, Some(strings.root()), sml::SharedStringItem::QNAME);
    if !table.stable || table.has_ac {
        return Err(ooxml_core::Error::UnresolvedSibling(sml::SharedStringTable::QNAME).into());
    }
    let mut entries = table.count;
    let mut reuse = std::sync::Arc::unwrap_or_clone(table.reuse);
    let prefix = strings.root().name().prefix().map(str::to_owned);
    let mut changed = Vec::new();
    let mut references = 0_u64;
    for sheet in census_sheet_parts(wb) {
        let bytes = package.read_part(&sheet)?;
        references += scan_sheet(&bytes)?.shared;
        let mut doc = XmlDocument::parse(&bytes)?;
        let paths = sheet_cell_paths(&doc, |cell| {
            matches!(cell.attr(sml::Cell::ATTR_T), Some("str" | "inlineStr"))
                && !cell.elements().any(|child| child.is(sml::CellFormula::QNAME))
        });
        if paths.is_empty() {
            continue;
        }
        let mut edited = false;
        for path in paths {
            let cell = doc.lens_at::<sml::Cell>(&path)?;
            crate::worksheet::refuse_alternate_content(cell.raw(), sml::Cell::QNAME)?;
            let inline = cell.child::<sml::InlineString>()
                .map(|value| value.detach_as::<sml::SharedStringItem>(&[])).transpose()?;
            let plain = cell.child::<sml::CellValue>().map(|value| SiContent::Plain(value.text().into_owned()));
            if inline.is_none() && plain.is_none() {
                continue;
            }
            let insert = |table: &mut LensMut<'_, sml::SharedStringTable>| {
                if let Some(value) = &inline {
                    table.insert_detached(value)?;
                } else if let Some(value) = &plain {
                    build_si(table, value)?;
                }
                Ok(())
            };
            let key = render::<sml::SharedStringTable>(prefix.as_deref(), insert)?;
            let index = if let Some(index) = reuse.get(&key) {
                *index
            } else {
                let index = entries;
                entries = entries.checked_add(1)
                    .ok_or_else(|| Error::Malformed("too many shared string entries".into()))?;
                insert(&mut strings.lens_mut::<sml::SharedStringTable>()?)?;
                reuse.insert(key, index);
                index
            };
            let mut cell = sml::CellViewMut(doc.lens_mut_at::<sml::Cell>(&path)?);
            cell.remove_inline_string();
            cell.remove_cell_value();
            cell.set_data_type(sml::CellValues::SharedString)?;
            cell.get_or_insert_cell_value()?.0.set_text(&index.to_string())?;
            references += 1;
            edited = true;
        }
        if edited {
            changed.push((sheet, doc.serialize().into_bytes()));
        }
    }
    if changed.is_empty() {
        return Ok(None);
    }
    {
        let mut table = sml::SharedStringTableViewMut(strings.lens_mut::<sml::SharedStringTable>()?);
        table.set_count(u32::try_from(references)
            .map_err(|_| Error::Malformed("too many shared string references".into()))?)?;
        table.set_unique_count(entries)?;
    }

    let mut output = package.fork();
    let table = strings.serialize().into_bytes();
    if let Some(part) = part {
        output.set_part(&part, table)?;
    } else {
        let directory = wb.workbook_part.rsplit_once('/').map_or("", |(dir, _)| dir);
        let prefix = if directory.is_empty() { String::new() } else { format!("{directory}/") };
        let canonical = format!("{prefix}sharedStrings.xml");
        let request = if output.part_name_in_use(&canonical).is_some() {
            PartNameRequest::Numbered(format!("{prefix}sharedStrings{{}}.xml"))
        } else {
            PartNameRequest::Exact(canonical)
        };
        let mut plan = RegistryPlan::new(&output);
        let part = plan.add_part(&output, request, CT_SHARED_STRINGS, table)?;
        plan.add_relationship(&output, Some(&wb.workbook_part), crate::workbook::REL_SHARED_STRINGS, Target::Part(part))?;
        output.apply(plan)?;
    }
    for (part, bytes) in changed {
        output.set_part(&part, bytes)?;
    }
    Ok(Some(output))
}

#[cfg(test)]
mod compact_tests {
    //! R4 `sst` compaction (ADR-0024 C4a): session items drop unless
    //! referenced, survivors renumber canonically, counts follow the Base
    //! plus the running change, and an unchanged part keeps its bytes.

    use super::*;
    use crate::reference::CellIndex;
    use ooxml_core::PartStateKind;

    fn at(cell: &str) -> CellIndex {
        CellIndex::parse(cell).unwrap()
    }

    fn part_of(bytes: &[u8], name: &str) -> Vec<u8> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name(name).unwrap(), &mut buf).unwrap();
        buf
    }

    fn sst_of(bytes: &[u8]) -> String {
        String::from_utf8(part_of(bytes, "xl/sharedStrings.xml")).unwrap()
    }

    fn sheet_of(bytes: &[u8], name: &str) -> String {
        String::from_utf8(part_of(bytes, name)).unwrap()
    }

    /// The base workbook: `A1 = "a"` on one sheet.
    fn base_one_string() -> Vec<u8> {
        let mut wb = Workbook::new().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_string("a").unwrap();
        wb.to_bytes().unwrap()
    }

    fn with_part(base: &[u8], name: &str, content: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(base)).unwrap();
        let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut out);
            for n in names {
                w.start_file(&n, zip::write::SimpleFileOptions::default()).unwrap();
                if n == name {
                    std::io::Write::write_all(&mut w, content).unwrap();
                } else {
                    let mut buf = Vec::new();
                    std::io::Read::read_to_end(&mut zip.by_name(&n).unwrap(), &mut buf).unwrap();
                    std::io::Write::write_all(&mut w, &buf).unwrap();
                }
            }
            w.finish().unwrap();
        }
        out.into_inner()
    }

    /// `si` texts in part order (`<si><t>..</t></si>` items only).
    fn si_texts(sst: &str) -> Vec<String> {
        sst.split("<si>")
            .skip(1)
            .map(|si| {
                let t = si.split("<t>").nth(1).unwrap_or("").split("</t>").next().unwrap_or("");
                t.to_owned()
            })
            .collect()
    }

    fn attr(xml: &str, name: &str) -> Option<String> {
        let pat = format!("{name}=\"");
        let i = xml.find(&pat)? + pat.len();
        Some(xml[i..].split('"').next().unwrap_or("").to_owned())
    }

    fn string_of(wb: &mut Workbook, sheet: usize, cell: &str) -> String {
        let at = at(cell);
        let v = wb.worksheet_by_index(sheet).unwrap().cell(at.row, at.col).unwrap().unwrap().value().unwrap();
        match v {
            crate::CellValue::String(s) => s,
            other => panic!("{cell} is not a string: {other:?}"),
        }
    }

    #[test]
    fn all_dropped_returns_to_base_bytes() {
        let base = base_one_string();
        let base_sst = sst_of(&base);
        let mut wb = Workbook::from_bytes(base.clone()).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 1, refs: 1, count: Some(1), unique_accurate: true });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_string("y").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_number(2.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        assert_eq!(sst_of(&wb.to_bytes().unwrap()), base_sst);
        // Back to the Base node, not re-rendered: raw-copies on save.
        assert_eq!(wb.pkg.state("xl/sharedStrings.xml"), Some(PartStateKind::Raw));
        // The registry stays usable: numbering continues at the Base count.
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 3).unwrap().set_string("new").unwrap();
        let out = wb.to_bytes().unwrap();
        assert_eq!(si_texts(&sst_of(&out)), ["a", "new"]);
        assert!(sheet_of(&out, "xl/worksheets/sheet1.xml").contains("<c r=\"D1\" t=\"s\"><v>1</v></c>"));
    }

    #[test]
    fn survivors_renumber_canonically_and_rewrite_v() {
        let base = base_one_string();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        // Written late-first: Z9 takes `si` 1, A2 takes `si` 2.
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_string("late").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_string("early").unwrap();
        wb.compact_sst(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        // Canonical order swaps them: A2 first.
        assert_eq!(si_texts(&sst_of(&out)), ["a", "early", "late"]);
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("<c r=\"A2\" t=\"s\"><v>1</v></c>"), "{sheet}");
        assert!(sheet.contains("<c r=\"Z9\" t=\"s\"><v>2</v></c>"), "{sheet}");
        let sst = sst_of(&out);
        assert_eq!(attr(&sst, "uniqueCount").as_deref(), Some("3"));
        assert_eq!(attr(&sst, "count").as_deref(), Some("3"));
        assert_eq!(string_of(&mut wb, 0, "A2"), "early");
        assert_eq!(string_of(&mut wb, 0, "Z9"), "late");
    }

    #[test]
    fn reuse_and_cache_follow_the_new_numbering() {
        let base = base_one_string();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_string("late").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_string("early").unwrap();
        wb.compact_sst(&counts).unwrap();
        // The same bytes reuse the compacted index; a new string appends.
        wb.worksheet_by_index(0).unwrap().cell_mut(2, 0).unwrap().set_string("late").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(3, 0).unwrap().set_string("fresh").unwrap();
        let out = wb.to_bytes().unwrap();
        assert_eq!(si_texts(&sst_of(&out)), ["a", "early", "late", "fresh"]);
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("<c r=\"A3\" t=\"s\"><v>2</v></c>"), "{sheet}");
        assert!(sheet.contains("<c r=\"A4\" t=\"s\"><v>3</v></c>"), "{sheet}");
        assert_eq!(string_of(&mut wb, 0, "A3"), "late");
        assert_eq!(string_of(&mut wb, 0, "A4"), "fresh");
    }

    #[test]
    fn count_is_base_plus_delta_not_recounted() {
        let base = with_part(&base_one_string(), "xl/sharedStrings.xml", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="10" uniqueCount="1"><si><t>a</t></si></sst>"#);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 1, refs: 1, count: Some(10), unique_accurate: true });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("y").unwrap();
        wb.compact_sst(&counts).unwrap();
        let sst = sst_of(&wb.to_bytes().unwrap());
        assert_eq!(attr(&sst, "uniqueCount").as_deref(), Some("2"));
        assert_eq!(attr(&sst, "count").as_deref(), Some("11"));
    }

    #[test]
    fn absent_attrs_stay_absent() {
        let sst = sst_of(&base_one_string()).replace(r#" count="1" uniqueCount="1""#, "");
        assert!(!sst.contains("count="));
        let base = with_part(&base_one_string(), "xl/sharedStrings.xml", sst.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 1, refs: 1, count: None, unique_accurate: true });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("y").unwrap();
        wb.compact_sst(&counts).unwrap();
        let sst = sst_of(&wb.to_bytes().unwrap());
        assert!(!sst.contains("count="), "{sst}");
        assert!(!sst.contains("uniqueCount="), "{sst}");
        assert_eq!(si_texts(&sst), ["a", "y"]);
    }

    #[test]
    fn stale_unique_count_re_renders_repaired() {
        // m1 skips the Base-node return when the Base's `uniqueCount`
        // disagrees with its item count: the re-render repairs it.
        let sst = sst_of(&base_one_string()).replace(r#"uniqueCount="1""#, r#"uniqueCount="7""#);
        let base = with_part(&base_one_string(), "xl/sharedStrings.xml", sst.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 1, refs: 1, count: Some(1), unique_accurate: false });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_string("y").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_number(2.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        assert_eq!(si_texts(&sst_of(&out)), ["a"]);
        let sst = sst_of(&out);
        assert_eq!(attr(&sst, "uniqueCount").as_deref(), Some("1"));
        assert_eq!(attr(&sst, "count").as_deref(), Some("1"));
        assert_eq!(wb.pkg.state("xl/sharedStrings.xml"), Some(PartStateKind::Parsed { dirty: true }));
    }

    #[test]
    fn unparsable_unique_count_re_renders_repaired() {
        // K2: unlike `@count`, an unparsable `uniqueCount` counts as
        // inaccurate: the write-then-drop case repairs it as sequential does.
        let sst = sst_of(&base_one_string()).replace(r#"uniqueCount="1""#, r#"uniqueCount="abc""#);
        let base = with_part(&base_one_string(), "xl/sharedStrings.xml", sst.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 1, refs: 1, count: Some(1), unique_accurate: false });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_string("y").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_number(2.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        let sst = sst_of(&wb.to_bytes().unwrap());
        assert_eq!(si_texts(&sst), ["a"]);
        assert_eq!(attr(&sst, "uniqueCount").as_deref(), Some("1"));
        assert_eq!(wb.pkg.state("xl/sharedStrings.xml"), Some(PartStateKind::Parsed { dirty: true }));
    }

    #[test]
    fn removals_only_keep_a_stale_unique_count() {
        // K3: without an append, `uniqueCount` stays as the Base had it
        // (as on `main`), while `@count` still follows Base-plus-delta.
        let mut base_wb = Workbook::new().unwrap();
        base_wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_string("x").unwrap();
        base_wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("y").unwrap();
        let built = base_wb.to_bytes().unwrap();
        let sst = sst_of(&built).replace(r#"uniqueCount="2""#, r#"uniqueCount="9""#);
        let base = with_part(&built, "xl/sharedStrings.xml", sst.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 2, refs: 2, count: Some(2), unique_accurate: false });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number(5.0).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_number(6.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        let sst = sst_of(&wb.to_bytes().unwrap());
        assert_eq!(si_texts(&sst), ["x", "y"]);
        assert_eq!(attr(&sst, "uniqueCount").as_deref(), Some("9"));
        assert_eq!(attr(&sst, "count").as_deref(), Some("0"));
    }

    #[test]
    fn untouched_strings_keep_stale_bytes() {
        // K1: a session that appends nothing leaves a stale Base alone,
        // exactly as sequential does.
        let sst = sst_of(&base_one_string()).replace(r#"uniqueCount="1""#, r#"uniqueCount="7""#);
        let base = with_part(&base_one_string(), "xl/sharedStrings.xml", sst.as_bytes());
        let base_sst = sst_of(&base);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 3).unwrap().set_number(1.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        assert_eq!(sst_of(&wb.to_bytes().unwrap()), base_sst);
        assert_eq!(wb.pkg.state("xl/sharedStrings.xml"), Some(PartStateKind::Raw));
    }

    #[test]
    fn unparsable_count_reads_as_refs() {
        let sst = sst_of(&base_one_string()).replace(r#"count="1""#, r#"count="abc""#);
        let base = with_part(&base_one_string(), "xl/sharedStrings.xml", sst.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 1, refs: 1, count: Some(1), unique_accurate: true });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("y").unwrap();
        wb.compact_sst(&counts).unwrap();
        let sst = sst_of(&wb.to_bytes().unwrap());
        assert_eq!(attr(&sst, "count").as_deref(), Some("2"));
    }

    #[test]
    fn bad_v_cells_are_left_alone() {
        let sheet = sheet_of(&base_one_string(), "xl/worksheets/sheet1.xml").replace(
            "</sheetData>",
            r#"<row r="9"><c r="B9" t="s"><v>abc</v></c><c r="C9" t="s"><v>99</v></c><c r="D9" t="s"/></row></sheetData>"#,
        );
        let base = with_part(&base_one_string(), "xl/worksheets/sheet1.xml", sheet.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 1, refs: 4, count: Some(1), unique_accurate: true });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 4).unwrap().set_string("y").unwrap();
        wb.compact_sst(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        assert_eq!(si_texts(&sst_of(&out)), ["a", "y"]);
        assert_eq!(attr(&sst_of(&out), "count").as_deref(), Some("2"));
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("<c r=\"B9\" t=\"s\"><v>abc</v></c>"), "{sheet}");
        assert!(sheet.contains("<c r=\"C9\" t=\"s\"><v>99</v></c>"), "{sheet}");
        assert!(sheet.contains("<c r=\"D9\" t=\"s\"/>"), "{sheet}");
        assert!(sheet.contains("<c r=\"E1\" t=\"s\"><v>1</v></c>"), "{sheet}");
    }

    #[test]
    fn canonical_order_runs_across_sheets() {
        let mut base_wb = Workbook::new().unwrap();
        base_wb.add_sheet("S2", 1).unwrap();
        let base = base_wb.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 0, refs: 0, count: Some(0), unique_accurate: true });
        wb.worksheet_by_index(1).unwrap().cell_mut(0, 0).unwrap().set_string("s2").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_string("s1").unwrap();
        wb.compact_sst(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        assert_eq!(si_texts(&sst_of(&out)), ["s1", "s2"]);
        assert!(sheet_of(&out, "xl/worksheets/sheet1.xml").contains("<c r=\"A1\" t=\"s\"><v>0</v></c>"));
        assert!(sheet_of(&out, "xl/worksheets/sheet2.xml").contains("<c r=\"A1\" t=\"s\"><v>1</v></c>"));
    }

    #[test]
    fn write_then_restore_compacts_to_base() {
        use crate::snapshot::RestoreStyle;
        let base = base_one_string();
        let base_sst = sst_of(&base);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        let snap = wb.snapshot_cell(0, at("A1")).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("y").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_string("z").unwrap();
        wb.restore_cell(0, at("A1"), &snap, RestoreStyle::Snapshot).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_number(1.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        assert_eq!(sst_of(&wb.to_bytes().unwrap()), base_sst);
        assert_eq!(wb.pkg.state("xl/sharedStrings.xml"), Some(PartStateKind::Raw));
        assert_eq!(string_of(&mut wb, 0, "A1"), "a");
    }

    #[test]
    fn base_items_are_never_dropped() {
        let mut base_wb = Workbook::new().unwrap();
        base_wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_string("x").unwrap();
        base_wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("y").unwrap();
        let base = base_wb.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        assert_eq!(counts, BaseSstCounts { entries: 2, refs: 2, count: Some(2), unique_accurate: true });
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number(5.0).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_string("z").unwrap();
        wb.compact_sst(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        assert_eq!(si_texts(&sst_of(&out)), ["x", "y", "z"]);
        let sst = sst_of(&out);
        assert_eq!(attr(&sst, "uniqueCount").as_deref(), Some("3"));
        assert_eq!(attr(&sst, "count").as_deref(), Some("2"));
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        assert!(!sheet.contains("<c r=\"A1\" t=\"s\">"), "{sheet}");
        assert!(sheet.contains("<c r=\"C1\" t=\"s\"><v>2</v></c>"), "{sheet}");
    }

    #[test]
    fn numbers_only_session_keeps_bytes() {
        let base = base_one_string();
        let base_sst = sst_of(&base);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 3).unwrap().set_number(1.0).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 4).unwrap().set_number(2.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        assert_eq!(sst_of(&wb.to_bytes().unwrap()), base_sst);
        // Activation finds no session item and no change: back to Raw.
        assert_eq!(wb.pkg.state("xl/sharedStrings.xml"), Some(PartStateKind::Raw));
    }

    #[test]
    fn structural_op_does_not_strand_session_items() {
        // F1: the op resets the registries; compact re-activates and drops.
        let base = base_one_string();
        let base_sst = sst_of(&base);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(4, 0).unwrap().set_string("gone").unwrap();
        wb.worksheet_by_index(0).unwrap().delete_rows(4, 1).unwrap();
        wb.compact_sst(&counts).unwrap();
        assert_eq!(sst_of(&wb.to_bytes().unwrap()), base_sst);
        assert_eq!(wb.pkg.state("xl/sharedStrings.xml"), Some(PartStateKind::Raw));
    }

    #[test]
    fn surviving_items_renumber_after_structural_op() {
        // F1: written late-first, then a row above is deleted (Z9 shifts to
        // Z8); compact re-activates and still renumbers canonically.
        let base = base_one_string();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_string("late").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_string("early").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(6, 3).unwrap().set_number(1.0).unwrap();
        wb.worksheet_by_index(0).unwrap().delete_rows(6, 1).unwrap();
        wb.compact_sst(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        assert_eq!(si_texts(&sst_of(&out)), ["a", "early", "late"]);
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("<c r=\"A2\" t=\"s\"><v>1</v></c>"), "{sheet}");
        assert!(sheet.contains("<c r=\"Z8\" t=\"s\"><v>2</v></c>"), "{sheet}");
        let sst = sst_of(&out);
        assert_eq!(attr(&sst, "uniqueCount").as_deref(), Some("3"));
        assert_eq!(attr(&sst, "count").as_deref(), Some("3"));
        assert_eq!(string_of(&mut wb, 0, "A2"), "early");
        assert_eq!(string_of(&mut wb, 0, "Z8"), "late");
    }

    #[test]
    fn removals_without_string_writes_update_count() {
        // No session item, but the change is not zero: `@count` follows it
        // while the unreferenced Base items stay.
        let mut base_wb = Workbook::new().unwrap();
        base_wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_string("x").unwrap();
        base_wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("y").unwrap();
        let base = base_wb.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number(5.0).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_number(6.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        assert_eq!(si_texts(&sst_of(&out)), ["x", "y"]);
        let sst = sst_of(&out);
        assert_eq!(attr(&sst, "uniqueCount").as_deref(), Some("2"));
        assert_eq!(attr(&sst, "count").as_deref(), Some("0"));
        assert_eq!(wb.pkg.state("xl/sharedStrings.xml"), Some(PartStateKind::Parsed { dirty: true }));
    }

    #[test]
    fn unusable_sst_without_writes_keeps_bytes() {
        // F1: activation fails (AlternateContent) and no session write could
        // have used the part, so compact leaves it alone instead of refusing.
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let sst = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" count="0" uniqueCount="2"><si><t>a</t></si><mc:AlternateContent><mc:Choice Requires="x14"><si><t>b</t></si></mc:Choice><mc:Fallback><si><t>b</t></si></mc:Fallback></mc:AlternateContent></sst>"#;
        let base = with_part(&base, "xl/sharedStrings.xml", sst.as_bytes());
        let base_sst = sst_of(&base);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_sst_counts().unwrap().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number(1.0).unwrap();
        wb.compact_sst(&counts).unwrap();
        assert_eq!(sst_of(&wb.to_bytes().unwrap()), base_sst);
    }

    #[test]
    fn no_sst_part_has_no_counts() {
        let base = base_one_string();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&base)).unwrap();
        let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut out);
            for n in names {
                if n == "xl/sharedStrings.xml" {
                    continue;
                }
                let mut buf = Vec::new();
                std::io::Read::read_to_end(&mut zip.by_name(&n).unwrap(), &mut buf).unwrap();
                let mut text = String::from_utf8(buf).unwrap();
                if n == "xl/_rels/workbook.xml.rels" {
                    text = text.replace(r#"<Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#, "");
                }
                if n == "[Content_Types].xml" {
                    text = text.replace(r#"<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#, "");
                }
                w.start_file(&n, zip::write::SimpleFileOptions::default()).unwrap();
                std::io::Write::write_all(&mut w, text.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        let base = out.into_inner();
        let mut wb = Workbook::from_bytes(base).unwrap();
        assert_eq!(wb.base_sst_counts().unwrap(), None);
        // Strings stay inline without a table; nothing compacts.
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_string("y").unwrap();
        let sheet = sheet_of(&wb.to_bytes().unwrap(), "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("inlineStr"), "{sheet}");
    }
}

#[cfg(test)]
mod edited_shared_tests {
    //! #721 M1: the `t="s"` count from the edits takes `sheetData/row/c` only, as `scan_sheet`.

    use super::*;

    const SHEET: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>0</v></c></row><row r="2"><c r="A2" t="s"><v>0</v></c></row></sheetData><dataValidations count="1"><dataValidation type="whole" sqref="C1"><formula1>1</formula1><c t="s"><v>0</v></c></dataValidation></dataValidations><extLst><ext uri="{X}"><c t="s"><v>0</v></c><row><c t="s"><v>0</v></c></row></ext></extLst></worksheet>"#;

    /// Removes the element at `path` and compares the count from the edits with a scan.
    fn removed(path: &[usize]) -> (Option<u64>, u64) {
        let mut doc = XmlDocument::parse(SHEET.as_bytes()).unwrap();
        let source = scan_sheet(SHEET.as_bytes()).unwrap().shared;
        assert_eq!(source, 3);
        doc.remove_element_at(path, |_, _| false).unwrap();
        (edited_shared(&doc, source), scan_sheet(doc.serialize().as_bytes()).unwrap().shared)
    }

    #[test]
    fn removals_off_and_on_the_rows() {
        for (what, path, now) in [
            ("the validation's stray cell", &[1, 0, 1][..], 3),
            ("the validations", &[1], 3),
            ("the extLst", &[2], 3),
            ("the ext's stray cell", &[2, 0, 0], 3),
            ("a row's cell", &[0, 0, 1], 2),
            ("a row", &[0, 0], 1),
            ("the sheetData", &[0], 0),
        ] {
            assert_eq!(removed(path), (Some(now), now), "{what}");
        }
    }

    /// `SstDeltaAnyDepth` (the count from the edits takes every SML `c`): a stray cell's removal
    /// is subtracted.
    #[test]
    fn mutant_sst_delta_any_depth_is_killed() {
        let _m = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::SstDeltaAnyDepth);
        assert_ne!(removed(&[1]), (Some(3), 3));
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl SharedStrings {
    #[doc(hidden)]
    pub fn ts_refs(&self) -> i64 {
        self.refs
    }
    #[doc(hidden)]
    pub fn ts_refs_mut(&mut self) -> &mut i64 {
        &mut self.refs
    }
}

#[cfg(test)]
mod append_tests {
    use super::*;

    const NS: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";

    /// The lens's own append (`insert`, the reference) against `build_si`'s tail fast path (#984).
    fn both(tables: &[&str]) {
        for body in tables {
            let xml = format!("<sst {NS} count=\"2\" uniqueCount=\"2\">{body}</sst>");
            let run = |fast: bool| -> Result<String> {
                let mut doc = XmlDocument::parse(xml.as_bytes())?;
                let mut sst = doc.lens_mut::<sml::SharedStringTable>()?;
                for c in [SiContent::Plain("a".into()), SiContent::Rich(vec![RichRun { font: None, fields: Default::default(), escaped: "r".into() }]), SiContent::Plain("b".into())] {
                    if fast {
                        build_si(&mut sst, &c)?;
                    } else {
                        let mut si = sst.insert::<sml::SharedStringItem>()?;
                        match &c {
                            SiContent::Plain(t) => si.insert::<sml::Text>()?.set_text(t)?,
                            SiContent::Rich(runs) => runs.iter().try_for_each(|r| build_run(&mut si, r))?,
                        }
                    }
                }
                Ok(doc.serialize())
            };
            let (a, b) = (run(true), run(false));
            assert_eq!(a.as_ref().map_err(|e| e.to_string()), b.as_ref().map_err(|e| e.to_string()), "{body}");
        }
    }

    #[test]
    fn tail_append_matches_lens_insert() {
        both(&[
            "",
            "<si><t>x</t></si>",
            "<si><t>x</t></si>\n  <si><t>y</t></si>\n",
            "<si><t>x</t></si><extLst/>",
            "<si><t>x</t></si><extLst/>\n",
            "<si><t>x</t></si><unknown xmlns=\"urn:u\"/><extLst/>",
            "<si><t>x</t></si><unknown xmlns=\"urn:u\"/>",
            "<extLst/>",
        ]);
        // an empty (self-closing) table
        let mut doc = XmlDocument::parse(format!("<sst {NS}/>").as_bytes()).unwrap();
        build_si(&mut doc.lens_mut::<sml::SharedStringTable>().unwrap(), &SiContent::Plain("a".into())).unwrap();
        assert!(doc.serialize().contains("<si><t>a</t></si>"));
    }

    #[test]
    fn append_index_takes_the_fast_path_for_normal_tables() {
        for body in ["", "<si><t>x</t></si>", "<si><t>x</t></si>\n", "<si><t>x</t></si><extLst/>", "<si><t>x</t></si><unknown xmlns=\"urn:u\"/><extLst/>"] {
            let doc = XmlDocument::parse(format!("<sst {NS}>{body}</sst>").as_bytes()).unwrap();
            assert!(append_index(doc.root()).is_some(), "{body}");
        }
    }

    /// N writes of new strings: one full check, and every append from the tail (#984).
    #[test]
    fn many_writes_check_once_and_append_from_the_tail() {
        COUNTS.with(|c| c.set((0, 0)));
        let mut wb = crate::Workbook::new().unwrap();
        {
            let mut ws = wb.add_worksheet().unwrap();
            for r in 0..50 {
                ws.write_string(r, 0, &format!("s{r}")).unwrap();
            }
        }
        let (checks, appends) = COUNTS.with(|c| c.get());
        assert_eq!(checks, 1);
        assert!(appends >= 50, "{appends}"); // plan renders and apply each append
    }

    #[test]
    fn tail_after_extlst_goes_before_it() {
        let mut doc = XmlDocument::parse(format!("<sst {NS}><si><t>x</t></si><extLst/></sst>").as_bytes()).unwrap();
        build_si(&mut doc.lens_mut::<sml::SharedStringTable>().unwrap(), &SiContent::Plain("a".into())).unwrap();
        assert!(doc.serialize().ends_with("<si><t>a</t></si><extLst/></sst>"), "{}", doc.serialize());
    }
}

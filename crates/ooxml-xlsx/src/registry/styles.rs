//! The style registry (ADR-0006 §5).
//!
//! - Tables `numFmts`, `fonts`, `fills`, `borders`, `cellXfs` only grow; a
//!   missing table is inserted in schema order; an empty table gets its
//!   reserved leading entries first (font 0, border 0, `xf` 0, fills 0/1).
//! - A new `Format` resolves bottom-up: number format, font, fill and border
//!   ids first, then the `xf` built from them. Each is reused when an entry
//!   with exactly the canonical bytes exists (including entries a previous
//!   session appended), else appended.
//! - Unset groups copy the default style's ids (`cellStyleXfs[0]`, else
//!   `cellXfs[0]`).
//! - A new custom `numFmtId` is above every `numFmtId` in any XML part of
//!   the package.
//! - A table with an `mc:AlternateContent` child never grows; indices in a
//!   table that is not index-stable are refused.
//! - Every plan works on a clone of the registry and a staged clone of
//!   `styles.xml`; apply swaps both in.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{ChildOf, ElementSpec, LensMut, QName, RawNode, XmlDocument};
use ooxml_schema::sml;

use super::format::{Alignment, BUILTIN, Border, Color, DateKind, DxfFormat, Fill, Font, Format, NumFormat, Protection, Side, Underline, date_kind, is_date_format};
use super::{Table, census_sheet_parts, limit, render};
use crate::error::{Error, Result};
use super::text_memo::{TextMemo, TextScan};
use crate::workbook::Workbook;

const REL_STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static ACTIVATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Compare every activation that used a scan memo with a whole scan (panics on a difference).
    pub static VERIFY_SCAN_MEMO: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Parts whose scan was taken from a memo, on this thread.
    pub static SCAN_MEMO_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Edited census sheets whose largest `s` was taken from the memo and the edits, on this thread.
    pub static SCAN_DELTA_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn activation_count() -> usize {
    ACTIVATIONS.get()
}

/// The tables a registry can grow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Which {
    NumFmts,
    Fonts,
    Fills,
    Borders,
    CellXfs,
    Dxfs,
}

impl Which {
    fn name(self) -> &'static str {
        match self {
            Which::NumFmts => "numFmts",
            Which::Fonts => "fonts",
            Which::Fills => "fills",
            Which::Borders => "borders",
            Which::CellXfs => "cellXfs",
            Which::Dxfs => "dxfs",
        }
    }
}

/// The unqualified attributes and children of an `xf`.
#[derive(Clone, Debug, Default)]
pub(crate) struct XfInfo {
    pub(crate) attrs: Vec<(String, String)>,
    /// A namespaced attribute or an unknown child: cannot be derived from.
    pub(crate) opaque: bool,
    pub(crate) alignment: Option<Vec<(String, String)>>,
    pub(crate) protection: Option<Vec<(String, String)>>,
}

impl XfInfo {
    fn read(n: &RawNode) -> XfInfo {
        let mut x = XfInfo::default();
        for a in n.attrs() {
            if a.name().ns().is_empty() && known(XF_ATTRS, a.name().local()).is_some() {
                x.attrs.push((a.name().local().to_owned(), a.value().to_owned()));
            } else if a.name().ns() != ooxml_core::name::XMLNS_NS {
                x.opaque = true;
            }
        }
        for c in n.elements() {
            let plain = |c: &RawNode| c.attrs().iter().map(|a| (a.name().local().to_owned(), a.value().to_owned())).collect::<Vec<_>>();
            let only = |c: &RawNode, set: &'static [&'static str]| {
                c.elements().next().is_none() && c.attrs().iter().all(|a| a.name().ns().is_empty() && known(set, a.name().local()).is_some())
            };
            if c.is(sml::Alignment::QNAME) && only(c, ALIGNMENT_ATTRS) {
                x.alignment = Some(plain(c));
            } else if c.is(sml::Protection::QNAME) && only(c, PROTECTION_ATTRS) {
                x.protection = Some(plain(c));
            } else {
                x.opaque = true;
            }
        }
        x
    }

    pub(crate) fn get(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }

    fn set(&mut self, k: &str, v: &str) {
        match self.attrs.iter_mut().find(|(n, _)| n == k) {
            Some(slot) => slot.1 = v.to_owned(),
            None => self.attrs.push((k.to_owned(), v.to_owned())),
        }
    }
}

/// The registry state.
#[derive(Clone, Debug)]
pub struct Styles {
    pub(crate) part: String,
    root_prefix: Option<String>,
    tables: HashMap<Which, Table>,
    prefixes: HashMap<Which, Option<String>>,
    exists: HashSet<Which>,
    count_attr: HashSet<Which>,
    csx: Table,
    /// ADR-0039 N: the `cellStyles` table (its entries are in `named`).
    cell_styles: Table,
    next_numfmt: u32,
    // The large members are `Arc`s: `plan` clones the registry for every
    // write, and only a plan that appends copies them (`Arc::make_mut`;
    // PR #50 review M5).
    custom_codes: Arc<HashMap<String, u32>>,
    /// Custom codes given an id for a `dxf/numFmt` this session (they are
    /// self-contained and never added to `numFmts`).
    dxf_codes: Arc<HashMap<String, u32>>,
    redefined: Arc<HashSet<u32>>,
    pub(crate) codes: Arc<HashMap<u32, String>>,
    custom_count: u32,
    pub(crate) default: Option<XfInfo>,
    /// The Normal style cannot be read (`cellStyleXfs` is not index-stable,
    /// or its entry 0 is an `mc:AlternateContent`): a `Format` with an
    /// unset group is refused instead of inheriting id 0 (review m6).
    default_unreadable: bool,
    pub(crate) xfs: Arc<Vec<Option<XfInfo>>>,
    csx_infos: Arc<Vec<Option<XfInfo>>>,
    named: Arc<Vec<(String, u32)>>,
    /// Largest existing reference into each table (cell/row `s`, column
    /// `style`, `xf` ids).
    max_ref: HashMap<Which, u32>,
}

#[cfg(any(test, feature = "test-support"))]
impl Styles {
    /// The whole registry, every map sorted: a rebased shadow's registry must
    /// equal a fresh activation (ADR-0024 C6c).
    pub fn dump(&self) -> String {
        fn sorted<K: std::fmt::Debug, V: std::fmt::Debug>(m: &HashMap<K, V>) -> Vec<String> {
            let mut v: Vec<String> = m.iter().map(|e| format!("{e:?}")).collect();
            v.sort();
            v
        }
        let table = |t: &Table| format!("{} {} {} {:?}", t.count, t.has_ac, t.stable, sorted(&t.reuse));
        let tables: Vec<String> = {
            let mut v: Vec<String> = self.tables.iter().map(|(w, t)| format!("{w:?}: {}", table(t))).collect();
            v.sort();
            v
        };
        let mut exists: Vec<String> = self.exists.iter().map(|w| format!("{w:?}")).collect();
        exists.sort();
        let mut counts: Vec<String> = self.count_attr.iter().map(|w| format!("{w:?}")).collect();
        counts.sort();
        let mut redefined: Vec<_> = self.redefined.iter().copied().collect();
        redefined.sort();
        format!(
            "{:?}",
            (
                (&self.part, &self.root_prefix, tables, sorted(&self.prefixes), table(&self.csx), table(&self.cell_styles), exists, counts),
                (self.next_numfmt, sorted(&self.custom_codes), sorted(&self.dxf_codes), redefined, sorted(&self.codes), self.custom_count),
                (&self.default, self.default_unreadable, &self.xfs, &self.csx_infos, &self.named, sorted(&self.max_ref)),
            )
        )
    }
}

impl Styles {
    /// How many entries each style table holds now (and the custom codes a
    /// `dxf` took): two marks differ exactly when a write appended to any of
    /// them. `truncate_fast` replays a cut that grew a table (PR #302 round 1,
    /// owner decision 2026-12-03).
    pub(crate) fn growth_mark(&self) -> [u32; 9] {
        let n = |w: Which| self.tables.get(&w).map_or(0, |t| t.count);
        #[cfg(any(test, feature = "test-support"))]
        if crate::mutant_hooks::on(crate::mutant_hooks::Hook::OnlyCellXfsMark) {
            return [0, 0, 0, 0, n(Which::CellXfs), 0, 0, 0, 0];
        }
        [n(Which::NumFmts), n(Which::Fonts), n(Which::Fills), n(Which::Borders), n(Which::CellXfs), n(Which::Dxfs), self.dxf_codes.len() as u32, self.csx.count, self.cell_styles.count]
    }
}

/// What a style plan produces.
#[derive(Debug)]
pub(crate) struct StylePlan {
    pub(crate) s: u32,
    pub(crate) staged: Option<XmlDocument>,
    pub(crate) next: Styles,
}

/// What a write asks of the style registry.
#[derive(Clone, Debug)]
pub(crate) enum StyleRequest {
    /// A value format (unset groups inherit from the default style).
    Format(Box<Format>),
    /// Replaces only the format groups supplied by the caller.
    Patch(std::sync::Arc<Format>),
    /// An existing `cellXfs` index.
    Index(u32),
    /// The row format with fields it omits supplied by the column.
    RowWithColumnDefaults { row: u32, column: u32 },
    /// A named style (`cellStyles/cellStyle/@name`).
    Named(String),
    /// The cell's current `xf` with another number format (ADR-0006 §5.6,
    /// "preserving edits").
    NumFormatOnly(NumFormat),
    /// The cell's current `xf` with another font (§5.6).
    FontOnly(Box<Font>),
    /// As `FontOnly`, but `name`, `sz`, `condense` and `extend` are written
    /// only when the [`crate::DeclaredFont::fields`] bit is set (ADR-0039 G-W5).
    DeclaredFontOnly(Box<crate::DeclaredFont>),
    /// The cell's current `xf` with another fill (§5.6).
    FillOnly(Fill),
    /// The cell's current `xf` with other borders (§5.6).
    BorderOnly(Box<Border>),
    ProtectionOnly(Protection),
    AlignmentOnly(Alignment),
    /// Preserve a matching number format and otherwise replace only that group.
    /// None uses the legacy setter rule (any date/time format, or built-in 14).
    EnsureDate(Option<DateKind>),
    /// An `xf` given by its content (components by value or by `Base`
    /// index), not by a session index.
    Xf(Box<XfContent>, BaseStyleCounts),
}

/// The sizes of the style tables when the workbook was opened: entries below
/// them are the file's own (never renumbered), entries at or above them were
/// appended by this session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseStyleCounts {
    pub(crate) fonts: u32,
    pub(crate) fills: u32,
    pub(crate) borders: u32,
    pub(crate) cell_xfs: u32,
    /// ADR-0039 N: entries in `cellStyleXfs` and `cellStyles` at open. Session entries
    /// (added by `add_named_style`) sit at or above them and are never compacted.
    pub(crate) cell_style_xfs: u32,
    pub(crate) cell_styles: u32,
    /// The first `numFmtId` a session may create.
    pub(crate) first_session_numfmt: u32,
    /// Entries in `numFmts` at open (0 when the table is absent).
    pub(crate) numfmts: u32,
    /// Entries in `dxfs` at open. `dxfs` are never compacted; a session
    /// append there vetoes the Base-node return.
    pub(crate) dxfs: u32,
    /// Bit per table in [`BASE_TABLES`] order: the Base had the element.
    pub(crate) exists: u8,
    /// Bit per table: the Base's element had `@count`.
    pub(crate) has_count: u8,
    /// Bit per table: the Base's `@count` (when present) equaled its item
    /// count. Absent counts as accurate; unparsable as inaccurate.
    pub(crate) count_accurate: u8,
}

/// The compacted tables in [`BaseStyleCounts`] bit order.
const BASE_TABLES: [Which; 5] = [Which::NumFmts, Which::Fonts, Which::Fills, Which::Borders, Which::CellXfs];

fn base_bit(w: Which) -> u8 {
    1 << BASE_TABLES.iter().position(|&t| t == w).expect("compacted table")
}

/// A font, fill or border of an `xf`: the file's own entry by index, or a
/// session entry by value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part<T> {
    Base(u32),
    Session(T),
}

/// The number format of an `xf`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NumFmtRef {
    /// A built-in id, or a custom id the file already had.
    Id(u32),
    /// A custom code appended by this session.
    Code(String),
}

/// A `cellXfs` entry by content: stable across sessions that append
/// different entries before it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct XfContent {
    /// Every `xf` attribute except `numFmtId`, `fontId`, `fillId` and
    /// `borderId`, verbatim, sorted by name.
    pub(crate) attrs: Vec<(String, String)>,
    pub(crate) num_fmt: NumFmtRef,
    pub(crate) font: Part<crate::DeclaredFont>,
    pub(crate) fill: Part<Fill>,
    pub(crate) border: Part<Border>,
    /// The `alignment` attributes, sorted by name.
    pub(crate) alignment: Option<Vec<(String, String)>>,
    /// The `protection` attributes, sorted by name.
    pub(crate) protection: Option<Vec<(String, String)>>,
}

/// A `cellXfs` entry resolved to element values, with no table index and no
/// Base/Session distinction (see [`Workbook::xf_resolved`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedXf {
    /// The `xf` element without its four id attributes.
    pub(crate) xf: String,
    /// The format code when the id has one, else the id.
    pub(crate) num_fmt: String,
    pub(crate) font: String,
    pub(crate) fill: String,
    pub(crate) border: String,
}

/// An element as a string that depends on its content only: the name,
/// the attributes sorted, the child elements in order, and the trimmed text of
/// a leaf. Spans, dirty flags and attribute spelling do not enter.
fn render_content(n: &RawNode, skip_attrs: &[&str], out: &mut String) {
    out.push_str(n.name().ns());
    out.push('|');
    out.push_str(n.name().local());
    let mut attrs: Vec<_> = n
        .attrs()
        .iter()
        .filter(|a| !(a.name().ns().is_empty() && skip_attrs.contains(&a.name().local())))
        .map(|a| (a.name().ns().to_owned(), a.name().local().to_owned(), a.value().to_owned()))
        .collect();
    attrs.sort();
    out.push_str(&format!("{attrs:?}["));
    let mut leaf = true;
    for e in n.elements() {
        leaf = false;
        render_content(e, &[], out);
    }
    if leaf {
        out.push_str(n.text().trim());
    }
    out.push(']');
}

const XF_ID_ATTRS: [&str; 4] = ["numFmtId", "fontId", "fillId", "borderId"];

/// The identity of an `xf` for reuse: its ids (an absent id is 0), the other
/// attributes and the two children, each sorted by name.
type XfKey = ([u32; 4], Vec<(String, String)>, Option<Vec<(String, String)>>, Option<Vec<(String, String)>>);

fn xf_key(x: &XfInfo) -> Option<XfKey> {
    let mut ids = [0u32; 4];
    for (slot, k) in ids.iter_mut().zip(XF_ID_ATTRS) {
        if let Some(v) = x.get(k) {
            *slot = v.trim().parse().ok()?;
        }
    }
    let sorted = |v: &Vec<(String, String)>| {
        let mut v = v.clone();
        v.sort();
        v
    };
    let mut attrs: Vec<_> = x.attrs.iter().filter(|(k, _)| !XF_ID_ATTRS.contains(&k.as_str())).cloned().collect();
    attrs.sort();
    Some((ids, attrs, x.alignment.as_ref().map(sorted), x.protection.as_ref().map(sorted)))
}

fn table_node<'d>(root: &'d RawNode, local: &str) -> Option<&'d RawNode> {
    root.elements().find(|e| e.name().ns() == crate::SML_NS && e.name().local() == local)
}

/// The largest values of the id attributes that share a package-wide space,
/// in any XML part.
struct IdScan {
    /// Every `numFmtId`.
    numfmt: u32,
    /// Main-table `dxfId` and `…DxfId` (`cfRule`, table and table-style
    /// elements, pivot formats): references into `dxfs`.
    dxf: Option<u32>,
}

/// Scans every XML part once (review n6: lexical rules, content-type
/// selection, UTF-16 decoded; a part that cannot be decoded refuses).
fn scan_ids(wb: &Workbook, styles_part: &str) -> Result<IdScan> {
    let mut out = IdScan { numfmt: 0, dxf: None };
    let names: Vec<String> = wb.pkg.part_names().map(str::to_owned).collect();
    for name in names {
        if !is_xml_part(wb, &name) {
            continue;
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::read_counts::note(crate::read_counts::Read::StylePart);
        let (numfmt, dxf) = part_ids(&name, &wb.pkg.read_part(&name)?, styles_part)?;
        out.numfmt = out.numfmt.max(numfmt);
        out.dxf = out.dxf.max(dxf);
    }
    Ok(out)
}

fn is_xml_part(wb: &Workbook, name: &str) -> bool {
    wb.pkg.content_type(name).is_some_and(|ct| {
        let e = ct.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        e.ends_with("/xml") || e.ends_with("+xml")
    })
}

/// One part's largest `numFmtId` (0 without one) and largest `dxfId`/`DxfId`, as `scan_ids` reads them.
fn part_ids(name: &str, bytes: &[u8], styles_part: &str) -> Result<(u32, Option<u32>)> {
    let text = decode_xml_text(bytes).ok_or_else(|| Error::Malformed(format!("{name}: cannot decode to scan numFmtId")))?;
    let numfmt = max_attr(name, &text, "numFmtId", &[])?.unwrap_or(0);
    let slicer_tags = if name == styles_part && text.contains("slicerStyleElement") { slicer_style_tags(&text) } else { Vec::new() };
    let mut dxf = None;
    for (needle, excluded) in [("dxfId", slicer_tags.as_slice()), ("DxfId", &[])] {
        if let Some(v) = max_attr(name, &text, needle, excluded)? {
            dxf = dxf.max(Some(v));
        }
    }
    Ok((numfmt, dxf))
}

/// What a style activation reads from one part's text: the largest `numFmtId` and
/// `dxfId`/`DxfId` (an XML part, `scan_ids`) and the largest `s`/`style` (a census sheet,
/// `scan_sheet`); `None` where the part was not read for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PartScan {
    ids: Option<(u32, Option<u32>)>,
    max_s: Option<Option<u32>>,
}

/// The [`PartScan`] of every part other than the styles part an activation read, by part name:
/// what it read of each part's current text (compared with a whole scan in tests). What it read of
/// a text with a source id goes into the workbook's [`TextMemo`].
pub(crate) type ScanMemo = HashMap<String, PartScan>;

/// `s` of an SML `c` or `row`, `style` of an SML `col`, as `scan_sheet` reads it.
fn style_value(node: &RawNode) -> Option<u32> {
    if node.name().ns() != crate::SML_NS {
        return None;
    }
    let attr = match node.name().local() {
        "c" | "row" => "s",
        "col" => "style",
        _ => return None,
    };
    node.attr(QName::new("", attr)).and_then(|v| v.trim().parse::<u32>().ok())
}

/// [`super::scan_sheet`] read from a parsed tree (#656 U2), in one walk: the `t="s"` cells at
/// `sheetData/row/c` as [`super::shared_in_tree`] counts them (#721; the others in
/// `shared_elsewhere`), and the largest [`style_value`] of every element at any depth. With
/// `VERIFY_TREE_COUNT` (on in tests) it is compared with a scan of the part's current text
/// (`read_part`), and a difference panics.
#[cfg_attr(not(any(test, feature = "test-support")), expect(unused_variables))]
fn scan_tree(pkg: &ooxml_core::Package, part: &str, doc: &XmlDocument) -> super::SheetScan {
    let (t, sml) = (QName::new("", "t"), |local| QName::new(crate::SML_NS, local));
    let mut out = super::SheetScan::default();
    // a node and its level on the root/`sheetData`/`row` path (`None`: off it)
    let mut stack = vec![(doc.root(), Some(0u8))];
    while let Some((node, level)) = stack.pop() {
        if node.is(sml("c")) && node.attr(t).is_some_and(|v| v.trim() == "s") {
            *(if level == Some(3) { &mut out.shared } else { &mut out.shared_elsewhere }) += 1;
        }
        let s = style_value(node);
        #[cfg(any(test, feature = "test-support"))]
        let s = s.filter(|_| !(node.is(sml("row")) && crate::mutant_hooks::on(crate::mutant_hooks::Hook::TreeScanIgnoresRowS)));
        out.max_s = out.max_s.max(s);
        stack.extend(node.elements().map(|e| {
            let next = match level {
                Some(0) => "sheetData",
                Some(1) => "row",
                Some(2) => "c",
                _ => "",
            };
            (e, level.filter(|_| !next.is_empty() && e.is(sml(next))).map(|l| l + 1))
        }));
    }
    #[cfg(any(test, feature = "test-support"))]
    if super::VERIFY_TREE_COUNT.get() {
        let text = super::scan_sheet(&pkg.read_part(part).expect("a parsed part reads")).ok().map(|s| (s.shared, s.shared_elsewhere, s.max_s));
        assert_eq!(Some((out.shared, out.shared_elsewhere, out.max_s)), text, "#656 U2: the tree scan of {part} is the scan of its current text");
    }
    out
}

/// The largest `s`/`style` a census scan of an edited sheet's serialized tree finds, from
/// `memo_max` (the scan of the tree's source, the text its `source_id` names) and the edits
/// (ADR-0024, "the style refresh of an edited sheet"): what the serializer re-renders is read from
/// the tree (added), what it no longer writes of the source is read from the source (removed).
/// The result is `max(memo_max, added)` when the source's maximum survives (everything removed is
/// strictly below it) or when `added` reaches it: the output is verbatim source, whose values are
/// all at most `memo_max`, and re-rendered nodes, which are all written and counted in `added`, so
/// `added >= memo_max` (always so for a source without `s`) makes `added` the output's maximum.
/// Otherwise `None` (read the whole part).
pub(crate) fn edited_max_s(doc: &XmlDocument, memo_max: Option<u32>) -> Option<Option<u32>> {
    let mut d = StyleDelta::default();
    d.walk(doc.source(), doc.root());
    #[cfg(any(test, feature = "test-support"))]
    let (at_max, below, strict) = {
        use crate::mutant_hooks::{Hook, on};
        (on(Hook::StyleDeltaRemovedAtMax), on(Hook::StyleDeltaAddedBelowMax), on(Hook::StyleDeltaAddedAboveMax))
    };
    #[cfg(not(any(test, feature = "test-support")))]
    let (at_max, below, strict) = (false, false, false);
    let survives = d.removed.is_none_or(|r| memo_max.is_some_and(|m| r < m || at_max && r == m));
    let reaches = if strict { d.added > memo_max } else { d.added >= memo_max.map(|m| m.saturating_sub(u32::from(below))) };
    (!d.opaque && (survives || reaches)).then(|| memo_max.max(d.added))
}

/// Whether a start tag may hold an attribute named `s` or `style`: some `=` follows that name
/// (an over-estimate: a quoted value can hold the same text). Lets the walk skip the parse of the
/// source tags of re-rendered cells and rows that have no style (an insert shifts every row).
fn may_name_style(tag: &str) -> bool {
    tag.match_indices('=').any(|(i, _)| {
        let name = tag[..i].trim_end();
        let name = &name[name.rfind(|c: char| c.is_ascii_whitespace() || matches!(c, '<' | '"' | '\'')).map_or(0, |p| p + 1)..];
        name == "s" || name == "style"
    })
}

/// What [`edited_max_s`] collects while it follows the serializer (`ooxml_core` `write_node`).
#[derive(Default)]
struct StyleDelta {
    added: Option<u32>,
    removed: Option<u32>,
    opaque: bool,
}

impl StyleDelta {
    /// `node` is written by the serializer and is not a verbatim span: subtree-dirty or created.
    fn walk(&mut self, src: &str, node: &RawNode) {
        let span = node.span();
        // re-rendered from its attributes; a wrong guess only over-counts (the attributes of a
        // tag written as its source are the source's)
        let rerender = node.own_dirty() || span.is_none_or(|s| s.close.is_none() && !node.children().is_empty());
        if rerender {
            // a changed namespace declaration could re-bind the names of verbatim descendants
            self.opaque |= node.attrs().iter().any(|a| a.name().is_namespace_declaration());
            self.added = self.added.max(style_value(node));
            #[cfg(any(test, feature = "test-support"))]
            let ignore_tag = crate::mutant_hooks::on(crate::mutant_hooks::Hook::StyleDeltaIgnoresOldTag);
            #[cfg(not(any(test, feature = "test-support")))]
            let ignore_tag = false;
            if let Some(s) = span.filter(|_| !ignore_tag) {
                let tag = &src[s.start..s.open_end];
                self.opaque |= tag.contains("xmlns");
                if may_name_style(tag) {
                    self.add_removed_text(tag);
                }
            }
        }
        if node.is_deferred() {
            // the content is written as its source
            return;
        }
        #[cfg(any(test, feature = "test-support"))]
        let ignore_gaps = crate::mutant_hooks::on(crate::mutant_hooks::Hook::StyleDeltaIgnoresGaps);
        #[cfg(not(any(test, feature = "test-support")))]
        let ignore_gaps = false;
        // the source of the content that no child writes any more: the gaps between the spans
        // the children keep, in source order (a child out of that order, as a move makes, or
        // from outside the content is not followed: read the whole part)
        let content = node.content_span().filter(|_| !ignore_gaps);
        let mut at = content.as_ref().map_or(0, |c| c.start);
        let mut keep = |this: &mut Self, r: Range<usize>| {
            let Some(c) = &content else { return };
            if r.start < at || r.end > c.end {
                this.opaque = true;
                return;
            }
            if r.start > at {
                this.add_removed_text(&src[at..r.start]);
            }
            at = r.end;
        };
        for item in node.children() {
            match item {
                ooxml_core::RawItem::Element(c) => match c.span() {
                    Some(cs) if !c.subtree_dirty() => keep(self, cs.start..cs.end()),
                    cs => {
                        if let Some(cs) = cs {
                            keep(self, cs.start..cs.end());
                        }
                        self.walk(src, c);
                    }
                },
                ooxml_core::RawItem::Text(t) => {
                    if let Some(r) = t.span() {
                        keep(self, r);
                    }
                }
                // a comment or processing instruction: no element a scan reads
                _ => {}
            }
        }
        if let Some(c) = content
            && at < c.end
        {
            self.add_removed_text(&src[at..c.end]);
        }
    }

    /// Source text that is no longer written: the largest `s`/`style` of any `c`, `row` or `col`
    /// start tag in it (any prefix: an over-count only sends the save to a whole read).
    fn add_removed_text(&mut self, text: &str) {
        use quick_xml::events::Event;
        if !text.contains('<') {
            return;
        }
        let mut reader = quick_xml::Reader::from_str(text);
        reader.config_mut().check_end_names = false;
        loop {
            match reader.read_event() {
                Ok(Event::Start(e) | Event::Empty(e)) => {
                    let local = e.local_name().into_inner();
                    let style_attr: &str = match local {
                        "c" | "row" => "s",
                        "col" => "style",
                        _ => continue,
                    };
                    for a in e.attributes().with_checks(false) {
                        let Ok(a) = a else {
                            self.opaque = true;
                            break;
                        };
                        if a.key.into_inner() != style_attr {
                            continue;
                        }
                        match a.normalized_value(quick_xml::XmlVersion::Implicit1_0) {
                            Ok(v) => self.removed = self.removed.max(v.trim().parse::<u32>().ok()),
                            Err(_) => self.opaque = true,
                        }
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
}

/// Scans every XML part once (review n6: lexical rules, content-type
/// selection, UTF-16 decoded; a part that cannot be decoded refuses), and every
/// census sheet for its largest `s`, reading each part's bytes once. With a
/// `memo`, a part other than the styles part whose current text has an entry takes
/// it instead of being read, and an edited census sheet whose tree's source has one takes
/// its largest `s` from the edits (ADR-0032 §5). Errors come
/// in the order of the two separate passes this replaces: the `numFmtId`/`dxfId`
/// pass over every part first, then the census sheets in sheet order.
fn scan_parts(wb: &Workbook, styles_part: &str, memo: Option<&TextMemo>) -> Result<(IdScan, Option<u32>, ScanMemo, SharedCounts)> {
    let census = super::census_sheet_parts(wb);
    let mut out = IdScan { numfmt: 0, dxf: None };
    let mut seen = ScanMemo::new();
    let mut shared = SharedCounts::new();
    let mut sheet_errors: HashMap<String, Error> = HashMap::new();
    let names: Vec<String> = wb.pkg.part_names().map(str::to_owned).collect();
    #[cfg(any(test, feature = "test-support"))]
    let reuse_edited = crate::mutant_hooks::on(crate::mutant_hooks::Hook::StyleScanReusesEdited);
    #[cfg(not(any(test, feature = "test-support")))]
    let reuse_edited = false;
    for name in names {
        if !is_xml_part(wb, &name) {
            continue;
        }
        let is_census = census.contains(&name);
        let memo = memo.filter(|_| name != styles_part);
        let original = memo.and_then(|m| if reuse_edited { m.source(&wb.pkg, &name) } else { m.current(&wb.pkg, &name) });
        let kept = original.filter(|e| e.ids.is_some() && (!is_census || e.max_s.is_some()));
        // #656 U2: a census sheet whose tree the census walks is walked, not scanned as text
        let tree = if is_census { crate::workbook::census_tree(&wb.pkg, &name) } else { None };
        let entry = match kept {
            Some(e) => {
                #[cfg(any(test, feature = "test-support"))]
                SCAN_MEMO_HITS.set(SCAN_MEMO_HITS.get() + 1);
                PartScan { ids: e.ids, max_s: e.max_s.filter(|_| is_census) }
            }
            None => {
                #[cfg(any(test, feature = "test-support"))]
                crate::read_counts::note(crate::read_counts::Read::StylePart);
                let t0 = crate::workbook::tick();
                let read;
                let bytes: &[u8] = match wb.pkg.parsed_part(&name) {
                    // a clean tree's source is the part's current text (what `read_part` inflates)
                    Some(d) if !d.is_dirty() && !wb.pkg.is_detached(&name) => {
                        // within `max_part_bytes` (the limit `read_part` checks): an opened tree's
                        // source was read under it, and since ADR-0029 R2 the core declines a save
                        // that writes a part above it, so a rebased tree's is too (PR #629 m3)
                        let source = d.source().as_bytes();
                        #[cfg(any(test, feature = "test-support"))]
                        if VERIFY_SCAN_MEMO.get() {
                            assert!(wb.pkg.read_part(&name)? == source, "{name}: a clean tree's source is not its stored bytes");
                        }
                        source
                    }
                    _ => {
                        read = wb.pkg.read_part(&name)?;
                        &read
                    }
                };
                crate::workbook::prof("scan:read_part", t0);
                let t0 = crate::workbook::tick();
                let mut e = PartScan { ids: Some(part_ids(&name, bytes, styles_part)?), max_s: None };
                crate::workbook::prof("scan:part_ids", t0);
                let t0 = crate::workbook::tick();
                // an entry without ids (the save's, across the rebase): the largest `s` it took
                // from the edits
                let delta = match original.filter(|_| is_census).and_then(|e| e.max_s) {
                    Some(max_s) => Some(max_s),
                    // an edited census sheet whose tree's source has an entry: its `s` from the edits
                    None => {
                        let d = memo
                            .filter(|_| is_census)
                            .and_then(|m| m.source(&wb.pkg, &name)?.max_s)
                            .and_then(|m| edited_max_s(wb.pkg.parsed_part(&name)?, m));
                        #[cfg(any(test, feature = "test-support"))]
                        if d.is_some() {
                            SCAN_DELTA_HITS.set(SCAN_DELTA_HITS.get() + 1);
                        }
                        d
                    }
                };
                crate::workbook::prof("scan:delta", t0);
                if let Some(max_s) = delta {
                    e.max_s = Some(max_s);
                } else if let Some(doc) = tree {
                    let t0 = crate::workbook::tick();
                    let scan = scan_tree(&wb.pkg, &name, doc);
                    e.max_s = Some(scan.max_s);
                    shared.insert(name.clone(), scan.shared);
                    crate::workbook::prof("scan:tree", t0);
                } else if is_census {
                    let t0 = crate::workbook::tick();
                    match super::scan_sheet(bytes) {
                        Ok(scan) => {
                            e.max_s = Some(scan.max_s);
                            shared.insert(name.clone(), scan.shared);
                        }
                        Err(err) => {
                            sheet_errors.insert(name.clone(), err);
                        }
                    }
                    crate::workbook::prof("scan:scan_sheet", t0);
                }
                e
            }
        };
        if let Some((numfmt, dxf)) = entry.ids {
            out.numfmt = out.numfmt.max(numfmt);
            out.dxf = out.dxf.max(dxf);
        }
        if name != styles_part {
            seen.insert(name, entry);
        }
    }
    let mut sheet_max_s: Option<u32> = None;
    for p in &census {
        let max_s = match seen.get(p).and_then(|e| e.max_s) {
            Some(m) => m,
            None => match sheet_errors.remove(p) {
                Some(err) => return Err(err),
                // not an XML part by its content type, the styles part, or listed twice: read as before
                None => {
                    let scan = super::scan_sheet(&wb.pkg.read_part(p)?)?;
                    shared.insert(p.clone(), scan.shared);
                    scan.max_s
                }
            },
        };
        sheet_max_s = sheet_max_s.max(max_s);
    }
    Ok((out, sheet_max_s, seen, shared))
}

/// The `t="s"` cell count `scan_sheet` read of each census sheet in one activation, by part
/// name (ADR-0024, "the open reads each census sheet once for both registries"). A part the
/// activation took from the memo or a style delta is not in it.
pub(crate) type SharedCounts = HashMap<String, u64>;

/// What the save takes of each part's output text before it serializes (ADR-0032 §3, ADR-0024 "the
/// save serializes an edited sheet once"), by part name, for [`TextMemo::rekey`] once the rebase
/// has given the parts their new source ids: the entry of every part whose current text has one
/// (the output is that text), and for an edited census sheet whose tree's source has one, its
/// largest `s` from the edits ([`edited_max_s`]) with no `t="s"` count and no ids (the refresh of the rebased package reads them from the output's text). Valid only while
/// nothing changes the package before it serializes.
pub fn output_scans(wb: &Workbook) -> Vec<(String, TextScan)> {
    let census = super::census_sheet_parts(wb);
    #[cfg(any(test, feature = "test-support"))]
    let (keeps_ids, drops_kept, base_entry) = {
        use crate::mutant_hooks::{Hook, on};
        // `StyleScanReusesEdited` takes the source's entry for an edited tree here too
        (on(Hook::OutputMemoKeepsIds), on(Hook::TextMemoDropsKept), on(Hook::OutputTakesBaseEntry) || on(Hook::StyleScanReusesEdited))
    };
    #[cfg(not(any(test, feature = "test-support")))]
    let (keeps_ids, drops_kept, base_entry) = (false, false, false);
    let memo = &wb.text_memo;
    let mut out = Vec::new();
    for name in wb.pkg.part_names() {
        if let Some(e) = memo.current(&wb.pkg, name).filter(|_| !drops_kept) {
            out.push((name.to_owned(), *e));
        } else if census.iter().any(|c| c == name)
            && let Some(doc) = wb.pkg.parsed_part(name)
            && let Some(e) = memo.source(&wb.pkg, name)
        {
            if base_entry {
                out.push((name.to_owned(), *e));
                continue;
            }
            let max_s = e.max_s.and_then(|m| edited_max_s(doc, m));
            if max_s.is_some() {
                #[cfg(any(test, feature = "test-support"))]
                SCAN_DELTA_HITS.set(SCAN_DELTA_HITS.get() + 1);
                // the ids are read from the output's text (the re-rendered source). No `t="s"`
                // count: its delta walk costs about as much as the next session's `scan_sheet`
                // (ADR-0032 G2 note, decision (B))
                let ids = if keeps_ids { e.ids } else { None };
                out.push((name.to_owned(), TextScan { ids, max_s, shared: None }));
            }
        }
    }
    out
}

/// The start tags named `c`, `row` or `col` (any prefix) in `raw`; an overcount (a comment, a
/// foreign namespace) only sends the caller to the exact walk.
fn style_tags(raw: &str) -> usize {
    raw.split('<')
        .skip(1)
        .filter(|t| {
            let name = t.split(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>').next().unwrap_or_default();
            matches!(name.rsplit(':').next(), Some("c" | "row" | "col"))
        })
        .count()
}

/// The largest `numFmtId` and the largest `dxfId`/`DxfId` value in `text`, as `scan_ids` finds them.
fn text_ids(text: &str) -> Result<(Option<u32>, Option<u32>)> {
    let numfmt = max_attr("removed text", text, "numFmtId", &[])?;
    let dxf = max_attr("removed text", text, "dxfId", &[])?.max(max_attr("removed text", text, "DxfId", &[])?);
    Ok((numfmt, dxf))
}

/// What a structural op takes out of the package that a style activation reads (ADR-0024 C6f
/// follow-up 4): the largest `s` of a removed `c`/`row`, the largest `style` of a removed `col`,
/// and the largest `numFmtId` and `dxfId` text of everything removed or rewritten. The style
/// registry holds a maximum of each (`max_ref`, `next_numfmt`); a maximum survives the removal
/// of values strictly below it, because the element that holds it is still there. A removal
/// that reaches or passes a maximum, or that this type cannot see through (`opaque`), is no
/// proof, and the registry is dropped.
#[derive(Clone, Debug, Default)]
pub(crate) struct StyleUses {
    max_s: Option<u32>,
    numfmt: Option<u32>,
    dxf: Option<u32>,
    opaque: bool,
}

impl StyleUses {
    /// Something was removed that cannot be accounted for.
    pub(crate) fn mark_opaque(&mut self) {
        self.opaque = true;
    }

    pub(crate) fn merge(&mut self, other: &StyleUses) {
        self.max_s = self.max_s.max(other.max_s);
        self.numfmt = self.numfmt.max(other.numfmt);
        self.dxf = self.dxf.max(other.dxf);
        self.opaque |= other.opaque;
    }

    /// A worksheet part that goes away (its `SheetScan`).
    pub(crate) fn add_sheet_scan(&mut self, scan: &super::SheetScan) {
        self.max_s = self.max_s.max(scan.max_s);
    }

    /// Text that goes away or is replaced: every `numFmtId`/`dxfId`/`DxfId` value in it.
    pub(crate) fn add_text(&mut self, text: &str) {
        #[cfg(any(test, feature = "test-support"))]
        if crate::mutant_hooks::on(crate::mutant_hooks::Hook::StyleUsesIgnoreText) {
            return;
        }
        if text.len() < 5 {
            // shorter than every needle
            return;
        }
        match text_ids(text) {
            Ok((numfmt, dxf)) => {
                self.numfmt = self.numfmt.max(numfmt);
                self.dxf = self.dxf.max(dxf);
            }
            Err(_) => self.opaque = true,
        }
    }

    /// The decoded text of an XML part as it is now; `None` for a part that is not XML (the
    /// scan reads XML parts only) or is absent, which nothing is lost with.
    fn part_text(&mut self, wb: &Workbook, name: &str) -> Option<String> {
        let Ok(Some(styles)) = styles_part(wb) else {
            self.opaque = true;
            return None;
        };
        if name == styles {
            self.opaque = true;
            return None;
        }
        if !wb.pkg.contains(name) {
            return None;
        }
        let is_xml = wb.pkg.content_type(name).is_some_and(|ct| {
            let e = ct.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
            e.ends_with("/xml") || e.ends_with("+xml")
        });
        if !is_xml {
            return None;
        }
        let text = wb.pkg.read_part(name).ok().and_then(|b| decode_xml_text(&b).map(std::borrow::Cow::into_owned));
        self.opaque |= text.is_none();
        text
    }

    /// Cells whose cached value a strip clears (`positions` are child indices of `<row>` in
    /// `<sheetData>` and of `<c>` in the row): the text of their `<v>` and `<is>` goes.
    pub(crate) fn add_stripped(&mut self, doc: &XmlDocument, positions: &[(usize, usize)]) {
        let Some(data) = doc.root().elements().find(|n| n.is(sml::SheetData::QNAME)) else {
            self.opaque = true;
            return;
        };
        for &(ri, ci) in positions {
            let cell = data.children().get(ri).and_then(ooxml_core::RawItem::as_element).and_then(|r| r.children().get(ci)).and_then(ooxml_core::RawItem::as_element);
            let Some(cell) = cell else {
                self.opaque = true;
                continue;
            };
            for child in cell.elements().filter(|e| !e.is(sml::CellFormula::QNAME)) {
                self.add_node(child);
            }
        }
    }

    /// An XML part that goes away, read from the package as it is now.
    pub(crate) fn add_part(&mut self, wb: &Workbook, name: &str) {
        if let Some(text) = self.part_text(wb, name) {
            self.add_text(&text);
        }
    }

    /// An XML part the op replaces by `new` (its bytes, rendered only when the old text has a
    /// scan name): when its largest `numFmtId` and `dxfId` do not change, the part loses nothing
    /// a scan reads, whatever else changed in it (a rewritten formula, a selected tab).
    pub(crate) fn add_replaced(&mut self, wb: &Workbook, name: &str, new: Option<&dyn Fn() -> Vec<u8>>) {
        let Some(old) = self.part_text(wb, name) else { return };
        if old.len() < 5 {
            return;
        }
        let Ok(before) = text_ids(&old) else {
            self.opaque = true;
            return;
        };
        if before == (None, None) {
            return;
        }
        #[cfg(any(test, feature = "test-support"))]
        if crate::mutant_hooks::on(crate::mutant_hooks::Hook::StyleUsesIgnoreText) {
            return;
        }
        if let Some(new) = new {
            match decode_xml_text(&new()).and_then(|t| text_ids(&t).ok()) {
                Some(after) if after == before => return,
                // a replaced part that gained a larger value is no removal
                Some(after) if after.0 > before.0 || after.1 > before.1 => self.opaque = true,
                Some(_) => {}
                None => self.opaque = true,
            }
        }
        self.numfmt = self.numfmt.max(before.0);
        self.dxf = self.dxf.max(before.1);
    }

    /// `s` of a removed `c` or `row`, `style` of a removed `col`.
    fn add_style_attr(&mut self, node: &RawNode) {
        let ignore_style = {
            #[cfg(any(test, feature = "test-support"))]
            {
                crate::mutant_hooks::on(crate::mutant_hooks::Hook::StyleUsesIgnoreRowCol) && matches!(node.name().local(), "row" | "col")
            }
            #[cfg(not(any(test, feature = "test-support")))]
            {
                false
            }
        };
        if !ignore_style && node.name().ns() == crate::SML_NS {
            let style_attr = match node.name().local() {
                "c" | "row" => Some("s"),
                "col" => Some("style"),
                _ => None,
            };
            if let Some(v) = style_attr.and_then(|a| node.attr(QName::new("", a))).and_then(|v| v.trim().parse::<u32>().ok()) {
                self.max_s = self.max_s.max(Some(v));
            }
        }
    }

    /// A removed `row` or `c` of a worksheet parsed from `source`. When its subtree is unedited the
    /// text is read from its span in `source` (what a scan reads, and no child is built: a delete
    /// of a column removes a cell per row); an edited one is walked as [`StyleUses::add_node`].
    pub(crate) fn add_removed(&mut self, source: &str, node: &RawNode) {
        let Some(span) = node.span().filter(|_| !node.subtree_dirty()) else {
            return self.add_node(node);
        };
        let Some(raw) = source.get(span.start..span.end()) else {
            self.opaque = true;
            return;
        };
        // a scan counts `s` of a `c`/`row` at any depth: a start tag of that name nested deeper
        // than the row's own cells (in an `extLst`, say) is read by the walk (#574 m2)
        let direct = if node.name().local() == "row" { node.elements().filter(|e| matches!(e.name().local(), "c" | "row" | "col")).count() } else { 0 };
        if style_tags(raw) > 1 + direct {
            return self.add_node(node);
        }
        self.add_text(raw);
        self.add_style_attr(node);
        if node.name().local() == "row" {
            for cell in node.elements() {
                self.add_style_attr(cell);
            }
        }
    }

    /// A container that loses element children: a non-whitespace text child may join another
    /// across the gap into text a scan reads (`numFmtId='` + `9000'`), which is not shown (#574 m3).
    pub(crate) fn add_container(&mut self, node: &RawNode) {
        self.opaque |= node.children().iter().any(|i| matches!(i, ooxml_core::RawItem::Text(t) if !t.value().trim().is_empty()));
    }

    /// An element that is removed with its subtree: `s` of cells and rows, `style` of columns,
    /// the text and the attributes of everything in it.
    pub(crate) fn add_node(&mut self, node: &RawNode) {
        self.add_style_attr(node);
        #[cfg(any(test, feature = "test-support"))]
        let ignore_text = crate::mutant_hooks::on(crate::mutant_hooks::Hook::StyleUsesIgnoreText);
        #[cfg(not(any(test, feature = "test-support")))]
        let ignore_text = false;
        for a in node.attrs().iter().filter(|_| !ignore_text) {
            self.add_text(a.value());
            let local = a.name().local();
            for (needle, slot) in [("numFmtId", 0), ("dxfId", 1), ("DxfId", 1)] {
                if local.ends_with(needle)
                    && let Ok(v) = a.value().trim().parse::<u64>()
                {
                    let v = Some(v.min(u64::from(u32::MAX)) as u32);
                    let to = if slot == 0 { &mut self.numfmt } else { &mut self.dxf };
                    *to = (*to).max(v);
                }
            }
        }
        for item in node.children() {
            match item {
                ooxml_core::RawItem::Element(n) => self.add_node(n),
                ooxml_core::RawItem::Text(t) => self.add_text(t.value()),
                _ => self.opaque = true,
            }
        }
    }
}

impl Styles {
    /// Whether this registry is what a fresh activation of the package gives after `removed`
    /// left it: nothing removed reaches a maximum the registry holds (`max_ref` of `cellXfs`
    /// and `dxfs`, `next_numfmt`).
    pub(crate) fn survives_removal(&self, removed: &StyleUses) -> bool {
        let below = |r: Option<u32>, w: Which| r.is_none_or(|r| self.max_ref.get(&w).is_some_and(|m| r < *m));
        !removed.opaque
            && below(removed.max_s, Which::CellXfs)
            && below(removed.dxf, Which::Dxfs)
            && removed.numfmt.is_none_or(|n| n <= 163 || n + 1 < self.next_numfmt)
    }
}

/// Opening tags whose unqualified dxfId indexes x14:dxfs (MS-XLSX
/// §2.6.45 and §2.4.24). Match the namespace and the extension path.
fn slicer_style_tags(text: &str) -> Vec<Range<usize>> {
    const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
    let Ok(doc) = XmlDocument::parse(text.as_bytes()) else { return Vec::new() };
    if !doc.root().is(sml::Stylesheet::QNAME) || doc.source() != text {
        return Vec::new();
    }
    let mut nodes = vec![doc.root()];
    for (ns, local) in [
        (crate::SML_NS, "extLst"),
        (crate::SML_NS, "ext"),
        (X14, "slicerStyles"),
        (X14, "slicerStyle"),
        (X14, "slicerStyleElements"),
        (X14, "slicerStyleElement"),
    ] {
        let name = QName::new(ns, local);
        nodes = nodes.into_iter().flat_map(RawNode::elements).filter(|node| node.is(name)).collect();
    }
    nodes.into_iter().filter_map(RawNode::span).map(|span| span.start..span.open_end).collect()
}

/// The largest value of attributes whose name ends with `needle` in `text`.
/// Skip exact unqualified names in the excluded opening tags, which are
/// in document order. Outside those tags keep the conservative suffix scan.
fn max_attr(name: &str, text: &str, needle: &str, excluded: &[Range<usize>]) -> Result<Option<u32>> {
    let mut best: Option<u32> = None;
    {
        let b = text.as_bytes();
        let mut i = 0;
        while let Some(off) = text[i..].find(needle) {
            let attr = i + off;
            let mut j = attr + needle.len();
            i = j;
            if attr > 0 && b[attr - 1].is_ascii_whitespace()
                && excluded.get(excluded.partition_point(|tag| tag.end <= attr)).is_some_and(|tag| tag.contains(&attr))
            {
                continue;
            }
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            if b.get(j) != Some(&b'=') {
                continue;
            }
            j += 1;
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            let Some(&q) = b.get(j).filter(|q| **q == b'"' || **q == b'\'') else { continue };
            let start = j + 1;
            let end = text[start..].find(q as char).map(|e| start + e).unwrap_or(start);
            let raw = &text[start..end];
            // a value with references (`&#49;70`) is decoded, never skipped:
            // the scan must not under-estimate (ADR-0006 n6; PR #50 review m7)
            let value = if raw.contains('&') {
                std::borrow::Cow::Owned(decode_references(raw).ok_or_else(|| Error::Malformed(format!("{name}: cannot decode {needle} value {raw:?}")))?)
            } else {
                std::borrow::Cow::Borrowed(raw)
            };
            let v = value.trim_matches([' ', '\t', '\r', '\n']);
            if let Ok(v) = v.parse::<u64>() {
                best = best.max(Some(v.min(u64::from(u32::MAX)) as u32));
            }
        }
    }
    Ok(best)
}

/// Decodes the five predefined entities and numeric character references of
/// an attribute value; `None` for anything else (an unknown entity, a bad
/// reference).
fn decode_references(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find(';')?;
        let name = &after[..end];
        let ch = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let n = if let Some(h) = name.strip_prefix("#x") {
                    u32::from_str_radix(h, 16).ok()?
                } else {
                    name.strip_prefix('#')?.parse::<u32>().ok()?
                };
                char::from_u32(n)?
            }
        };
        out.push(ch);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn decode_xml_text(b: &[u8]) -> Option<std::borrow::Cow<'_, str>> {
    let utf16 = |le: bool, b: &[u8]| -> Option<std::borrow::Cow<'_, str>> {
        let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| if le { u16::from_le_bytes(*c) } else { u16::from_be_bytes(*c) }).collect();
        String::from_utf16(&units).ok().map(std::borrow::Cow::Owned)
    };
    match b {
        [0xFF, 0xFE, rest @ ..] => utf16(true, rest),
        [0xFE, 0xFF, rest @ ..] => utf16(false, rest),
        _ => std::str::from_utf8(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)).ok().map(std::borrow::Cow::Borrowed),
    }
}

/// The workbook's styles part, if it has one (through the workbook
/// relationship, as Phase0 locates it).
pub(crate) fn styles_part(wb: &Workbook) -> Result<Option<String>> {
    let rels = wb.pkg.relationships(&wb.workbook_part)?;
    Ok(rels.by_type(REL_STYLES).next().and_then(|r| rels.resolve(r)).filter(|p| wb.pkg.contains(p)))
}

impl Styles {
    /// Activates the registry. [`Error::NoStylesPart`] without a styles
    /// part; [`Error::UnsupportedStylesPart`] when its root is not a
    /// SpreadsheetML `styleSheet`.
    pub fn activate(wb: &mut Workbook) -> Result<Styles> {
        Ok(Self::activate_with(wb, false)?.0)
    }

    /// [`Self::activate`], also returning what it read of each part. With `memo`, the workbook's
    /// [`TextMemo`] is taken for the parts whose text it describes (ADR-0032 §5), and what was read
    /// of a text with a source id is recorded in it. In tests (`VERIFY_SCAN_MEMO`, on by default) a
    /// result that used a non-empty memo is compared with an activation that reads every part.
    pub fn activate_with(wb: &mut Workbook, memo: bool) -> Result<(Styles, ScanMemo)> {
        let (st, scanned, _) = Self::activate_counting(wb, memo)?;
        Ok((st, scanned))
    }

    /// [`Self::activate_with`], also returning the `t="s"` counts of the census sheets it read.
    pub(crate) fn activate_counting(wb: &mut Workbook, memo: bool) -> Result<(Styles, ScanMemo, SharedCounts)> {
        #[cfg(any(test, feature = "test-support"))]
        ACTIVATIONS.set(ACTIVATIONS.get() + 1);
        let mut m = memo.then(|| std::mem::take(&mut wb.text_memo));
        #[cfg(any(test, feature = "test-support"))]
        let verify = m.as_ref().is_some_and(|m| !m.is_empty()) && VERIFY_SCAN_MEMO.get();
        let out = Self::activate_inner(wb, m.as_ref());
        if let Some(m) = m.as_mut()
            && let Ok((_, seen, shared)) = &out
        {
            for (name, e) in seen {
                m.record(&wb.pkg, name, TextScan { ids: e.ids, max_s: e.max_s, shared: shared.get(name).copied() });
            }
        }
        if let Some(m) = m {
            wb.text_memo = m;
        }
        let out = out?;
        #[cfg(any(test, feature = "test-support"))]
        if verify {
            let (full, full_scan, _) = Self::activate_inner(wb, None)?;
            assert_eq!(out.0.dump(), full.dump(), "the style registry from the scan memo differs from a whole scan");
            assert_eq!(out.1, full_scan, "the scan memo differs from a whole scan");
        }
        Ok(out)
    }

    fn activate_inner(wb: &mut Workbook, memo: Option<&TextMemo>) -> Result<(Styles, ScanMemo, SharedCounts)> {
        let part = styles_part(wb)?.ok_or(Error::NoStylesPart)?;
        let (ids, sheet_max_s, scanned, shared) = scan_parts(wb, &part, memo)?;
        let max_id = ids.numfmt;
        let doc = super::current_document(wb.pkg.xml_part(&part)?)?;
        let root = doc.root();
        if !root.is(sml::Stylesheet::QNAME) {
            return Err(Error::UnsupportedStylesPart(format!("{part}: root is {{{}}}{}", root.name().ns(), root.name().local())));
        }
        if root.elements().any(|e| e.is(MC_ALTERNATE_CONTENT)) {
            // a table wrapped in AC is neither present nor absent (review n9)
            return Err(ooxml_core::Error::UnresolvedSibling(sml::Stylesheet::QNAME).into());
        }
        let mut st = Styles {
            part: part.clone(),
            root_prefix: root.name().prefix().map(str::to_owned),
            tables: HashMap::new(),
            prefixes: HashMap::new(),
            exists: HashSet::new(),
            count_attr: HashSet::new(),
            csx: Table::default(),
            cell_styles: Table::default(),
            next_numfmt: max_id.max(163) + 1,
            custom_codes: Arc::default(),
            dxf_codes: Arc::default(),
            redefined: Arc::default(),
            codes: Arc::default(),
            custom_count: 0,
            default: None,
            default_unreadable: false,
            xfs: Arc::default(),
            csx_infos: Arc::default(),
            named: Arc::default(),
            max_ref: HashMap::new(),
        };
        let entry = |w: Which| match w {
            Which::NumFmts => sml::NumberingFormat::QNAME,
            Which::Fonts => sml::Font::QNAME,
            Which::Fills => sml::Fill::QNAME,
            Which::Borders => sml::Border::QNAME,
            Which::CellXfs => sml::CellFormat::QNAME,
            Which::Dxfs => sml::DifferentialFormat::QNAME,
        };
        if let Some(d) = ids.dxf {
            st.max_ref.insert(Which::Dxfs, d);
        }
        for w in [Which::NumFmts, Which::Fonts, Which::Fills, Which::Borders, Which::CellXfs, Which::Dxfs] {
            let node = table_node(root, w.name());
            if let Some(n) = node {
                st.exists.insert(w);
                st.prefixes.insert(w, n.name().prefix().map(str::to_owned));
                if n.attr(QName::new("", "count")).is_some() {
                    st.count_attr.insert(w);
                }
            }
            st.tables.insert(w, Table::read(&doc, node, entry(w)));
        }
        // fills 0 and 1 are reserved; 0 is a reuse target only as canonical `none`
        let none_key = render::<sml::Fills>(st.prefix(Which::Fills).as_deref(), |p| build_fill(p, &Fill::NoFill))?;
        let gray_key = render::<sml::Fills>(st.prefix(Which::Fills).as_deref(), |p| build_fill(p, &gray125()))?;
        Arc::make_mut(&mut st.tables.get_mut(&Which::Fills).expect("read").reuse).retain(|k, i| *i >= 2 || (*i == 0 && *k == none_key) || (*i == 1 && *k == gray_key));
        // number formats
        if let Some(n) = table_node(root, "numFmts") {
            let use_smallest = !st.table(Which::NumFmts).has_ac;
            let mut exact_by_id = HashMap::new();
            for e in n.elements().filter(|e| e.is(sml::NumberingFormat::QNAME)) {
                let Some(id) = e.attr(QName::new("", "numFmtId")).and_then(|v| v.trim().parse::<u32>().ok()) else {
                    continue;
                };
                let code = e.attr(QName::new("", "formatCode"));
                let exact = code.filter(|_| e.attrs().len() == 2 && e.elements().next().is_none());
                if use_smallest && id >= 164 {
                    // An incomplete, non-exact or conflicting record disqualifies the ID.
                    exact_by_id.entry(id).and_modify(|prior| {
                        if *prior != exact {
                            *prior = None;
                        }
                    }).or_insert(exact);
                }
                let Some(code) = code else { continue };
                Arc::make_mut(&mut st.codes).insert(id, code.to_owned());
                if id < 164 {
                    Arc::make_mut(&mut st.redefined).insert(id);
                } else {
                    st.custom_count += 1;
                    if exact.is_some() {
                        Arc::make_mut(&mut st.custom_codes).entry(code.to_owned()).or_insert(id);
                    }
                }
            }
            // Keep the first-entry policy when the current choice is ambiguous.
            let choices = Arc::make_mut(&mut st.custom_codes);
            for (&id, &code) in &exact_by_id {
                if let Some(code) = code
                    && let Some(choice) = choices.get_mut(code)
                    && exact_by_id.get(choice).copied().flatten() == Some(code)
                {
                    *choice = (*choice).min(id);
                }
            }
        }
        if let Some(dxfs) = table_node(root, "dxfs") {
            for dxf in dxfs.elements().filter(|e| e.is(sml::DifferentialFormat::QNAME)) {
                let Some(n) = dxf.elements().find(|e| e.is(sml::NumberingFormat::QNAME)) else { continue };
                let (Some(id), Some(code)) = (n.attr(QName::new("", "numFmtId")).and_then(|v| v.trim().parse::<u32>().ok()), n.attr(QName::new("", "formatCode"))) else {
                    continue;
                };
                if (164..=65_535).contains(&id) && st.codes.get(&id).is_none_or(|existing| existing == code) {
                    Arc::make_mut(&mut st.dxf_codes).entry(code.to_owned()).and_modify(|existing| *existing = (*existing).min(id)).or_insert(id);
                }
            }
        }
        // xfs, cell style xfs, named styles
        let xfs = |local: &str| -> Vec<Option<XfInfo>> {
            table_node(root, local)
                .map(|t| t.elements().map(|e| e.is(sml::CellFormat::QNAME).then(|| XfInfo::read(e))).collect())
                .unwrap_or_default()
        };
        st.xfs = Arc::new(xfs("cellXfs"));
        st.csx_infos = Arc::new(xfs("cellStyleXfs"));
        st.csx = Table::read(&doc, table_node(root, "cellStyleXfs"), sml::CellFormat::QNAME);
        // ADR-0039 N: the reuse maps of these two tables are never read (a named style is looked up by name)
        st.csx.reuse = Arc::default();
        st.cell_styles = Table::read(&doc, table_node(root, "cellStyles"), sml::CellStyle::QNAME);
        st.cell_styles.reuse = Arc::default();
        if st.csx.count > 0 {
            st.default = if st.csx.stable { st.csx_infos.first().cloned().flatten() } else { None };
            st.default_unreadable = st.default.is_none();
        } else {
            st.default = st.xfs.first().cloned().flatten();
        }
        for x in st.xfs.iter().chain(st.csx_infos.iter()).flatten() {
            for (k, w) in [("fontId", Which::Fonts), ("fillId", Which::Fills), ("borderId", Which::Borders)] {
                if let Some(v) = x.get(k).and_then(|v| v.trim().parse::<u32>().ok()) {
                    let e = st.max_ref.entry(w).or_insert(0);
                    *e = (*e).max(v);
                }
            }
        }
        if let Some(m) = sheet_max_s {
            st.max_ref.insert(Which::CellXfs, m);
        }
        if let Some(cs) = table_node(root, "cellStyles") {
            for e in cs.elements().filter(|e| e.is(sml::CellStyle::QNAME)) {
                if let (Some(n), Some(x)) = (e.attr(QName::new("", "name")), e.attr(QName::new("", "xfId")).and_then(|v| v.trim().parse().ok())) {
                    Arc::make_mut(&mut st.named).push((n.to_owned(), x));
                }
            }
        }
        Ok((st, scanned, shared))
    }

    fn prefix(&self, w: Which) -> Option<String> {
        if self.exists.contains(&w) { self.prefixes.get(&w).cloned().flatten() } else { self.root_prefix.clone() }
    }

    fn table(&self, w: Which) -> &Table {
        self.tables.get(&w).expect("all tables read")
    }

    /// Whether an index-stable cell format explicitly unlocks the cell.
    pub(crate) fn directly_unlocked(&self, index: u32) -> Result<bool> {
        self.table(Which::CellXfs).require_stable()?;
        Ok(self.xfs.get(index as usize).and_then(Option::as_ref)
            .and_then(|xf| xf.protection.as_ref())
            .is_some_and(|attributes| attributes.iter().any(|(name, value)| {
                name == "locked" && matches!(value.trim(), "0" | "false")
            })))
    }

    /// Entries in `cellXfs`.
    pub(crate) fn xf_count(&self) -> u32 {
        self.table(Which::CellXfs).count
    }

    /// The number format code of a `cellXfs` index (built-in table, or
    /// the file's `numFmts`), and whether it is a date.
    pub(crate) fn num_format_of(&self, s: u32) -> (Option<u32>, Option<String>) {
        let id = self.xfs.get(s as usize).cloned().flatten().and_then(|x| x.get("numFmtId").and_then(|v| v.trim().parse::<u32>().ok()));
        let code = id.and_then(|i| self.codes.get(&i).cloned().or_else(|| BUILTIN.iter().find(|(b, _)| u32::from(*b) == i).map(|(_, c)| (*c).to_owned())));
        (id, code)
    }

    /// Plans a style request for a cell whose current `s` is `current`.
    pub(crate) fn plan(&self, wb: &mut Workbook, req: &StyleRequest, current: u32, staged: Option<&XmlDocument>) -> Result<StylePlan> {
        let mut p = Planner { next: self.clone(), staged: staged.cloned() };
        let s = match req {
            StyleRequest::Index(n) => {
                p.next.table(Which::CellXfs).require_stable()?;
                if *n >= p.next.table(Which::CellXfs).count {
                    return Err(Error::StyleIndexOutOfRange { index: *n, count: p.next.table(Which::CellXfs).count });
                }
                *n
            }
            StyleRequest::RowWithColumnDefaults { row, column } => {
                let mut spec = p.current(wb, *row)?;
                let fallback = p.current(wb, *column)?;
                if spec.opaque || fallback.opaque {
                    return Err(Error::NotExpressible("Cannot combine opaque row and column formats".into()));
                }
                let (row_num_fmt, row_code) = p.next.num_format_of(*row);
                for (key, apply, use_column) in [
                    ("numFmtId", "applyNumberFormat", row_num_fmt.is_none_or(|id| id == 0) || row_code.is_none()),
                    ("fontId", "applyFont", spec.get("fontId").is_none_or(|id| id == "0") && spec.get("applyFont") != Some("1")),
                    ("fillId", "applyFill", spec.get("fillId").is_none_or(|id| id == "0") && spec.get("applyFill") != Some("1")),
                    ("borderId", "applyBorder", spec.get("borderId").is_none_or(|id| id == "0") && spec.get("applyBorder") != Some("1")),
                ] {
                    if use_column && let Some(value) = fallback.get(key) {
                        spec.set(key, value);
                        spec.set(apply, fallback.get(apply).unwrap_or("1"));
                    }
                }
                if spec.alignment.is_none() && fallback.alignment.is_some() {
                    spec.alignment = fallback.alignment;
                    spec.set("applyAlignment", "1");
                }
                if spec.protection.is_none() && fallback.protection.is_some() {
                    spec.protection = fallback.protection;
                    spec.set("applyProtection", "1");
                }
                p.xf(wb, spec)?
            }
            StyleRequest::Format(f) => p.format(wb, f)?,
            StyleRequest::Patch(f) => p.patch(wb, f, current)?,
            StyleRequest::Xf(c, base) => p.content(wb, c, base)?,
            StyleRequest::Named(name) => p.named(wb, name, current)?,
            StyleRequest::NumFormatOnly(nf) => p.derive(wb, &Group::NumFormat(nf), current)?,
            StyleRequest::FontOnly(f) => p.derive(wb, &Group::Font(f), current)?,
            StyleRequest::DeclaredFontOnly(f) => p.derive(wb, &Group::DeclaredFont(f), current)?,
            StyleRequest::FillOnly(f) => p.derive(wb, &Group::Fill(f), current)?,
            StyleRequest::BorderOnly(b) => p.derive(wb, &Group::Border(b), current)?,
            StyleRequest::AlignmentOnly(alignment) => {
                Format { alignment: Some(alignment.clone()), ..Format::default() }.validate()?;
                let mut spec = p.current(wb, current)?;
                if spec.opaque {
                    return Err(Error::NotExpressible(format!("cellXfs[{current}] has content the registry does not model")));
                }
                let attrs = alignment.attrs();
                spec.alignment = (!attrs.is_empty()).then(|| attrs.into_iter().map(|(key, value)| (key.into(), value)).collect());
                spec.set("applyAlignment", if spec.alignment.is_some() { "1" } else { "0" });
                p.xf(wb, spec)?
            }
            StyleRequest::ProtectionOnly(protection) => {
                let mut spec = p.current(wb, current)?;
                if spec.opaque {
                    return Err(Error::NotExpressible(format!("cellXfs[{current}] has content the registry does not model")));
                }
                spec.protection = Some(vec![
                    ("locked".into(), u8::from(protection.locked).to_string()),
                    ("hidden".into(), u8::from(protection.hidden).to_string()),
                ]);
                spec.set("applyProtection", "1");
                p.xf(wb, spec)?
            }
            StyleRequest::EnsureDate(kind) => {
                let (id, code) = p.next.num_format_of(current);
                let custom = id.filter(|i| p.next.codes.contains_key(i)).and(code);
                let code = custom.as_deref();
                let keep = match kind {
                    Some(kind) => date_kind(id, code) == Some(*kind),
                    None => is_date_format(id, code),
                };
                if keep && p.next.table(Which::CellXfs).stable {
                    current
                } else {
                    let with_fallback = |id, code: &str| {
                        if p.next.redefined.contains(&u32::from(id)) {
                            NumFormat::Code(code.into())
                        } else {
                            NumFormat::Builtin(id)
                        }
                    };
                    let format = match kind {
                        None | Some(DateKind::Date) => NumFormat::DefaultDate,
                        Some(DateKind::Time) => with_fallback(21, "h:mm:ss"),
                        Some(DateKind::DateTime) => with_fallback(22, "m/d/yyyy h:mm"),
                        Some(DateKind::Elapsed) => with_fallback(46, "[h]:mm:ss"),
                    };
                    p.derive(wb, &Group::NumFormat(&format), current)?
                }
            }
        };
        self.check_limits(&p.next)?;
        Ok(StylePlan { s, staged: p.staged, next: p.next })
    }
}

impl Styles {
    /// Only a table this plan grows is checked: a file already past a
    /// limit can still apply, reuse and derive from existing entries.
    fn check_limits(&self, n: &Styles) -> Result<()> {
        let check = |table: &'static str, before: u32, after: u32| -> Result<()> {
            if after > before && after > limit(table) { Err(Error::StyleTableFull { table: table.into(), limit: limit(table) }) } else { Ok(()) }
        };
        check("cellXfs+cellStyleXfs", self.table(Which::CellXfs).count + self.csx.count, n.table(Which::CellXfs).count + n.csx.count)?;
        check("fonts", self.table(Which::Fonts).count, n.table(Which::Fonts).count)?;
        check("fills", self.table(Which::Fills).count, n.table(Which::Fills).count)?;
        check("borders", self.table(Which::Borders).count, n.table(Which::Borders).count)?;
        check("custom numFmts", self.custom_count, n.custom_count)?;
        Ok(())
    }
}

/// The font to validate: an undeclared name is not written, so only a declared one is checked.
fn probe_font(f: &crate::DeclaredFont) -> Font {
    let name = if f.fields & super::read::DECLARED_FONT_NAME != 0 { f.font.name.clone() } else { "x".into() };
    Font { name, ..f.font.clone() }
}

/// The group a preserving edit replaces.
enum Group<'a> {
    NumFormat(&'a NumFormat),
    Font(&'a Font),
    DeclaredFont(&'a crate::DeclaredFont),
    Fill(&'a Fill),
    Border(&'a Border),
}

impl Styles {
    /// Plans one differential format (ADR-0006 §5.8): reused when an
    /// existing `dxf` has exactly its canonical bytes, else appended. The
    /// result's `s` is the `dxf` index.
    pub(crate) fn plan_dxf(&self, wb: &mut Workbook, d: &DxfFormat) -> Result<StylePlan> {
        let mut p = Planner { next: self.clone(), staged: None };
        let s = p.dxf(wb, d)?;
        Ok(StylePlan { s, staged: p.staged, next: p.next })
    }
}

// ADR-0039 N
/// A named cell style to add (`cellStyleXfs` entry plus `cellStyles` entry): the groups of a
/// cell patch, each applied to the style when set (`apply*="1"`), and the `cellStyle` attributes.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedStyleSpec {
    pub name: String,
    pub builtin_id: Option<u32>,
    pub hidden: bool,
    pub num_format: Option<NumFormat>,
    pub font: Option<crate::DeclaredFont>,
    pub fill: Option<Fill>,
    pub border: Option<Border>,
    pub alignment: Option<Alignment>,
    pub protection: Option<Protection>,
}

impl Styles {
    /// ADR-0039 N: plans one named style (appended to `cellStyleXfs` and `cellStyles`).
    pub(crate) fn plan_named_style(&self, wb: &mut Workbook, spec: &NamedStyleSpec) -> Result<StylePlan> {
        let mut p = Planner { next: self.clone(), staged: None };
        p.add_named_style(wb, spec)?;
        self.check_limits(&p.next)?;
        Ok(StylePlan { s: p.next.csx.count - 1, staged: p.staged, next: p.next })
    }
}

struct Planner {
    next: Styles,
    staged: Option<XmlDocument>,
}

/// Appends under table `T` of the staged `styleSheet`.
fn append_to<T>(doc: &mut XmlDocument, set_count: Option<u32>, build: impl FnOnce(&mut LensMut<'_, T>) -> Result<()>) -> Result<()>
where
    T: ElementSpec + ChildOf<sml::Stylesheet>,
{
    let mut ss = doc.lens_mut::<sml::Stylesheet>()?;
    let mut t = ss.get_or_insert::<T>()?;
    build(&mut t)?;
    if let Some(n) = set_count {
        t.set_attr(QName::new("", "count"), &n.to_string())?;
    }
    Ok(())
}

impl Planner {
    fn stage(&mut self, wb: &mut Workbook) -> Result<&mut XmlDocument> {
        if self.staged.is_none() {
            self.staged = Some(wb.pkg.xml_part(&self.next.part)?.clone());
        }
        Ok(self.staged.as_mut().expect("staged"))
    }

    /// Reuses an entry with exactly these bytes, else appends it.
    fn entry<T>(&mut self, wb: &mut Workbook, w: Which, build: &dyn Fn(&mut LensMut<'_, T>) -> Result<()>) -> Result<u32>
    where
        T: ElementSpec + ChildOf<sml::Stylesheet>,
    {
        let key = render::<T>(self.next.prefix(w).as_deref(), |p| build(p))?;
        let t = self.next.table(w);
        if t.stable
            && let Some(&i) = t.reuse.get(&key)
        {
            return Ok(i);
        }
        self.ensure_reserved(wb, w)?;
        self.push::<T>(wb, w, key, build)
    }

    /// Appends a new entry after the dangling-reference check (ADR-0006 §2,
    /// review m2): an existing reference at or past the end would silently
    /// start meaning the new entry.
    fn push<T>(&mut self, wb: &mut Workbook, w: Which, key: String, build: &dyn Fn(&mut LensMut<'_, T>) -> Result<()>) -> Result<u32>
    where
        T: ElementSpec + ChildOf<sml::Stylesheet>,
    {
        let count = self.next.table(w).count;
        if let Some(&m) = self.next.max_ref.get(&w)
            && m >= count
        {
            return Err(Error::DanglingReference { table: w.name().into(), index: m });
        }
        self.push_reserved::<T>(wb, w, key, build)
    }

    /// Appends without the dangling check: the reserved entries give an
    /// index-0 (or `fills[1]`) reference exactly the meaning a reader
    /// already assumes (review n8).
    fn push_reserved<T>(&mut self, wb: &mut Workbook, w: Which, key: String, build: &dyn Fn(&mut LensMut<'_, T>) -> Result<()>) -> Result<u32>
    where
        T: ElementSpec + ChildOf<sml::Stylesheet>,
    {
        let t = self.next.table(w);
        if t.has_ac {
            return Err(ooxml_core::Error::UnresolvedSibling(T::QNAME).into());
        }
        t.require_stable()?;
        let index = t.count;
        let created = !self.next.exists.contains(&w);
        let set_count = (created || self.next.count_attr.contains(&w)).then_some(index + 1);
        let doc = self.stage(wb)?;
        append_to::<T>(doc, set_count, |p| build(p))?;
        if created {
            self.next.exists.insert(w);
            self.next.count_attr.insert(w);
            self.next.prefixes.insert(w, self.next.root_prefix.clone());
        }
        let t = self.next.tables.get_mut(&w).expect("read");
        t.count += 1;
        Arc::make_mut(&mut t.reuse).entry(key).or_insert(index);
        Ok(index)
    }

    /// Reserved leading entries of an empty table (ADR-0006 §5.4).
    fn ensure_reserved(&mut self, wb: &mut Workbook, w: Which) -> Result<()> {
        let count = self.next.table(w).count;
        match w {
            Which::Fonts if count == 0 => {
                let f = Font::default();
                let key = render::<sml::Fonts>(self.next.prefix(w).as_deref(), |p| build_font(p, &f))?;
                self.push_reserved::<sml::Fonts>(wb, w, key, &|p| build_font(p, &f))?;
            }
            Which::Borders if count == 0 => {
                let b = Border::default();
                let key = render::<sml::Borders>(self.next.prefix(w).as_deref(), |p| build_border(p, &b))?;
                self.push_reserved::<sml::Borders>(wb, w, key, &|p| build_border(p, &b))?;
            }
            Which::Fills if count < 2 => {
                for k in count..2 {
                    let f = if k == 0 { Fill::NoFill } else { gray125() };
                    let key = render::<sml::Fills>(self.next.prefix(w).as_deref(), |p| build_fill(p, &f))?;
                    self.push_reserved::<sml::Fills>(wb, w, key, &|p| build_fill(p, &f))?;
                }
            }
            Which::CellXfs if count == 0 => {
                for dep in [Which::Fonts, Which::Fills, Which::Borders] {
                    self.ensure_reserved(wb, dep)?;
                }
                let mut spec = XfInfo::default();
                for k in ["numFmtId", "fontId", "fillId", "borderId"] {
                    spec.set(k, "0");
                }
                if self.next.csx.count > 0 {
                    spec.set("xfId", "0");
                }
                let key = render::<sml::CellFormats>(self.next.prefix(w).as_deref(), |p| build_xf(p, &spec))?;
                self.push_reserved::<sml::CellFormats>(wb, w, key, &|p| build_xf(p, &spec))?;
                let xfs = Arc::make_mut(&mut self.next.xfs);
                xfs.resize(1, None);
                xfs[0] = Some(spec);
                if self.next.default.is_none() {
                    self.next.default = self.next.xfs[0].clone();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn num_fmt_id(&mut self, wb: &mut Workbook, nf: &NumFormat) -> Result<u32> {
        match nf {
            NumFormat::General => self.num_fmt_id(wb, &NumFormat::Builtin(0)),
            NumFormat::DefaultDate => {
                if self.next.redefined.contains(&14) {
                    self.num_fmt_id(wb, &NumFormat::Code("yyyy-mm-dd".into()))
                } else {
                    Ok(14)
                }
            }
            NumFormat::Builtin(id) => {
                if *id >= 164 {
                    return Err(Error::InvalidFormat(format!("numFmtId {id} is not a built-in id (0-163)")));
                }
                let id = u32::from(*id);
                if self.next.redefined.contains(&id) {
                    return Err(Error::BuiltinNumFormatRedefined { id });
                }
                Ok(id)
            }
            NumFormat::Code(code) => {
                if code.is_empty() {
                    return Err(Error::InvalidFormat("empty number format code".into()));
                }
                if let Some((id, _)) = BUILTIN.iter().find(|(id, c)| c == code && !super::format::LOCALE_DEPENDENT.contains(id))
                    && !self.next.redefined.contains(&u32::from(*id))
                {
                    return Ok(u32::from(*id));
                }
                if let Some(&id) = self.next.custom_codes.get(code) {
                    return Ok(id);
                }
                if crate::escape::encode(code) != *code || ooxml_core::value::first_invalid_xml_char(code).is_some() {
                    return Err(Error::InvalidNumFormat(code.clone()));
                }
                let id = self.next.next_numfmt;
                if id > 65_535 {
                    return Err(Error::NumFmtIdExhausted);
                }
                let code_c = code.clone();
                let key = render::<sml::NumberingFormats>(self.next.prefix(Which::NumFmts).as_deref(), |p| build_numfmt(p, id, &code_c))?;
                self.push::<sml::NumberingFormats>(wb, Which::NumFmts, key, &|p| build_numfmt(p, id, &code_c))?;
                self.next.next_numfmt += 1;
                self.next.custom_count += 1;
                Arc::make_mut(&mut self.next.custom_codes).insert(code.clone(), id);
                Arc::make_mut(&mut self.next.codes).insert(id, code.clone());
                Ok(id)
            }
        }
    }

    /// The `(numFmtId, formatCode)` of a `dxf/numFmt`. Built-in ids keep
    /// their id with the table's code. A custom code reuses an id from
    /// `dxfs` or `numFmts`, or gets one above every id in the package
    /// (the same space as `numFmts`, ADR-0006 §5.3).
    fn dxf_num_fmt(&mut self, nf: &NumFormat) -> Result<(u32, String)> {
        let builtin = |next: &Styles, id: u16| -> Result<(u32, String)> {
            if next.redefined.contains(&u32::from(id)) {
                return Err(Error::BuiltinNumFormatRedefined { id: u32::from(id) });
            }
            let code = BUILTIN.iter().find(|(b, _)| *b == id).map(|(_, c)| (*c).to_owned());
            code.map(|c| (u32::from(id), c)).ok_or_else(|| Error::InvalidFormat(format!("built-in number format {id} has no fixed code; give the code")))
        };
        match nf {
            NumFormat::General => builtin(&self.next, 0),
            NumFormat::Builtin(id) if *id >= 164 => Err(Error::InvalidFormat(format!("numFmtId {id} is not a built-in id (0-163)"))),
            NumFormat::Builtin(id) => builtin(&self.next, *id),
            NumFormat::DefaultDate if self.next.redefined.contains(&14) => self.dxf_num_fmt(&NumFormat::Code("yyyy-mm-dd".into())),
            NumFormat::DefaultDate => builtin(&self.next, 14),
            NumFormat::Code(code) => {
                if code.is_empty() {
                    return Err(Error::InvalidFormat("empty number format code".into()));
                }
                if let Some((id, _)) = BUILTIN.iter().find(|(id, c)| c == code && !super::format::LOCALE_DEPENDENT.contains(id))
                    && !self.next.redefined.contains(&u32::from(*id))
                {
                    return Ok((u32::from(*id), code.clone()));
                }
                if crate::escape::encode(code) != *code || ooxml_core::value::first_invalid_xml_char(code).is_some() {
                    return Err(Error::InvalidNumFormat(code.clone()));
                }
                if let Some(&id) = self.next.dxf_codes.get(code).or_else(|| self.next.custom_codes.get(code)) {
                    return Ok((id, code.clone()));
                }
                let id = self.next.next_numfmt;
                if id > 65_535 {
                    return Err(Error::NumFmtIdExhausted);
                }
                self.next.next_numfmt += 1;
                Arc::make_mut(&mut self.next.dxf_codes).insert(code.clone(), id);
                Ok((id, code.clone()))
            }
        }
    }

    fn dxf(&mut self, wb: &mut Workbook, d: &DxfFormat) -> Result<u32> {
        d.validate()?;
        let nf = d.num_format.as_ref().map(|n| self.dxf_num_fmt(n)).transpose()?;
        let nf = nf.as_ref().map(|(i, c)| (*i, c.as_str()));
        self.entry::<sml::DifferentialFormats>(wb, Which::Dxfs, &|p| build_dxf(p, d, nf))
    }

    fn default_attr(&self, k: &str) -> String {
        self.next.default.as_ref().and_then(|d| d.get(k)).unwrap_or("0").to_owned()
    }

    fn format(&mut self, wb: &mut Workbook, f: &Format) -> Result<u32> {
        f.validate()?;
        let inherits = f.num_format.is_none() || f.font.is_none() || f.fill.is_none() || f.border.is_none() || f.alignment.is_none() || f.protection.is_none();
        if inherits && self.next.default_unreadable {
            return Err(Error::NotExpressible("the Normal style (cellStyleXfs[0]) is inside mc:AlternateContent; a Format with unset groups cannot inherit it".into()));
        }
        let mut spec = XfInfo::default();
        let num = match &f.num_format {
            Some(nf) => self.num_fmt_id(wb, nf)?.to_string(),
            None => self.default_attr("numFmtId"),
        };
        let font = match &f.font {
            Some(font) => self.entry::<sml::Fonts>(wb, Which::Fonts, &|p| build_font(p, font))?.to_string(),
            None => {
                self.ensure_reserved(wb, Which::Fonts)?;
                self.default_attr("fontId")
            }
        };
        let fill = match &f.fill {
            Some(fill) => {
                self.ensure_reserved(wb, Which::Fills)?;
                self.entry::<sml::Fills>(wb, Which::Fills, &|p| build_fill(p, fill))?.to_string()
            }
            None => {
                self.ensure_reserved(wb, Which::Fills)?;
                self.default_attr("fillId")
            }
        };
        let border = match &f.border {
            Some(b) => self.entry::<sml::Borders>(wb, Which::Borders, &|p| build_border(p, b))?.to_string(),
            None => {
                self.ensure_reserved(wb, Which::Borders)?;
                self.default_attr("borderId")
            }
        };
        spec.set("numFmtId", &num);
        spec.set("fontId", &font);
        spec.set("fillId", &fill);
        spec.set("borderId", &border);
        if self.next.csx.count > 0 {
            self.next.csx.require_stable()?;
            spec.set("xfId", "0");
        }
        if f.quote_prefix {
            spec.set("quotePrefix", "1");
        }
        // rust_xlsxwriter's pattern: a flag for each group the format sets
        // to something other than index 0 / the default
        let nonzero = |v: &str| v != "0";
        for (set, k) in [
            (f.num_format.is_some() && nonzero(&num), "applyNumberFormat"),
            (f.font.is_some() && nonzero(&font), "applyFont"),
            (f.fill.is_some() && nonzero(&fill), "applyFill"),
            (f.border.is_some() && nonzero(&border), "applyBorder"),
            (f.alignment.as_ref().is_some_and(|a| !a.attrs().is_empty()), "applyAlignment"),
            (f.protection.is_some_and(|p| p != Protection::default()), "applyProtection"),
        ] {
            if set {
                spec.set(k, "1");
            }
        }
        let default = self.next.default.clone();
        spec.alignment = match &f.alignment {
            Some(a) => Some(a.attrs().into_iter().map(|(k, v)| (k.to_owned(), v)).collect::<Vec<_>>()).filter(|v| !v.is_empty()),
            None => default.as_ref().and_then(|d| d.alignment.clone()),
        };
        spec.protection = match &f.protection {
            Some(pr) => {
                let mut v = Vec::new();
                if !pr.locked {
                    v.push(("locked".to_owned(), "0".to_owned()));
                }
                if pr.hidden {
                    v.push(("hidden".to_owned(), "1".to_owned()));
                }
                Some(v).filter(|v| !v.is_empty())
            }
            None => default.as_ref().and_then(|d| d.protection.clone()),
        };
        self.xf(wb, spec)
    }

    fn xf(&mut self, wb: &mut Workbook, spec: XfInfo) -> Result<u32> {
        self.ensure_reserved(wb, Which::CellXfs)?;
        let s = self.entry::<sml::CellFormats>(wb, Which::CellXfs, &|p| build_xf(p, &spec))?;
        if s as usize >= self.next.xfs.len() {
            let xfs = Arc::make_mut(&mut self.next.xfs);
            xfs.resize(s as usize + 1, None);
            xfs[s as usize] = Some(spec);
        }
        Ok(s)
    }

    /// The cell's current `xf` (an empty `cellXfs` first gets its reserved
    /// `xf` 0, which a cell without `s` already means). A cell whose `xf`
    /// is an `mc:AlternateContent` entry, or whose `s` is out of range,
    /// cannot be derived from: using any other `xf` would change its look.
    fn current(&mut self, wb: &mut Workbook, current: u32) -> Result<XfInfo> {
        self.next.table(Which::CellXfs).require_stable()?;
        self.ensure_reserved(wb, Which::CellXfs)?;
        let count = self.next.table(Which::CellXfs).count;
        if current >= count {
            return Err(Error::DanglingReference { table: "cellXfs".into(), index: current });
        }
        self.next
            .xfs
            .get(current as usize)
            .cloned()
            .flatten()
            .ok_or_else(|| Error::NotExpressible(format!("cellXfs[{current}] is an mc:AlternateContent entry")))
    }

    // ADR-0039 N
    fn add_named_style(&mut self, wb: &mut Workbook, spec: &NamedStyleSpec) -> Result<()> {
        let fold = crate::formula::precedents::fold;
        if spec.name.is_empty() {
            return Err(Error::invalid_argument(None, "a named style needs a name".into()));
        }
        if let Some(c) = ooxml_core::value::first_invalid_xml_char(&spec.name) {
            return Err(Error::invalid_argument(None, format!("named style name has an invalid character {c:?}")));
        }
        if self.next.named.iter().any(|(n, _)| fold(n) == fold(&spec.name)) {
            return Err(Error::invalid_argument(None, format!("Style {} exists already", spec.name)));
        }
        // a first entry would become index 0, the parent of every `xf` with `xfId` 0 or none
        for (what, t) in [("cellStyleXfs", &self.next.csx), ("cellStyles", &self.next.cell_styles)] {
            if t.count == 0 {
                return Err(Error::NotExpressible(format!("the workbook has no {what} entry; a named style cannot be added")));
            }
            if t.has_ac || !t.stable {
                return Err(Error::NotExpressible(format!("{what} has content the registry cannot append to")));
            }
        }
        let index = self.next.csx.count;
        // an existing `xfId` at or past the end would start meaning the new entry
        if let Some(m) = self.next.xfs.iter().flatten().filter_map(|x| x.get("xfId")).filter_map(|v| v.trim().parse::<u32>().ok()).max()
            && m >= index
        {
            return Err(Error::DanglingReference { table: "cellStyleXfs".into(), index: m });
        }
        if let Some(m) = self.next.named.iter().map(|(_, x)| *x).max()
            && m >= index
        {
            return Err(Error::DanglingReference { table: "cellStyleXfs".into(), index: m });
        }
        Format {
            font: spec.font.as_ref().map(probe_font),
            fill: spec.fill.clone(),
            border: spec.border.clone(),
            alignment: spec.alignment.clone(),
            protection: spec.protection,
            ..Format::default()
        }
        .validate()?;
        if self.next.default_unreadable {
            return Err(Error::NotExpressible("the Normal style (cellStyleXfs[0]) is inside mc:AlternateContent".into()));
        }
        let num = match &spec.num_format {
            Some(nf) => self.num_fmt_id(wb, nf)?.to_string(),
            None => self.default_attr("numFmtId"),
        };
        let font = match &spec.font {
            Some(f) => self.entry::<sml::Fonts>(wb, Which::Fonts, &|p| build_font_with(p, &f.font, f.fields, false))?.to_string(),
            None => {
                self.ensure_reserved(wb, Which::Fonts)?;
                self.default_attr("fontId")
            }
        };
        let fill = match &spec.fill {
            Some(f) => {
                self.ensure_reserved(wb, Which::Fills)?;
                self.entry::<sml::Fills>(wb, Which::Fills, &|p| build_fill(p, f))?.to_string()
            }
            None => {
                self.ensure_reserved(wb, Which::Fills)?;
                self.default_attr("fillId")
            }
        };
        let border = match &spec.border {
            Some(b) => self.entry::<sml::Borders>(wb, Which::Borders, &|p| build_border(p, b))?.to_string(),
            None => {
                self.ensure_reserved(wb, Which::Borders)?;
                self.default_attr("borderId")
            }
        };
        let mut xf = XfInfo::default();
        for (k, v) in [("numFmtId", &num), ("fontId", &font), ("fillId", &fill), ("borderId", &border)] {
            xf.set(k, v);
        }
        for (set, k) in [
            (spec.num_format.is_some(), "applyNumberFormat"),
            (spec.font.is_some(), "applyFont"),
            (spec.fill.is_some(), "applyFill"),
            (spec.border.is_some(), "applyBorder"),
            (spec.alignment.is_some(), "applyAlignment"),
            (spec.protection.is_some(), "applyProtection"),
        ] {
            if set {
                xf.set(k, "1");
            }
        }
        let default = self.next.default.clone();
        xf.alignment = match &spec.alignment {
            Some(a) => Some(a.attrs().into_iter().map(|(k, v)| (k.to_owned(), v)).collect::<Vec<_>>()).filter(|v| !v.is_empty()),
            None => default.as_ref().and_then(|d| d.alignment.clone()),
        };
        xf.protection = match &spec.protection {
            Some(pr) => {
                let mut v = Vec::new();
                if !pr.locked {
                    v.push(("locked".to_owned(), "0".to_owned()));
                }
                if pr.hidden {
                    v.push(("hidden".to_owned(), "1".to_owned()));
                }
                Some(v).filter(|v| !v.is_empty())
            }
            None => default.as_ref().and_then(|d| d.protection.clone()),
        };
        // `@count` is kept as accurate as the Base had it: written only where the table has one
        let want_count = |doc: &XmlDocument, local: &str, n: u32| table_node(doc.root(), local).is_some_and(|t| t.attr(QName::new("", "count")).is_some()).then_some(n);
        let (csx_count, cs_count) = (self.next.csx.count + 1, self.next.cell_styles.count + 1);
        let doc = self.stage(wb)?;
        let (set_csx, set_cs) = (want_count(doc, "cellStyleXfs", csx_count), want_count(doc, "cellStyles", cs_count));
        append_to::<sml::CellStyleFormats>(doc, set_csx, |p| build_xf(p, &xf))?;
        append_to::<sml::CellStyles>(doc, set_cs, |p| {
            let mut e = p.insert::<sml::CellStyle>()?;
            e.set_attr(sml::CellStyle::ATTR_NAME, &spec.name)?;
            e.set_attr(sml::CellStyle::ATTR_XF_ID, &index.to_string())?;
            if let Some(b) = spec.builtin_id {
                e.set_attr(sml::CellStyle::ATTR_BUILTIN_ID, &b.to_string())?;
            }
            if spec.hidden {
                e.set_attr(sml::CellStyle::ATTR_HIDDEN, "1")?;
            }
            Ok(())
        })?;
        self.next.csx.count += 1;
        Arc::make_mut(&mut self.next.csx_infos).push(Some(xf));
        self.next.cell_styles.count += 1;
        Arc::make_mut(&mut self.next.named).push((spec.name.clone(), index));
        Ok(())
    }

    fn named(&mut self, wb: &mut Workbook, name: &str, current: u32) -> Result<u32> {
        let fold = crate::formula::precedents::fold;
        let hits: Vec<u32> = self.next.named.iter().filter(|(n, _)| fold(n) == fold(name)).map(|(_, x)| *x).collect();
        let xf_id = match hits[..] {
            [x] => x,
            [] => return Err(Error::NoSuchStyle(name.to_owned())),
            _ => return Err(Error::AmbiguousStyleName(name.to_owned())),
        };
        self.next.csx.require_stable()?;
        let style = self.next.csx_infos.get(xf_id as usize).cloned().flatten().ok_or_else(|| Error::NoSuchStyle(name.to_owned()))?;
        if style.opaque {
            return Err(Error::NotExpressible(format!("named style {name:?} has extension content")));
        }
        let cell = self.current(wb, current)?;
        let mut spec = XfInfo::default();
        for (id, apply) in [("numFmtId", "applyNumberFormat"), ("fontId", "applyFont"), ("fillId", "applyFill"), ("borderId", "applyBorder")] {
            let from_style = style.get(apply) != Some("0") && style.get(apply) != Some("false");
            let v = if from_style { style.get(id) } else { cell.get(id) }.unwrap_or("0").to_owned();
            spec.set(id, &v);
        }
        spec.set("xfId", &xf_id.to_string());
        for apply in ["applyNumberFormat", "applyFont", "applyFill", "applyBorder", "applyAlignment", "applyProtection"] {
            if style.get(apply) != Some("0") && style.get(apply) != Some("false") {
                spec.set(apply, "1");
            }
        }
        let al = style.get("applyAlignment") != Some("0") && style.get("applyAlignment") != Some("false");
        spec.alignment = if al { style.alignment.clone() } else { cell.alignment.clone() };
        let pr = style.get("applyProtection") != Some("0") && style.get("applyProtection") != Some("false");
        spec.protection = if pr { style.protection.clone() } else { cell.protection.clone() };
        self.xf(wb, spec)
    }

    /// A preserving edit (ADR-0006 §5.6, Q4): the cell's current `xf`
    /// with one group replaced. Only that group's id attribute and its
    /// `apply*` flag change; every other attribute and the `alignment` and
    /// `protection` children are carried over as they are, so the cell's
    /// named style and the rest of its look are kept. Ids are copied by
    /// index; no existing entry is parsed into a value.
    fn derive(&mut self, wb: &mut Workbook, group: &Group<'_>, current: u32) -> Result<u32> {
        let mut spec = self.current(wb, current)?;
        if spec.opaque {
            return Err(Error::NotExpressible(format!("cellXfs[{current}] has content the registry does not model")));
        }
        let probe = Format {
            font: match group {
                Group::Font(f) => Some((*f).clone()),
                Group::DeclaredFont(f) => Some(probe_font(f)),
                _ => None,
            },
            fill: match group {
                Group::Fill(f) => Some((*f).clone()),
                _ => None,
            },
            border: match group {
                Group::Border(b) => Some((*b).clone()),
                _ => None,
            },
            ..Format::default()
        };
        probe.validate()?;
        self.apply_group(wb, group, &mut spec)?;
        self.xf(wb, spec)
    }

    fn patch(&mut self, wb: &mut Workbook, format: &Format, current: u32) -> Result<u32> {
        format.validate()?;
        let mut spec = self.current(wb, current)?;
        if spec.opaque {
            return Err(Error::NotExpressible(format!("cellXfs[{current}] has content the registry does not model")));
        }
        for group in [
            format.num_format.as_ref().map(Group::NumFormat),
            format.font.as_ref().map(Group::Font),
            format.fill.as_ref().map(Group::Fill),
            format.border.as_ref().map(Group::Border),
        ].into_iter().flatten() {
            self.apply_group(wb, &group, &mut spec)?;
        }
        if let Some(alignment) = &format.alignment {
            let attrs = alignment.attrs();
            spec.alignment = (!attrs.is_empty()).then(|| attrs.into_iter().map(|(key, value)| (key.into(), value)).collect());
            spec.set("applyAlignment", if spec.alignment.is_some() { "1" } else { "0" });
        }
        if let Some(protection) = format.protection {
            spec.protection = Some(vec![
                ("locked".into(), u8::from(protection.locked).to_string()),
                ("hidden".into(), u8::from(protection.hidden).to_string()),
            ]);
            spec.set("applyProtection", "1");
        }
        if format.quote_prefix {
            spec.set("quotePrefix", "1");
        }
        self.xf(wb, spec)
    }

    fn apply_group(&mut self, wb: &mut Workbook, group: &Group<'_>, spec: &mut XfInfo) -> Result<()> {
        let (id_attr, apply, id) = match group {
            Group::NumFormat(nf) => ("numFmtId", "applyNumberFormat", self.num_fmt_id(wb, nf)?),
            Group::Font(f) => ("fontId", "applyFont", self.entry::<sml::Fonts>(wb, Which::Fonts, &|p| build_font(p, f))?),
            Group::DeclaredFont(f) => ("fontId", "applyFont", self.entry::<sml::Fonts>(wb, Which::Fonts, &|p| build_font_with(p, &f.font, f.fields, false))?),
            Group::Fill(f) => {
                self.ensure_reserved(wb, Which::Fills)?;
                ("fillId", "applyFill", self.entry::<sml::Fills>(wb, Which::Fills, &|p| build_fill(p, f))?)
            }
            Group::Border(b) => ("borderId", "applyBorder", self.entry::<sml::Borders>(wb, Which::Borders, &|p| build_border(p, b))?),
        };
        spec.set(id_attr, &id.to_string());
        spec.set(apply, "1");
        Ok(())
    }

    /// The index of a file-own entry of table `w`: `index` must be below the
    /// Base count `limit` (the entries the session appended are not the
    /// file's own, whatever the current table length is).
    fn base_ref(&self, w: Which, index: u32, limit: u32) -> Result<u32> {
        let t = self.next.table(w);
        t.require_stable()?;
        if index >= limit.min(t.count) {
            return Err(Error::DanglingReference { table: w.name().into(), index });
        }
        Ok(index)
    }

    /// An `xf` by content ([`XfContent`]): file-own components by index,
    /// session components reused or appended by value, then the `xf` itself
    /// reused (an existing entry with the same content, lowest index) or
    /// appended. Attributes are written in schema order.
    fn content(&mut self, wb: &mut Workbook, c: &XfContent, base: &BaseStyleCounts) -> Result<u32> {
        self.next.table(Which::CellXfs).require_stable()?;
        let probe = |f: Format| f.validate();
        let num = match &c.num_fmt {
            NumFmtRef::Id(i) => *i,
            NumFmtRef::Code(code) => self.num_fmt_id(wb, &NumFormat::Code(code.clone()))?,
        };
        let font = match &c.font {
            Part::Base(i) => self.base_ref(Which::Fonts, *i, base.fonts)?,
            Part::Session(f) => {
                probe(Format { font: Some(probe_font(f)), ..Format::default() })?;
                self.ensure_reserved(wb, Which::Fonts)?;
                self.entry::<sml::Fonts>(wb, Which::Fonts, &|p| build_font_with(p, &f.font, f.fields, false))?
            }
        };
        let fill = match &c.fill {
            Part::Base(i) => self.base_ref(Which::Fills, *i, base.fills)?,
            Part::Session(f) => {
                probe(Format { fill: Some(f.clone()), ..Format::default() })?;
                self.ensure_reserved(wb, Which::Fills)?;
                self.entry::<sml::Fills>(wb, Which::Fills, &|p| build_fill(p, f))?
            }
        };
        let border = match &c.border {
            Part::Base(i) => self.base_ref(Which::Borders, *i, base.borders)?,
            Part::Session(b) => {
                probe(Format { border: Some(b.clone()), ..Format::default() })?;
                self.ensure_reserved(wb, Which::Borders)?;
                self.entry::<sml::Borders>(wb, Which::Borders, &|p| build_border(p, b))?
            }
        };
        let mut spec = XfInfo::default();
        for k in XF_ATTRS {
            let v = match *k {
                "numFmtId" => num.to_string(),
                "fontId" => font.to_string(),
                "fillId" => fill.to_string(),
                "borderId" => border.to_string(),
                other => match c.attrs.iter().find(|(n, _)| n == other) {
                    Some((_, v)) => v.clone(),
                    None => continue,
                },
            };
            spec.attrs.push(((*k).to_owned(), v));
        }
        if let Some((k, _)) = c.attrs.iter().find(|(k, _)| known(XF_ATTRS, k).is_none() || XF_ID_ATTRS.contains(&k.as_str())) {
            return Err(Error::Malformed(format!("xf attribute {k}")));
        }
        // ADR-0039 N: an `xfId` at or above the Base's `cellStyleXfs` names a session entry, which must exist now
        if let Some(x) = c.attrs.iter().find(|(k, _)| k == "xfId").and_then(|(_, v)| v.trim().parse::<u32>().ok())
            && self.next.csx.count > base.cell_style_xfs // some session entry exists (a file's own dangling `xfId` stays as it is)
            && x >= base.cell_style_xfs
            && x >= self.next.csx.count
        {
            return Err(Error::DanglingReference { table: "cellStyleXfs".into(), index: x });
        }
        let ordered = |v: &Vec<(String, String)>, set: &'static [&'static str]| {
            let mut v = v.clone();
            v.sort_by_key(|(k, _)| set.iter().position(|n| n == k).unwrap_or(usize::MAX));
            v
        };
        spec.alignment = c.alignment.as_ref().map(|a| ordered(a, ALIGNMENT_ATTRS));
        spec.protection = c.protection.as_ref().map(|a| ordered(a, PROTECTION_ATTRS));
        self.ensure_reserved(wb, Which::CellXfs)?;
        let want = xf_key(&spec);
        if want.is_some()
            && let Some(i) = self.next.xfs.iter().position(|x| x.as_ref().is_some_and(|x| !x.opaque && xf_key(x) == want))
        {
            return Ok(i as u32);
        }
        self.xf(wb, spec)
    }
}

// ------------------------------------------------------------ xf by content

impl Workbook {
    /// The style table sizes now. Call it at open, before any style edit
    /// (later it would count the session's own entries as the file's), and
    /// again after every successful Commit (ADR section 10.1): the session
    /// entries that survive a save become Base entries of the new file, and a
    /// stale count would read them back as `Session` values. The Journal keeps
    /// the counts together with its Base.
    pub fn base_style_counts(&mut self) -> Result<BaseStyleCounts> {
        let (fonts, fills, borders, cell_xfs, numfmts, dxfs, first_session_numfmt, exists_set, count_set, part, csx_count, cell_styles_count) = {
            let st = self.styles()?;
            (
                st.table(Which::Fonts).count,
                st.table(Which::Fills).count,
                st.table(Which::Borders).count,
                st.table(Which::CellXfs).count,
                st.table(Which::NumFmts).count,
                st.table(Which::Dxfs).count,
                st.next_numfmt,
                st.exists.clone(),
                st.count_attr.clone(),
                st.part.clone(),
                st.csx.count,
                st.cell_styles.count,
            )
        };
        // The `@count` values the file has now (an unparsable one counts as
        // inaccurate, like `sst`'s `uniqueCount`).
        let doc = self.pkg.xml_part(&part)?;
        let root = doc.root();
        let mut exists = 0u8;
        let mut has_count = 0u8;
        let mut count_accurate = 0u8;
        for w in BASE_TABLES {
            let bit = base_bit(w);
            let entries = match w {
                Which::NumFmts => numfmts,
                Which::Fonts => fonts,
                Which::Fills => fills,
                Which::Borders => borders,
                Which::CellXfs => cell_xfs,
                Which::Dxfs => unreachable!("not compacted"),
            };
            if exists_set.contains(&w) {
                exists |= bit;
            }
            let node = table_node(root, w.name());
            let has = count_set.contains(&w);
            if has {
                has_count |= bit;
            }
            let accurate = !has
                || node.and_then(|n| n.attr(QName::new("", "count"))).is_some_and(|v| {
                    ooxml_core::value::parse_u32(v) == Some(entries)
                });
            if accurate {
                count_accurate |= bit;
            }
        }
        Ok(BaseStyleCounts {
            fonts,
            fills,
            borders,
            cell_xfs,
            cell_style_xfs: csx_count,
            cell_styles: cell_styles_count,
            first_session_numfmt,
            numfmts,
            dxfs,
            exists,
            has_count,
            count_accurate,
        })
    }

    /// `cellXfs[index]` as content. [`Error::NotExpressible`] for an `xf`
    /// with extension content or an `mc:AlternateContent` entry, a style
    /// table with `mc:AlternateContent`, a number format without a code, or a
    /// session font, fill or border that cannot be read back as a value.
    /// A reference past the end of a table (a dangling `fontId`, `fillId` or
    /// `borderId` in the file, or one derived from it) is refused with
    /// [`Error::DanglingReference`], even though the sequential API accepts it.
    /// Changes nothing.
    pub(crate) fn xf_content(&mut self, index: u32, base: &BaseStyleCounts) -> Result<XfContent> {
        self.styles()?;
        let st = self.registries.styles.as_ref().expect("active");
        for w in [Which::NumFmts, Which::Fonts, Which::Fills, Which::Borders, Which::CellXfs] {
            let t = st.table(w);
            if t.has_ac {
                return Err(Error::NotExpressible(format!("{} has mc:AlternateContent", w.name())));
            }
            t.require_stable()?;
        }
        let count = st.table(Which::CellXfs).count;
        if index >= count {
            return Err(Error::DanglingReference { table: "cellXfs".into(), index });
        }
        let xf = st
            .xfs
            .get(index as usize)
            .cloned()
            .flatten()
            .ok_or_else(|| Error::NotExpressible(format!("cellXfs[{index}] is an mc:AlternateContent entry")))?;
        if xf.opaque {
            return Err(Error::NotExpressible(format!("cellXfs[{index}] has content the registry does not model")));
        }
        let id = |k: &str| -> Result<u32> {
            match xf.get(k) {
                None => Ok(0),
                Some(v) => v.trim().parse().map_err(|_| Error::NotExpressible(format!("cellXfs[{index}]/@{k} = {v:?}"))),
            }
        };
        let (num, font, fill, border) = (id("numFmtId")?, id("fontId")?, id("fillId")?, id("borderId")?);
        let num_fmt = if num >= base.first_session_numfmt {
            NumFmtRef::Code(st.codes.get(&num).cloned().ok_or_else(|| Error::NotExpressible(format!("numFmtId {num} has no format code")))?)
        } else {
            NumFmtRef::Id(num)
        };
        let part = st.part.clone();
        let mut attrs: Vec<_> = xf.attrs.iter().filter(|(k, _)| !XF_ID_ATTRS.contains(&k.as_str())).cloned().collect();
        attrs.sort();
        let sorted = |v: &Option<Vec<(String, String)>>| {
            v.clone().map(|mut v| {
                v.sort();
                v
            })
        };
        let (alignment, protection) = (sorted(&xf.alignment), sorted(&xf.protection));
        let doc = self.pkg.xml_part(&part)?;
        let node = |local: &str, i: u32| -> Result<&RawNode> {
            table_node(doc.root(), local)
                .and_then(|t| t.elements().nth(i as usize))
                .ok_or_else(|| Error::DanglingReference { table: local.into(), index: i })
        };
        let unreadable = |what: &str, i: u32| Error::NotExpressible(format!("session {what}[{i}] cannot be read back as a value"));
        let font = if font < base.fonts {
            Part::Base(font)
        } else {
            // `outline`/`shadow` cannot be written back (`build_font_with`), so such a font is not a value
            let declared = super::read::declared_font_from_node(node("fonts", font)?)
                .filter(|d| d.fields & (super::read::DECLARED_FONT_OUTLINE | super::read::DECLARED_FONT_SHADOW) == 0);
            Part::Session(declared.ok_or_else(|| unreadable("fonts", font))?)
        };
        let fill = if fill < base.fills {
            Part::Base(fill)
        } else {
            Part::Session(super::read::fill_from_node(node("fills", fill)?).map_err(|_| unreadable("fills", fill))?)
        };
        let border = if border < base.borders {
            Part::Base(border)
        } else {
            Part::Session(super::read::border_from_node(node("borders", border)?).map_err(|_| unreadable("borders", border))?)
        };
        Ok(XfContent { attrs, num_fmt, font, fill, border, alignment, protection })
    }
}

impl Workbook {
    /// `cellXfs[index]` resolved to element values, for comparing the style of
    /// a cell that [`Format`] cannot express across a save (normalized reads).
    ///
    /// Unlike [`Workbook::xf_content`] this never refuses: the `xf`, its font,
    /// fill and border are rendered from the elements themselves (name,
    /// sorted attributes, child elements, leaf text), so extension content,
    /// `mc:AlternateContent` and unmodelled markup are part of the key. The
    /// id attributes are replaced by what they point at, and a number format
    /// by its code, so the key survives what a save changes: dropping unused
    /// entries and renumbering the rest (R4), and reopening the output (a
    /// session entry becomes a Base one). A reference past a table's end
    /// renders as `dangling`. Changes nothing.
    pub(crate) fn xf_resolved(&mut self, index: u32) -> Result<ResolvedXf> {
        self.styles()?;
        let st = self.registries.styles.as_ref().expect("active");
        let part = st.part.clone();
        let codes = st.codes.clone();
        let doc = self.pkg.xml_part(&part)?;
        let entry = |local: &str, i: u32| table_node(doc.root(), local).and_then(|t| t.elements().nth(i as usize));
        let Some(xf) = entry("cellXfs", index) else {
            return Ok(ResolvedXf { xf: format!("dangling cellXfs[{index}]"), num_fmt: String::new(), font: String::new(), fill: String::new(), border: String::new() });
        };
        let id = |k: &str| xf.attrs().iter().find(|a| a.name().ns().is_empty() && a.name().local() == k).and_then(|a| a.value().trim().parse::<u32>().ok()).unwrap_or(0);
        let render = |local: &str, i: u32| {
            let mut out = String::new();
            match entry(local, i) {
                Some(n) => render_content(n, &[], &mut out),
                None => out.push_str("dangling"),
            }
            out
        };
        let num = id("numFmtId");
        let num_fmt = codes.get(&num).map_or_else(|| format!("id {num}"), |c| format!("code {c}"));
        let mut text = String::new();
        render_content(xf, &XF_ID_ATTRS, &mut text);
        Ok(ResolvedXf { xf: text, num_fmt, font: render("fonts", id("fontId")), fill: render("fills", id("fillId")), border: render("borders", id("borderId")) })
    }
}

// ------------------------------------------------------------ R4 styles compaction (C4b)

/// One explicit style reference in a sheet: where, and the old `xf` index.
#[derive(Clone, Copy, Debug)]
enum StyleRef {
    Cell { data: usize, row: usize, cell: usize, old: u32 },
    Row { data: usize, row: usize, old: u32 },
    Col { cols: usize, col: usize, old: u32 },
}

/// One table's reorder, fully planned from a read-only snapshot: `items`
/// maps entry ordinals to child positions, and `survivors` holds the cloned
/// entries in canonical order. Executing it — removing `items[base_count..]`
/// in reverse, then appending the survivors at the end of the table's
/// children, where `main` appends — cannot fail on the live tree, and
/// leaves Base entries and any text/markup between them untouched.
struct ReorderPlan {
    table_pos: usize,
    items: Vec<usize>,
    base_count: u32,
    survivors: Vec<RawNode>,
}

fn entry_qname(w: Which) -> QName {
    match w {
        Which::NumFmts => sml::NumberingFormat::QNAME,
        Which::Fonts => sml::Font::QNAME,
        Which::Fills => sml::Fill::QNAME,
        Which::Borders => sml::Border::QNAME,
        Which::CellXfs => sml::CellFormat::QNAME,
        Which::Dxfs => sml::DifferentialFormat::QNAME,
    }
}

/// The table's item index among the stylesheet children, with the item
/// indices of its entry children in order.
fn table_entries(doc: &XmlDocument, w: Which) -> Option<(usize, Vec<usize>)> {
    let entry = entry_qname(w);
    for (ti, t) in doc.root().indexed_elements() {
        if t.name().ns() == crate::SML_NS && t.name().local() == w.name() {
            let items: Vec<usize> =
                t.indexed_elements().filter(|(_, e)| e.is(entry)).map(|(i, _)| i).collect();
            return Some((ti, items));
        }
    }
    None
}

/// ADR-0039 N: as `table_entries` for `cellStyleXfs`.
fn csx_entries(doc: &XmlDocument) -> Option<(usize, Vec<usize>)> {
    let (ti, t) = doc.root().indexed_elements().find(|(_, t)| t.name().ns() == crate::SML_NS && t.name().local() == "cellStyleXfs")?;
    Some((ti, t.indexed_elements().filter(|(_, e)| e.is(sml::CellFormat::QNAME)).map(|(i, _)| i).collect()))
}

fn parse_id(v: Option<&str>) -> u32 {
    v.and_then(ooxml_core::value::parse_u32).unwrap_or(0)
}

impl Workbook {
    /// R4 `styles` compaction (ADR-0024 C4b) on the shadow: drops the session
    /// `cellXfs`/font/fill/border/custom-`numFmt` items nothing references and
    /// renumbers the survivors canonically — appended after the Base's items
    /// in first-reference order — rewriting the `s`/`style` of the sheet
    /// references and the `xf` ids that use them, and rebuilding the reverse
    /// lookups, so the shadow keeps the output's numbering after the save.
    /// Base items keep their numbers and are never dropped, referenced or
    /// not; only `s` at or above the Base's `cellXfs` count is ever rewritten.
    /// Entry ordinals are mapped to child positions on every access, so an
    /// indented Base (whitespace or comments between entries) compacts like
    /// a packed one. `dxfs` are never compacted (§4.4); their `numFmt` ids
    /// reserve that namespace except that a survivor may share the id of a
    /// `dxf` carrying its own code. Each table's `@count` becomes its item
    /// count, unless the
    /// Base lacked the attribute (then none is added), mirroring `main`, which
    /// rewrites `@count` only when it appends. When no session item survives,
    /// no session `dxf` was appended and every appended table's Base `@count`
    /// was accurate, the part goes back to its Base node, clean, and
    /// raw-copies on save.
    ///
    /// A structural op resets the registries, so an inactive registry is
    /// re-activated here: session items cannot survive it. Activation fails
    /// only on a part no session write could have used (then nothing
    /// compacts, and the part keeps its bytes). References with an unparsable
    /// or out-of-range `s` keep their bytes. The element and lens ops below
    /// cannot fail: paths and indices come from the live tree in this call,
    /// and attribute values are writer-produced digits.
    // The Journal's Commit (J1) is the first caller.
    #[cfg(any(test, feature = "test-support"))]
    #[cfg_attr(not(test), expect(dead_code, reason = "only the library's own unit tests call it"))]
    pub(crate) fn compact_styles(&mut self, base: &BaseStyleCounts) -> Result<()> {
        self.compact_styles_deferred(base)?;
        self.refresh_styles_registry(false)
    }

    /// `compact_styles` without the final registry refresh: the tree is
    /// compacted, the registry is left as it was (stale). The Journal calls
    /// [`Self::refresh_styles_registry`] after C7, which can still take an
    /// `s="0"` away, so the kept registry equals a scan of the output. An
    /// inactive registry is activated with the text memo.
    pub(crate) fn compact_styles_deferred(&mut self, base: &BaseStyleCounts) -> Result<()> {
        if self.registries.styles.is_none() {
            match Styles::activate_with(self, true) {
                Ok((reg, _)) => self.registries.styles = Some(reg),
                Err(_) => {
                    // No session write could have used this part (any style
                    // write would have activated it first and hit the same
                    // error), so when it parses it holds no session item.
                    return Ok(());
                }
            }
        }
        let mut reg = self.registries.styles.take().expect("activated");
        let result = self.compact_styles_inner(base, &mut reg);
        self.registries.styles = Some(reg);
        result
    }

    /// The state after the save must equal a fresh activation of the output
    /// (oracles 12, 13): rebuild it. Nothing runs when no registry is active
    /// (the part was unusable, or untouched). This cannot fail when the
    /// pre-compact activation succeeded: the edits keep the root, add no
    /// `mc:AlternateContent` and write digits. On an error the old registry
    /// stays. With `memo` only the parts whose text the text memo does not
    /// describe are read.
    pub(crate) fn refresh_styles_registry(&mut self, memo: bool) -> Result<()> {
        if self.registries.styles.is_none() {
            return Ok(());
        }
        let (reg, _) = Styles::activate_with(self, memo)?;
        self.registries.styles = Some(reg);
        Ok(())
    }

    fn compact_styles_inner(&mut self, base: &BaseStyleCounts, reg: &mut Styles) -> Result<()> {
        // Session items only append, and nothing adds `@count` to a table the
        // Base had without one.
        debug_assert!(base.fonts <= reg.table(Which::Fonts).count, "the Base cannot hold more fonts");
        debug_assert!(base.fills <= reg.table(Which::Fills).count, "the Base cannot hold more fills");
        debug_assert!(base.borders <= reg.table(Which::Borders).count, "the Base cannot hold more borders");
        debug_assert!(base.cell_xfs <= reg.table(Which::CellXfs).count, "the Base cannot hold more xfs");
        debug_assert!(base.numfmts <= reg.table(Which::NumFmts).count, "the Base cannot hold more numFmts");
        debug_assert!(base.dxfs <= reg.table(Which::Dxfs).count, "the Base cannot hold more dxfs");
        let cur_xfs = reg.table(Which::CellXfs).count;
        // Referenced session `xf`s in first-reference order, with the sheet
        // references to rewrite per part. Base items keep their numbers, so
        // only `s` at or above the Base's count is recorded. Document order
        // over the sheets in workbook order; within a sheet the `col`s (which
        // precede `sheetData`) come first, then each row's `s` before its
        // cells'. `row/@s` counts however `customFormat` reads (R4).
        let mut order: Vec<u32> = Vec::new();
        let mut seen: HashSet<u32> = HashSet::new();
        let mut rewrites: Vec<(String, Vec<StyleRef>)> = Vec::new();
        for part in census_sheet_parts(self) {
            let mut refs: Vec<StyleRef> = Vec::new();
            {
                let doc = self.pkg.xml_part(&part)?;
                for (ci, cols) in doc.root().indexed_elements().filter(|(_, e)| e.is(sml::Columns::QNAME)) {
                    for (ii, col) in cols.indexed_elements().filter(|(_, e)| e.is(sml::Column::QNAME)) {
                        if let Some(v) = col.attr(sml::Column::ATTR_STYLE).and_then(ooxml_core::value::parse_u32)
                            && v >= base.cell_xfs
                            && v < cur_xfs
                        {
                            if seen.insert(v) {
                                order.push(v);
                            }
                            refs.push(StyleRef::Col { cols: ci, col: ii, old: v });
                        }
                    }
                }
                for (di, data) in doc.root().indexed_elements().filter(|(_, d)| d.is(sml::SheetData::QNAME)) {
                    for (ri, row) in data.indexed_elements().filter(|(_, r)| r.is(sml::Row::QNAME)) {
                        if let Some(v) = row.attr(sml::Row::ATTR_S).and_then(ooxml_core::value::parse_u32)
                            && v >= base.cell_xfs
                            && v < cur_xfs
                        {
                            if seen.insert(v) {
                                order.push(v);
                            }
                            refs.push(StyleRef::Row { data: di, row: ri, old: v });
                        }
                        for (ii, cell) in row.indexed_elements().filter(|(_, c)| c.is(sml::Cell::QNAME)) {
                            if let Some(v) = cell.attr(sml::Cell::ATTR_S).and_then(ooxml_core::value::parse_u32)
                                && v >= base.cell_xfs
                                && v < cur_xfs
                            {
                                if seen.insert(v) {
                                    order.push(v);
                                }
                                refs.push(StyleRef::Cell { data: di, row: ri, cell: ii, old: v });
                            }
                        }
                    }
                }
            }
            if !refs.is_empty() {
                rewrites.push((part, refs));
            }
        }
        // A missing `s` means `xf` 0. When the Base has no `cellXfs` table,
        // `xf` 0 is the session's reserved default: dropping it would
        // renumber a surviving `xf` to 0 and change both the implicit look
        // and the inherited default (no `cellStyleXfs` reads `xfs[0]`).
        // Reserved entries pin to the head no matter how they were
        // referenced: like Base entries they keep their numbers and sit
        // outside the canonical order; the other survivors follow behind.
        if base.cell_xfs == 0 && !order.is_empty() && cur_xfs > 0 {
            order.retain(|&x| x != 0);
            order.insert(0, 0);
        }
        // Survivors that are the same `xf` once their attributes are in
        // canonical order merge into the first-referenced one (ADR-0024
        // "canonical attribute order"): the registry reuses an entry by its
        // rendered bytes, so the same format reached through different op
        // orders can sit in two entries that differ only in attribute order.
        // The sheets' references to a merged entry follow the survivor.
        // A survivor equal to a Base `xf` maps to the Base's (lowest) number
        // and its session entry is dropped; the Base's bytes do not change.
        let mut merged: Vec<(u32, u32)> = Vec::new();
        let mut merged_base: Vec<(u32, u32)> = Vec::new();
        if !order.is_empty() {
            let t = reg.table(Which::CellXfs);
            if !t.has_ac && t.stable {
                let doc = self.pkg.xml_part(&reg.part)?;
                if let Some((table_pos, items)) = table_entries(doc, Which::CellXfs)
                    && let Some(table) = doc.root().children()[table_pos].as_element()
                {
                    let node = |old: u32| items.get(old as usize).and_then(|&i| table.children()[i].as_element());
                    let mut reps: Vec<u32> = Vec::with_capacity(order.len());
                    for &old in &order {
                        let Some(n) = node(old) else {
                            reps.push(old);
                            continue;
                        };
                        if let Some(b) = (0..base.cell_xfs).find(|&b| node(b).is_some_and(|m| same_xf(m, n))) {
                            merged_base.push((old, b));
                        } else if let Some(r) = reps.iter().copied().find(|&r| node(r).is_some_and(|m| same_xf(m, n))) {
                            merged.push((old, r));
                        } else {
                            reps.push(old);
                        }
                    }
                    order = reps;
                }
            }
        }
        let xf_of = |reg: &Styles, i: u32| -> (u32, u32, u32, u32) {
            reg.xfs.get(i as usize).cloned().flatten().map_or((0, 0, 0, 0), |x| {
                (parse_id(x.get("numFmtId")), parse_id(x.get("fontId")), parse_id(x.get("fillId")), parse_id(x.get("borderId")))
            })
        };
        let cur = |reg: &Styles, w: Which| reg.table(w).count;
        // Session fonts, fills, borders and custom `numFmt`s referenced by a
        // surviving `xf`, at their first referencing `xf`. Base `xf`s never
        // reference a session item: a dangling Base reference would have
        // refused the session's append, so only surviving session `xf`s are
        // scanned (plus the pinned reserved entries below).
        let mut font_order: Vec<u32> = Vec::new();
        let mut fill_order: Vec<u32> = Vec::new();
        let mut border_order: Vec<u32> = Vec::new();
        let mut numfmt_order: Vec<u32> = Vec::new();
        let mut font_seen: HashSet<u32> = HashSet::new();
        let mut fill_seen: HashSet<u32> = HashSet::new();
        let mut border_seen: HashSet<u32> = HashSet::new();
        let mut numfmt_seen: HashSet<u32> = HashSet::new();
        // ADR-0039 N (ii): every session `cellStyleXfs` entry is a root, walked first in table
        // order, so its font, fill, border and `numFmt` come before the sheets' references.
        let csx_roots: Vec<u32> = (base.cell_style_xfs..reg.csx.count).collect();
        let csx_ids = |reg: &Styles, i: u32| -> (u32, u32, u32, u32) {
            reg.csx_infos.get(i as usize).cloned().flatten().map_or((0, 0, 0, 0), |x| {
                (parse_id(x.get("numFmtId")), parse_id(x.get("fontId")), parse_id(x.get("fillId")), parse_id(x.get("borderId")))
            })
        };
        let roots = csx_roots.iter().map(|&i| csx_ids(reg, i)).chain(order.iter().map(|&xf| xf_of(reg, xf)));
        for (num, font, fill, border) in roots.collect::<Vec<_>>() {
            if font >= base.fonts && font < cur(reg, Which::Fonts) && font_seen.insert(font) {
                font_order.push(font);
            }
            if fill >= base.fills && fill < cur(reg, Which::Fills) && fill_seen.insert(fill) {
                fill_order.push(fill);
            }
            if border >= base.borders && border < cur(reg, Which::Borders) && border_seen.insert(border) {
                border_order.push(border);
            }
            if num >= base.first_session_numfmt && numfmt_seen.insert(num) {
                numfmt_order.push(num);
            }
        }
        // Reserved leading entries `main` always creates with the table: font
        // 0, border 0, fills 0/1. A table that survives keeps them at the
        // head even when no surviving `xf` names them (a later `main` write
        // from this output would create them again) — and even when one was
        // referenced after another survivor.
        if !order.is_empty() || !csx_roots.is_empty() {
            if base.fonts == 0 && cur(reg, Which::Fonts) > 0 {
                font_order.retain(|&x| x != 0);
                font_order.insert(0, 0);
            }
            if base.borders == 0 && cur(reg, Which::Borders) > 0 {
                border_order.retain(|&x| x != 0);
                border_order.insert(0, 0);
            }
            if base.fills < 2 && cur(reg, Which::Fills) > base.fills {
                for pinned in [1u32, 0] {
                    if pinned >= base.fills {
                        fill_order.retain(|&x| x != pinned);
                        fill_order.insert(0, pinned);
                    }
                }
            }
        }
        let numfmts_appended = cur(reg, Which::NumFmts) > base.numfmts;
        // No surviving session item, no session `dxf`, and every appended
        // table's Base `@count` accurate: back to the Base node. A stale Base
        // `@count` on an appended table re-renders repaired instead, as
        // `main`'s append did. Nothing above mutates, so a refusal here
        // changes nothing.
        // ADR-0039 N (iii): a session `cellStyleXfs` or `cellStyles` entry vetoes it too
        let no_session_dxf = cur(reg, Which::Dxfs) == base.dxfs && csx_roots.is_empty() && reg.cell_styles.count == base.cell_styles;
        let stale_appended = BASE_TABLES.iter().any(|&w| {
            let (base_count, bit) = match w {
                Which::NumFmts => (base.numfmts, base_bit(w)),
                Which::Fonts => (base.fonts, base_bit(w)),
                Which::Fills => (base.fills, base_bit(w)),
                Which::Borders => (base.borders, base_bit(w)),
                Which::CellXfs => (base.cell_xfs, base_bit(w)),
                Which::Dxfs => unreachable!("not compacted"),
            };
            cur(reg, w) > base_count && base.count_accurate & bit == 0
        });
        if order.is_empty()
            && merged_base.is_empty()
            && font_order.is_empty()
            && fill_order.is_empty()
            && border_order.is_empty()
            && numfmt_order.is_empty()
            && no_session_dxf
            && !stale_appended
        {
            self.pkg.reset_part(&reg.part)?;
            return Ok(());
        }
        // New numbers: session `xf`s, fonts, fills and borders append after
        // the Base's in canonical order.
        let mut new_xf: HashMap<u32, u32> = HashMap::with_capacity(order.len());
        for (pos, &old) in order.iter().enumerate() {
            new_xf.insert(old, base.cell_xfs + pos as u32);
        }
        for &(dup, rep) in &merged {
            let to = new_xf[&rep];
            new_xf.insert(dup, to);
        }
        for &(dup, b) in &merged_base {
            new_xf.insert(dup, b);
        }
        let mut new_font: HashMap<u32, u32> = HashMap::with_capacity(font_order.len());
        for (pos, &old) in font_order.iter().enumerate() {
            new_font.insert(old, base.fonts + pos as u32);
        }
        let mut new_fill: HashMap<u32, u32> = HashMap::with_capacity(fill_order.len());
        for (pos, &old) in fill_order.iter().enumerate() {
            new_fill.insert(old, base.fills + pos as u32);
        }
        let mut new_border: HashMap<u32, u32> = HashMap::with_capacity(border_order.len());
        for (pos, &old) in border_order.iter().enumerate() {
            new_border.insert(old, base.borders + pos as u32);
        }
        // Custom `numFmt` ids reassign from the session's first id. The
        // Base's custom ids are always skipped; a `dxf` id is skipped unless
        // the `dxf` carries the survivor's own code (`dxf` codes are
        // self-contained but share the namespace, and `dxf_num_fmt` already
        // reuses a cell `numFmt` id for the same code at write time). The
        // `dxf`s themselves are never touched.
        let mut base_reserved: HashSet<u32> = HashSet::new();
        let mut dxf_codes: HashMap<u32, String> = HashMap::new();
        let mut dxf_codeless: HashSet<u32> = HashSet::new();
        let mut numfmt_entries: Vec<(u32, String)> = Vec::new();
        {
            let doc = self.pkg.xml_part(&reg.part)?;
            if let Some(t) = table_node(doc.root(), "numFmts") {
                for e in t.elements().filter(|e| e.is(sml::NumberingFormat::QNAME)) {
                    if let (Some(id), Some(code)) =
                        (e.attr(QName::new("", "numFmtId")).and_then(ooxml_core::value::parse_u32), e.attr(QName::new("", "formatCode")))
                    {
                        numfmt_entries.push((id, code.to_owned()));
                    }
                }
            }
            for (i, (id, _)) in numfmt_entries.iter().enumerate() {
                if (i as u32) < base.numfmts {
                    base_reserved.insert(*id);
                }
            }
            if let Some(t) = table_node(doc.root(), "dxfs") {
                for dxf in t.elements().filter(|e| e.is(sml::DifferentialFormat::QNAME)) {
                    let Some(n) = dxf.elements().find(|e| e.is(sml::NumberingFormat::QNAME)) else { continue };
                    let Some(id) = n.attr(QName::new("", "numFmtId")).and_then(ooxml_core::value::parse_u32) else { continue };
                    match n.attr(QName::new("", "formatCode")) {
                        Some(code) => {
                            dxf_codes.entry(id).or_insert_with(|| code.to_owned());
                        }
                        None => {
                            dxf_codeless.insert(id);
                        }
                    }
                }
            }
        }
        // Every survivor must exist in the table; checked before any mutation.
        for &old in &numfmt_order {
            if !numfmt_entries.iter().any(|(id, _)| *id == old) {
                return Err(Error::Malformed(format!("{}: `numFmtId {old}` is gone", reg.part)));
            }
        }
        let numfmt_code: HashMap<u32, String> = numfmt_entries.into_iter().collect();
        let mut new_numfmt: HashMap<u32, u32> = HashMap::with_capacity(numfmt_order.len());
        let mut assigned: HashSet<u32> = HashSet::new();
        let mut next_id = base.first_session_numfmt;
        for &old in &numfmt_order {
            let code = numfmt_code.get(&old);
            while base_reserved.contains(&next_id)
                || dxf_codeless.contains(&next_id)
                || assigned.contains(&next_id)
                || dxf_codes.get(&next_id).is_some_and(|d| Some(d) != code)
            {
                next_id = next_id.checked_add(1).ok_or(Error::NumFmtIdExhausted)?;
            }
            if next_id > 65_535 {
                return Err(Error::NumFmtIdExhausted);
            }
            assigned.insert(next_id);
            new_numfmt.insert(old, next_id);
            next_id = next_id.saturating_add(1);
        }
        // Drop the unreferenced session entries and put the survivors in
        // canonical order, unless they already are. Tables `main` could not
        // have appended to (an `mc:AlternateContent` child, or not
        // index-stable) hold no session item and are left alone.
        //
        // Entry ordinals are mapped to child positions through `items` on
        // every access: with whitespace or comment children (an indented
        // Base) the two differ, and Base entries must keep their numbers
        // and bytes. All fallible lookups run before the first mutation
        // (two phases), so `Err` leaves the tree unchanged.
        let part = reg.part.clone();
        let mut plans: Vec<(Which, ReorderPlan)> = Vec::new();
        for (w, base_count, survivors) in [
            (Which::Fonts, base.fonts, &font_order),
            (Which::Fills, base.fills, &fill_order),
            (Which::Borders, base.borders, &border_order),
            (Which::CellXfs, base.cell_xfs, &order),
        ] {
            let t = reg.table(w);
            if t.has_ac || !t.stable {
                debug_assert_eq!(cur(reg, w), base_count, "{} holds no session item", w.name());
                continue;
            }
            if cur(reg, w) == base_count {
                debug_assert!(survivors.is_empty(), "{} holds no session item", w.name());
                continue;
            }
            let doc = self.pkg.xml_part(&part)?;
            let (table_pos, items) =
                table_entries(doc, w).ok_or_else(|| Error::Malformed(format!("{part}: `{}` is gone", w.name())))?;
            // `<=`: equal through the public API (append-only); fewer only
            // when the tree was edited behind the registry's back, which the
            // lookups below report as `Err` before any mutation.
            debug_assert!(items.len() <= cur(reg, w) as usize, "at most one entry per {}", w.name());
            let canonical = items.len() == base_count as usize + survivors.len()
                && survivors.iter().enumerate().all(|(pos, &old)| old == base_count + pos as u32);
            if canonical {
                continue;
            }
            let table = doc.root().children()[table_pos]
                .as_element()
                .ok_or_else(|| Error::Malformed(format!("{part}: `{}` is gone", w.name())))?;
            let mut nodes = Vec::with_capacity(survivors.len());
            for &old in survivors.iter() {
                let node = items
                    .get(old as usize)
                    .and_then(|&i| table.children()[i].as_element().cloned())
                    .ok_or_else(|| Error::Malformed(format!("{part}: `{}[{old}]` is gone", w.name())))?;
                nodes.push(node);
            }
            plans.push((w, ReorderPlan { table_pos, items, base_count, survivors: nodes }));
        }
        // The `numFmts` table: survivors by old id, then new ids.
        if numfmts_appended || !numfmt_order.is_empty() {
            let t = reg.table(Which::NumFmts);
            if !t.has_ac && t.stable {
                let doc = self.pkg.xml_part(&part)?;
                let (table_pos, items) = table_entries(doc, Which::NumFmts)
                    .ok_or_else(|| Error::Malformed(format!("{part}: `numFmts` is gone")))?;
                let table = doc.root().children()[table_pos]
                    .as_element()
                    .ok_or_else(|| Error::Malformed(format!("{part}: `numFmts` is gone")))?;
                // Old ids in table order.
                let old_ids: Vec<Option<u32>> = items
                    .iter()
                    .map(|&i| {
                        table.children()[i]
                            .as_element()
                            .and_then(|n| n.attr(QName::new("", "numFmtId")))
                            .and_then(ooxml_core::value::parse_u32)
                    })
                    .collect();
                let session_ids: Vec<u32> =
                    old_ids.iter().skip(base.numfmts as usize).filter_map(|&id| id).collect();
                let canonical = session_ids.len() == numfmt_order.len()
                    && session_ids == numfmt_order
                    && numfmt_order.iter().all(|old| new_numfmt.get(old) == Some(old));
                if !canonical {
                    let mut nodes = Vec::with_capacity(numfmt_order.len());
                    for &old in numfmt_order.iter() {
                        let node = old_ids
                            .iter()
                            .position(|&id| id == Some(old))
                            .and_then(|pos| items.get(pos))
                            .and_then(|&i| table.children()[i].as_element().cloned())
                            .ok_or_else(|| Error::Malformed(format!("{part}: `numFmtId {old}` is gone")))?;
                        nodes.push(node);
                    }
                    plans.push((
                        Which::NumFmts,
                        ReorderPlan { table_pos, items, base_count: base.numfmts, survivors: nodes },
                    ));
                }
            }
        }
        // Execute the reorders. Removals run in reverse so earlier child
        // positions stay valid; the survivors append at the end of the
        // table's children — where `main` appends, past any trailing
        // whitespace or comments — so reorder histories agree byte-for-byte
        // with canonical ones (whose session entries already trail, by
        // append-only). No text is added or removed, and Base entries keep
        // their positions and bytes. Positions come from the live tree, so
        // the element ops below cannot fail.
        for (w, plan) in plans {
            let ReorderPlan { table_pos, items, base_count, survivors } = plan;
            let doc = self.pkg.xml_part_mut(&part)?;
            for &i in items[base_count as usize..].iter().rev() {
                doc.remove_element_at(&[table_pos, i], |_, _| false)
                    .ok_or_else(|| Error::Malformed(format!("{part}: `{}[{i}]` is gone", w.name())))?;
            }
            let start = doc
                .root()
                .children()[table_pos]
                .as_element()
                .map(|t| t.children().len())
                .ok_or_else(|| Error::Malformed(format!("{part}: `{}` is gone", w.name())))?;
            for (k, node) in survivors.into_iter().enumerate() {
                if !doc.insert_element_at(&[table_pos], start + k, node) {
                    return Err(Error::Malformed(format!("{part}: cannot insert `{}` survivor", w.name())));
                }
            }
        }
        // New ids on the `numFmt` survivors (skip identical values), each at
        // its child position from a fresh entry map.
        if !numfmt_order.is_empty() {
            let t = reg.table(Which::NumFmts);
            if !t.has_ac && t.stable {
                for (pos, &old) in numfmt_order.iter().enumerate() {
                    let new = new_numfmt[&old];
                    if new == old {
                        continue;
                    }
                    let (table_pos, at) = {
                        let doc = self.pkg.xml_part(&part)?;
                        let (table_pos, items) = table_entries(doc, Which::NumFmts)
                            .ok_or_else(|| Error::Malformed(format!("{part}: `numFmts` is gone")))?;
                        let at = items
                            .get(base.numfmts as usize + pos)
                            .copied()
                            .ok_or_else(|| Error::Malformed(format!("{part}: `numFmt` survivor {pos} is gone")))?;
                        (table_pos, at)
                    };
                    let doc = self.pkg.xml_part_mut(&part)?;
                    let mut n = doc.lens_mut_at::<sml::NumberingFormat>(&[table_pos, at])?;
                    n.set_attr(QName::new("", "numFmtId"), new.format_into(&mut core::fmt::NumBuffer::new()))?;
                }
            }
        }
        // Rewrite the survivors' `xf` ids (skip identical values), each at
        // its child position from a fresh entry map.
        if !order.is_empty() {
            let (table_pos, items) = {
                let doc = self.pkg.xml_part(&part)?;
                table_entries(doc, Which::CellXfs).ok_or_else(|| Error::Malformed(format!("{part}: `cellXfs` is gone")))?
            };
            for (pos, &old) in order.iter().enumerate() {
                let (num, font, fill, border) = xf_of(reg, old);
                let want = [
                    ("numFmtId", num, new_numfmt.get(&num).copied().unwrap_or(num)),
                    ("fontId", font, new_font.get(&font).copied().unwrap_or(font)),
                    ("fillId", fill, new_fill.get(&fill).copied().unwrap_or(fill)),
                    ("borderId", border, new_border.get(&border).copied().unwrap_or(border)),
                ];
                if want.iter().all(|(_, o, n)| o == n) {
                    continue;
                }
                let at = items
                    .get(base.cell_xfs as usize + pos)
                    .copied()
                    .ok_or_else(|| Error::Malformed(format!("{part}: `cellXfs` survivor {pos} is gone")))?;
                let doc = self.pkg.xml_part_mut(&part)?;
                let mut xf = doc.lens_mut_at::<sml::CellFormat>(&[table_pos, at])?;
                for (k, o, n) in want {
                    if o != n {
                        xf.set_attr(QName::new("", k), n.format_into(&mut core::fmt::NumBuffer::new()))?;
                    }
                }
            }
        }
        // ADR-0039 N (ii): the session `cellStyleXfs` entries take the same new ids (the entries
        // themselves are never compacted or reordered).
        if !csx_roots.is_empty() {
            let (table_pos, items) = csx_entries(self.pkg.xml_part(&part)?)
                .ok_or_else(|| Error::Malformed(format!("{part}: `cellStyleXfs` is gone")))?;
            for &i in &csx_roots {
                let (num, font, fill, border) = csx_ids(reg, i);
                let want = [
                    ("numFmtId", num, new_numfmt.get(&num).copied().unwrap_or(num)),
                    ("fontId", font, new_font.get(&font).copied().unwrap_or(font)),
                    ("fillId", fill, new_fill.get(&fill).copied().unwrap_or(fill)),
                    ("borderId", border, new_border.get(&border).copied().unwrap_or(border)),
                ];
                if want.iter().all(|(_, o, n)| o == n) {
                    continue;
                }
                let at = items.get(i as usize).copied().ok_or_else(|| Error::Malformed(format!("{part}: `cellStyleXfs[{i}]` is gone")))?;
                let mut xf = self.pkg.xml_part_mut(&part)?.lens_mut_at::<sml::CellFormat>(&[table_pos, at])?;
                for (k, o, n) in want {
                    if o != n {
                        xf.set_attr(QName::new("", k), n.format_into(&mut core::fmt::NumBuffer::new()))?;
                    }
                }
            }
        }
        // Canonical attribute order (ADR-0024): the survivors' attributes in
        // schema order, whichever op created each entry first (entries are
        // moved as they are; Base entries keep their bytes).
        for (w, base_count, count, order_of) in [
            (Which::CellXfs, base.cell_xfs, order.len(), XF_ATTRS),
            (Which::NumFmts, base.numfmts, numfmt_order.len(), NUMFMT_ATTRS),
        ] {
            if count == 0 || reg.table(w).has_ac || !reg.table(w).stable {
                continue;
            }
            let Some((table_pos, items)) = table_entries(self.pkg.xml_part(&part)?, w) else { continue };
            for pos in 0..count {
                let Some(&at) = items.get(base_count as usize + pos) else { continue };
                let doc = self.pkg.xml_part_mut(&part)?;
                if w == Which::CellXfs {
                    crate::canonical::reorder_attrs(&mut doc.lens_mut_at::<sml::CellFormat>(&[table_pos, at])?, order_of);
                } else {
                    crate::canonical::reorder_attrs(&mut doc.lens_mut_at::<sml::NumberingFormat>(&[table_pos, at])?, order_of);
                }
            }
        }
        // Rewrite the sheets' `s`/`style` (skip identical values; untouched
        // sheets stay clean).
        for (part, refs) in &rewrites {
            let changes: Vec<(StyleRef, u32)> = refs
                .iter()
                .filter_map(|r| {
                    let old = match *r {
                        StyleRef::Cell { old, .. } | StyleRef::Row { old, .. } | StyleRef::Col { old, .. } => old,
                    };
                    new_xf.get(&old).copied().filter(|&new| new != old).map(|new| (*r, new))
                })
                .collect();
            if changes.is_empty() {
                continue;
            }
            let doc = self.pkg.xml_part_mut(part)?;
            for (r, new) in changes {
                let text = new.format_into(&mut core::fmt::NumBuffer::new()).to_owned();
                match r {
                    StyleRef::Cell { data, row, cell, .. } => {
                        doc.lens_mut_at::<sml::Cell>(&[data, row, cell])?.set_attr(sml::Cell::ATTR_S, &text)?;
                    }
                    StyleRef::Row { data, row, .. } => {
                        doc.lens_mut_at::<sml::Row>(&[data, row])?.set_attr(sml::Row::ATTR_S, &text)?;
                    }
                    StyleRef::Col { cols, col, .. } => {
                        doc.lens_mut_at::<sml::Column>(&[cols, col])?.set_attr(sml::Column::ATTR_STYLE, &text)?;
                    }
                }
            }
        }
        // Counts: the item count, but only for tables the session appended
        // to — and only when the Base had `@count`, or the table is new with
        // survivors (as `main` writes it). A new table left empty goes away.
        let new_counts = [
            (Which::NumFmts, base.numfmts + numfmt_order.len() as u32),
            (Which::Fonts, base.fonts + font_order.len() as u32),
            (Which::Fills, base.fills + fill_order.len() as u32),
            (Which::Borders, base.borders + border_order.len() as u32),
            (Which::CellXfs, base.cell_xfs + order.len() as u32),
        ];
        let mut drop_tables: Vec<usize> = Vec::new();
        for (w, new_count) in new_counts {
            let base_count = match w {
                Which::NumFmts => base.numfmts,
                Which::Fonts => base.fonts,
                Which::Fills => base.fills,
                Which::Borders => base.borders,
                Which::CellXfs => base.cell_xfs,
                Which::Dxfs => unreachable!("not compacted"),
            };
            if cur(reg, w) == base_count {
                continue;
            }
            let bit = base_bit(w);
            let base_exists = base.exists & bit != 0;
            if !base_exists && new_count == 0 {
                if let Some((table_pos, _)) = table_entries(self.pkg.xml_part(&part)?, w) {
                    drop_tables.push(table_pos);
                }
                continue;
            }
            if new_count == cur(reg, w) {
                continue;
            }
            if base_exists && base.has_count & bit == 0 {
                continue;
            }
            let (table_pos, current) = {
                let doc = self.pkg.xml_part(&part)?;
                let (table_pos, _) = table_entries(doc, w).ok_or_else(|| Error::Malformed(format!("{part}: `{}` is gone", w.name())))?;
                let cur_attr = doc.root().children()[table_pos]
                    .as_element()
                    .and_then(|n| n.attr(QName::new("", "count")))
                    .map(str::to_owned);
                (table_pos, cur_attr)
            };
            let want = new_count.to_string();
            if current.as_deref() == Some(want.as_str()) {
                continue;
            }
            let doc = self.pkg.xml_part_mut(&part)?;
            macro_rules! set_count {
                ($t:ty) => {{
                    doc.lens_mut_at::<$t>(&[table_pos])?.set_attr(QName::new("", "count"), &want)?;
                }};
            }
            match w {
                Which::NumFmts => set_count!(sml::NumberingFormats),
                Which::Fonts => set_count!(sml::Fonts),
                Which::Fills => set_count!(sml::Fills),
                Which::Borders => set_count!(sml::Borders),
                Which::CellXfs => set_count!(sml::CellFormats),
                Which::Dxfs => unreachable!("not compacted"),
            }
        }
        drop_tables.sort_unstable_by(|a, b| b.cmp(a));
        for table_pos in drop_tables {
            let doc = self.pkg.xml_part_mut(&part)?;
            doc.remove_element_at(&[table_pos], |_, _| false)
                .ok_or_else(|| Error::Malformed(format!("{part}: table is gone")))?;
        }
        Ok(())
    }
}

// ------------------------------------------------------------ builders

fn gray125() -> Fill {
    Fill::Pattern { pattern: "gray125".into(), fg: None, bg: None }
}

fn color<C: ElementSpec>(l: &mut LensMut<'_, C>, c: &Color) -> Result<()> {
    for (k, v) in c.attrs() {
        l.set_attr(QName::new("", k), &v)?;
    }
    Ok(())
}

pub(crate) fn build_font(p: &mut LensMut<'_, sml::Fonts>, f: &Font) -> Result<()> {
    build_font_with(p, f, u8::MAX, true)
}

/// `build_font` writing `name`, `sz`, `condense`, `extend` only when their
/// `DECLARED_FONT_*` bit is in `fields` (the font's reuse key is its bytes, so a
/// declared font never matches an entry that differs in those elements).
/// With `plain` (a `Font` without declared bits) only a true flag is written; otherwise a
/// `strike`/`condense`/`extend` whose bit is set is written, `val="0"` when it is false.
fn build_font_with(p: &mut LensMut<'_, sml::Fonts>, f: &Font, fields: u8, plain: bool) -> Result<()> {
    use super::read::{DECLARED_FONT_CONDENSE, DECLARED_FONT_EXTEND, DECLARED_FONT_NAME, DECLARED_FONT_SIZE, DECLARED_FONT_STRIKE};
    let mut n = p.insert::<sml::Font>()?;
    if f.bold {
        n.insert::<sml::Bold>()?;
    }
    if f.italic {
        n.insert::<sml::Italic>()?;
    }
    let declared = |bit: u8| !plain && fields & bit != 0;
    if f.strike {
        n.insert::<sml::Strike>()?;
    } else if declared(DECLARED_FONT_STRIKE) {
        n.insert::<sml::Strike>()?.set_attr(QName::new("", "val"), "0")?;
    }
    if f.condense && fields & DECLARED_FONT_CONDENSE != 0 {
        n.insert::<sml::Condense>()?;
    } else if declared(DECLARED_FONT_CONDENSE) {
        n.insert::<sml::Condense>()?.set_attr(QName::new("", "val"), "0")?;
    }
    if f.extend && fields & DECLARED_FONT_EXTEND != 0 {
        n.insert::<sml::Extend>()?;
    } else if declared(DECLARED_FONT_EXTEND) {
        n.insert::<sml::Extend>()?.set_attr(QName::new("", "val"), "0")?;
    }
    if let Some(u) = f.underline {
        let mut e = n.insert::<sml::Underline>()?;
        match u {
            Underline::Single => {}
            Underline::Double => e.set_attr(QName::new("", "val"), "double")?,
            Underline::SingleAccounting => e.set_attr(QName::new("", "val"), "singleAccounting")?,
            Underline::DoubleAccounting => e.set_attr(QName::new("", "val"), "doubleAccounting")?,
        }
    }
    if let Some(v) = f.vert_align {
        n.insert::<sml::VerticalTextAlignment>()?.set_attr(QName::new("", "val"), v.as_str())?;
    }
    if fields & DECLARED_FONT_SIZE != 0 {
        n.insert::<sml::FontSize>()?.set_attr(QName::new("", "val"), &f.size.to_string())?;
    }
    if let Some(c) = &f.color {
        color(&mut n.insert::<sml::Color>()?, c)?;
    }
    if fields & DECLARED_FONT_NAME != 0 {
        n.insert::<sml::FontName>()?.set_attr(QName::new("", "val"), &f.name)?;
    }
    if let Some(fam) = f.family {
        n.insert::<sml::FontFamilyNumbering>()?.set_attr(QName::new("", "val"), &fam.to_string())?;
    }
    if let Some(cs) = f.charset {
        n.insert::<sml::FontCharSet>()?.set_attr(QName::new("", "val"), &cs.to_string())?;
    }
    if let Some(s) = &f.scheme {
        n.insert::<sml::FontScheme>()?.set_attr(QName::new("", "val"), s)?;
    }
    Ok(())
}

enum GradientFill {}
enum GradientStop {}
enum GradientColor {}

macro_rules! gradient_element {
    ($tag:ident, $name:literal, $parent:ty, $content:expr) => {
        impl ElementSpec for $tag {
            const QNAME: QName = QName::new(crate::SML_NS, $name);
            const SDK_NAME: &'static str = $name;
            const ATTRS: &'static [ooxml_core::AttrSpec] = &[];
            const CONTENT: ooxml_core::Content = $content;
        }
        impl ooxml_core::ChildOf<$parent> for $tag {}
    };
}

gradient_element!(GradientFill, "gradientFill", sml::Fill, ooxml_core::Content::Slots(&[
    ooxml_core::Slot { names: &[GradientStop::QNAME], wildcard: None, max_each: None, max_total: None },
]));
gradient_element!(GradientStop, "stop", GradientFill, ooxml_core::Content::Slots(&[
    ooxml_core::Slot { names: &[GradientColor::QNAME], wildcard: None, max_each: Some(1), max_total: Some(1) },
]));
gradient_element!(GradientColor, "color", GradientStop, ooxml_core::Content::Empty);

fn build_gradient(n: &mut LensMut<'_, sml::Fill>, geometry: &crate::Gradient, stops: &[(crate::Tint, Color)]) -> Result<()> {
    let mut gradient = n.insert::<GradientFill>()?;
    match geometry {
        crate::Gradient::Angle(degree) => gradient.set_attr(QName::new("", "degree"), &degree.to_string())?,
        crate::Gradient::Path { left, top, right, bottom } => {
            gradient.set_attr(QName::new("", "type"), "path")?;
            for (name, offset) in [("left", left), ("top", top), ("right", right), ("bottom", bottom)] {
                if offset.get() != 0.0 {
                    gradient.set_attr(QName::new("", name), &offset.get().to_string())?;
                }
            }
        }
    }
    for (position, stop_color) in stops {
        let mut stop = gradient.insert::<GradientStop>()?;
        stop.set_attr(QName::new("", "position"), &position.get().to_string())?;
        color(&mut stop.insert::<GradientColor>()?, stop_color)?;
    }
    Ok(())
}

pub(crate) fn build_fill(p: &mut LensMut<'_, sml::Fills>, f: &Fill) -> Result<()> {
    let mut n = p.insert::<sml::Fill>()?;
    if let Fill::Gradient { geometry, stops } = f {
        return build_gradient(&mut n, geometry, stops);
    }
    let mut pf = n.insert::<sml::PatternFill>()?;
    match f {
        Fill::Gradient { .. } => unreachable!("gradient handled before pattern insertion"),
        Fill::NoFill => pf.set_attr(QName::new("", "patternType"), "none")?,
        Fill::Pattern { pattern, fg, bg } => {
            // rust_xlsxwriter's forms: a bare pattern without colours; a
            // solid/none pattern gets the default `bgColor indexed="64"`
            // "none" with colours is a colour-only fill as openpyxl writes it: no patternType, no default bgColor
            let colour_only = pattern == "none" && (fg.is_some() || bg.is_some());
            if !colour_only {
                pf.set_attr(QName::new("", "patternType"), pattern)?;
            }
            if fg.is_none() && bg.is_none() && pattern != "none" {
                return Ok(());
            }
            if let Some(c) = fg {
                color(&mut pf.insert::<sml::ForegroundColor>()?, c)?;
            }
            match bg {
                Some(c) => color(&mut pf.insert::<sml::BackgroundColor>()?, c)?,
                None if !colour_only && (pattern == "solid" || pattern == "none") => {
                    pf.insert::<sml::BackgroundColor>()?.set_attr(QName::new("", "indexed"), "64")?;
                }
                None => {}
            }
        }
    }
    Ok(())
}

fn side<S: ElementSpec + ChildOf<sml::Border>>(b: &mut LensMut<'_, sml::Border>, s: &Option<Side>) -> Result<()>
where
    sml::Color: ChildOf<S>,
{
    let mut e = b.insert::<S>()?;
    if let Some(s) = s {
        if s.style.is_empty() {
            // colour-only side: the colour alone, no style attribute and no default colour
            if let Some(c) = &s.color {
                color(&mut e.insert::<sml::Color>()?, c)?;
            }
            return Ok(());
        }
        e.set_attr(QName::new("", "style"), &s.style)?;
        color(&mut e.insert::<sml::Color>()?, s.color.as_ref().unwrap_or(&Color::Auto))?;
    }
    Ok(())
}

pub(crate) fn build_border(p: &mut LensMut<'_, sml::Borders>, b: &Border) -> Result<()> {
    let mut n = p.insert::<sml::Border>()?;
    if b.diagonal_up {
        n.set_attr(QName::new("", "diagonalUp"), "1")?;
    }
    if b.diagonal_down {
        n.set_attr(QName::new("", "diagonalDown"), "1")?;
    }
    side::<sml::LeftBorder>(&mut n, &b.left)?;
    side::<sml::RightBorder>(&mut n, &b.right)?;
    side::<sml::TopBorder>(&mut n, &b.top)?;
    side::<sml::BottomBorder>(&mut n, &b.bottom)?;
    side::<sml::DiagonalBorder>(&mut n, &b.diagonal)?;
    if b.vertical.is_some() {
        side::<sml::VerticalBorder>(&mut n, &b.vertical)?;
    }
    if b.horizontal.is_some() {
        side::<sml::HorizontalBorder>(&mut n, &b.horizontal)?;
    }
    Ok(())
}

/// The canonical `dxf`: only the overriding parts, in schema order (`font`,
/// `numFmt`, `fill`, `alignment`, `border`, `protection`).
pub(crate) fn build_dxf(p: &mut LensMut<'_, sml::DifferentialFormats>, d: &DxfFormat, nf: Option<(u32, &str)>) -> Result<()> {
    let val = QName::new("", "val");
    let mut x = p.insert::<sml::DifferentialFormat>()?;
    if let Some(f) = &d.font {
        let mut n = x.insert::<sml::Font>()?;
        if f.bold {
            n.insert::<sml::Bold>()?;
        }
        if f.italic {
            n.insert::<sml::Italic>()?;
        }
        if f.strike {
            n.insert::<sml::Strike>()?;
        }
        if let Some(u) = f.underline {
            let mut e = n.insert::<sml::Underline>()?;
            match u {
                Underline::Single => {}
                Underline::Double => e.set_attr(val, "double")?,
                Underline::SingleAccounting => e.set_attr(val, "singleAccounting")?,
                Underline::DoubleAccounting => e.set_attr(val, "doubleAccounting")?,
            }
        }
        if let Some(sz) = f.size {
            n.insert::<sml::FontSize>()?.set_attr(val, &sz.to_string())?;
        }
        if let Some(c) = &f.color {
            color(&mut n.insert::<sml::Color>()?, c)?;
        }
        if let Some(name) = &f.name {
            n.insert::<sml::FontName>()?.set_attr(val, name)?;
        }
        if let Some(align) = f.vert_align {
            n.insert::<sml::VerticalTextAlignment>()?.set_attr(val, align.as_str())?;
        }
        if let Some(scheme) = &f.scheme {
            n.insert::<sml::FontScheme>()?.set_attr(val, scheme)?;
        }
        if let Some(family) = f.family {
            n.insert::<sml::FontFamilyNumbering>()?.set_attr(val, &family.to_string())?;
        }
        if let Some(charset) = f.charset {
            n.insert::<sml::FontCharSet>()?.set_attr(val, &charset.to_string())?;
        }
    }
    if let Some((id, code)) = nf {
        let mut n = x.insert::<sml::NumberingFormat>()?;
        n.set_attr(QName::new("", "numFmtId"), &id.to_string())?;
        n.set_attr(QName::new("", "formatCode"), code)?;
    }
    if let Some(fill) = &d.fill {
        let mut n = x.insert::<sml::Fill>()?;
        if let Fill::Gradient { geometry, stops } = fill {
            build_gradient(&mut n, geometry, stops)?;
        } else {
            let mut pf = n.insert::<sml::PatternFill>()?;
            match fill {
                Fill::Gradient { .. } => unreachable!("gradient handled before pattern insertion"),
                Fill::NoFill => pf.set_attr(QName::new("", "patternType"), "none")?,
                Fill::Pattern { pattern, fg, bg } => {
                    // in a dxf an omitted patternType means solid (Excel's form)
                    if pattern != "solid" {
                        pf.set_attr(QName::new("", "patternType"), pattern)?;
                    }
                    if let Some(c) = fg {
                        color(&mut pf.insert::<sml::ForegroundColor>()?, c)?;
                    }
                    if let Some(c) = bg {
                        color(&mut pf.insert::<sml::BackgroundColor>()?, c)?;
                    }
                }
            }
        }
    }
    if let Some(a) = &d.alignment {
        let mut n = x.insert::<sml::Alignment>()?;
        for (k, v) in a.attrs() {
            n.set_attr(QName::new("", k), &v)?;
        }
    }
    if let Some(b) = &d.border {
        let mut n = x.insert::<sml::Border>()?;
        if b.diagonal_up {
            n.set_attr(QName::new("", "diagonalUp"), "1")?;
        }
        if b.diagonal_down {
            n.set_attr(QName::new("", "diagonalDown"), "1")?;
        }
        // only the sides that override
        if b.left.is_some() {
            side::<sml::LeftBorder>(&mut n, &b.left)?;
        }
        if b.right.is_some() {
            side::<sml::RightBorder>(&mut n, &b.right)?;
        }
        if b.top.is_some() {
            side::<sml::TopBorder>(&mut n, &b.top)?;
        }
        if b.bottom.is_some() {
            side::<sml::BottomBorder>(&mut n, &b.bottom)?;
        }
        if b.diagonal.is_some() {
            side::<sml::DiagonalBorder>(&mut n, &b.diagonal)?;
        }
        if b.vertical.is_some() {
            side::<sml::VerticalBorder>(&mut n, &b.vertical)?;
        }
        if b.horizontal.is_some() {
            side::<sml::HorizontalBorder>(&mut n, &b.horizontal)?;
        }
    }
    if let Some(pr) = &d.protection {
        let mut n = x.insert::<sml::Protection>()?;
        n.set_attr(QName::new("", "locked"), if pr.locked { "1" } else { "0" })?;
        n.set_attr(QName::new("", "hidden"), if pr.hidden { "1" } else { "0" })?;
    }
    Ok(())
}

pub(crate) fn build_numfmt(p: &mut LensMut<'_, sml::NumberingFormats>, id: u32, code: &str) -> Result<()> {
    let mut n = p.insert::<sml::NumberingFormat>()?;
    n.set_attr(QName::new("", "numFmtId"), &id.to_string())?;
    n.set_attr(QName::new("", "formatCode"), code)?;
    Ok(())
}

pub(crate) fn build_xf<T>(p: &mut LensMut<'_, T>, x: &XfInfo) -> Result<()>
where
    T: ElementSpec,
    sml::CellFormat: ChildOf<T>,
{
    let mut n = p.insert::<sml::CellFormat>()?;
    for (k, v) in &x.attrs {
        n.set_attr(QName::new("", known(XF_ATTRS, k).ok_or_else(|| Error::Malformed(format!("xf attribute {k}")))?), v)?;
    }
    if let Some(a) = &x.alignment {
        let mut e = n.insert::<sml::Alignment>()?;
        for (k, v) in a {
            e.set_attr(QName::new("", known(ALIGNMENT_ATTRS, k).ok_or_else(|| Error::Malformed(format!("alignment attribute {k}")))?), v)?;
        }
    }
    if let Some(pr) = &x.protection {
        let mut e = n.insert::<sml::Protection>()?;
        for (k, v) in pr {
            e.set_attr(QName::new("", known(PROTECTION_ATTRS, k).ok_or_else(|| Error::Malformed(format!("protection attribute {k}")))?), v)?;
        }
    }
    Ok(())
}

/// The unqualified attributes an `xf` and its `alignment`/`protection`
/// children may carry (ECMA-376 `CT_Xf`, `CT_CellAlignment`,
/// `CT_CellProtection`). `QName` takes `&'static str`, so a name read from
/// the file is mapped onto this closed set; anything else makes the entry
/// opaque (never interned or leaked).
const XF_ATTRS: &[&str] = &[
    "numFmtId", "fontId", "fillId", "borderId", "xfId", "quotePrefix", "pivotButton",
    "applyNumberFormat", "applyFont", "applyFill", "applyBorder", "applyAlignment", "applyProtection",
];
/// Whether two `xf` entries are the same format: the same attributes in any
/// order, and structurally equal children.
fn same_xf(a: &RawNode, b: &RawNode) -> bool {
    a.name() == b.name()
        && a.attrs().len() == b.attrs().len()
        && a.attrs().iter().all(|x| b.attrs().iter().any(|y| x.name() == y.name() && x.value() == y.value()))
        && a.children().len() == b.children().len()
        && a.children().iter().zip(b.children()).all(|(x, y)| match (x, y) {
            (ooxml_core::RawItem::Element(x), ooxml_core::RawItem::Element(y)) => x.structurally_eq(y),
            _ => false,
        })
}

/// `CT_NumFmt` attribute order.
const NUMFMT_ATTRS: &[&str] = &["numFmtId", "formatCode"];
const ALIGNMENT_ATTRS: &[&str] =
    &["horizontal", "vertical", "textRotation", "wrapText", "indent", "relativeIndent", "justifyLastLine", "shrinkToFit", "readingOrder"];
const PROTECTION_ATTRS: &[&str] = &["locked", "hidden"];

fn known(set: &'static [&'static str], k: &str) -> Option<&'static str> {
    set.iter().copied().find(|n| *n == k)
}

/// Exports worksheets using neutral cell formats, retaining the independent
/// named, differential and table style registries for other package parts.
pub(crate) fn without_cell_styles(wb: &Workbook) -> Result<Option<ooxml_core::Package>> {
    let Some(part) = styles_part(wb)? else { return Ok(None) };
    wb.check_editable()?;
    let mut styles = XmlDocument::parse(&wb.pkg.read_part(&part)?)?;
    styles.lens::<sml::Stylesheet>()?;
    let style_table = styles.root().elements().find(|node| node.is(sml::CellFormats::QNAME));
    let formats = Table::read(&styles, style_table, sml::CellFormat::QNAME);
    if !formats.stable || formats.has_ac {
        return Err(Error::UnsupportedStylesPart(part));
    }
    let custom: HashMap<_, _> = styles.root().elements()
        .find(|node| node.is(sml::NumberingFormats::QNAME))
        .into_iter().flat_map(RawNode::elements)
        .filter(|node| node.is(sml::NumberingFormat::QNAME))
        .filter_map(|node| {
            let id = export_style_id(node, QName::new("", "numFmtId"))?;
            Some((id, node.attr(QName::new("", "formatCode"))?.to_owned()))
        })
        .collect();
    let dates: Vec<_> = style_table.into_iter().flat_map(RawNode::elements)
        .map(|node| {
            let id = export_style_id(node, sml::CellFormat::ATTR_NUM_FMT_ID);
            is_date_format(id, id.and_then(|id| custom.get(&id)).map(String::as_str))
        })
        .collect();
    let font = export_style_entry::<sml::Fonts>(&mut styles, sml::Font::QNAME, |table| build_font(table, &Font::default()))?;
    let fill = export_style_entry::<sml::Fills>(&mut styles, sml::Fill::QNAME, |table| build_fill(table, &Fill::NoFill))?;
    let border = export_style_entry::<sml::Borders>(&mut styles, sml::Border::QNAME, |table| build_border(table, &Border::default()))?;
    let xf = |format: u32| XfInfo {
        attrs: [("numFmtId", format), ("fontId", font), ("fillId", fill), ("borderId", border), ("xfId", 0)]
            .into_iter().map(|(key, value)| (key.to_owned(), value.to_string())).collect(),
        ..XfInfo::default()
    };
    let normal = export_style_entry::<sml::CellFormats>(&mut styles, sml::CellFormat::QNAME, |table| build_xf(table, &xf(0)))?;
    let date = if dates.iter().any(|date| *date) {
        let format = if custom.contains_key(&14) {
            let id = scan_ids(wb, &part)?.numfmt.max(163).checked_add(1)
                .ok_or_else(|| Error::Malformed("no available date format ID".into()))?;
            export_style_entry::<sml::NumberingFormats>(&mut styles, sml::NumberingFormat::QNAME, |table| {
                let mut format = table.insert::<sml::NumberingFormat>()?;
                format.set_attr(QName::new("", "numFmtId"), &id.to_string())?;
                format.set_attr(QName::new("", "formatCode"), "mm-dd-yy")?;
                Ok(())
            })?;
            id
        } else {
            14
        };
        Some(export_style_entry::<sml::CellFormats>(&mut styles, sml::CellFormat::QNAME, |table| build_xf(table, &xf(format)))?)
    } else {
        None
    };

    let mut output = wb.pkg.fork();
    for sheet in super::census_sheet_parts(wb) {
        let mut doc = XmlDocument::parse(&wb.pkg.read_part(&sheet)?)?;
        export_sheet_styles(&mut doc, &dates, normal, date)?;
        if doc.is_dirty() {
            *output.xml_part_mut(&sheet)? = doc;
        }
    }
    if styles.is_dirty() {
        *output.xml_part_mut(&part)? = styles;
    }
    Ok(Some(output))
}

fn export_style_id(node: &RawNode, attr: QName) -> Option<u32> {
    node.attr(attr).and_then(ooxml_core::value::parse_u32)
}

fn export_style_entry<T>(
    doc: &mut XmlDocument, child: QName, build: impl Fn(&mut LensMut<'_, T>) -> Result<()>,
) -> Result<u32>
where
    T: ElementSpec + ChildOf<sml::Stylesheet>,
{
    let container = doc.root().elements().find(|node| node.is(T::QNAME));
    let table = Table::read(doc, container, child);
    if !table.stable || table.has_ac {
        return Err(Error::UnsupportedStylesPart(T::QNAME.local.into()));
    }
    let prefix = container.unwrap_or_else(|| doc.root()).name().prefix();
    let key = render::<T>(prefix, &build)?;
    if let Some(&index) = table.reuse.get(&key) {
        return Ok(index);
    }
    append_to(doc, Some(table.count + 1), build)?;
    Ok(table.count)
}

fn export_sheet_styles(doc: &mut XmlDocument, dates: &[bool], normal: u32, date: Option<u32>) -> Result<()> {
    let mut column_styles = vec![0; 16_384];
    let mut columns = Vec::new();
    let mut rows = Vec::new();
    for (index, node) in doc.root().indexed_elements() {
        if node.is(sml::Columns::QNAME) {
            for (column_index, col) in node.indexed_elements().filter(|(_, col)| col.is(sml::Column::QNAME)) {
                let start = export_style_id(col, sml::Column::ATTR_MIN);
                let end = export_style_id(col, sml::Column::ATTR_MAX);
                let old = export_style_id(col, sml::Column::ATTR_STYLE).unwrap_or(0);
                if let (Some(start), Some(end)) = (start, end)
                    && (1..=16_384).contains(&start) && (start..=16_384).contains(&end)
                {
                    column_styles[(start - 1) as usize..end as usize].fill(old);
                }
                if col.attr(sml::Column::ATTR_STYLE).is_some() {
                    columns.push([index, column_index]);
                }
            }
        }
        if node.is(sml::SheetData::QNAME) {
            rows.extend(node.indexed_elements().filter(|(_, row)| row.is(sml::Row::QNAME))
                .map(|(row_index, _)| [index, row_index]));
        }
    }
    for path in columns {
        let mut column = sml::ColumnViewMut(doc.lens_mut_at::<sml::Column>(&path)?);
        column.remove_style()?;
    }
    for [data, row] in rows {
        let current = doc.lens_at::<sml::Row>(&[data, row])?;
        let row_style = export_style_id(current.raw(), sml::Row::ATTR_S);
        let reset_row = row_style.is_some() || current.raw().attr(sml::Row::ATTR_CUSTOM_FORMAT).is_some();
        let cells: Vec<_> = current.raw().indexed_elements().filter(|(_, cell)| cell.is(sml::Cell::QNAME))
            .filter_map(|(position, cell)| {
                let explicit = export_style_id(cell, sml::Cell::ATTR_S);
                let old = explicit.or(row_style).or_else(|| {
                    cell.attr(sml::Cell::ATTR_R)
                        .and_then(|address| crate::reference::CellIndex::parse(address).ok())
                        .map(|index| column_styles[index.col as usize])
                }).unwrap_or(0);
                let numeric = matches!(cell.attr(sml::Cell::ATTR_T), None | Some("n"));
                let has_value = cell.elements().any(|child| child.is(sml::CellValue::QNAME));
                let desired = if numeric && has_value && dates.get(old as usize) == Some(&true) {
                    date.unwrap_or(normal)
                } else {
                    normal
                };
                (explicit != (desired != 0).then_some(desired)).then_some((position, desired))
            })
            .collect();
        if reset_row {
            let mut row = sml::RowViewMut(doc.lens_mut_at::<sml::Row>(&[data, row])?);
            row.remove_style_index()?;
            row.remove_custom_format()?;
        }
        for (position, desired) in cells {
            let mut cell = sml::CellViewMut(doc.lens_mut_at::<sml::Cell>(&[data, row, position])?);
            if desired == 0 {
                cell.remove_style_index()?;
            } else {
                cell.set_style_index(desired)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod xf_content_tests {
    use std::io::{Cursor, Write};

    use super::*;
    use crate::reference::CellIndex;
    use crate::{Color, ExcelDateTime};

    const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

    /// A one-sheet package around a `styleSheet` body.
    fn package(styles: &str) -> Vec<u8> {
        let decl = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
        let parts: Vec<(&str, String)> = vec![
            ("[Content_Types].xml", format!(r#"{decl}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#)),
            ("_rels/.rels", format!(r#"{decl}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)),
            ("xl/workbook.xml", format!(r#"{decl}<workbook xmlns="{NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
            ("xl/_rels/workbook.xml.rels", format!(r#"{decl}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#)),
            ("xl/styles.xml", format!(r#"{decl}<styleSheet xmlns="{NS}">{styles}</styleSheet>"#)),
            ("xl/worksheets/sheet1.xml", format!(r#"{decl}<worksheet xmlns="{NS}"><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#)),
        ];
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for (n, b) in &parts {
            z.start_file(*n, opts).unwrap();
            z.write_all(b.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// Entries the model cannot express: font 2 (`outline`), fill 2 (gradient);
    /// named style, `pivotButton`, `quotePrefix`, `applyFont="0"`, a custom
    /// number format and attributes out of schema order.
    fn styles() -> String {
        concat!(
            r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="0.0&quot;u&quot;"/></numFmts>"#,
            r#"<fonts count="3"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font><font><outline/><sz val="11"/><name val="Calibri"/></font></fonts>"#,
            r#"<fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><gradientFill degree="90"><stop position="0"><color rgb="FFFF0000"/></stop><stop position="1"><color rgb="FF0000FF"/></stop></gradientFill></fill></fills>"#,
            r#"<borders count="2"><border><left/><right/><top/><bottom/><diagonal/></border><border><left style="thin"><color auto="1"/></left><right/><top/><bottom/><diagonal/></border></borders>"#,
            r#"<cellStyleXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" applyFont="1"/></cellStyleXfs>"#,
            r#"<cellXfs count="6">"#,
            r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
            r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="1" applyFont="1"/>"#,
            r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" quotePrefix="1" pivotButton="1"/>"#,
            r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="1" xfId="0" applyFont="0" applyBorder="1"/>"#,
            r#"<xf numFmtId="164" fontId="2" fillId="2" borderId="1" xfId="0" applyNumberFormat="1" applyAlignment="1" applyProtection="1"><alignment wrapText="1" horizontal="center"/><protection hidden="1" locked="0"/></xf>"#,
            r#"<xf applyFont="1" xfId="0" numFmtId="0" fontId="1" fillId="0" borderId="0"/>"#,
            r#"</cellXfs><cellStyles count="2"><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Heading" xfId="1"/></cellStyles><dxfs count="0"/>"#,
        )
        .to_owned()
    }

    fn at(a1: &str) -> CellIndex {
        CellIndex::parse(a1).unwrap()
    }

    fn styles_doc(wb: &mut Workbook) -> String {
        let part = styles_part(wb).unwrap().unwrap();
        wb.pkg.xml_part(&part).unwrap().serialize()
    }

    fn s_of(wb: &mut Workbook, a1: &str) -> u32 {
        let c = at(a1);
        wb.worksheet().unwrap().cell(c.row, c.col).unwrap().unwrap_or_else(|| panic!("no cell {a1}")).style_index().unwrap()
    }

    /// `cellXfs[s]` resolved to its content (P's resolution): the attributes
    /// without ids, the number format code, the font, fill and border bytes,
    /// the children sorted. `xfId` is compared as a value: it is an index
    /// into `cellStyleXfs`, which a session never appends to, so this equals
    /// resolving it through that table.
    fn resolve(wb: &mut Workbook, s: u32) -> String {
        let part = styles_part(wb).unwrap().unwrap();
        let doc = super::super::current_document(wb.pkg.xml_part(&part).unwrap()).unwrap();
        let root = doc.root();
        let xf = table_node(root, "cellXfs").unwrap().elements().nth(s as usize).unwrap();
        let id = |k: &'static str| xf.attr(QName::new("", k)).map_or(0, |v| v.parse::<usize>().unwrap());
        let bytes = |t: &str, i: usize| {
            let n = table_node(root, t).unwrap().elements().nth(i).unwrap();
            let sp = n.span().unwrap();
            doc.source()[sp.start..sp.end()].to_owned()
        };
        let num = id("numFmtId");
        let code = table_node(root, "numFmts")
            .and_then(|t| t.elements().find(|e| e.attr(QName::new("", "numFmtId")).map(|v| v.parse::<usize>().unwrap()) == Some(num)))
            .and_then(|e| e.attr(QName::new("", "formatCode")).map(str::to_owned))
            .unwrap_or_else(|| format!("builtin:{num}"));
        let mut attrs: Vec<String> =
            xf.attrs().iter().filter(|a| !XF_ID_ATTRS.contains(&a.name().local())).map(|a| format!("{}={}", a.name().local(), a.value())).collect();
        attrs.sort();
        let mut kids: Vec<String> = xf
            .elements()
            .map(|c| {
                let mut a: Vec<String> = c.attrs().iter().map(|a| format!("{}={}", a.name().local(), a.value())).collect();
                a.sort();
                format!("{}[{}]", c.name().local(), a.join(","))
            })
            .collect();
        kids.sort();
        format!("{attrs:?}|{code}|{}|{}|{}|{kids:?}", bytes("fonts", id("fontId")), bytes("fills", id("fillId")), bytes("borders", id("borderId")))
    }

    /// Round trip of every `xf` of `wb` (acceptance 1): the content applied to
    /// another cell resolves to the same index or an earlier one with the same
    /// content, and nothing is appended.
    fn round_trip_all(wb: &mut Workbook) -> usize {
        let base = wb.base_style_counts().unwrap();
        let mut done = 0;
        for i in 0..base.cell_xfs {
            let Ok(c) = wb.xf_content(i, &base) else { continue };
            let before = styles_doc(wb);
            wb.set_cell_xf(0, at("Z9"), &c, &base).unwrap();
            let s = s_of(wb, "Z9");
            assert!(s <= i, "xf {i} resolved to {s}");
            assert_eq!(resolve(wb, s), resolve(wb, i), "xf {i}");
            assert_eq!(styles_doc(wb), before, "xf {i}: styles.xml changed");
            done += 1;
        }
        done
    }

    #[test]
    fn round_trip_custom_styles() {
        let mut wb = Workbook::from_bytes(package(&styles())).unwrap();
        // the six entries are all expressible as content (Base components by index)
        assert_eq!(round_trip_all(&mut wb), 6);
    }

    #[test]
    fn round_trip_poi_fixtures() {
        let mut ran = 0;
        for name in ["52348", "57523", "61605", "FillWithoutColor"] {
            let path = format!("{}/../../reference/fixtures/xlsx/poi/{name}.xlsx", env!("CARGO_MANIFEST_DIR"));
            let mut wb = Workbook::from_bytes(std::fs::read(&path).unwrap()).unwrap();
            if wb.edit_refusal().is_some() {
                continue;
            }
            let n = round_trip_all(&mut wb);
            assert!(n > 0, "{name}: no xf was expressible");
            eprintln!("{name}: {n} xfs round-tripped");
            ran += 1;
        }
        assert_eq!(ran, 4, "every fixture must be editable");
    }

    #[test]
    fn attrs_kept_verbatim() {
        let mut wb = Workbook::from_bytes(package(&styles())).unwrap();
        let base = wb.base_style_counts().unwrap();
        let c1 = wb.xf_content(1, &base).unwrap();
        assert!(c1.attrs.contains(&("xfId".into(), "1".into())));
        let c2 = wb.xf_content(2, &base).unwrap();
        assert!(c2.attrs.contains(&("pivotButton".into(), "1".into())) && c2.attrs.contains(&("quotePrefix".into(), "1".into())));
        let c3 = wb.xf_content(3, &base).unwrap();
        assert!(c3.attrs.contains(&("applyFont".into(), "0".into())));
        // and they reach the written xf
        wb.set_cell_xf(0, at("B2"), &c1, &base).unwrap();
        wb.set_cell_xf(0, at("B3"), &c2, &base).unwrap();
        wb.set_cell_xf(0, at("B4"), &c3, &base).unwrap();
        assert_eq!((s_of(&mut wb, "B2"), s_of(&mut wb, "B3"), s_of(&mut wb, "B4")), (1, 2, 3));
        // a base font the model cannot express is carried by index
        let c4 = wb.xf_content(4, &base).unwrap();
        assert_eq!((&c4.font, &c4.fill), (&Part::Base(2), &Part::Base(2)));
        assert_eq!(c4.num_fmt, NumFmtRef::Id(164));
    }

    /// `Format` cannot write these: the same content written through it
    /// gives another `xf` (the reason for the request).
    #[test]
    fn content_differs_from_format() {
        let mut wb = Workbook::from_bytes(package(&styles())).unwrap();
        let base = wb.base_style_counts().unwrap();
        let named = wb.xf_content(1, &base).unwrap();
        wb.set_cell_xf(0, at("C1"), &named, &base).unwrap();
        assert_eq!(s_of(&mut wb, "C1"), 1);
        let f = crate::Format::new().set_bold();
        wb.worksheet().unwrap().cell_mut(0, 3).unwrap().set_format(&f).unwrap();
        let via_format = s_of(&mut wb, "D1");
        assert_ne!(via_format, 1, "set_format writes xfId 0");
    }

    /// Every request kind makes an `xf` that round-trips.
    #[test]
    fn round_trip_request_kinds() {
        let mut wb = Workbook::from_bytes(package(&styles())).unwrap();
        let base = wb.base_style_counts().unwrap();
        let fmt = crate::Format::new()
            .set_num_format("0.000\" z\"")
            .set_bold()
            .set_font_color(Color::rgb(0xFF0000))
            .set_background_color(Color::rgb(0xFFFF00))
            .set_border("thin");
        let font = crate::Font { bold: true, italic: true, ..crate::Font::default() };
        {
            let mut ws = wb.worksheet().unwrap();
            ws.cell_mut(1, 0).unwrap().set_format(&fmt).unwrap();
            ws.cell_mut(1, 1).unwrap().set_num_format("0.0000\" n\"").unwrap();
            ws.cell_mut(1, 2).unwrap().set_font(&font).unwrap();
            ws.cell_mut(1, 3).unwrap().set_fill(&crate::Fill::Pattern { pattern: "solid".into(), fg: Some(Color::rgb(0x00FF00)), bg: None }).unwrap();
            ws.cell_mut(1, 4).unwrap().set_border(&crate::Border { top: Some(crate::Side { style: "double".into(), color: None }), ..crate::Border::default() }).unwrap();
            ws.cell_mut(1, 5).unwrap().set_named_style("Heading").unwrap();
            ws.cell_mut(1, 6).unwrap().set_datetime(ExcelDateTime::from_ymd(2024, 5, 6).unwrap()).unwrap();
            ws.cell_mut(1, 7).unwrap().set_number_with_format(1.5, &fmt).unwrap();
            ws.cell_mut(1, 8).unwrap().set_string_with_format("x", &fmt).unwrap();
            ws.cell_mut(1, 9).unwrap().set_datetime_with_format(ExcelDateTime::from_ymd(2024, 5, 6).unwrap(), &fmt).unwrap();
        }
        let mut seen = Vec::new();
        for col in 0..10 {
            let a1 = format!("{}2", CellIndex::column_name(col));
            seen.push(s_of(&mut wb, &a1));
        }
        for (k, &s) in seen.iter().enumerate() {
            let c = wb.xf_content(s, &base).unwrap_or_else(|e| panic!("kind {k}: {e}"));
            let before = styles_doc(&mut wb);
            wb.set_cell_xf(0, at("Z9"), &c, &base).unwrap();
            let t = s_of(&mut wb, "Z9");
            assert!(t <= s, "kind {k}: {t} > {s}");
            assert_eq!(resolve(&mut wb, t), resolve(&mut wb, s), "kind {k}");
            assert_eq!(styles_doc(&mut wb), before, "kind {k}: styles.xml changed");
        }
    }

    /// Replay invariance (acceptance 2): content captured on A, applied on a
    /// fresh B that first appended unrelated session entries.
    #[test]
    fn replay_invariance() {
        let fmt = crate::Format::new()
            .set_num_format("0.000\" q\"")
            .set_italic()
            .set_background_color(Color::rgb(0x112233))
            .set_border("thin");
        let mut a = Workbook::from_bytes(package(&styles())).unwrap();
        let base = a.base_style_counts().unwrap();
        a.worksheet().unwrap().cell_mut(0, 0).unwrap().set_format(&fmt).unwrap();
        let sa = s_of(&mut a, "A1");
        let c = a.xf_content(sa, &base).unwrap();
        assert!(matches!(c.font, Part::Session(_)) && matches!(c.fill, Part::Session(_)) && matches!(c.border, Part::Session(_)));
        assert!(matches!(c.num_fmt, NumFmtRef::Code(_)));

        let mut b = Workbook::from_bytes(package(&styles())).unwrap();
        {
            let mut ws = b.worksheet().unwrap();
            let junk = crate::Format::new().set_num_format("0.99\" junk\"").set_underline(Underline::Single).set_background_color(Color::rgb(0x998877)).set_border("thick");
            ws.cell_mut(4, 4).unwrap().set_format(&junk).unwrap();
            ws.cell_mut(4, 5).unwrap().set_num_format("0.98\" junk\"").unwrap();
        }
        b.set_cell_xf(0, at("A1"), &c, &base).unwrap();
        let sb = s_of(&mut b, "A1");
        assert_ne!(sa, sb, "the garbage must shift the indices");
        assert_eq!(resolve(&mut a, sa), resolve(&mut b, sb));
        // and the content captured on B equals the one captured on A
        assert_eq!(b.xf_content(sb, &base).unwrap(), c);
    }

    /// An empty styleSheet: replaying a session font and border reserves
    /// entry 0 first, so no duplicate of the reserved entries is appended.
    #[test]
    fn empty_tables_replay_without_duplicates() {
        let fmt = crate::Format::new().set_italic().set_border("thin");
        let mut a = Workbook::from_bytes(package("")).unwrap();
        let base = a.base_style_counts().unwrap();
        a.worksheet().unwrap().cell_mut(0, 0).unwrap().set_format(&fmt).unwrap();
        let sa = s_of(&mut a, "A1");
        let c = a.xf_content(sa, &base).unwrap();
        let mut b = Workbook::from_bytes(package("")).unwrap();
        b.set_cell_xf(0, at("A1"), &c, &base).unwrap();
        let sb = s_of(&mut b, "A1");
        assert_eq!(resolve(&mut a, sa), resolve(&mut b, sb));
        // the default content maps to the reserved xf 0, adding nothing
        let zero = a.xf_content(0, &base).unwrap();
        let before = styles_doc(&mut b);
        b.set_cell_xf(0, at("A2"), &zero, &base).unwrap();
        assert_eq!(s_of(&mut b, "A2"), 0);
        assert_eq!(styles_doc(&mut b), before);
    }

    #[test]
    fn refusals_change_nothing() {
        // an xf with extension content, and a session font the readers cannot read
        let opaque = styles().replace(r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" quotePrefix="1" pivotButton="1"/>"#, r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"><extLst/></xf>"#);
        let mut wb = Workbook::from_bytes(package(&opaque)).unwrap();
        let base = wb.base_style_counts().unwrap();
        let before = wb.to_bytes().unwrap();
        assert!(matches!(wb.xf_content(2, &base), Err(Error::NotExpressible(_))));
        assert!(matches!(wb.xf_content(99, &base), Err(Error::DanglingReference { .. })));
        // font 2 (`outline`) treated as a session entry cannot be read back
        let low = BaseStyleCounts { fonts: 1, ..base };
        assert!(matches!(wb.xf_content(4, &low), Err(Error::NotExpressible(_))));
        let good = wb.xf_content(1, &base).unwrap();
        for bad in [
            XfContent { font: Part::Base(99), ..good.clone() },
            XfContent { fill: Part::Base(3), ..good.clone() },
            XfContent { border: Part::Base(2), ..good.clone() },
            XfContent { attrs: vec![("fontId".into(), "1".into())], ..good.clone() },
            XfContent { attrs: vec![("bogus".into(), "1".into())], ..good.clone() },
            XfContent { num_fmt: NumFmtRef::Code(String::new()), ..good.clone() },
        ] {
            assert!(wb.set_cell_xf(0, at("C3"), &bad, &base).is_err(), "{bad:?}");
            assert_eq!(wb.to_bytes().unwrap(), before, "{bad:?}");
        }
        // `Base(i)` is checked against the Base count, not the table length:
        // an entry the session appended is not a file-own one
        wb.worksheet().unwrap().cell_mut(5, 5).unwrap().set_font(&crate::Font { bold: true, name: "Zeta".into(), ..crate::Font::default() }).unwrap();
        let grown = XfContent { font: Part::Base(base.fonts), ..good.clone() };
        let before = wb.to_bytes().unwrap();
        assert!(matches!(wb.set_cell_xf(0, at("C3"), &grown, &base), Err(Error::DanglingReference { .. })));
        assert_eq!(wb.to_bytes().unwrap(), before);
    }

    #[test]
    fn alternate_content_table_is_refused() {
        let ac = styles().replace(
            "<fonts count=\"3\">",
            r#"<fonts count="3" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:AlternateContent><mc:Choice Requires="x"><font><sz val="11"/><name val="Calibri"/></font></mc:Choice></mc:AlternateContent>"#,
        );
        // fonts: AC counts as one entry, so drop one plain font to keep three
        let ac = ac.replacen(r#"<font><b/><sz val="11"/><name val="Calibri"/></font>"#, "", 1);
        let mut wb = Workbook::from_bytes(package(&ac)).unwrap();
        let base = wb.base_style_counts().unwrap();
        let before = wb.to_bytes().unwrap();
        assert!(matches!(wb.xf_content(0, &base), Err(Error::NotExpressible(_))));
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
}

#[cfg(test)]
mod compact_styles_tests {
    //! R4 `styles` compaction (ADR-0024 C4b): session items drop unless
    //! referenced, survivors renumber canonically, `dxf` ids are skipped,
    //! counts follow `main`'s rules, and an unchanged part keeps its bytes.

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

    fn styles_of(bytes: &[u8]) -> String {
        String::from_utf8(part_of(bytes, "xl/styles.xml")).unwrap()
    }

    fn sheet_of(bytes: &[u8], name: &str) -> String {
        String::from_utf8(part_of(bytes, name)).unwrap()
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

    /// The `count` attribute of the `<table>` element in `styles.xml`.
    fn table_count(styles: &str, table: &str) -> Option<String> {
        let start = styles.find(&format!("<{table}"))?;
        let end = styles[start..].find('>')? + start;
        let tag = &styles[start..end];
        let pat = "count=\"";
        let i = tag.find(pat)? + pat.len();
        Some(tag[i..].split('"').next().unwrap_or("").to_owned())
    }

    fn s_of(wb: &mut Workbook, a1: &str) -> u32 {
        let c = at(a1);
        wb.worksheet_by_index(0).unwrap().cell(c.row, c.col).unwrap().unwrap_or_else(|| panic!("no cell {a1}")).style_index().unwrap()
    }

    fn xf_font_ids(styles: &str) -> Vec<String> {
        // `fontId` of each `<xf>` in `<cellXfs>`, in order.
        let start = styles.find("<cellXfs").expect("cellXfs");
        let end = styles[start..].find("</cellXfs>").expect("cellXfs end") + start;
        let body = &styles[start..end];
        body.split("<xf ")
            .skip(1)
            .map(|xf| {
                let pat = "fontId=\"";
                match xf.find(pat) {
                    Some(i) => xf[i + pat.len()..].split('"').next().unwrap_or("?").to_owned(),
                    None => "(none)".to_owned(),
                }
            })
            .collect()
    }

    fn font_bold_italic(styles: &str) -> Vec<String> {
        // Each `<font>` in `<fonts>`: whether it has `<b/>` / `<i/>`.
        let start = styles.find("<fonts").expect("fonts");
        let end = styles[start..].find("</fonts>").expect("fonts end") + start;
        let body = &styles[start..end];
        body.split("<font>").skip(1).map(|f| {
            let b = f.contains("<b/>");
            let i = f.contains("<i/>");
            format!("b={b} i={i}")
        }).collect()
    }

    fn numfmt_ids(styles: &str) -> Vec<(String, String)> {
        // `(numFmtId, formatCode)` of each `<numFmt>` in `<numFmts>`.
        let Some(start) = styles.find("<numFmts") else { return Vec::new() };
        let end = styles[start..].find("</numFmts>").expect("numFmts end") + start;
        let body = &styles[start..end];
        body.split("<numFmt ").skip(1).map(|e| {
            let id = e.split("numFmtId=\"").nth(1).unwrap_or("?\"").split('"').next().unwrap_or("?").to_owned();
            let code = e.split("formatCode=\"").nth(1).unwrap_or("?\"").split('"').next().unwrap_or("?").to_owned();
            (id, code)
        }).collect()
    }

    fn dxf_numfmts(styles: &str) -> Vec<(String, String)> {
        let Some(start) = styles.find("<dxfs") else { return Vec::new() };
        let end = styles[start..].find("</dxfs>").expect("dxfs end") + start;
        let body = &styles[start..end];
        body.split("<numFmt ").skip(1).map(|e| {
            let id = e.split("numFmtId=\"").nth(1).unwrap_or("?\"").split('"').next().unwrap_or("?").to_owned();
            let code = e.split("formatCode=\"").nth(1).unwrap_or("?\"").split('"').next().unwrap_or("?").to_owned();
            (id, code)
        }).collect()
    }

    /// T1: write then write back drops everything; the part keeps its bytes.
    #[test]
    fn t1_write_then_write_back_returns_to_base_bytes() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let base_styles = styles_of(&base);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        assert_eq!((counts.fonts, counts.fills, counts.borders, counts.cell_xfs, counts.numfmts), (1, 2, 1, 1, 0));
        assert_eq!(counts.first_session_numfmt, 164);
        let f = crate::Format::new().set_bold().set_num_format("0.00\"t1\"");
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&f).unwrap();
        assert_eq!(s_of(&mut wb, "A1"), 1);
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        assert_eq!(styles_of(&wb.to_bytes().unwrap()), base_styles);
        // Back to the Base bytes (rebuilt registry parses clean, so the part
        // raw-copies on save either way).
        assert!(matches!(
            wb.pkg.state("xl/styles.xml"),
            Some(PartStateKind::Raw) | Some(PartStateKind::Parsed { dirty: false })
        ));
        // The registry stays usable: numbering continues at the Base count.
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_format(&f).unwrap();
        assert_eq!(s_of(&mut wb, "B1"), 1);
        let out = wb.to_bytes().unwrap();
        assert_eq!(numfmt_ids(&styles_of(&out)), [("164".to_owned(), "0.00&quot;t1&quot;".to_owned())]);
    }

    /// T2: survivors renumber canonically; the sheets' `s` follows.
    #[test]
    fn t2_survivors_renumber_canonically_and_rewrite_s() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        // Written late-first: Z9 takes `xf` 1, A2 takes `xf` 2.
        let bold = crate::Format::new().set_bold();
        let italic = crate::Format::new().set_italic();
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_format(&bold).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_format(&italic).unwrap();
        assert_eq!((s_of(&mut wb, "Z9"), s_of(&mut wb, "A2")), (1, 2));
        wb.compact_styles(&counts).unwrap();
        // Canonical order swaps them: A2 first.
        assert_eq!((s_of(&mut wb, "A2"), s_of(&mut wb, "Z9")), (1, 2));
        let out = wb.to_bytes().unwrap();
        let styles = styles_of(&out);
        assert_eq!(font_bold_italic(&styles), ["b=false i=false", "b=false i=true", "b=true i=false"]);
        assert_eq!(xf_font_ids(&styles), ["0", "1", "2"]);
        assert_eq!(table_count(&styles, "fonts").as_deref(), Some("3"));
        assert_eq!(table_count(&styles, "cellXfs").as_deref(), Some("3"));
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("<c r=\"A2\" s=\"1\"/>"), "{sheet}");
        assert!(sheet.contains("<c r=\"Z9\" s=\"2\"/>"), "{sheet}");
    }

    /// T3: the same final state from two histories compacts byte-identically,
    /// with `numFmt` ids from the session's first id.
    #[test]
    fn t3_history_independence_with_numfmt_noise() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let fa = crate::Format::new().set_bold().set_num_format("0.00\"a\"");
        let fb = crate::Format::new().set_italic().set_num_format("0.00\"b\"");
        // History A: direct, A1 then B1.
        let mut a = Workbook::from_bytes(base.clone()).unwrap();
        let counts_a = a.base_style_counts().unwrap();
        a.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number_with_format(1.0, &fa).unwrap();
        a.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_number_with_format(2.0, &fb).unwrap();
        a.compact_styles(&counts_a).unwrap();
        let out_a = a.to_bytes().unwrap();
        // History B: junk on A1, then B1, then A1 overwritten (B1 first).
        let mut b = Workbook::from_bytes(base).unwrap();
        let counts_b = b.base_style_counts().unwrap();
        let junk = crate::Format::new().set_underline(crate::Underline::Single).set_num_format("0.99\"junk\"");
        b.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number_with_format(9.0, &junk).unwrap();
        b.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_number_with_format(2.0, &fb).unwrap();
        b.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_number_with_format(1.0, &fa).unwrap();
        b.compact_styles(&counts_b).unwrap();
        let out_b = b.to_bytes().unwrap();
        assert_eq!(styles_of(&out_a), styles_of(&out_b));
        assert_eq!(
            sheet_of(&out_a, "xl/worksheets/sheet1.xml"),
            sheet_of(&out_b, "xl/worksheets/sheet1.xml")
        );
        // The junk `numFmt` is gone; ids start at the session's first id in
        // canonical (cell) order: A1's code first.
        assert_eq!(
            numfmt_ids(&styles_of(&out_a)),
            [("164".to_owned(), "0.00&quot;a&quot;".to_owned()), ("165".to_owned(), "0.00&quot;b&quot;".to_owned())]
        );
    }

    /// T4: a `dxf` `numFmt` reserves its id; the `dxf` itself never changes.
    #[test]
    fn t4_dxf_numfmt_ids_are_skipped_and_dxfs_untouched() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        // The `dxf` takes 164; the cells take 165 and 166.
        let mut dxf = crate::DxfFormat::new();
        dxf.num_format = Some(crate::NumFormat::Code("0.00\"d\"".into()));
        let dxf_id = wb.add_differential_format(&dxf).unwrap();
        assert_eq!(dxf_id, 0);
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"c1\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_num_format("0.00\"c2\"").unwrap();
        let before_dxf = dxf_numfmts(&styles_of(&wb.to_bytes().unwrap()));
        assert_eq!(before_dxf, [("164".to_owned(), "0.00&quot;d&quot;".to_owned())]);
        // Revert A1: its `numFmt` (165) drops, B1's (166) must skip the dxf's
        // 164 and land on 165.
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        let styles = styles_of(&out);
        assert_eq!(dxf_numfmts(&styles), [("164".to_owned(), "0.00&quot;d&quot;".to_owned())]);
        assert_eq!(numfmt_ids(&styles), [("165".to_owned(), "0.00&quot;c2&quot;".to_owned())]);
        assert_eq!(s_of(&mut wb, "B1"), 1);
        // The `dxf` table keeps its count; the session `dxf` stays.
        assert_eq!(table_count(&styles, "dxfs").as_deref(), Some("1"));
    }

    /// T5: Base entries keep their numbers and bytes; a session `xf` over
    /// Base components still resolves.
    #[test]
    fn t5_base_entries_keep_numbers_and_bytes() {
        let mut base_wb = Workbook::new().unwrap();
        base_wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap()
            .set_number_with_format(1.0, &crate::Format::new().set_bold().set_num_format("0.0\"base\"")).unwrap();
        let base = base_wb.to_bytes().unwrap();
        let base_styles = styles_of(&base);
        let base_xf_entries: Vec<String> = {
            let start = base_styles.find("<cellXfs").unwrap();
            let end = base_styles[start..].find("</cellXfs>").unwrap() + start;
            base_styles[start..end].split("<xf ").skip(1).map(|e| format!("<xf {e}")).collect()
        };
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        assert_eq!((counts.cell_xfs, counts.numfmts), (2, 1));
        // A session `xf` reusing the Base bold font (no new font), plus one
        // with a new italic font, written late-first.
        let same_bold = crate::Font { bold: true, ..crate::Font::default() };
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 8).unwrap().set_font(&same_bold).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 1).unwrap()
            .set_font(&crate::Font { italic: true, ..crate::Font::default() }).unwrap();
        wb.compact_styles(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        let styles = styles_of(&out);
        // Base `xf`s first, byte-identical; Base `numFmt` untouched.
        let start = styles.find("<cellXfs").unwrap();
        let end = styles[start..].find("</cellXfs>").unwrap() + start;
        let compacted_entries: Vec<String> =
            styles[start..end].split("<xf ").skip(1).map(|e| format!("<xf {e}")).collect();
        assert_eq!(compacted_entries.len(), 4, "{styles}");
        assert_eq!(&compacted_entries[..2], &base_xf_entries[..]);
        assert_eq!(numfmt_ids(&styles)[0], ("164".to_owned(), "0.0&quot;base&quot;".to_owned()));
        // The late-written Base-reuse `xf` sorts canonically after the
        // earlier cell's: B2 (italic) is `xf` 2, I9 (Base bold) is `xf` 3.
        assert_eq!((s_of(&mut wb, "B2"), s_of(&mut wb, "I9")), (2, 3));
        // The Base-reuse `xf` still points at the Base font.
        let ids = xf_font_ids(&styles);
        assert_eq!(ids.len(), 4);
        assert_eq!((ids[0].as_str(), ids[1].as_str()), ("0", "1"));
    }

    /// T6: `@count` is the item count; an absent Base attribute stays absent.
    #[test]
    fn t6_counts_follow_main_rules() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        // Absent `@count` on `fonts` stays absent after an append + compact.
        let styles = styles_of(&base).replace("<fonts count=\"1\">", "<fonts>");
        let base = with_part(&base, "xl/styles.xml", styles.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_font(&crate::Font { bold: true, ..crate::Font::default() }).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_font(&crate::Font { italic: true, ..crate::Font::default() }).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert!(styles.contains("<fonts>"), "{styles}");
        assert!(!styles.contains("<fonts count="), "{styles}");
        assert_eq!(font_bold_italic(&styles), ["b=false i=false", "b=false i=true"]);
        assert_eq!(table_count(&styles, "cellXfs").as_deref(), Some("2"));
        // Fills and borders with survivors keep accurate counts.
        let mut wb = Workbook::from_bytes(Workbook::new().unwrap().to_bytes().unwrap()).unwrap();
        let counts = wb.base_style_counts().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap()
            .set_fill(&crate::Fill::Pattern { pattern: "solid".into(), fg: Some(crate::Color::rgb(0xFF0000)), bg: None }).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_border(&crate::Border {
            top: Some(crate::Side { style: "thin".into(), color: None }),
            ..crate::Border::default()
        }).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert_eq!(table_count(&styles, "fills").as_deref(), Some("3"));
        assert_eq!(table_count(&styles, "borders").as_deref(), Some("2"));
        assert_eq!(table_count(&styles, "cellXfs").as_deref(), Some("3"));
        // A stale Base `@count` on an appended table re-renders repaired
        // instead of returning to the Base node.
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let styles = styles_of(&base).replace("<fonts count=\"1\">", "<fonts count=\"99\">");
        let base = with_part(&base, "xl/styles.xml", styles.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_font(&crate::Font { bold: true, ..crate::Font::default() }).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert_eq!(table_count(&styles, "fonts").as_deref(), Some("1"));
        assert_eq!(wb.pkg.state("xl/styles.xml"), Some(PartStateKind::Parsed { dirty: true }));
        // A new `numFmts` table left empty goes away when other tables keep
        // session items.
        let mut wb = Workbook::from_bytes(Workbook::new().unwrap().to_bytes().unwrap()).unwrap();
        let counts = wb.base_style_counts().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"gone\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_font(&crate::Font { bold: true, ..crate::Font::default() }).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert!(!styles.contains("<numFmts"), "{styles}");
        assert_eq!(table_count(&styles, "cellXfs").as_deref(), Some("2"));
    }

    /// T7: after compact the same content dedupes onto the renumbered `xf`,
    /// and the registry equals a fresh activation of the output.
    #[test]
    fn t7_reuse_follows_compaction_and_registry_matches_reactivation() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        let bold = crate::Format::new().set_bold();
        let italic = crate::Format::new().set_italic();
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_format(&bold).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_format(&italic).unwrap();
        wb.compact_styles(&counts).unwrap();
        // The same bytes reuse the compacted index; no duplicate `xf`.
        wb.worksheet_by_index(0).unwrap().cell_mut(2, 0).unwrap().set_format(&bold).unwrap();
        assert_eq!(s_of(&mut wb, "A3"), s_of(&mut wb, "Z9"));
        let out = wb.to_bytes().unwrap();
        assert_eq!(table_count(&styles_of(&out), "cellXfs").as_deref(), Some("3"));
        // The registry state equals a fresh activation of the output.
        let live = wb.base_style_counts().unwrap();
        let mut fresh = Workbook::from_bytes(out).unwrap();
        assert_eq!(live, fresh.base_style_counts().unwrap());
    }

    /// T8: `row/@s` and `col/@style` keep a session item alive, however
    /// `customFormat` reads.
    #[test]
    fn t8_row_and_column_styles_keep_session_items() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        let bold = crate::Format::new().set_bold();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&bold).unwrap();
        let s = s_of(&mut wb, "A1");
        assert_eq!(s, 1);
        wb.worksheet_by_index(0).unwrap().set_row_style_index(4, s).unwrap();
        wb.worksheet_by_index(0).unwrap().set_column_style_index(2, 2, s).unwrap();
        // The row keeps its `s` but loses `customFormat`: still a reference.
        {
            use ooxml_core::QName;
            let part = wb.sheets[0].part.clone().unwrap();
            let target: Option<[usize; 2]> = {
                let doc = wb.pkg.xml_part(&part).unwrap();
                let mut found = None;
                for (di, data) in doc.root().indexed_elements().filter(|(_, d)| d.is(sml::SheetData::QNAME)) {
                    for (ri, row) in data.indexed_elements().filter(|(_, r)| r.is(sml::Row::QNAME)) {
                        if row.attr(QName::new("", "r")) == Some("5") {
                            found = Some([di, ri]);
                        }
                    }
                }
                found
            };
            let [di, ri] = target.expect("row 5");
            wb.pkg.xml_part_mut(&part).unwrap().lens_mut_at::<sml::Row>(&[di, ri]).unwrap()
                .remove_attr(QName::new("", "customFormat")).unwrap();
        }
        // The cell no longer references the session `xf`; the row and column do.
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        let out = wb.to_bytes().unwrap();
        let styles = styles_of(&out);
        assert_eq!(table_count(&styles, "cellXfs").as_deref(), Some("2"));
        assert_eq!(font_bold_italic(&styles), ["b=false i=false", "b=true i=false"]);
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("s=\"1\""), "{sheet}");
        assert!(sheet.contains("style=\"1\""), "{sheet}");
    }

    /// T9: a Base without `cellStyleXfs` (and an empty one) keeps its default.
    #[test]
    fn t9_base_without_cell_style_xfs_keeps_its_default() {
        // Empty `styleSheet`: the session's `xf` 0 is the reserved default
        // and must survive alongside the referenced `xf` 1.
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let decl = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
        let ns = crate::SML_NS;
        let empty = format!(r#"{decl}<styleSheet xmlns="{ns}"/>"#);
        let base = with_part(&base, "xl/styles.xml", empty.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        assert_eq!((counts.fonts, counts.cell_xfs, counts.numfmts), (0, 0, 0));
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        assert_eq!(s_of(&mut wb, "A1"), 1);
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert_eq!(table_count(&styles, "cellXfs").as_deref(), Some("2"));
        assert_eq!(xf_font_ids(&styles), ["0", "1"]);
        assert_eq!(font_bold_italic(&styles), ["b=false i=false", "b=true i=false"]);
        assert_eq!(s_of(&mut wb, "A1"), 1);
        // Unset groups of a later write still inherit the plain default, not
        // the surviving bold `xf`.
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_num_format("0.00\"t9\"").unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        let ids = xf_font_ids(&styles);
        assert_eq!(ids[2].as_str(), "0");
        // A Base with `cellXfs` but no `cellStyleXfs`: the Base `xf` 0 stays
        // the default through compaction.
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let styles = styles_of(&base);
        let no_csx = styles
            .replace(r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#, "");
        let base = with_part(&base, "xl/styles.xml", no_csx.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        wb.compact_styles(&counts).unwrap();
        assert_eq!(s_of(&mut wb, "A1"), 1);
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_num_format("0.00\"t9b\"").unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert_eq!(xf_font_ids(&styles)[2].as_str(), "0");
    }

    /// T10: sheets nothing rewrote stay clean.
    #[test]
    fn t10_untouched_sheets_stay_clean() {
        let mut base_wb = Workbook::new().unwrap();
        base_wb.add_sheet("S2", 1).unwrap();
        let base = base_wb.to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        // Late-first on sheet 1 only, so compaction rewrites there.
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_format(&crate::Format::new().set_italic()).unwrap();
        wb.compact_styles(&counts).unwrap();
        let _ = wb.to_bytes().unwrap();
        let s2_part = wb.sheets[1].part.clone().unwrap();
        assert!(
            matches!(wb.pkg.state(&s2_part), Some(PartStateKind::Raw) | Some(PartStateKind::Parsed { dirty: false })),
            "sheet 2 must stay clean"
        );
        assert_eq!((s_of(&mut wb, "A2")), 1);
    }

    /// `Err` ⇒ byte-identical: a `reset_part` refusal changes nothing.
    #[test]
    fn err_reset_refusal_changes_nothing() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        // Replace the part wholesale so the Base-node return refuses.
        let part = styles_part(&wb).unwrap().unwrap();
        wb.pkg.set_part(&part, b"<replaced/>".to_vec()).unwrap();
        let before = wb.to_bytes().unwrap();
        assert!(wb.compact_styles(&counts).is_err());
        assert_eq!(wb.to_bytes().unwrap(), before);
    }

    /// An indented `styles.xml`: whitespace before every element plus one
    /// comment, so entry ordinals and child positions differ.
    fn indented(styles: &str) -> String {
        styles
            .replace("><", ">\n  <")
            .replace("<cellXfs>", "<cellXfs><!-- c4b-probe -->")
            .replace("<cellXfs count=\"1\">", "<cellXfs count=\"1\"><!-- c4b-probe -->")
    }

    /// The entry element bytes of one table, in ordinal order.
    fn entry_bytes(styles: &str, table: &str, entry: QName) -> Vec<String> {
        let doc = XmlDocument::parse(styles.as_bytes()).unwrap();
        let root = doc.root();
        let t = root.elements().find(|e| e.name().local() == table).unwrap_or_else(|| panic!("no {table}"));
        t.elements()
            .filter(|e| e.is(entry))
            .map(|e| {
                let sp = e.span().unwrap();
                styles[sp.start..sp.end()].to_owned()
            })
            .collect()
    }

    fn poi_52348() -> Vec<u8> {
        std::fs::read(format!("{}/../../reference/fixtures/xlsx/poi/52348.xlsx", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// `styles.xml` with one whole table removed.
    fn without_table(styles: &str, table: &str) -> String {
        let start = styles.find(&format!("<{table}")).unwrap();
        let end_tag = format!("</{table}>");
        let end = styles.find(&end_tag).unwrap() + end_tag.len();
        format!("{}{}", &styles[..start], &styles[end..])
    }

    fn empty_stylesheet() -> Vec<u8> {
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let decl = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
        let empty = format!(r#"{decl}<styleSheet xmlns="{}"/>"#, crate::SML_NS);
        with_part(&fresh, "xl/styles.xml", empty.as_bytes())
    }

    /// B1: reorder (the T2 procedure) on an indented Base keeps every Base
    /// entry's number and bytes; the `s`-less look (`xf` 0) is unchanged.
    #[test]
    fn b1_indented_reorder() {
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let base = with_part(&fresh, "xl/styles.xml", indented(&styles_of(&fresh)).as_bytes());
        let base_styles = styles_of(&base);
        let base_xfs = entry_bytes(&base_styles, "cellXfs", sml::CellFormat::QNAME);
        let base_fonts = entry_bytes(&base_styles, "fonts", sml::Font::QNAME);
        assert_eq!((base_xfs.len(), base_fonts.len()), (1, 1));
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        let bold = crate::Format::new().set_bold();
        let italic = crate::Format::new().set_italic();
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_format(&bold).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_format(&italic).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(2, 2).unwrap().set_number(3.0).unwrap();
        wb.compact_styles(&counts).unwrap();
        assert_eq!((s_of(&mut wb, "A2"), s_of(&mut wb, "Z9")), (1, 2));
        let out = wb.to_bytes().unwrap();
        let styles = styles_of(&out);
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        let fonts = entry_bytes(&styles, "fonts", sml::Font::QNAME);
        assert_eq!(xfs.len(), 3);
        assert_eq!(fonts.len(), 3);
        assert_eq!(&xfs[..1], &base_xfs[..]);
        assert_eq!(&fonts[..1], &base_fonts[..]);
        assert!(fonts[1].contains("<i/>") && fonts[2].contains("<b/>"), "{styles}");
        assert!(xfs[1].contains("fontId=\"1\"") && xfs[2].contains("fontId=\"2\""), "{styles}");
        // The `s`-less cell still has no `s`, and `xf` 0 still resolves it.
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        let c3 = sheet.find("<c r=\"C3\"").map(|i| &sheet[i..sheet[i..].find('>').unwrap() + i]).unwrap();
        assert!(!c3.contains("s="), "{c3}");
    }

    /// B1: `numFmt` renumbering on an indented Base rewrites the survivor's
    /// entry and its `xf`, leaving Base entries alone.
    #[test]
    fn b1_indented_numfmt_renumber() {
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let base = with_part(&fresh, "xl/styles.xml", indented(&styles_of(&fresh)).as_bytes());
        let base_styles = styles_of(&base);
        let base_xfs = entry_bytes(&base_styles, "cellXfs", sml::CellFormat::QNAME);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        assert_eq!(counts.first_session_numfmt, 164);
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"x\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_num_format("0.00\"y\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        assert_eq!(s_of(&mut wb, "B1"), 1);
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert_eq!(numfmt_ids(&styles), [("164".to_owned(), "0.00&quot;y&quot;".to_owned())]);
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert_eq!(xfs.len(), 2);
        assert_eq!(&xfs[..1], &base_xfs[..]);
        assert!(xfs[1].contains("numFmtId=\"164\""), "{styles}");
        assert_eq!(table_count(&styles, "numFmts").as_deref(), Some("1"));
    }

    /// B1: `xf` id rewrites (with a `dxf` in play) land on the survivor, on
    /// an indented Base: no dangling reference, Base `xf` 0 untouched.
    #[test]
    fn b1_indented_xf_rewrite_with_dxf() {
        // Probe 3: the `dxf` shares the cell code, so the survivor keeps 164.
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let base = with_part(&fresh, "xl/styles.xml", indented(&styles_of(&fresh)).as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.0\"x\"").unwrap();
        let mut dxf = crate::DxfFormat::new();
        dxf.num_format = Some(crate::NumFormat::Code("0.0\"x\"".into()));
        wb.add_differential_format(&dxf).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert_eq!(numfmt_ids(&styles), [("164".to_owned(), "0.0&quot;x&quot;".to_owned())]);
        assert_eq!(dxf_numfmts(&styles), [("164".to_owned(), "0.0&quot;x&quot;".to_owned())]);
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert!(xfs[0].contains("numFmtId=\"0\""), "{styles}");
        assert!(xfs[1].contains("numFmtId=\"164\""), "{styles}");
        // A different-code `dxf` forces a real rewrite (166 -> 165).
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let base = with_part(&fresh, "xl/styles.xml", indented(&styles_of(&fresh)).as_bytes());
        let base_xf0 = entry_bytes(&styles_of(&base), "cellXfs", sml::CellFormat::QNAME).remove(0);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        let mut dxf = crate::DxfFormat::new();
        dxf.num_format = Some(crate::NumFormat::Code("0.00\"d\"".into()));
        wb.add_differential_format(&dxf).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"c1\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_num_format("0.00\"c2\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert_eq!(numfmt_ids(&styles), [("165".to_owned(), "0.00&quot;c2&quot;".to_owned())]);
        assert_eq!(dxf_numfmts(&styles), [("164".to_owned(), "0.00&quot;d&quot;".to_owned())]);
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert_eq!(xfs[0], base_xf0);
        assert!(xfs[1].contains("numFmtId=\"165\""), "{styles}");
        assert_eq!(s_of(&mut wb, "B1"), 1);
    }

    /// B1: reorder on `poi/52348.xlsx` (indented, no `@count`s): all 35 Base
    /// `xf`s keep their numbers and bytes.
    #[test]
    fn b1_poi_reorder() {
        let base = poi_52348();
        let base_styles = styles_of(&base);
        let base_xfs = entry_bytes(&base_styles, "cellXfs", sml::CellFormat::QNAME);
        let base_fonts = entry_bytes(&base_styles, "fonts", sml::Font::QNAME);
        let base_fills = entry_bytes(&base_styles, "fills", sml::Fill::QNAME);
        let base_borders = entry_bytes(&base_styles, "borders", sml::Border::QNAME);
        let base_numfmts = entry_bytes(&base_styles, "numFmts", sml::NumberingFormat::QNAME);
        let mut wb = Workbook::from_bytes(base).unwrap();
        assert!(wb.edit_refusal().is_none());
        let counts = wb.base_style_counts().unwrap();
        assert_eq!((counts.cell_xfs, counts.fonts, counts.fills, counts.borders, counts.numfmts), (35, 3, 36, 18, 3));
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_format(&crate::Format::new().set_italic()).unwrap();
        wb.compact_styles(&counts).unwrap();
        let mut c = |r: u32, col: u32| {
            wb.worksheet_by_index(0).unwrap().cell(r, col).unwrap().unwrap().style_index().unwrap()
        };
        assert_eq!((c(1, 0), c(8, 25)), (35, 36));
        let styles = styles_of(&wb.to_bytes().unwrap());
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert_eq!(xfs.len(), 37);
        assert_eq!(&xfs[..35], &base_xfs[..]);
        assert_eq!(&entry_bytes(&styles, "fonts", sml::Font::QNAME)[..3], &base_fonts[..]);
        assert_eq!(&entry_bytes(&styles, "fills", sml::Fill::QNAME)[..36], &base_fills[..]);
        assert_eq!(&entry_bytes(&styles, "borders", sml::Border::QNAME)[..18], &base_borders[..]);
        assert_eq!(&entry_bytes(&styles, "numFmts", sml::NumberingFormat::QNAME)[..3], &base_numfmts[..]);
        // No `@count` in the Base, none added.
        for t in ["numFmts", "fonts", "fills", "borders", "cellXfs"] {
            assert_eq!(table_count(&styles, t), None, "{t}");
        }
    }

    /// B1: `numFmt` renumbering on `poi/52348.xlsx`.
    #[test]
    fn b1_poi_numfmt_renumber() {
        let base = poi_52348();
        let base_styles = styles_of(&base);
        let base_xfs = entry_bytes(&base_styles, "cellXfs", sml::CellFormat::QNAME);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        let first = counts.first_session_numfmt;
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"x\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_num_format("0.00\"y\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        let ids = numfmt_ids(&styles);
        assert_eq!(ids.len(), 4);
        assert_eq!(ids[3], (first.to_string(), "0.00&quot;y&quot;".to_owned()));
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert_eq!(xfs.len(), 36);
        assert_eq!(&xfs[..35], &base_xfs[..]);
        assert!(xfs[35].contains(&format!("numFmtId=\"{first}\"")), "{styles}");
    }

    /// B1: `xf` id rewrites with a `dxf` on `poi/52348.xlsx`: same-code
    /// sharing keeps 164-free numbering, different-code forces a rewrite.
    #[test]
    fn b1_poi_xf_rewrite_with_dxf() {
        let base = poi_52348();
        let base_xf0 = entry_bytes(&styles_of(&base), "cellXfs", sml::CellFormat::QNAME).remove(0);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        let first = counts.first_session_numfmt;
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.0\"x\"").unwrap();
        let mut dxf = crate::DxfFormat::new();
        dxf.num_format = Some(crate::NumFormat::Code("0.0\"x\"".into()));
        wb.add_differential_format(&dxf).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        let ids = numfmt_ids(&styles);
        assert_eq!(ids.len(), 4);
        assert_eq!(ids[3], (first.to_string(), "0.0&quot;x&quot;".to_owned()));
        assert_eq!(dxf_numfmts(&styles), [(first.to_string(), "0.0&quot;x&quot;".to_owned())]);
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert_eq!(xfs[0], base_xf0);
        assert!(xfs[35].contains(&format!("numFmtId=\"{first}\"")), "{styles}");
        // A different-code `dxf` forces a real rewrite on the survivor.
        let base = poi_52348();
        let base_xf0 = entry_bytes(&styles_of(&base), "cellXfs", sml::CellFormat::QNAME).remove(0);
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        let first = counts.first_session_numfmt;
        let mut dxf = crate::DxfFormat::new();
        dxf.num_format = Some(crate::NumFormat::Code("0.00\"d\"".into()));
        wb.add_differential_format(&dxf).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"c1\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_num_format("0.00\"c2\"").unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        let ids = numfmt_ids(&styles);
        assert_eq!(ids.len(), 4);
        assert_eq!(ids[3], ((first + 1).to_string(), "0.00&quot;c2&quot;".to_owned()));
        assert_eq!(dxf_numfmts(&styles), [(first.to_string(), "0.00&quot;d&quot;".to_owned())]);
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert_eq!(xfs[0], base_xf0);
        assert!(xfs[35].contains(&format!("numFmtId=\"{}\"", first + 1)), "{styles}");
    }

    /// m1: with no noise, a cell `numFmt` and a same-code `dxf` share one id.
    #[test]
    fn m1_same_code_dxf_id_shared() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"x\"").unwrap();
        let mut dxf = crate::DxfFormat::new();
        dxf.num_format = Some(crate::NumFormat::Code("0.00\"x\"".into()));
        wb.add_differential_format(&dxf).unwrap();
        wb.compact_styles(&counts).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        assert_eq!(numfmt_ids(&styles), [("164".to_owned(), "0.00&quot;x&quot;".to_owned())]);
        assert_eq!(dxf_numfmts(&styles), [("164".to_owned(), "0.00&quot;x&quot;".to_owned())]);
        assert_eq!(s_of(&mut wb, "A1"), 1);
    }

    /// m1: the review's F/L histories agree on the cell side (`numFmts` and
    /// `cellXfs` bytes); only the `dxf` id differs.
    #[test]
    fn m1_f_l_cell_side_bytes_equal() {
        fn table_body(styles: &str, table: &str) -> String {
            let start = styles.find(&format!("<{table}")).unwrap();
            let end = styles.find(&format!("</{table}>")).unwrap() + table.len() + 3;
            styles[start..end].to_owned()
        }
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        // F: A1 with X, and a dxf with X (shares 164 at write time).
        let mut f = Workbook::from_bytes(base.clone()).unwrap();
        let counts = f.base_style_counts().unwrap();
        f.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"x\"").unwrap();
        let mut dxf = crate::DxfFormat::new();
        dxf.num_format = Some(crate::NumFormat::Code("0.00\"x\"".into()));
        f.add_differential_format(&dxf).unwrap();
        f.compact_styles(&counts).unwrap();
        let out_f = styles_of(&f.to_bytes().unwrap());
        // L: noise Y (164) written back, A1 with X (165), dxf with X (165).
        let mut l = Workbook::from_bytes(base).unwrap();
        let counts = l.base_style_counts().unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(4, 4).unwrap().set_num_format("0.99\"y\"").unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(4, 4).unwrap().set_style_index(0).unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"x\"").unwrap();
        let mut dxf = crate::DxfFormat::new();
        dxf.num_format = Some(crate::NumFormat::Code("0.00\"x\"".into()));
        l.add_differential_format(&dxf).unwrap();
        l.compact_styles(&counts).unwrap();
        let out_l = styles_of(&l.to_bytes().unwrap());
        assert_eq!(table_body(&out_f, "numFmts"), table_body(&out_l, "numFmts"));
        assert_eq!(table_body(&out_f, "cellXfs"), table_body(&out_l, "cellXfs"));
        assert_eq!(dxf_numfmts(&out_f), [("164".to_owned(), "0.00&quot;x&quot;".to_owned())]);
        assert_eq!(dxf_numfmts(&out_l), [("165".to_owned(), "0.00&quot;x&quot;".to_owned())]);
    }

    /// A compact that fails part-way (here: a session `xf` deleted behind
    /// its back) leaves the tree byte-identical: every fallible lookup runs
    /// before the first mutation.
    #[test]
    fn err_failed_compact_leaves_tree_unchanged() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        // Late-first, so the fonts table would reorder before cellXfs fails.
        wb.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(1, 0).unwrap().set_format(&crate::Format::new().set_italic()).unwrap();
        // Delete the second session `xf` entry behind the registry's back.
        let part = styles_part(&wb).unwrap().unwrap();
        let (table_pos, at) = {
            let doc = wb.pkg.xml_part(&part).unwrap();
            let (table_pos, items) = table_entries(doc, Which::CellXfs).unwrap();
            (table_pos, items[1])
        };
        wb.pkg.xml_part_mut(&part).unwrap().remove_element_at(&[table_pos, at], |_, _| false).unwrap();
        let before = wb.to_bytes().unwrap();
        assert!(wb.compact_styles(&counts).is_err());
        assert_eq!(wb.to_bytes().unwrap(), before);
    }

    /// M1: on an empty `styleSheet`, an explicitly referenced reserved `xf`
    /// 0 still pins to the head: the `s`-less look stays the default, fills
    /// 0/1 stay none/gray125, and the red fill survives on A1.
    #[test]
    fn m1_reserved_pin_with_explicit_zero() {
        let mut wb = Workbook::from_bytes(empty_stylesheet()).unwrap();
        let counts = wb.base_style_counts().unwrap();
        assert_eq!((counts.fonts, counts.fills, counts.borders, counts.cell_xfs), (0, 0, 0, 0));
        let red = crate::Format::new().set_bold().set_background_color(crate::Color::rgb(0xFF0000));
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&red).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_style_index(0).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 2).unwrap().set_number(1.0).unwrap();
        wb.compact_styles(&counts).unwrap();
        assert_eq!((s_of(&mut wb, "A1"), s_of(&mut wb, "B1")), (1, 0));
        let out = wb.to_bytes().unwrap();
        let styles = styles_of(&out);
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        let fonts = entry_bytes(&styles, "fonts", sml::Font::QNAME);
        let fills = entry_bytes(&styles, "fills", sml::Fill::QNAME);
        assert_eq!((xfs.len(), fonts.len(), fills.len()), (2, 2, 3));
        // `xf` 0 is the default: no bold, no red.
        assert!(xfs[0].contains("fontId=\"0\"") && xfs[0].contains("fillId=\"0\""), "{styles}");
        assert!(!xfs[0].contains("applyFont") && !xfs[0].contains("applyFill"), "{styles}");
        assert!(!fonts[0].contains("<b/>"), "{styles}");
        // Fills 0/1 are none/gray125; the red fill survives for A1.
        assert!(fills[0].contains("patternType=\"none\""), "{styles}");
        assert!(fills[1].contains("patternType=\"gray125\""), "{styles}");
        assert!(fills[2].contains("FFFF0000"), "{styles}");
        assert!(xfs[1].contains("fillId=\"2\"") && xfs[1].contains("fontId=\"1\""), "{styles}");
        // C1 still has no `s`, so it resolves through the default `xf` 0.
        let sheet = sheet_of(&out, "xl/worksheets/sheet1.xml");
        let c1 = sheet.find("<c r=\"C1\"").map(|i| &sheet[i..sheet[i..].find('>').unwrap() + i]).unwrap();
        assert!(!c1.contains("s="), "{c1}");
    }

    /// M1: with no Base `fonts` table, font 0 pins to the head even when a
    /// surviving `xf` referenced it after another font.
    #[test]
    fn m1_reserved_pin_without_fonts_table() {
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let no_fonts = without_table(&styles_of(&fresh), "fonts");
        assert!(!no_fonts.contains("<fonts"));
        let base = with_part(&fresh, "xl/styles.xml", no_fonts.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        assert_eq!(counts.fonts, 0);
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        // Fill-only: the font inherits the default id 0, after font 1.
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap()
            .set_format(&crate::Format::new().set_background_color(crate::Color::rgb(0xFF0000))).unwrap();
        wb.compact_styles(&counts).unwrap();
        assert_eq!((s_of(&mut wb, "A1"), s_of(&mut wb, "B1")), (1, 2));
        let styles = styles_of(&wb.to_bytes().unwrap());
        let fonts = entry_bytes(&styles, "fonts", sml::Font::QNAME);
        assert_eq!(fonts.len(), 2);
        assert!(!fonts[0].contains("<b/>") && fonts[1].contains("<b/>"), "{styles}");
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert!(xfs[1].contains("fontId=\"1\"") && xfs[2].contains("fontId=\"0\""), "{styles}");
    }

    /// M1: with no Base `borders` table, border 0 pins to the head even when
    /// a surviving `xf` referenced it after another border.
    #[test]
    fn m1_reserved_pin_without_borders_table() {
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let no_borders = without_table(&styles_of(&fresh), "borders");
        assert!(!no_borders.contains("<borders"));
        let base = with_part(&fresh, "xl/styles.xml", no_borders.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        assert_eq!(counts.borders, 0);
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_border("thin")).unwrap();
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap()
            .set_format(&crate::Format::new().set_background_color(crate::Color::rgb(0xFF0000))).unwrap();
        wb.compact_styles(&counts).unwrap();
        assert_eq!((s_of(&mut wb, "A1"), s_of(&mut wb, "B1")), (1, 2));
        let styles = styles_of(&wb.to_bytes().unwrap());
        let borders = entry_bytes(&styles, "borders", sml::Border::QNAME);
        assert_eq!(borders.len(), 2);
        assert!(!borders[0].contains("style=\"thin\"") && borders[1].contains("style=\"thin\""), "{styles}");
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert!(xfs[1].contains("borderId=\"1\"") && xfs[2].contains("borderId=\"0\""), "{styles}");
    }

    /// M2: on an indented Base, a reorder history and a canonical history
    /// agree byte-for-byte (`styles.xml` and the sheet).
    #[test]
    fn m2_indented_fl_bytes_equal() {
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let base = with_part(&fresh, "xl/styles.xml", indented(&styles_of(&fresh)).as_bytes());
        let mut f = Workbook::from_bytes(base.clone()).unwrap();
        let counts = f.base_style_counts().unwrap();
        f.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        f.compact_styles(&counts).unwrap();
        let out_f = f.to_bytes().unwrap();
        let mut l = Workbook::from_bytes(base).unwrap();
        let counts = l.base_style_counts().unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_italic()).unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        l.compact_styles(&counts).unwrap();
        let out_l = l.to_bytes().unwrap();
        assert_eq!(styles_of(&out_f), styles_of(&out_l));
        assert_eq!(sheet_of(&out_f, "xl/worksheets/sheet1.xml"), sheet_of(&out_l, "xl/worksheets/sheet1.xml"));
    }

    /// M2: the same, with `numFmt` noise exercising renumbering.
    #[test]
    fn m2_indented_fl_bytes_equal_numfmt() {
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let base = with_part(&fresh, "xl/styles.xml", indented(&styles_of(&fresh)).as_bytes());
        let mut f = Workbook::from_bytes(base.clone()).unwrap();
        let counts = f.base_style_counts().unwrap();
        f.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"x\"").unwrap();
        f.compact_styles(&counts).unwrap();
        let out_f = f.to_bytes().unwrap();
        let mut l = Workbook::from_bytes(base).unwrap();
        let counts = l.base_style_counts().unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.99\"y\"").unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00\"x\"").unwrap();
        l.compact_styles(&counts).unwrap();
        let out_l = l.to_bytes().unwrap();
        assert_eq!(styles_of(&out_f), styles_of(&out_l));
        assert_eq!(sheet_of(&out_f, "xl/worksheets/sheet1.xml"), sheet_of(&out_l, "xl/worksheets/sheet1.xml"));
        assert_eq!(numfmt_ids(&styles_of(&out_f)), [("164".to_owned(), "0.00&quot;x&quot;".to_owned())]);
    }

    /// M2: F/L byte equality on `poi/52348.xlsx`.
    #[test]
    fn m2_poi_fl_bytes_equal() {
        let base = poi_52348();
        let mut f = Workbook::from_bytes(base.clone()).unwrap();
        let counts = f.base_style_counts().unwrap();
        f.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        f.compact_styles(&counts).unwrap();
        let out_f = f.to_bytes().unwrap();
        let mut l = Workbook::from_bytes(base).unwrap();
        let counts = l.base_style_counts().unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_italic()).unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_style_index(0).unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_format(&crate::Format::new().set_bold()).unwrap();
        l.compact_styles(&counts).unwrap();
        let out_l = l.to_bytes().unwrap();
        assert_eq!(styles_of(&out_f), styles_of(&out_l));
        assert_eq!(sheet_of(&out_f, "xl/worksheets/sheet1.xml"), sheet_of(&out_l, "xl/worksheets/sheet1.xml"));
    }

    /// M2: F/L byte equality with `numFmt` noise on `poi/52348.xlsx`.
    #[test]
    fn m2_poi_fl_bytes_equal_numfmt() {
        // Z9 is free (implicit `xf` 0), so both histories derive the final
        // `xf` from the same base; A1's Base style would make L's
        // post-`set_style_index(0)` derivation differ from F's.
        let base = poi_52348();
        let mut f = Workbook::from_bytes(base.clone()).unwrap();
        let counts = f.base_style_counts().unwrap();
        f.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_num_format("0.00\"x\"").unwrap();
        f.compact_styles(&counts).unwrap();
        let out_f = f.to_bytes().unwrap();
        let mut l = Workbook::from_bytes(base).unwrap();
        let counts = l.base_style_counts().unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_num_format("0.99\"y\"").unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_style_index(0).unwrap();
        l.worksheet_by_index(0).unwrap().cell_mut(8, 25).unwrap().set_num_format("0.00\"x\"").unwrap();
        l.compact_styles(&counts).unwrap();
        let out_l = l.to_bytes().unwrap();
        assert_eq!(styles_of(&out_f), styles_of(&out_l));
        assert_eq!(sheet_of(&out_f, "xl/worksheets/sheet1.xml"), sheet_of(&out_l, "xl/worksheets/sheet1.xml"));
    }

    /// #1001: `vertical`/`horizontal` are written (after `diagonal`, only when
    /// set) and a colour-only side (empty `style`) has the colour and no
    /// `style` attribute and no default colour; both read back unchanged.
    #[test]
    fn border_vertical_horizontal_and_colour_only_side() {
        let mut wb = Workbook::new().unwrap();
        let side = |style: &str, color| Some(crate::Side { style: style.into(), color });
        let b = crate::Border {
            left: side("", Some(crate::Color::rgb(0xFF0000))),
            diagonal: side("thin", Some(crate::Color::rgb(0x0000FF))),
            vertical: side("dashed", Some(crate::Color::rgb(0x112233))),
            horizontal: side("", Some(crate::Color::rgb(0x00FF00))),
            ..crate::Border::default()
        };
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_border(&b).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        let borders = entry_bytes(&styles, "borders", sml::Border::QNAME);
        let mine = borders.iter().find(|x| x.contains("vertical")).unwrap();
        let at = |t: &str| mine.find(t).unwrap_or_else(|| panic!("{t} in {mine}"));
        assert!(at("<diagonal") < at("<vertical") && at("<vertical") < at("<horizontal"), "{mine}");
        assert!(mine.contains("<left><color rgb=\"FFFF0000\"/></left>"), "{mine}");
        assert!(mine.contains("<horizontal><color"), "{mine}");
        assert!(!mine.contains("style=\"\"") && !mine.contains("auto"), "{mine}");
        // no vertical/horizontal element unless set
        assert!(!borders[0].contains("vertical") && !borders[0].contains("horizontal"), "{styles}");
        let mut again = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
        let Some(crate::FormatRead::Expressible(g)) = again.worksheet_by_index(0).unwrap().format(0, 0).unwrap() else { panic!("{styles}") };
        assert_eq!(g.border, Some(b));
    }

    /// #992: a `none` pattern with colours is written as openpyxl writes a
    /// `PatternFill` without `patternType`: colour elements only, no attribute
    /// and no default `bgColor`; an explicit `none` without colours is unchanged.
    #[test]
    fn colour_only_fill_has_no_pattern_type() {
        let mut wb = Workbook::new().unwrap();
        let f = |fg, bg| crate::Fill::Pattern { pattern: "none".into(), fg, bg };
        let mut ws = wb.worksheet_by_index(0).unwrap();
        ws.cell_mut(0, 0).unwrap().set_fill(&f(Some(crate::Color::rgb(0xFF0000)), Some(crate::Color::rgb(0x0000FF)))).unwrap();
        ws.cell_mut(0, 1).unwrap().set_fill(&f(Some(crate::Color::rgb(0x00FF00)), None)).unwrap();
        ws.cell_mut(0, 2).unwrap().set_fill(&crate::Fill::NoFill).unwrap();
        let styles = styles_of(&wb.to_bytes().unwrap());
        let fills = entry_bytes(&styles, "fills", sml::Fill::QNAME);
        let both = fills.iter().find(|x| x.contains("FFFF0000")).unwrap();
        assert!(!both.contains("patternType") && both.contains("FF0000FF"), "{styles}");
        let fg_only = fills.iter().find(|x| x.contains("FF00FF00")).unwrap();
        assert!(!fg_only.contains("patternType") && !fg_only.contains("bgColor"), "{styles}");
        assert!(fills.iter().filter(|x| x.contains("patternType=\"none\"")).count() == 1, "{styles}");
    }

    /// m1: with a single Base fill (`none`), the reserved gray125 pins at
    /// fill 1 even when a surviving `xf` referenced it after a session fill.
    #[test]
    fn m1_reserved_fill1_pin_after_session_fill() {
        let fresh = Workbook::new().unwrap().to_bytes().unwrap();
        let styles = styles_of(&fresh);
        let start = styles.find("<fills").unwrap();
        let end = styles.find("</fills>").unwrap() + "</fills>".len();
        let one_fill = format!(
            "{}<fills count=\"1\"><fill><patternFill patternType=\"none\"/></fill></fills>{}",
            &styles[..start],
            &styles[end..]
        );
        let base = with_part(&fresh, "xl/styles.xml", one_fill.as_bytes());
        let mut wb = Workbook::from_bytes(base).unwrap();
        let counts = wb.base_style_counts().unwrap();
        assert_eq!(counts.fills, 1);
        let red = crate::Fill::Pattern { pattern: "solid".into(), fg: Some(crate::Color::rgb(0xFF0000)), bg: None };
        let gray = crate::Fill::Pattern { pattern: "gray125".into(), fg: None, bg: None };
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_fill(&red).unwrap();
        // Reuses the reserved gray125 `main` appended at fill 1.
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 1).unwrap().set_fill(&gray).unwrap();
        wb.compact_styles(&counts).unwrap();
        assert_eq!((s_of(&mut wb, "A1"), s_of(&mut wb, "B1")), (1, 2));
        let styles = styles_of(&wb.to_bytes().unwrap());
        let fills = entry_bytes(&styles, "fills", sml::Fill::QNAME);
        assert_eq!(fills.len(), 3);
        assert!(fills[0].contains("patternType=\"none\""), "{styles}");
        assert!(fills[1].contains("patternType=\"gray125\""), "{styles}");
        assert!(fills[2].contains("FFFF0000"), "{styles}");
        let xfs = entry_bytes(&styles, "cellXfs", sml::CellFormat::QNAME);
        assert!(xfs[1].contains("fillId=\"2\"") && xfs[2].contains("fillId=\"1\""), "{styles}");
    }
    /// J1e-1 (ADR-0024 "canonical attribute order"): the same `xf` reached
    /// by a fill then a number format, and by the reverse, is byte-identical
    /// after compaction, with the attributes in `CT_Xf` order.
    #[test]
    fn j1e1_session_xf_attribute_order_does_not_depend_on_history() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let red = crate::Fill::Pattern { pattern: "solid".into(), fg: Some(crate::Color::rgb(0xFF0000)), bg: None };
        let run = |fill_first: bool| {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            let counts = wb.base_style_counts().unwrap();
            macro_rules! ws {
                () => {
                    wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap()
                };
            }
            if fill_first {
                ws!().set_fill(&red).unwrap();
                ws!().set_num_format("0.00").unwrap();
            } else {
                ws!().set_num_format("0.00").unwrap();
                ws!().set_fill(&red).unwrap();
            }
            wb.compact_styles(&counts).unwrap();
            let out = wb.to_bytes().unwrap();
            (styles_of(&out), sheet_of(&out, "xl/worksheets/sheet1.xml"))
        };
        let (a, sa) = run(true);
        let (b, sb) = run(false);
        assert_eq!(a, b);
        assert_eq!(sa, sb);
        let xfs = entry_bytes(&a, "cellXfs", sml::CellFormat::QNAME);
        let at_num = xfs[1].find("applyNumberFormat").expect("applyNumberFormat");
        let at_fill = xfs[1].find("applyFill").expect("applyFill");
        assert!(xfs[1].find("numFmtId").unwrap() < xfs[1].find("fillId").unwrap(), "{}", xfs[1]);
        assert!(at_num < at_fill, "{}", xfs[1]);
    }

    /// Base entries keep their attribute order (and bytes) even when it is
    /// not the schema's.
    #[test]
    fn base_xf_attribute_order_is_untouched() {
        let bytes = Workbook::new().unwrap().to_bytes().unwrap();
        let mut pkg = ooxml_core::Package::from_bytes(bytes).unwrap();
        let mut styles = styles_of(&pkg.to_bytes().unwrap());
        let from = styles.find("<cellXfs").unwrap();
        let xf = styles[from..].find("<xf ").unwrap() + from;
        let end = styles[xf..].find('>').unwrap() + xf;
        let odd = "<xf applyFill=\"0\" xfId=\"0\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\"";
        let close = if styles[..end].ends_with('/') { "/" } else { "" };
        styles.replace_range(xf..end, &format!("{odd}{close}"));
        pkg.set_part("xl/styles.xml", styles.clone().into_bytes()).unwrap();
        let mut wb = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
        let counts = wb.base_style_counts().unwrap();
        let red = crate::Fill::Pattern { pattern: "solid".into(), fg: Some(crate::Color::rgb(0xFF0000)), bg: None };
        wb.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_fill(&red).unwrap();
        wb.compact_styles(&counts).unwrap();
        let out = styles_of(&wb.to_bytes().unwrap());
        assert!(out.contains(odd), "{out}");
    }
    /// M1 (round 1): the same format reached through different op orders on
    /// two cells ends as one `xf`, with the same `s`, as when both cells
    /// were written in the same order.
    #[test]
    fn m1_survivors_identical_after_canonical_order_merge() {
        let base = Workbook::new().unwrap().to_bytes().unwrap();
        let red = crate::Fill::Pattern { pattern: "solid".into(), fg: Some(crate::Color::rgb(0xFF0000)), bg: None };
        let run = |second_reversed: bool| {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            let counts = wb.base_style_counts().unwrap();
            macro_rules! cell {
                ($r:expr) => {
                    wb.worksheet_by_index(0).unwrap().cell_mut($r, 0).unwrap()
                };
            }
            cell!(0).set_fill(&red).unwrap();
            cell!(0).set_num_format("0.00").unwrap();
            if second_reversed {
                cell!(1).set_num_format("0.00").unwrap();
                cell!(1).set_fill(&red).unwrap();
            } else {
                cell!(1).set_fill(&red).unwrap();
                cell!(1).set_num_format("0.00").unwrap();
            }
            wb.compact_styles(&counts).unwrap();
            let s = (s_of(&mut wb, "A1"), s_of(&mut wb, "A2"));
            let out = wb.to_bytes().unwrap();
            (s, styles_of(&out), sheet_of(&out, "xl/worksheets/sheet1.xml"))
        };
        let a = run(true);
        let b = run(false);
        assert_eq!(a, b);
        assert_eq!(a.0, (1, 1));
        assert_eq!(table_count(&a.1, "cellXfs").as_deref(), Some("2"));
    }
    /// M1 (round 2): a session `xf` equal to a Base `xf` maps to the Base's
    /// number, whichever order the ops ran in.
    #[test]
    fn m1_round2_session_xf_equal_to_a_base_xf_merges_into_it() {
        let red = crate::Fill::Pattern { pattern: "solid".into(), fg: Some(crate::Color::rgb(0xFF0000)), bg: None };
        // a Base that already holds the format (a reopened earlier output)
        let mut first = Workbook::new().unwrap();
        let c0 = first.base_style_counts().unwrap();
        first.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_num_format("0.00").unwrap();
        first.worksheet_by_index(0).unwrap().cell_mut(0, 0).unwrap().set_fill(&red).unwrap();
        first.compact_styles(&c0).unwrap();
        let base = first.to_bytes().unwrap();
        let run = |fill_first: bool| {
            let mut wb = Workbook::from_bytes(base.clone()).unwrap();
            let counts = wb.base_style_counts().unwrap();
            macro_rules! b5 {
                () => {
                    wb.worksheet_by_index(0).unwrap().cell_mut(4, 1).unwrap()
                };
            }
            if fill_first {
                b5!().set_fill(&red).unwrap();
                b5!().set_num_format("0.00").unwrap();
            } else {
                b5!().set_num_format("0.00").unwrap();
                b5!().set_fill(&red).unwrap();
            }
            wb.compact_styles(&counts).unwrap();
            let s = s_of(&mut wb, "B5");
            let out = wb.to_bytes().unwrap();
            (s, styles_of(&out), sheet_of(&out, "xl/worksheets/sheet1.xml"))
        };
        let (a, b) = (run(true), run(false));
        assert_eq!(a, b);
        assert_eq!(a.0, 1, "the Base's number");
        assert_eq!(table_count(&a.1, "cellXfs").as_deref(), Some("2"));
    }
}

#[cfg(test)]
mod style_delta_tests {
    use super::*;

    #[test]
    fn may_name_style_finds_every_spelling_of_s_and_style() {
        for tag in [r#"<c r="A1" s="3">"#, r#"<c s = '3'/>"#, "<col min=\"1\" style=\"2\">", r#"<x:c r="A1"s="3">"#, "<c\ns\n=\n\"3\">"] {
            assert!(may_name_style(tag), "{tag}");
        }
        for tag in [r#"<c r="A1">"#, r#"<row r="1" spans="1:11">"#, r#"<c r="A1" x:s="3">"#, r#"<c r="A1" t="s">"#] {
            assert!(!may_name_style(tag), "{tag}");
        }
    }

    #[test]
    fn removed_text_counts_c_row_col_at_any_prefix_and_refuses_what_it_cannot_read() {
        let removed = |text: &str| {
            let mut d = StyleDelta::default();
            d.add_removed_text(text);
            (d.removed, d.opaque)
        };
        assert_eq!(removed(r#"<row r="2" s="4"><x:c r="A2" s=" 7 "/><v>1</v></row><col style="5"/>"#), (Some(7), false));
        assert_eq!(removed(r#"<c r="A2" t="s"><v>9</v></c><f s="99"/>"#), (None, false));
        assert_eq!(removed(r#"<c r="A2" s="&#56;"/>"#), (Some(8), false));
        assert!(removed(r#"<c r="A2" s="&bogus;"/>"#).1);
        assert!(removed(r#"<c r="A2" s="1></c>"#).1);
    }

    /// A sheet whose `sheetData` holds `rows`; path `[0, i]` is row `i`.
    fn sheet(rows: &str) -> XmlDocument {
        XmlDocument::parse(format!(r#"<worksheet xmlns="{}"><sheetData>{rows}</sheetData></worksheet>"#, crate::SML_NS).as_bytes()).unwrap()
    }

    /// Re-renders row `i`'s start tag (a changed `spans`).
    fn touch(doc: &mut XmlDocument, i: usize) {
        doc.lens_mut_at::<sml::Row>(&[0, i]).unwrap().set_attr(QName::new("", "spans"), "1:1").unwrap();
    }

    const ROWS: &str = r#"<row r="1" s="1"><c r="A1" s="3"/></row><row r="2" s="2"/>"#;

    // m2 (c), removed text the lexical reader cannot read, has no parsed tree: the core parser
    // refuses the same attribute text (`removed_text_counts_...` covers `add_removed_text`).

    /// The cases below fall back only for the reason each names: the same edit without it
    /// takes the delta.
    #[test]
    fn a_re_rendered_tag_without_a_reason_to_fall_back_takes_the_delta() {
        let mut doc = sheet(ROWS);
        touch(&mut doc, 1);
        assert_eq!(edited_max_s(&doc, Some(3)), Some(Some(3)));
    }

    /// PR #609 round 1, m2 (a): a namespace declaration on a re-rendered tag, in the tree or only
    /// in its source tag (the tree's row is another tree's, at the same offsets, without it).
    #[test]
    fn a_namespace_declaration_on_a_re_rendered_tag_falls_back() {
        let mut doc = sheet(ROWS);
        doc.lens_mut_at::<sml::Row>(&[0, 1]).unwrap().ensure_namespace_prefix(ooxml_core::NsDecl::new("x", "urn:x")).unwrap();
        assert_eq!(edited_max_s(&doc, Some(3)), None);
        // PR #610 round 1, m1: the `added >= m` acceptance (and m = None) must not bypass it.
        assert_eq!(edited_max_s(&doc, Some(2)), None);
        assert_eq!(edited_max_s(&doc, None), None);

        let decl = r#"<row r="1" s="1" xmlns:x="urn:x"><c r="A1" s="3"/></row><row r="2" s="2"/>"#;
        let none = r#"<row r="1" s="1" abcdefg="urn:x"><c r="A1" s="3"/></row><row r="2" s="2"/>"#;
        let mut other = sheet(none);
        touch(&mut other, 0);
        let row = other.root().children()[0].as_element().unwrap().children()[0].as_element().unwrap().clone();
        let mut doc = sheet(decl);
        assert!(doc.replace_element_at(&[0, 0], row, |_, _| false));
        assert!(!doc.root().children()[0].as_element().unwrap().children()[0].as_element().unwrap().attrs().iter().any(|a| a.name().is_namespace_declaration()));
        assert_eq!(edited_max_s(&doc, Some(3)), None);
    }

    /// PR #609 round 1, m2 (b): a child the serializer writes as its source span out of source
    /// order (moved, reordered) or twice (duplicated).
    #[test]
    fn a_moved_or_duplicated_child_falls_back() {
        let mut doc = sheet(ROWS);
        let row = doc.remove_element_at(&[0, 1], |_, _| false).unwrap();
        assert!(doc.insert_element_at(&[0], 0, row));
        assert_eq!(edited_max_s(&doc, Some(3)), None);

        let mut doc = sheet(ROWS);
        let row = doc.root().children()[0].as_element().unwrap().children()[1].as_element().unwrap().clone();
        assert!(doc.insert_element_at(&[0], 2, row));
        assert_eq!(edited_max_s(&doc, Some(3)), None);
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl BaseStyleCounts {
    #[doc(hidden)]
    pub fn ts_cell_style_xfs(&self) -> u32 {
        self.cell_style_xfs
    }
    #[doc(hidden)]
    pub fn ts_cell_style_xfs_mut(&mut self) -> &mut u32 {
        &mut self.cell_style_xfs
    }

    #[doc(hidden)]
    pub fn ts_cell_styles(&self) -> u32 {
        self.cell_styles
    }
    #[doc(hidden)]
    pub fn ts_cell_styles_mut(&mut self) -> &mut u32 {
        &mut self.cell_styles
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl BaseStyleCounts {
    #[doc(hidden)]
    pub fn ts_cell_xfs(&self) -> u32 {
        self.cell_xfs
    }
    #[doc(hidden)]
    pub fn ts_cell_xfs_mut(&mut self) -> &mut u32 {
        &mut self.cell_xfs
    }
}

// ADR-0040 D3.3: constructor for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl XfContent {
    #[doc(hidden)]
    pub fn ts_new(attrs: Vec<(String, String)>, num_fmt: NumFmtRef, font: Part<crate::DeclaredFont>, fill: Part<Fill>, border: Part<Border>, alignment: Option<Vec<(String, String)>>, protection: Option<Vec<(String, String)>>) -> Self {
        Self { attrs, num_fmt, font, fill, border, alignment, protection }
    }
}

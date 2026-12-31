//! Canonical cell form at save (ADR-0024 C7, §7.1).
//!
//! The text of a changed `c` depends on the history that led to it (F11): a
//! `set_style_index(0)` on a cell without `s` writes `s="0"` where a plain
//! `set_number` writes none, and a node that lost its children renders as
//! `<c …></c>`. [`Workbook::canonicalize_cells`] puts each changed cell in
//! one form whatever its history; the Journal's Commit calls it before
//! serialization.
//!
//! Visibility: `pub(crate)`, as the Journal (J0) is in this crate. ooxml-core
//! is not touched, so Layer 2's default rendering (docx, pptx) is unchanged.
//!
//! Which cells count as "changed", and what the Base node had: the caller
//! passes the changed set (ADR-0024 §4.4); dirty is not changed. A cell whose
//! node is not `subtree_dirty` is the Base's node (or restored to it) and is
//! left alone, which is only a filter: a Base cell that a structural op merely
//! shifted is dirty but not changed, and the caller must not pass it (its
//! `s="00"` would be rewritten to `s="0"`). For a changed cell, the Base node
//! is the node the cell was parsed from: it has a source span, and the Base's
//! `s` is read from the original open tag in the part's retained source text
//! (`XmlDocument::source`), which edits never alter. A node without a span
//! was created in the session: there is no Base node. This derives the
//! answer from the document itself; the Journal need not carry a flag.
//!
//! Precondition: `XmlDocument::source()` is the session's Base (epoch 0, or
//! the output of the previous save once C6 / the (A') reopen replaced it).
//! The part must never be re-parsed at a structural op or an epoch boundary
//! (§4.4: a structural op only closes the snapshot; nodes stay dirty and keep
//! their span). Re-parsing would make the open tag of an intermediate state
//! the "Base" and the rule would silently read the wrong `s`. The source is
//! replaced only after a save.
//!
//! Call it once per save, on the part as the session left it: a rebuilt
//! `c` is a created node with no Base, so a second call would see "no Base
//! `s`" for it (a rebuilt cell with `s="0"` stays `s="0"`; one whose `s` was
//! then set to 0 again would lose it). The Journal re-parses the part after
//! the save, which gives the next epoch its Base.

#![cfg_attr(not(test), allow(dead_code))] // the Journal (J0) is the first caller

use ooxml_core::{ElementSpec, LensMut, RawItem, RawNode, XmlDocument};
use ooxml_schema::sml;

use crate::error::{Error, Result};
use crate::reference::{CellIndex, CellRange};
use crate::workbook::Workbook;

/// Cells with the Base open tag C7 reads for them (`None`: no Base cell),
/// sorted by cell: [`Workbook::canonicalize_cells`]'s `bases`.
pub(crate) type BaseTags = Vec<(CellIndex, Option<Box<str>>)>;

/// Rows (by 0-based row) and cols (by 0-based `min`) with the Base open tag
/// [`Workbook::canonicalize_rows_cols`] reads for them (`None`: the session
/// made the node), each sorted: the row/col counterpart of [`BaseTags`] (#669).
#[derive(Debug, Default)]
pub(crate) struct AxisTags {
    pub(crate) rows: Vec<(u32, Option<Box<str>>)>,
    pub(crate) cols: Vec<(u32, Option<Box<str>>)>,
}

/// The tag `tags` gives for the 1-based `at` (a row's `r`, a col's `min`).
fn given_tag<'t>(tags: &'t [(u32, Option<Box<str>>)], at: Option<&str>) -> Option<Option<&'t str>> {
    let at = at?.trim().parse::<u32>().ok()?.checked_sub(1)?;
    tags.binary_search_by_key(&at, |(i, _)| *i).ok().map(|i| tags[i].1.as_deref())
}

/// The attributes of a cell that a canonical rebuild can copy. A cell with
/// another attribute keeps its node (only `s` is normalized on it).
const COPIED: [ooxml_core::QName; 6] = [
    sml::Cell::ATTR_R,
    sml::Cell::ATTR_S,
    sml::Cell::ATTR_T,
    sml::Cell::ATTR_CM,
    sml::Cell::ATTR_VM,
    sml::Cell::ATTR_PH,
];

/// `CT_Row` attribute order.
const ROW_ATTR_ORDER: [&str; 12] = [
    "r", "spans", "s", "customFormat", "ht", "hidden", "customHeight", "outlineLevel", "collapsed", "thickTop",
    "thickBot", "ph",
];
/// `CT_Col` attribute order.
const COL_ATTR_ORDER: [&str; 10] =
    ["min", "max", "width", "style", "hidden", "bestFit", "customWidth", "phonetic", "outlineLevel", "collapsed"];
/// `CT_Cell` attribute order.
const CELL_ATTR_ORDER: [&str; 6] = ["r", "s", "t", "cm", "vm", "ph"];

/// The key of an attribute in canonical order (ADR-0024 "canonical
/// attribute order"): the unprefixed attributes named in `order` first, in
/// `order`; every other attribute (unknown, extension, namespaced) after them,
/// by namespace URI then local name; equal keys keep their relative order.
fn attr_key(a: &ooxml_core::RawAttr, order: &[&str]) -> (usize, String, String) {
    let n = a.name();
    match order.iter().position(|o| n.ns().is_empty() && n.prefix().is_none() && *o == n.local()) {
        Some(p) => (p, String::new(), String::new()),
        None => (order.len(), n.ns().to_owned(), n.local().to_owned()),
    }
}

/// Puts the attributes of the element `lens` is on in canonical order. The
/// entries are moved as parsed, so nothing is re-escaped or rejected: this
/// cannot fail, and values such as `&#1;` keep their text. Returns whether
/// the order changed.
pub(crate) fn reorder_attrs<E: ElementSpec>(lens: &mut LensMut<'_, E>, order: &[&str]) -> bool {
    lens.sort_attrs_by_key(|a| attr_key(a, order))
}

/// Attributes of an open tag as `(prefix:local, unescaped value)`; `None`
/// when the tag cannot be read (then the caller leaves the node alone).
pub(crate) fn source_attrs(tag: &str) -> Option<Vec<(String, String)>> {
    let b = tag.as_bytes();
    let mut i = 1;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    let mut out = Vec::new();
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if matches!(b.get(i), Some(b'/' | b'>') | None) {
            return Some(out);
        }
        let name_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'/' | b'>') {
            i += 1;
        }
        let name = tag.get(name_start..i).filter(|n| !n.is_empty())?;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) != Some(&b'=') {
            return None;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let quote = *b.get(i)?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        let v_start = i + 1;
        let v_len = tag.get(v_start..)?.find(quote as char)?;
        let raw = &tag[v_start..v_start + v_len];
        let value = quick_xml::escape::unescape(raw).ok()?.into_owned();
        out.push((name.to_owned(), value));
        i = v_start + v_len + 1;
    }
}

/// How to order the attributes of a node the session touched.
pub(crate) enum AttrRule {
    /// Leave the node as it is (a Base node whose open tag cannot be read).
    Skip,
    /// Schema order, then the rest by namespace URI and local name: the node
    /// was created, or its attribute set or values differ from the Base's.
    Schema,
    /// The attribute set and values equal the Base node's: restore the Base
    /// open tag's order (`prefix:local` names, in source order), so the tag is
    /// byte-identical to the Base's however the attributes were removed and
    /// set again.
    Base(Vec<String>),
}

pub(crate) fn qualified(a: &ooxml_core::RawAttr) -> String {
    let n = a.name();
    n.prefix().map_or_else(|| n.local().to_owned(), |p| format!("{p}:{}", n.local()))
}

/// The rule for `node`; see [`AttrRule`].
pub(crate) fn attr_rule(doc: &XmlDocument, node: &RawNode) -> AttrRule {
    attr_rule_ignoring(doc, node, &[])
}

/// [`attr_rule`] comparing the attribute sets without the `ignored` names: a
/// Base row a structural op shifted differs from its Base tag by `r` alone
/// and is not "changed" for attribute order (ADR-0024 decision 7, J2b).
pub(crate) fn attr_rule_ignoring(doc: &XmlDocument, node: &RawNode, ignored: &[&str]) -> AttrRule {
    let Some(span) = node.span() else { return AttrRule::Schema };
    attr_rule_of(doc.source().get(span.start..span.open_end), node, ignored)
}

/// [`attr_rule_ignoring`] against the Base open tag `tag` (`None`: unreadable).
fn attr_rule_of(tag: Option<&str>, node: &RawNode, ignored: &[&str]) -> AttrRule {
    let Some(src) = tag.and_then(source_attrs) else {
        return AttrRule::Skip;
    };
    let mut now: Vec<(String, String)> = node.attrs().iter().map(|a| (qualified(a), a.value().to_owned())).collect();
    now.retain(|(n, _)| !ignored.contains(&n.as_str()));
    let mut sorted = src.clone();
    sorted.retain(|(n, _)| !ignored.contains(&n.as_str()));
    now.sort();
    sorted.sort();
    if now == sorted {
        AttrRule::Base(src.into_iter().map(|(n, _)| n).collect())
    } else {
        AttrRule::Schema
    }
}

/// Applies `rule` to the element `lens` is on.
pub(crate) fn apply_rule<E: ElementSpec>(lens: &mut LensMut<'_, E>, order: &[&str], rule: &AttrRule) -> bool {
    match rule {
        AttrRule::Skip => false,
        AttrRule::Schema => reorder_attrs(lens, order),
        AttrRule::Base(names) => lens.sort_attrs_by_key(|a| names.iter().position(|n| *n == qualified(a))),
    }
}

/// Puts the attributes of the changed cell at `path` in `c` schema order
/// (`r s t cm vm ph`), or restores the Base order when the attributes equal the Base's
/// (`base`: the Base open tag the caller gave, see [`Plan`]; `Some(None)` is schema order).
fn order_cell_attrs(doc: &mut XmlDocument, path: &[usize; 3], base: Option<Option<&str>>) {
    let rule = doc.root().children()[path[0]]
        .as_element()
        .and_then(|e| e.children()[path[1]].as_element())
        .and_then(|e| e.children()[path[2]].as_element())
        .map_or(AttrRule::Skip, |c| match base {
            None => attr_rule(doc, c),
            Some(None) => AttrRule::Schema,
            Some(tag) => attr_rule_of(tag, c, &[]),
        });
    let mut cell = doc.lens_mut_at::<sml::Cell>(path).expect("the located cell");
    apply_rule(&mut cell, &CELL_ATTR_ORDER, &rule);
}

/// The value of the unprefixed attribute `s` in the open tag `tag`
/// (`<c r="A1" s="5">`), or `None` if the tag has none.
fn source_s(tag: &str) -> Option<String> {
    let b = tag.as_bytes();
    // skip `<` and the element name
    let mut i = 1;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'/' | b'>') {
            i += 1;
        }
        if name_start == i {
            return None;
        }
        let name = &tag[name_start..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) != Some(&b'=') {
            return None;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let quote = *b.get(i)?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        let v_start = i + 1;
        let v_len = tag[v_start..].find(quote as char)?;
        if name == "s" {
            return Some(tag[v_start..v_start + v_len].to_owned());
        }
        i = v_start + v_len + 1;
    }
}

/// The open tag of the Base node of `cell` in the part's source text. `None`:
/// there is no Base node.
fn base_tag<'d>(doc: &'d XmlDocument, cell: &RawNode) -> Option<&'d str> {
    let span = cell.span()?;
    doc.source().get(span.start..span.open_end)
}

/// Does `s` index `xf` 0? An absent `s` does.
fn is_xf0(s: Option<&str>) -> bool {
    s.is_none_or(|s| s.trim().parse::<u32>() == Ok(0))
}

impl Workbook {
    /// Writes each cell of `cells` on `sheet` that has changed in the
    /// canonical form (ADR-0024 C7):
    ///
    /// - an `s` that resolves to `xf` 0 (absent, or index 0) is absent when
    ///   the cell has no Base node or its Base node has no `s`, and `s="0"`
    ///   otherwise;
    /// - a `c` without children (whitespace-only text counts as none) is replaced by a fresh empty-element node
    ///   (own-dirty, no source span), which renders `<c …/>`.
    ///
    /// `cells` is the changed set the caller tracks (§4.4), not "every dirty
    /// cell". A cell that is missing, or whose node is clean (the Base's, or restored
    /// to it), is left untouched. A cell with an attribute other than
    /// `r`, `s`, `t`, `cm`, `vm`, `ph` gets the `s` rule only. Cells may come
    /// in any order and repeat. `Err` for a sheet whose cells cannot be
    /// located (the refusals of any cell edit); nothing changes then.
    ///
    /// A cell also in `bases` (sorted by cell, for a binary search: the save
    /// stays linear in the changed set) has its Base open tag given there, not
    /// read from the node's source text: `None` for no Base cell (a carried
    /// mark with `base_s: None`, as `copy_sheet` gives a copy's inherited
    /// cells, ADR-0031 §6.2), or the tag the cell had before a table rename
    /// re-parsed the sheet (#665). It is canonicalized even when its node is
    /// clean, and its `s` and attribute order follow that tag whatever text the
    /// node was parsed from.
    pub(crate) fn canonicalize_cells(
        &mut self,
        sheet: usize,
        cells: impl IntoIterator<Item = CellIndex>,
        bases: &[(CellIndex, Option<Box<str>>)],
    ) -> Result<()> {
        self.check_poisoned()?;
        self.ensure_index(sheet)?;
        let part = self.sheets[sheet]
            .part
            .clone()
            .ok_or_else(|| Error::Malformed("worksheet part".into()))?;
        debug_assert!(bases.is_sorted_by_key(|(c, _)| *c), "`bases` is sorted");
        // locate first, so that an `Err` changes nothing
        let mut paths = Vec::new();
        {
            let doc = self.pkg.xml_part(&part)?;
            let index = self.indexes.get(&sheet).expect("built by ensure_index");
            let sd = doc
                .root()
                .children()
                .iter()
                .position(|c| c.as_element().is_some_and(|e| e.is(sml::SheetData::QNAME)));
            for at in cells {
                let loc = crate::worksheet::locate(doc, index, &part, at)?;
                if let (Some(si), Some(ri), Some(ci)) = (sd, loc.row, loc.cell) {
                    let base = bases.binary_search_by_key(&at, |(c, _)| *c).ok().map(|i| bases[i].1.as_deref());
                    paths.push(([si, ri, ci], base));
                }
            }
        }
        paths.sort_unstable();
        paths.dedup_by_key(|(path, _)| *path);
        let doc = self.pkg.xml_part_mut(&part)?;
        for (path, base) in paths {
            canonicalize_at(doc, path, base);
        }
        Ok(())
    }

    /// The Base open tag [`Self::canonicalize_cells`] would read for each
    /// edited `c` of `sheet` (a dirty subtree): the source text of its open
    /// tag, `None` for a node the session created. A table rename re-parses
    /// the sheet's text, after which every node is clean with an open tag from
    /// that text (#665); the Journal takes these just before, as the `bases`
    /// of the save. A cell without `r` is left out (C7 keeps its node as the
    /// rename left it). Changes nothing.
    pub(crate) fn edited_cell_tags(&mut self, sheet: usize) -> Result<Vec<(CellIndex, Option<Box<str>>)>> {
        self.check_poisoned()?;
        let Some(part) = self.sheets.get(sheet).and_then(|s| s.part.clone()) else {
            return Ok(Vec::new());
        };
        if !matches!(self.pkg.state(&part), Some(ooxml_core::PartStateKind::Parsed { dirty: true })) {
            return Ok(Vec::new());
        }
        let doc = self.pkg.xml_part(&part)?;
        let mut out = Vec::new();
        let rows = doc.root().elements().filter(|e| e.is(sml::SheetData::QNAME)).flat_map(|sd| sd.elements());
        for row in rows.filter(|r| r.is(sml::Row::QNAME) && r.subtree_dirty()) {
            for c in row.elements().filter(|c| c.is(sml::Cell::QNAME) && c.subtree_dirty()) {
                if let Some(Ok(at)) = c.attr(sml::Cell::ATTR_R).map(CellIndex::parse) {
                    out.push((at, base_tag(doc, c).map(Box::from)));
                }
            }
        }
        Ok(out)
    }

    /// The Base open tag [`Self::canonicalize_rows_cols`] would read for each
    /// changed (`own_dirty`) `row` and `col` of `sheet`, by 0-based row and
    /// `min`: [`Self::edited_cell_tags`] for rows and cols (#669). A node
    /// without a readable `r` or `min` is left out. Changes nothing.
    pub(crate) fn edited_axis_tags(&mut self, sheet: usize) -> Result<AxisTags> {
        self.check_poisoned()?;
        let mut out = AxisTags::default();
        let Some(part) = self.sheets.get(sheet).and_then(|s| s.part.clone()) else {
            return Ok(out);
        };
        if !matches!(self.pkg.state(&part), Some(ooxml_core::PartStateKind::Parsed { dirty: true })) {
            return Ok(out);
        }
        let doc = self.pkg.xml_part(&part)?;
        let at = |v: Option<&str>| v?.trim().parse::<u32>().ok()?.checked_sub(1);
        for group in doc.root().elements() {
            let (list, item, attr) = if group.is(sml::Columns::QNAME) {
                (&mut out.cols, sml::Column::QNAME, sml::Column::ATTR_MIN)
            } else if group.is(sml::SheetData::QNAME) {
                (&mut out.rows, sml::Row::QNAME, sml::Row::ATTR_R)
            } else {
                continue;
            };
            for n in group.elements().filter(|n| n.is(item) && n.own_dirty()) {
                if let Some(i) = at(n.attr(attr)) {
                    list.push((i, base_tag(doc, n).map(Box::from)));
                }
            }
        }
        Ok(out)
    }

    /// Grows `dimension/@ref` of `sheet` to cover `cells` (ADR-0024 C5, §6.1).
    ///
    /// A shadow workbook with `freeze_dimension` set leaves `dimension` alone
    /// on cell writes; the Journal's Commit calls this once with the changed
    /// set. A sheet without `dimension` stays without one. When `cells` is
    /// empty or already inside the range, the element is not touched, so its
    /// bytes stay the Base's. A `dimension/@ref` that is not a cell range is
    /// `Error::Malformed`, as on the write path; nothing changes then.
    pub(crate) fn grow_dimension(
        &mut self,
        sheet: usize,
        cells: impl IntoIterator<Item = CellIndex>,
    ) -> Result<()> {
        let Some((range, grown)) = self.grown_dimension(sheet, cells)? else {
            return Ok(());
        };
        if grown != range {
            let part = self.sheets[sheet]
                .part
                .clone()
                .ok_or_else(|| Error::Malformed("worksheet part".into()))?;
            let doc = self.pkg.xml_part_mut(&part)?;
            sml::WorksheetViewMut(doc.lens_mut::<sml::Worksheet>()?)
                .sheet_dimension_mut()
                .expect("dimension exists")
                .set_reference(&grown.to_string())?;
        }
        Ok(())
    }

    /// `(current, grown)` of `sheet`'s `dimension/@ref` for `cells`: the one
    /// rule behind [`Self::grow_dimension`] (what the save writes) and the
    /// Journal's `dimension` read (J1d). `None` when the sheet has no
    /// `dimension`. Changes nothing.
    pub(crate) fn grown_dimension(
        &mut self,
        sheet: usize,
        cells: impl IntoIterator<Item = CellIndex>,
    ) -> Result<Option<(CellRange, CellRange)>> {
        self.check_poisoned()?;
        let part = self.sheets[sheet]
            .part
            .clone()
            .ok_or_else(|| Error::Malformed("worksheet part".into()))?;
        let doc = self.pkg.xml_part(&part)?;
        let Some(r) = sml::WorksheetView(doc.lens::<sml::Worksheet>()?)
            .sheet_dimension()
            .map(|d| d.reference().map(str::to_owned))
        else {
            return Ok(None);
        };
        let Some(Ok(range)) = r.as_deref().map(CellRange::parse) else {
            return Err(Error::Malformed(format!(
                "{part}: dimension/@ref {:?} is not a cell range; it could not be kept up to date",
                r.unwrap_or_default()
            )));
        };
        let grown = cells.into_iter().fold(range, |acc, c| acc.union(c));
        Ok(Some((range, grown)))
    }
}

impl Workbook {
    /// Puts the attributes of the rows and cols the session created or
    /// changed in schema order (`CT_Row`, `CT_Col`; ADR-0024 "canonical
    /// attribute order"), on every worksheet part that has edited nodes. A
    /// node counts as changed when its own tag is dirty (`own_dirty`:
    /// created, an attribute edited, or a self-closing Base node that gained
    /// a child, which is re-rendered anyway); Base rows and cols that were
    /// not touched keep their bytes. A node with an attribute outside the
    /// schema list keeps its order.
    ///
    /// A row or col in `tags[sheet]` has its Base open tag given there, not
    /// read from its source text, and counts as changed even when clean: a
    /// table rename re-parsed the sheet after it was edited (#669).
    pub(crate) fn canonicalize_rows_cols(&mut self, tags: &std::collections::BTreeMap<usize, AxisTags>) -> Result<()> {
        self.check_poisoned()?;
        let none = AxisTags::default();
        for part in crate::registry::census_sheet_parts(self) {
            let given = self
                .sheets
                .iter()
                .position(|s| s.part.as_deref() == Some(part.as_str()))
                .and_then(|i| tags.get(&i))
                .unwrap_or(&none);
            let tagged = !given.rows.is_empty() || !given.cols.is_empty();
            if !tagged && !matches!(self.pkg.state(&part), Some(ooxml_core::PartStateKind::Parsed { dirty: true })) {
                continue;
            }
            let mut rows: Vec<([usize; 2], AttrRule)> = Vec::new();
            let mut cols: Vec<([usize; 2], AttrRule)> = Vec::new();
            {
                let doc = self.pkg.xml_part(&part)?;
                for (ci, group) in doc.root().indexed_elements() {
                    if group.is(sml::Columns::QNAME) {
                        for (ii, col) in group.indexed_elements().filter(|(_, c)| c.is(sml::Column::QNAME)) {
                            if let Some(tag) = given_tag(&given.cols, col.attr(sml::Column::ATTR_MIN)) {
                                cols.push(([ci, ii], tag.map_or(AttrRule::Schema, |t| attr_rule_of(Some(t), col, &[]))));
                            } else if col.own_dirty() {
                                cols.push(([ci, ii], attr_rule(doc, col)));
                            }
                        }
                    } else if group.is(sml::SheetData::QNAME) {
                        for (ri, row) in group.indexed_elements().filter(|(_, r)| r.is(sml::Row::QNAME)) {
                            #[cfg(any(test, feature = "test-support"))]
                            let keep = crate::mutant_hooks::on(crate::mutant_hooks::Hook::ShiftedRowIsChanged);
                            #[cfg(not(any(test, feature = "test-support")))]
                            let keep = false;
                            let ignored: &[&str] = if keep { &[] } else { &["r"] };
                            if let Some(tag) = given_tag(&given.rows, row.attr(sml::Row::ATTR_R)) {
                                rows.push(([ci, ri], tag.map_or(AttrRule::Schema, |t| attr_rule_of(Some(t), row, ignored))));
                            } else if row.own_dirty() {
                                rows.push(([ci, ri], attr_rule_ignoring(doc, row, ignored)));
                            }
                        }
                    }
                }
            }
            if rows.is_empty() && cols.is_empty() {
                continue;
            }
            let doc = self.pkg.xml_part_mut(&part)?;
            for (path, rule) in cols {
                apply_rule(&mut doc.lens_mut_at::<sml::Column>(&path)?, &COL_ATTR_ORDER, &rule);
            }
            for (path, rule) in rows {
                apply_rule(&mut doc.lens_mut_at::<sml::Row>(&path)?, &ROW_ATTR_ORDER, &rule);
            }
        }
        Ok(())
    }
}

/// What to do with one changed cell.
struct Plan {
    /// The target `s`: `None` = absent.
    s: Option<String>,
    /// Replace the node by a fresh empty element with these attributes (but
    /// `s`, which goes in after `r`).
    rebuild: Option<Vec<(ooxml_core::QName, String)>>,
}

/// `base`: the Base open tag the caller gave (`Some(None)`: no Base cell), or
/// `None` to read it from the node's span.
fn plan(doc: &XmlDocument, path: &[usize; 3], base: Option<Option<&str>>) -> Option<Plan> {
    let cell = doc.root().children()[path[0]].as_element()?.children()[path[1]]
        .as_element()?
        .children()[path[2]]
        .as_element()?;
    if !cell.subtree_dirty() && base.is_none() {
        return None;
    }
    let base = base.unwrap_or_else(|| base_tag(doc, cell));
    let cur_s = cell.attr(sml::Cell::ATTR_S);
    #[cfg(any(test, feature = "test-support"))]
    let keeps_s0 = crate::mutant_hooks::on(crate::mutant_hooks::Hook::C7KeepsS0);
    #[cfg(not(any(test, feature = "test-support")))]
    let keeps_s0 = false;
    let s = if is_xf0(cur_s) && !keeps_s0 {
        base.is_some_and(|t| source_s(t).is_some()).then(|| "0".to_owned())
    } else {
        cur_s.map(str::to_owned)
    };
    let copyable = cell
        .attrs()
        .iter()
        .all(|a| COPIED.iter().any(|q| a.name().is(*q)));
    // whitespace-only text (a pretty-printed source) is no child; only XML
    // whitespace counts: NBSP and the like are character data
    let childless = cell
        .children()
        .iter()
        .all(|c| matches!(c, RawItem::Text(t) if is_xml_space(t.value())));
    let rebuild = (childless && copyable).then(|| {
        cell.attrs()
            .iter()
            .filter_map(|a| {
                COPIED
                    .iter()
                    .find(|q| a.name().is(**q))
                    .map(|q| (*q, a.value().to_owned()))
            })
            .filter(|(q, _)| *q != sml::Cell::ATTR_S)
            .collect()
    });
    Some(Plan { s, rebuild })
}

/// Canonicalizes the `c` at `path` (sheetData, row, cell item indices).
/// Replacing keeps the item index, so the other paths stay valid.
fn canonicalize_at(doc: &mut XmlDocument, path: [usize; 3], base: Option<Option<&str>>) {
    let Some(Plan { s, rebuild }) = plan(doc, &path, base) else {
        return;
    };
    if let Some(attrs) = rebuild {
        // a fresh node goes in before the old one, which is removed after
        let mut row = doc
            .lens_mut_at::<sml::Row>(&path[..2])
            .expect("the located row");
        if let Ok(mut fresh) = row.insert_at::<sml::Cell>(path[2]) {
            // usual order: r s t cm vm ph
            let mut all = attrs.clone();
            if let Some(s) = &s {
                all.push((sml::Cell::ATTR_S, s.clone()));
            }
            all.sort_by_key(|(q, _)| COPIED.iter().position(|c| c == q));
            let ok = all.iter().all(|(q, v)| fresh.set_attr(*q, v).is_ok());
            if ok {
                row.remove_at(path[2] + 1);
                return;
            }
            row.remove_at(path[2]); // give the fresh node up
        }
    }
    set_s(doc, &path, s.as_deref());
    order_cell_attrs(doc, &path, base);
}

/// Sets or removes `s` on the cell at `path`; writes nothing when it already is so.
fn set_s(doc: &mut XmlDocument, path: &[usize; 3], s: Option<&str>) {
    let mut cell = doc
        .lens_mut_at::<sml::Cell>(path)
        .expect("the located cell");
    let _ = match s {
        Some(s) => cell.set_attr(sml::Cell::ATTR_S, s),
        None => cell.remove_attr(sml::Cell::ATTR_S).map(|_| ()),
    };
}

/// XML whitespace only (space, tab, CR, LF); not Unicode `White_Space`.
fn is_xml_space(s: &str) -> bool {
    s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
}

#[cfg(test)]
mod tests {
    use ooxml_core::Package;

    use super::*;
    use crate::edit::CellOp;
    use crate::workbook::{CalcPolicy, TEMPLATE};

    const PART: &str = "xl/worksheets/sheet1.xml";
    const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:F3"/><sheetData>"#;
    const TAIL: &str = "</sheetData></worksheet>";

    fn sheet_xml() -> String {
        let rows = concat!(
            r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1" s="0"><v>2</v></c><c r="C1" s="5"><v>3</v></c><c r="D1" t="n" s="05"><v>4</v></c><c r="E1"><v>5</v></c></row>"#,
            "\n",
            r#"<row r="2"><c r="A2" s="'x'"/></row>"#,
        );
        format!("{HEAD}{rows}{TAIL}")
    }

    fn open(xml: &str) -> Workbook {
        let mut pkg = Package::from_bytes(TEMPLATE).unwrap();
        pkg.set_part(PART, xml.as_bytes().to_vec()).unwrap();
        let mut wb = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
        wb.policy = CalcPolicy::KeepStaleCaches;
        wb
    }

    fn at(a1: &str) -> CellIndex {
        CellIndex::parse(a1).unwrap()
    }

    fn part(wb: &mut Workbook) -> String {
        wb.pkg.xml_part(PART).unwrap().serialize()
    }

    /// `s` written by hand, as `set_style_index` leaves it.
    fn set_s(wb: &mut Workbook, path: [usize; 3], s: &str) {
        let doc = wb.pkg.xml_part_mut(PART).unwrap();
        doc.lens_mut_at::<sml::Cell>(&path)
            .unwrap()
            .set_attr(sml::Cell::ATTR_S, s)
            .unwrap();
    }

    fn canon(wb: &mut Workbook, cells: &[&str]) -> String {
        wb.canonicalize_cells(0, cells.iter().map(|c| at(c)), &[])
            .unwrap();
        assert!(wb.pkg.xml_part(PART).unwrap().dirty_counts_consistent());
        part(wb)
    }

    #[test]
    fn source_s_reads_the_original_open_tag() {
        assert_eq!(source_s(r#"<c r="A1" s="5">"#).as_deref(), Some("5"));
        assert_eq!(source_s(r#"<c r="A1" s='7'/>"#).as_deref(), Some("7"));
        assert_eq!(source_s(r#"<c r="A1">"#), None);
        assert_eq!(source_s(r#"<c r="A1" t="s"/>"#), None);
        assert_eq!(source_s(r#"<x:c x:s="5" r="A1">"#), None);
        assert_eq!(
            source_s("<c\n  s = \"3\"\n r=\"A1\">").as_deref(),
            Some("3")
        );
    }

    #[test]
    fn xf0_on_a_cell_without_s_is_absent() {
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("A1"), CellOp::Number("9".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 0], "0");
        assert!(part(&mut wb).contains(r#"<c r="A1" s="0">"#));
        let out = canon(&mut wb, &["A1"]);
        assert!(out.contains(r#"<c r="A1"><v>9</v></c>"#), "{out}");
    }

    #[test]
    fn the_real_setter_agrees() {
        let mut wb = open(&sheet_xml());
        wb.worksheet()
            .unwrap()
            .cell_mut(0, 4)
            .unwrap()
            .set_style_index(0)
            .unwrap();
        assert!(part(&mut wb).contains(r#"<c r="E1" s="0">"#));
        let out = canon(&mut wb, &["E1"]);
        assert!(out.contains(r#"<c r="E1"><v>5</v></c>"#), "{out}");
    }

    #[test]
    fn xf0_on_a_base_cell_with_s0_stays_s0() {
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("B1"), CellOp::Number("9".into()))
            .unwrap();
        let out = canon(&mut wb, &["B1"]);
        assert!(out.contains(r#"<c r="B1" s="0"><v>9</v></c>"#), "{out}");
        // the `s` a write dropped comes back as "0"
        let doc = wb.pkg.xml_part_mut(PART).unwrap();
        doc.lens_mut_at::<sml::Cell>(&[1, 0, 1])
            .unwrap()
            .remove_attr(sml::Cell::ATTR_S)
            .unwrap();
        let out = canon(&mut wb, &["B1"]);
        assert!(out.contains(r#"<c r="B1" s="0"><v>9</v></c>"#), "{out}");
    }

    #[test]
    fn s5_set_to_0_where_the_base_had_s5_becomes_s0() {
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("C1"), CellOp::Number("9".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 2], "0");
        let out = canon(&mut wb, &["C1"]);
        assert!(out.contains(r#"<c r="C1" s="0"><v>9</v></c>"#), "{out}");
        // another index than 0 is kept as written
        set_s(&mut wb, [1, 0, 2], "7");
        let out = canon(&mut wb, &["C1"]);
        assert!(out.contains(r#"<c r="C1" s="7"><v>9</v></c>"#), "{out}");
    }

    #[test]
    fn s_spelled_00_resolves_to_xf0() {
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("D1"), CellOp::Number("9".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 3], "00");
        let out = canon(&mut wb, &["D1"]);
        assert!(
            out.contains(r#"s="0""#) && !out.contains(r#"s="00""#),
            "{out}"
        );
    }

    #[test]
    fn a_new_cell_has_no_s() {
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("F1"), CellOp::Number("9".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 5], "0");
        let out = canon(&mut wb, &["F1"]);
        assert!(out.contains(r#"<c r="F1"><v>9</v></c>"#), "{out}");
        // also a new cell in a new row
        wb.edit_cell(0, at("B3"), CellOp::Number("1".into()))
            .unwrap();
        set_s(&mut wb, [1, 2, 0], "0");
        let out = canon(&mut wb, &["B3"]);
        assert!(out.contains(r#"<c r="B3"><v>1</v></c>"#), "{out}");
    }

    #[test]
    fn a_cell_that_lost_its_children_is_self_closing() {
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("C1"), CellOp::Clear).unwrap();
        let before = part(&mut wb);
        assert!(
            before.contains(r#"<c r="C1" s="5"></c>"#),
            "Layer 2 renders the emptied node with a close tag: {before}"
        );
        let out = canon(&mut wb, &["C1"]);
        assert!(out.contains(r#"<c r="C1" s="5"/>"#), "{out}");
        // the node is a fresh element, as the lens makes it
        let doc = wb.pkg.xml_part(PART).unwrap();
        let c = doc.root().children()[1].as_element().unwrap().children()[0]
            .as_element()
            .unwrap()
            .children()[2]
            .as_element()
            .unwrap();
        assert!(c.span().is_none() && c.own_dirty() && c.children().is_empty());
        // idempotent: the rebuilt node is already canonical
        let out = canon(&mut wb, &["C1"]);
        assert!(out.contains(r#"<c r="C1" s="5"/>"#), "idempotent: {out}");
        // the xf 0 rule applies on the rebuild: the Base had `s`, so `s="0"`
        let mut wb2 = open(&sheet_xml());
        wb2.edit_cell(0, at("C1"), CellOp::Clear).unwrap();
        set_s(&mut wb2, [1, 0, 2], "0");
        let out = canon(&mut wb2, &["C1"]);
        assert!(out.contains(r#"<c r="C1" s="0"/>"#), "{out}");
        // a cleared cell without a Base `s` and with xf 0
        wb.edit_cell(0, at("A1"), CellOp::Clear).unwrap();
        set_s(&mut wb, [1, 0, 0], "0");
        let out = canon(&mut wb, &["A1"]);
        assert!(out.contains(r#"<c r="A1"/>"#), "{out}");
    }

    #[test]
    fn the_other_cells_are_untouched_and_so_is_an_unchanged_workbook() {
        let xml = sheet_xml();
        let mut wb = open(&xml);
        let all = ["A1", "B1", "C1", "D1", "E1", "A2", "Z9"];
        assert_eq!(canon(&mut wb, &all), xml);
        assert!(!wb.pkg.xml_part(PART).unwrap().is_dirty());
        // a change to C1 only: the rest of the part is byte for byte the source
        wb.edit_cell(0, at("C1"), CellOp::Number("9".into()))
            .unwrap();
        let before = part(&mut wb);
        let out = canon(&mut wb, &all);
        assert_eq!(out, before);
        assert_eq!(
            out.replace(
                r#"<c r="C1" s="5"><v>9</v></c>"#,
                r#"<c r="C1" s="5"><v>3</v></c>"#
            ),
            xml
        );
    }

    #[test]
    fn a_cell_not_listed_is_not_canonicalized() {
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("A1"), CellOp::Number("9".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 0], "0");
        let out = canon(&mut wb, &["E1"]);
        assert!(out.contains(r#"<c r="A1" s="0">"#), "{out}");
    }

    #[test]
    fn an_unlocatable_sheet_is_refused_and_unchanged() {
        let xml = sheet_xml().replace(r#"<c r="E1">"#, r#"<c r="A1">"#);
        let mut wb = open(&xml);
        assert!(wb.canonicalize_cells(0, [at("A1")], &[]).is_err());
        assert_eq!(part(&mut wb), xml);
    }

    #[test]
    fn the_base_s_is_the_session_base_across_epochs() {
        // Base: A1 has no `s`. Epoch 0 writes s="7"; epoch 1 sets s="0".
        // The part is not re-parsed at the boundary (§4.4), so the Base tag
        // still says "no s" and the canonical form has none.
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("A1"), CellOp::Number("9".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 0], "7");
        wb.edit_cell(0, at("A1"), CellOp::Number("8".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 0], "0");
        let out = canon(&mut wb, &["A1"]);
        assert!(out.contains(r#"<c r="A1"><v>8</v></c>"#), "{out}");
        // Re-parsing at the boundary would make epoch 0's tag the "Base" and
        // read `s="7"`: wrong. This is why the precondition forbids it.
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("A1"), CellOp::Number("9".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 0], "7");
        let mid = part(&mut wb);
        let mut re = open(&mid);
        re.edit_cell(0, at("A1"), CellOp::Number("8".into()))
            .unwrap();
        set_s(&mut re, [1, 0, 0], "0");
        let out = canon(&mut re, &["A1"]);
        assert!(out.contains(r#"<c r="A1" s="0"><v>8</v></c>"#), "{out}");
    }

    #[test]
    fn a_pretty_printed_cell_that_lost_its_children_is_self_closing() {
        let xml = format!(
            "{HEAD}\n<row r=\"1\">\n  <c r=\"A1\" s=\"3\">\n    <v>1</v>\n  </c>\n  <c r=\"B1\">\n    <v>2</v>\n  </c>\n</row>\n{TAIL}"
        );
        let mut wb = open(&xml);
        wb.edit_cell(0, at("A1"), CellOp::Clear).unwrap();
        let out = canon(&mut wb, &["A1"]);
        assert!(out.contains(r#"<c r="A1" s="3"/>"#), "{out}");
        // B1 is unchanged: its bytes, whitespace included, stay
        assert!(
            out.contains("<c r=\"B1\">\n    <v>2</v>\n  </c>"),
            "{out}"
        );
    }

    #[test]
    fn a_cell_with_only_nbsp_text_is_not_rebuilt() {
        let xml = format!(
            "{HEAD}<row r=\"1\"><c r=\"A1\" s=\"3\">\u{a0}</c></row>{TAIL}"
        );
        let mut wb = open(&xml);
        set_s(&mut wb, [1, 0, 0], "4"); // changed: dirty
        let out = canon(&mut wb, &["A1"]);
        assert!(out.contains("\u{a0}</c>"), "{out}");
    }

    #[test]
    fn a_rebuild_keeps_cm_vm_ph_in_the_usual_order() {
        let xml = format!(
            r#"{HEAD}<row r="1"><c r="A1" ph="1" vm="2" cm="3" t="n" s="4"><v>1</v></c></row>{TAIL}"#
        );
        let mut wb = open(&xml);
        // `edit_cell` refuses unknown metadata ids: drop the children by hand
        wb.pkg
            .xml_part_mut(PART)
            .unwrap()
            .lens_mut_at::<sml::Cell>(&[1, 0, 0])
            .unwrap()
            .remove_at(0);
        let out = canon(&mut wb, &["A1"]);
        assert!(
            out.contains(r#"<c r="A1" s="4" t="n" cm="3" vm="2" ph="1"/>"#),
            "{out}"
        );
    }

    #[test]
    fn a_cell_put_back_by_restore_cell_reads_the_base_s() {
        use crate::snapshot::RestoreStyle;
        let mut wb = open(&sheet_xml());
        // A1: Base has no s. B1: Base has s="0".
        wb.edit_cell(0, at("A1"), CellOp::Number("9".into()))
            .unwrap();
        wb.edit_cell(0, at("B1"), CellOp::Number("9".into()))
            .unwrap();
        set_s(&mut wb, [1, 0, 0], "0");
        wb.pkg
            .xml_part_mut(PART)
            .unwrap()
            .lens_mut_at::<sml::Cell>(&[1, 0, 1])
            .unwrap()
            .remove_attr(sml::Cell::ATTR_S)
            .unwrap();
        // a later epoch's snapshots: dirty nodes that keep their span
        let a = wb.snapshot_cell(0, at("A1")).unwrap();
        let b = wb.snapshot_cell(0, at("B1")).unwrap();
        wb.edit_cell(0, at("A1"), CellOp::Number("8".into()))
            .unwrap();
        wb.edit_cell(0, at("B1"), CellOp::Number("8".into()))
            .unwrap();
        wb.restore_cell(0, at("A1"), &a, RestoreStyle::Snapshot)
            .unwrap();
        wb.restore_cell(0, at("B1"), &b, RestoreStyle::Snapshot)
            .unwrap();
        let out = canon(&mut wb, &["A1", "B1"]);
        assert!(out.contains(r#"<c r="A1"><v>9</v></c>"#), "{out}");
        assert!(out.contains(r#"<c r="B1" s="0"><v>9</v></c>"#), "{out}");
    }

    #[test]
    fn a_base_cell_shifted_by_a_structural_op_keeps_its_base_s() {
        let mut wb = open(&sheet_xml());
        wb.worksheet().unwrap().insert_rows(0, 1).unwrap();
        // B1 (Base s="0") is now B2; its node is dirty with its old span
        wb.edit_cell(0, at("B2"), CellOp::Number("9".into()))
            .unwrap();
        let out = canon(&mut wb, &["B2"]);
        assert!(out.contains(r#"<c r="B2" s="0"><v>9</v></c>"#), "{out}");
        // a changed Base cell without s stays without it
        wb.edit_cell(0, at("A2"), CellOp::Number("9".into()))
            .unwrap();
        let doc = wb.pkg.xml_part_mut(PART).unwrap();
        doc.lens_mut_at::<sml::Cell>(&[1, 0, 0])
            .unwrap()
            .set_attr(sml::Cell::ATTR_S, "0")
            .unwrap();
        let out = canon(&mut wb, &["A2"]);
        assert!(out.contains(r#"<c r="A2"><v>9</v></c>"#), "{out}");
    }

    // ---- ADR-0024 C5: freeze_dimension and grow_dimension ----

    fn dim_of(out: &str) -> &str {
        let a = out.find("<dimension ref=\"").expect("dimension") + 16;
        &out[a..a + out[a..].find('"').unwrap()]
    }

    fn malformed_xml() -> String {
        sheet_xml().replace(r#"ref="A1:F3""#, r#"ref="nope""#)
    }

    #[test]
    fn frozen_write_outside_the_range_leaves_dimension_bytes() {
        let mut wb = open(&sheet_xml());
        wb.freeze_dimension = true;
        wb.edit_cell(0, at("Z9"), CellOp::Number("1".into())).unwrap();
        let out = part(&mut wb);
        assert!(out.contains(r#"<dimension ref="A1:F3"/>"#), "{out}");
        assert!(out.contains(r#"r="Z9""#), "{out}");
        // unfrozen grows, as before
        let mut wb = open(&sheet_xml());
        wb.edit_cell(0, at("Z9"), CellOp::Number("1".into())).unwrap();
        assert_eq!(dim_of(&part(&mut wb)), "A1:Z9");
    }

    #[test]
    fn frozen_write_still_refuses_a_malformed_dimension() {
        let mut errs = Vec::new();
        for frozen in [false, true] {
            let mut wb = open(&malformed_xml());
            wb.freeze_dimension = frozen;
            let before = part(&mut wb);
            let e = wb.edit_cell(0, at("A1"), CellOp::Number("9".into())).unwrap_err();
            assert!(matches!(e, Error::Malformed(_)), "{e:?}");
            assert_eq!(part(&mut wb), before, "Err leaves the part as it was");
            errs.push(e.to_string());
        }
        assert_eq!(errs[0], errs[1]);
    }

    #[test]
    fn structural_insert_rows_rewrites_dimension_when_frozen() {
        let mut outs = Vec::new();
        for frozen in [false, true] {
            let mut wb = open(&sheet_xml());
            wb.freeze_dimension = frozen;
            wb.worksheet().unwrap().insert_rows(0, 1).unwrap();
            outs.push(part(&mut wb));
        }
        assert_eq!(dim_of(&outs[0]), "A2:F4");
        assert_eq!(outs[0], outs[1]);
    }

    #[test]
    fn grow_dimension_without_the_element_creates_none() {
        let xml = sheet_xml().replace(r#"<dimension ref="A1:F3"/>"#, "");
        let mut wb = open(&xml);
        let before = part(&mut wb);
        wb.grow_dimension(0, [at("Z9")]).unwrap();
        assert_eq!(part(&mut wb), before);
        assert!(!before.contains("<dimension"));
    }

    #[test]
    fn grow_dimension_touches_nothing_when_no_growth_is_needed() {
        // a ref that a rewrite would normalize shows any touch
        let mut wb = open(&sheet_xml().replace(r#"ref="A1:F3""#, r#"ref="a1:f3""#));
        let before = part(&mut wb);
        assert!(before.contains(r#"ref="a1:f3""#), "{before}");
        wb.grow_dimension(0, []).unwrap();
        assert_eq!(part(&mut wb), before);
        wb.grow_dimension(0, [at("A1"), at("F3"), at("C2")]).unwrap();
        assert_eq!(part(&mut wb), before);
    }

    #[test]
    fn grow_dimension_grows_to_the_union() {
        let mut wb = open(&sheet_xml());
        wb.grow_dimension(0, [at("B2"), at("H2"), at("A5")]).unwrap();
        let out = part(&mut wb);
        assert_eq!(dim_of(&out), "A1:H5");
        assert!(wb.pkg.xml_part(PART).unwrap().dirty_counts_consistent());
    }

    #[test]
    fn grow_dimension_refuses_a_malformed_ref() {
        let mut wb = open(&malformed_xml());
        let before = part(&mut wb);
        let e = wb.grow_dimension(0, [at("A1")]).unwrap_err();
        assert!(matches!(e, Error::Malformed(_)), "{e:?}");
        assert_eq!(part(&mut wb), before);
    }
    /// J1e-2 (ADR-0024 "canonical attribute order"): a changed cell's
    /// attributes come out `r s t cm vm ph` whichever was set first.
    #[test]
    fn j1e2_changed_cell_attribute_order_does_not_depend_on_history() {
        let xml = format!("{HEAD}{}{TAIL}", r#"<row r="1"><c r="A1"><v>1</v></c></row>"#);
        let run = |s_first: bool| {
            let mut wb = open(&xml);
            wb.edit_cell(0, at("A1"), CellOp::Number("9".into())).unwrap();
            let doc = wb.pkg.xml_part_mut(PART).unwrap();
            let mut c = doc.lens_mut_at::<sml::Cell>(&[1, 0, 0]).unwrap();
            if s_first {
                c.set_attr(sml::Cell::ATTR_S, "1").unwrap();
                c.set_attr(sml::Cell::ATTR_T, "str").unwrap();
            } else {
                c.set_attr(sml::Cell::ATTR_T, "str").unwrap();
                c.set_attr(sml::Cell::ATTR_S, "1").unwrap();
            }
            canon(&mut wb, &["A1"])
        };
        let (a, b) = (run(true), run(false));
        assert_eq!(a, b);
        assert!(a.contains(r#"<c r="A1" s="1" t="str">"#), "{a}");
    }

    /// An untouched (Base) cell keeps its attribute order, even a non-schema one.
    #[test]
    fn base_cell_attribute_order_is_untouched() {
        let xml = format!("{HEAD}{}{TAIL}", r#"<row r="1"><c t="n" r="A1" s="5"><v>1</v></c><c r="B1"><v>2</v></c></row>"#);
        let mut wb = open(&xml);
        wb.edit_cell(0, at("B1"), CellOp::Number("3".into())).unwrap();
        let out = canon(&mut wb, &["B1"]);
        assert!(out.contains(r#"<c t="n" r="A1" s="5"><v>1</v></c>"#), "{out}");
    }
    fn layout_run(rows: &str, f: impl Fn(&mut crate::worksheet::Worksheet<'_>)) -> String {
        let xml = format!("{HEAD}{rows}{TAIL}");
        let mut wb = open(&xml);
        f(&mut wb.worksheet_by_index(0).unwrap());
        wb.canonicalize_rows_cols(&Default::default()).unwrap();
        part(&mut wb)
    }

    /// M2 (round 1): row attributes come out in `CT_Row` order whichever op ran first.
    #[test]
    fn m2_row_attribute_order_does_not_depend_on_history() {
        let base = r#"<row r="9"><c r="A9"><v>1</v></c></row>"#;
        let a = layout_run(base, |w| {
            w.set_row_hidden(8, true).unwrap();
            w.set_row_height(8, 20.0).unwrap();
        });
        let b = layout_run(base, |w| {
            w.set_row_height(8, 20.0).unwrap();
            w.set_row_hidden(8, true).unwrap();
        });
        assert_eq!(a, b);
        assert!(a.contains(r#"<row r="9" ht="20" hidden="1" customHeight="1">"#), "{a}");
        let c = layout_run(base, |w| {
            w.set_row_outline(8, 1).unwrap();
            w.set_row_height(8, 20.0).unwrap();
        });
        let d = layout_run(base, |w| {
            w.set_row_height(8, 20.0).unwrap();
            w.set_row_outline(8, 1).unwrap();
        });
        assert_eq!(c, d);
    }

    /// M2 (round 1): col attributes in `CT_Col` order.
    #[test]
    fn m2_col_attribute_order_does_not_depend_on_history() {
        let base = r#"<row r="1"><c r="A1"><v>1</v></c></row>"#;
        let a = layout_run(base, |w| {
            w.set_column_outline(4, 4, 1).unwrap();
            w.set_column_width(4, 4, 20.0).unwrap();
        });
        let b = layout_run(base, |w| {
            w.set_column_width(4, 4, 20.0).unwrap();
            w.set_column_outline(4, 4, 1).unwrap();
        });
        assert_eq!(a, b);
        let c = layout_run(base, |w| {
            w.set_column_hidden(5, 5, true).unwrap();
            w.set_column_width(5, 5, 20.0).unwrap();
        });
        let d = layout_run(base, |w| {
            w.set_column_width(5, 5, 20.0).unwrap();
            w.set_column_hidden(5, 5, true).unwrap();
        });
        assert_eq!(c, d);
        assert!(c.contains(r#"width="20" hidden="1" customWidth="1""#), "{c}");
    }

    /// Base rows that the session did not touch keep their attribute order.
    #[test]
    fn base_row_attribute_order_is_untouched() {
        let rows = r#"<row ht="20" r="1" customHeight="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>1</v></c></row>"#;
        let out = layout_run(rows, |w| w.set_row_hidden(1, true).unwrap());
        assert!(out.contains(r#"<row ht="20" r="1" customHeight="1">"#), "{out}");
    }
    /// M2 (round 2): a row with `x14ac:dyDescent` (Excel 2010+) is ordered too:
    /// schema attributes first, the rest after, whichever op ran first.
    #[test]
    fn m2_x14ac_rows_of_a_fixture_do_not_depend_on_history() {
        let path = format!(
            "{}/../../reference/fixtures/xlsx/poi/workbookProtection-sheet_password-2013.xlsx",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = std::fs::read(path).unwrap();
        let run = |hidden_first: bool| {
            let mut wb = Workbook::from_bytes(bytes.clone()).unwrap();
            {
                let mut w = wb.worksheet_by_index(0).unwrap();
                if hidden_first {
                    w.set_row_hidden(0, true).unwrap();
                    w.set_row_outline(0, 1).unwrap();
                } else {
                    w.set_row_outline(0, 1).unwrap();
                    w.set_row_hidden(0, true).unwrap();
                }
            }
            wb.canonicalize_rows_cols(&Default::default()).unwrap();
            wb.pkg.xml_part(PART).unwrap().serialize()
        };
        let (a, b) = (run(true), run(false));
        assert_eq!(a, b);
        let row = &a[a.find("<row r=\"1\"").unwrap()..];
        let row = &row[..row.find('>').unwrap()];
        assert!(row.find("hidden=").unwrap() < row.find("outlineLevel=").unwrap(), "{row}");
        assert!(row.find("outlineLevel=").unwrap() < row.find("x14ac:dyDescent").unwrap(), "{row}");
    }

    /// M3 (round 2): an attribute value that is a character reference to a
    /// non-Char (`&#1;`) is moved, not re-set: no panic, no error, the text kept.
    #[test]
    fn m3_a_non_char_reference_in_a_cell_attribute_is_kept_and_does_not_panic() {
        let xml = format!("{HEAD}{}{TAIL}", r#"<row r="1"><c s="0" r="A1" ph="&#1;"><v>1</v></c></row>"#);
        let mut wb = open(&xml);
        wb.edit_cell(0, at("A1"), CellOp::Number("5".into())).unwrap();
        set_s(&mut wb, [1, 0, 0], "1");
        let out = canon(&mut wb, &["A1"]);
        assert!(out.contains("<c r=\"A1\" s=\"1\" ph=\"\u{1}\">"), "{out}");
    }

    /// M3 (round 2): the same on a row; the save still works.
    #[test]
    fn m3_a_non_char_reference_in_a_row_attribute_does_not_fail_the_save() {
        let rows = r#"<row spans="&#1;" r="1"><c r="A1"><v>1</v></c></row>"#;
        let out = layout_run(rows, |w| w.set_row_hidden(0, true).unwrap());
        // (core renders a re-rendered tag's non-Char value as the raw
        // character; that is unchanged by this PR)
        let row = &out[out.find("<row").unwrap()..];
        let row = &row[..row.find('>').unwrap()];
        assert!(row.starts_with(r#"<row r="1" spans=""#) && row.ends_with(r#"" hidden="1""#), "{row:?}");
    }

    /// m1 (round 2): a Base row whose own attributes the session did not
    /// touch keeps its order, self-closing or not, when it gains cells.
    #[test]
    fn m1_a_row_that_only_gained_a_child_keeps_its_attribute_order() {
        let rows = r#"<row customHeight="1" ht="30" r="3"/>"#;
        let xml = format!("{HEAD}{rows}{TAIL}");
        let mut wb = open(&xml);
        wb.edit_cell(0, at("B3"), CellOp::Number("1".into())).unwrap();
        wb.canonicalize_rows_cols(&Default::default()).unwrap();
        let out = part(&mut wb);
        assert!(out.contains(r#"<row customHeight="1" ht="30" r="3">"#), "{out}");
    }
    /// M1 (round 3): an attribute removed and set again with the same value
    /// goes back to its Base position: the bytes equal the no-op history's.
    #[test]
    fn m1_round3_removed_and_re_added_row_attributes_return_to_the_base_order() {
        let rows = r#"<row r="1" spans="1:2" ht="20" hidden="1" customHeight="1"><c r="A1"><v>1</v></c></row>"#;
        let noop = layout_run(rows, |_| {});
        let hidden = layout_run(rows, |w| {
            w.set_row_hidden(0, false).unwrap();
            w.set_row_hidden(0, true).unwrap();
        });
        assert_eq!(hidden, noop);
        let rows = r#"<row r="1" outlineLevel="1" spans="1:2"><c r="A1"><v>1</v></c></row>"#;
        let noop = layout_run(rows, |_| {});
        let outline = layout_run(rows, |w| {
            w.set_row_outline(0, 0).unwrap();
            w.set_row_outline(0, 1).unwrap();
        });
        let tag = |x: &str| x[x.find("<row").unwrap()..].split('>').next().unwrap().to_owned();
        assert_eq!(tag(&outline), tag(&noop));
        assert_eq!(tag(&outline), r#"<row r="1" outlineLevel="1" spans="1:2""#);
    }

    /// M1 (round 3): the same on a cell's `t`.
    #[test]
    fn m1_round3_a_cell_attribute_set_again_returns_to_the_base_order() {
        let xml = format!(
            "{HEAD}{}{TAIL}",
            r#"<row r="1"><c r="A1" t="d" s="1"><v>2020-01-02T00:00:00Z</v></c></row>"#
        );
        let date = || CellOp::Date("2020-01-02T00:00:00Z".into());
        let mut a = open(&xml);
        a.edit_cell(0, at("A1"), date()).unwrap();
        let a = canon(&mut a, &["A1"]);
        let mut b = open(&xml);
        b.edit_cell(0, at("A1"), CellOp::Number("3".into())).unwrap();
        b.edit_cell(0, at("A1"), date()).unwrap();
        let b = canon(&mut b, &["A1"]);
        assert_eq!(a, b);
        assert!(a.contains(r#"<c r="A1" t="d" s="1">"#), "{a}");
    }

    /// A touched Base row whose attributes differ from the Base's goes to schema order.
    #[test]
    fn m1_round3_a_changed_base_row_goes_to_schema_order() {
        let rows = r#"<row ht="20" r="1" customHeight="1"><c r="A1"><v>1</v></c></row>"#;
        let out = layout_run(rows, |w| w.set_row_hidden(0, true).unwrap());
        assert!(out.contains(r#"<row r="1" ht="20" hidden="1" customHeight="1">"#), "{out}");
    }
}

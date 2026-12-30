//! Phase2 registries (ADR-0006): the shared-string table and the style
//! table, append-only, with byte-identical reuse of existing entries.
//!
//! Both are activated lazily by the first write that needs them. Until
//! then `sharedStrings.xml` and `styles.xml` stay exactly as Phase0/1 left
//! them (raw, or dirty-free parsed). Every write plans its registry
//! additions first (the style table on a staged clone; the shared-string
//! append after a dry-run check), and the apply step installs them in the
//! same apply phase as the cell write, under Phase1's poisoning.

pub(crate) mod dates;
pub mod format;
pub mod read;
pub mod strings;
pub mod styles;
pub mod text_memo;

use std::borrow::Cow;

use ooxml_core::name::MC_ALTERNATE_CONTENT;
use ooxml_core::{ElementSpec, LensMut, ParseOptions, QName, RawNode, XmlDocument};

use crate::error::{Error, Result};

/// The registries of one workbook (each `None` until activated).
#[derive(Clone, Debug, Default)]
pub struct Registries {
    pub(crate) strings: Option<strings::SharedStrings>,
    pub(crate) styles: Option<styles::Styles>,
}

/// Exclusive upper bounds from Microsoft's "Excel specifications and
/// limits" (ADR-0006 §5.10). The mapping onto tables is **inferred**
/// (review n10) and kept here so it can be replaced.
pub(crate) const LIMITS: &[(&str, u32)] = &[
    ("cellXfs+cellStyleXfs", 65_490),
    ("fills", 256),
    ("borders", 256),
    ("fonts", 512),
    ("custom numFmts", 200),
];

pub(crate) fn limit(table: &str) -> u32 {
    LIMITS.iter().find(|(t, _)| *t == table).map_or(u32::MAX, |(_, l)| *l)
}

/// Gives registry activation source spans for the current entry bytes.
pub(crate) fn current_document(doc: &XmlDocument) -> Result<Cow<'_, XmlDocument>> {
    if !doc.is_dirty() {
        return Ok(Cow::Borrowed(doc));
    }
    let mut options = ParseOptions::default();
    options.max_depth = doc.max_depth();
    Ok(Cow::Owned(XmlDocument::parse_with(doc.serialize().as_bytes(), &options)?))
}

/// One registry table as found at activation (ADR-0006 §2).
#[derive(Clone, Debug, Default)]
pub(crate) struct Table {
    /// Number of entries (an index-stable `mc:AlternateContent` counts as one).
    pub(crate) count: u32,
    /// Has an `mc:AlternateContent` child: appending is refused.
    pub(crate) has_ac: bool,
    /// Every index can be computed (review n9).
    pub(crate) stable: bool,
    /// Canonical bytes → smallest index, for exact-form reuse. Shared
    /// (`Arc`) so that a plan's clone of the registry is cheap and the map
    /// is copied only when the plan appends (PR #50 review M5).
    pub(crate) reuse: std::sync::Arc<std::collections::HashMap<String, u32>>,
}

impl Table {
    /// Reads `table`'s entries (`entry` QName) from `doc`.
    pub(crate) fn read(doc: &XmlDocument, table: Option<&RawNode>, entry: QName) -> Table {
        let mut t = Table { stable: true, ..Table::default() };
        let Some(node) = table else { return t };
        for child in node.elements() {
            if child.is(entry) {
                if let Some(span) = child.span() {
                    std::sync::Arc::make_mut(&mut t.reuse).entry(doc.source()[span.start..span.end()].to_owned()).or_insert(t.count);
                }
                t.count += 1;
            } else if child.is(MC_ALTERNATE_CONTENT) {
                t.has_ac = true;
                if !ac_is_index_stable(child, entry) {
                    t.stable = false;
                }
                t.count += 1;
            } else {
                t.stable = false;
            }
        }
        t
    }

    /// An index-dependent operation needs every index (review n9).
    pub(crate) fn require_stable(&self) -> Result<()> {
        if self.stable {
            Ok(())
        } else {
            Err(ooxml_core::Error::UnresolvedSibling(QName::new(crate::SML_NS, "styleSheet")).into())
        }
    }
}

/// Every branch of `ac` holds exactly one `entry` and no other element, and
/// there is a `Fallback` (ADR-0006 §2, review M4/n9).
fn ac_is_index_stable(ac: &RawNode, entry: QName) -> bool {
    let mc = ooxml_core::name::MC_NS;
    let mut has_fallback = false;
    for branch in ac.elements() {
        let local = branch.name().local();
        if branch.name().ns() != mc || !(local == "Choice" || local == "Fallback") {
            return false;
        }
        has_fallback |= local == "Fallback";
        let mut kids = branch.elements();
        if !matches!((kids.next(), kids.next()), (Some(e), None) if e.is(entry)) {
            return false;
        }
    }
    has_fallback
}

/// The canonical bytes of an entry: built by `build` under a scratch parent
/// `T` with the table's prefix, then cut out of the serialisation. The same
/// builder appends the real entry, so the bytes agree by construction.
pub(crate) fn render<T: ElementSpec>(prefix: Option<&str>, build: impl FnOnce(&mut LensMut<'_, T>) -> Result<()>) -> Result<String> {
    let (local, ns) = (T::QNAME.local, T::QNAME.ns);
    let src = match prefix {
        Some(p) => format!("<{p}:{local} xmlns:{p}=\"{ns}\"/>"),
        None => format!("<{local} xmlns=\"{ns}\"/>"),
    };
    let mut doc = XmlDocument::parse(src.as_bytes())?;
    {
        let mut lens = doc.lens_mut::<T>()?;
        build(&mut lens)?;
    }
    let s = doc.serialize();
    let open_end = s.find('>').ok_or_else(|| Error::Malformed("render".into()))? + 1;
    let close = s.rfind("</").ok_or_else(|| Error::Malformed("render".into()))?;
    Ok(s[open_end..close].to_owned())
}

/// What a sheet part holds that the registries need: the number of `c`
/// elements with `t="s"`, and the largest `s` (cell, row) or `style`
/// (column) value.
#[derive(Debug, Default)]
pub struct SheetScan {
    /// `t="s"` cells at `sheetData/row/c`, the only cells Excel reads (#721).
    pub(crate) shared: u64,
    /// `t="s"` cells anywhere else (an `extLst`, an `mc:AlternateContent` branch): not counted.
    pub(crate) shared_elsewhere: u64,
    pub(crate) max_s: Option<u32>,
}

/// The sheet parts the Phase1 census scans: worksheets, macro sheets and
/// dialog sheets (ADR-0006 review n1).
pub fn census_sheet_parts(wb: &crate::workbook::Workbook) -> Vec<String> {
    use crate::census::SheetKind;
    wb.sheets
        .iter()
        .filter(|s| matches!(s.kind, SheetKind::Worksheet | SheetKind::MacroSheet | SheetKind::DialogSheet))
        .filter_map(|s| s.part.clone())
        .collect()
}

/// [`scan_sheet`]'s `t="s"` count read from a parsed tree instead of its text (ADR-0031 §8
/// item 3): every SpreadsheetML `c` element, at any depth, whose unprefixed `t` trims to `s`. A
/// walk of the tree's nodes costs a fraction of scanning (or serializing and scanning) the text.
pub fn shared_in_tree(doc: &XmlDocument) -> Result<u64> {
    #[cfg(any(test, feature = "test-support"))]
    if TREE_COUNT_OFF.get() {
        return Ok(scan_sheet(doc.serialize().as_bytes())?.shared);
    }
    use ooxml_schema::sml;
    let mut n = 0;
    #[cfg(any(test, feature = "test-support"))]
    let mutant = crate::mutant_hooks::on(crate::mutant_hooks::Hook::TreeCountRowsOnly);
    for data in doc.root().elements().filter(|d| d.is(sml::SheetData::QNAME)) {
        for row in data.elements().filter(|r| r.is(sml::Row::QNAME)) {
            // the mutant counts no cell: it stops at the rows
            #[cfg(any(test, feature = "test-support"))]
            if mutant {
                continue;
            }
            let shared = |c: &&RawNode| c.is(sml::Cell::QNAME) && c.attr(sml::Cell::ATTR_T).is_some_and(|t| t.trim() == "s");
            n += row.elements().filter(shared).count() as u64;
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    if VERIFY_TREE_COUNT.get() {
        // the scan of a text that parsed does not fail, so the count refuses nothing new
        assert_eq!(Some(n), scan_sheet(doc.serialize().as_bytes()).map(|s| s.shared).ok(), "the tree's `t=\"s\"` count is the text scan's");
    }
    Ok(n)
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// ADR-0031 §8 item 3: every tree count is compared with a scan of the serialized text (the
    /// measurements turn it off).
    pub static VERIFY_TREE_COUNT: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// `OOXML_C2_OFF=1` in the measurements: the counts scan the (serialized) text, as before.
    pub static TREE_COUNT_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The `t="s"` count of a census sheet's current text: the walk of its tree when the census
/// walks it ([`crate::workbook::census_tree`], #655: a dirty or detached tree, or a clean one
/// parsed from this archive's entry), else a scan of its bytes. #656 U1: the registry
/// activation of a `copy_sheet` copy (a detached tree) walks it instead of serializing it.
/// The flag says whether the tree was walked (the sst activation's read counts).
pub(crate) fn shared_in_part(pkg: &ooxml_core::Package, part: &str) -> Result<(u64, bool)> {
    let Some(doc) = crate::workbook::census_tree(pkg, part) else {
        return Ok((scan_sheet(&pkg.read_part(part)?)?.shared, false));
    };
    let n = shared_in_tree(doc)?;
    #[cfg(any(test, feature = "test-support"))]
    if VERIFY_TREE_COUNT.get() {
        // the text the scan would have read (a clean tree's is its archive entry, not `serialize`)
        let text = scan_sheet(&pkg.read_part(part).expect("a parsed part reads")).map(|s| s.shared).ok();
        assert_eq!(Some(n), text, "#656 U1: the tree count of {part} is the scan of its current text");
    }
    Ok((n, true))
}

pub fn scan_sheet(xml: &[u8]) -> Result<SheetScan> {
    #[cfg(any(test, feature = "test-support"))]
    crate::read_counts::note(crate::read_counts::Read::SheetScan);
    use quick_xml::events::Event;
    use quick_xml::name::ResolveResult;
    use quick_xml::{NsReader, XmlVersion};
    let fail = |e: String| Error::Malformed(format!("cannot scan a sheet part for shared strings and styles: {e}"));
    let mut reader = NsReader::from_reader(xml);
    let mut out = SheetScan::default();
    // open elements, and how many of the outermost of them are on the root/sheetData/row path
    let (mut depth, mut on_path) = (0usize, 0usize);
    loop {
        let (ns, ev) = reader.read_resolved_event().map_err(|e| fail(e.to_string()))?;
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let sml = matches!(ns, ResolveResult::Bound(b) if b.into_inner() == crate::SML_NS);
                // compared as bytes: no allocation per element or attribute (a save's style refresh
                // scans every cell of the big sheets)
                let local = e.local_name().into_inner();
                let in_row = on_path == 3 && depth == 3;
                if matches!(ev, Event::Start(_)) {
                    let on = on_path == depth
                        && match depth {
                            0 => true,
                            1 => sml && local == "sheetData",
                            2 => sml && local == "row",
                            _ => false,
                        };
                    depth += 1;
                    if on {
                        on_path = depth;
                    }
                }
                if !sml {
                    continue;
                }
                let style_attr = match local {
                    "c" | "row" => "s",
                    "col" => "style",
                    _ => continue,
                };
                for a in e.attributes().with_checks(true) {
                    let a = a.map_err(|e| fail(e.to_string()))?;
                    if a.key.prefix().is_some() {
                        continue;
                    }
                    let k = a.key.local_name().into_inner();
                    if local == "c" && k == "t" || k == style_attr {
                        let v = a.normalized_value(XmlVersion::Implicit1_0).map_err(|e| fail(e.to_string()))?;
                        if k == "t" {
                            let n = if in_row { &mut out.shared } else { &mut out.shared_elsewhere };
                            *n += u64::from(v.trim() == "s");
                        } else if let Ok(n) = v.trim().parse::<u32>() {
                            out.max_s = out.max_s.max(Some(n));
                        }
                    }
                }
            }
            Event::End(_) => {
                on_path = on_path.min(depth - 1);
                depth -= 1;
            }
            Event::Eof => return Ok(out),
            _ => {}
        }
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl SheetScan {
    #[doc(hidden)]
    pub fn ts_shared(&self) -> u64 {
        self.shared
    }
    #[doc(hidden)]
    pub fn ts_shared_mut(&mut self) -> &mut u64 {
        &mut self.shared
    }

    #[doc(hidden)]
    pub fn ts_shared_elsewhere(&self) -> u64 {
        self.shared_elsewhere
    }
    #[doc(hidden)]
    pub fn ts_shared_elsewhere_mut(&mut self) -> &mut u64 {
        &mut self.shared_elsewhere
    }
}

// ADR-0040 D3.3: accessors for ooxml-xlsx-oracles (fields stay private).
#[cfg(feature = "test-support")]
impl Registries {
    #[doc(hidden)]
    pub fn ts_strings(&self) -> &Option<strings::SharedStrings> {
        &self.strings
    }
    #[doc(hidden)]
    pub fn ts_strings_mut(&mut self) -> &mut Option<strings::SharedStrings> {
        &mut self.strings
    }

    #[doc(hidden)]
    pub fn ts_styles(&self) -> &Option<styles::Styles> {
        &self.styles
    }
    #[doc(hidden)]
    pub fn ts_styles_mut(&mut self) -> &mut Option<styles::Styles> {
        &mut self.styles
    }
}

//! #674: a table rename re-parses the worksheets whose formulas it rewrites, from their
//! serialized text. A `col`, `row` or `c` the session had re-rendered (an edited open tag)
//! would then have the rendered text as its source: its Base spelling (quotes, spaces) and
//! its attribute-spelling preference are gone, so its saved bytes would depend on whether the
//! edit came before or after the rename. On the Journal's shadow (`CalcPolicy::Deferred`) the
//! rename puts each such node's Base open tag back in the text it parses, then sets the node's
//! attributes, their order, its dirt and its preference as they were: the tree is the one the
//! rename would leave without re-parsing that node.
//!
//! Best effort and deterministic: a node whose Base tag or attributes this cannot write back
//! (a prefixed or unknown attribute, a namespace declaration, an unreadable tag) keeps the
//! re-parsed text, and if the restored text does not parse or a write-back fails the rename
//! keeps its own re-parse. Nothing here refuses or fails the call.

use ooxml_core::{ElementSpec, ParseOptions, QName, RawNode, XmlDocument};
use ooxml_schema::sml;

use crate::canonical::source_attrs;

#[derive(Clone, Copy)]
enum Kind {
    Col,
    Row,
    Cell,
}

/// One node to restore: its item path in the re-parsed tree, the span of its open tag
/// there, the live node, and the text that replaces that open tag.
struct Restore<'a> {
    kind: Kind,
    path: Vec<usize>,
    open: (usize, usize),
    live: &'a RawNode,
    tag: String,
}

/// `parsed` (the rename's re-parse of `out`, the serialization of `live`) with the Base
/// spelling of the re-rendered `col`, `row` and `c` nodes of `live` put back.
pub(super) fn restore_base_spelling(live: &XmlDocument, parsed: XmlDocument, options: &ParseOptions) -> XmlDocument {
    let mut todo = Vec::new();
    collect(live, &parsed, &mut todo);
    if todo.is_empty() {
        return parsed;
    }
    let out = parsed.source();
    let mut text = String::with_capacity(out.len() + 64);
    let mut cursor = 0;
    for r in &todo {
        text.push_str(&out[cursor..r.open.0]);
        text.push_str(&r.tag);
        cursor = r.open.1;
    }
    text.push_str(&out[cursor..]);
    let Ok(mut doc) = XmlDocument::parse_with(text.as_bytes(), options) else {
        return parsed;
    };
    for r in &todo {
        let done = match r.kind {
            Kind::Col => write_back::<sml::Column>(&mut doc, r),
            Kind::Row => write_back::<sml::Row>(&mut doc, r),
            Kind::Cell => write_back::<sml::Cell>(&mut doc, r),
        };
        if done.is_none() {
            return parsed;
        }
    }
    doc
}

/// The nodes to restore, in document order. `live` and `parsed` have the same elements.
fn collect<'a>(live: &'a XmlDocument, parsed: &XmlDocument, todo: &mut Vec<Restore<'a>>) {
    let src = live.source();
    let mut add = |kind: Kind, n: &'a RawNode, m: &RawNode, path: Vec<usize>| {
        if let Some(r) = restore(src, kind, n, m, path) {
            todo.push(r);
        }
    };
    for ((gi, g), h) in parsed.root().indexed_elements().zip(live.root().elements()) {
        if g.name() != h.name() {
            return;
        }
        if g.is(sml::Columns::QNAME) {
            for ((ci, m), n) in g.indexed_elements().zip(h.elements()) {
                if m.is(sml::Column::QNAME) {
                    add(Kind::Col, n, m, vec![gi, ci]);
                }
            }
        } else if g.is(sml::SheetData::QNAME) {
            for ((ri, row), live_row) in g.indexed_elements().zip(h.elements()) {
                if !row.is(sml::Row::QNAME) {
                    continue;
                }
                add(Kind::Row, live_row, row, vec![gi, ri]);
                for ((ci, m), n) in row.indexed_elements().zip(live_row.elements()) {
                    if m.is(sml::Cell::QNAME) {
                        add(Kind::Cell, n, m, vec![gi, ri, ci]);
                    }
                }
            }
        }
    }
}

/// `n` (live) as `m` (re-parsed) to restore, if the rename re-rendered its open tag (as
/// `write_node` decides) and both its Base tag and its attributes can be written back.
fn restore<'a>(src: &str, kind: Kind, n: &'a RawNode, m: &RawNode, path: Vec<usize>) -> Option<Restore<'a>> {
    let base = n.span()?;
    let empty = n.children().is_empty();
    if n.name() != m.name() || !(n.own_dirty() || (base.close.is_none() && !empty)) {
        return None;
    }
    let names = match kind {
        Kind::Col => sml::Column::ATTRS,
        Kind::Row => sml::Row::ATTRS,
        Kind::Cell => sml::Cell::ATTRS,
    };
    let known = |local: &str| names.iter().any(|s| s.name.ns.is_empty() && s.name.local == local);
    let open = src.get(base.start..base.open_end)?;
    let base_names: Vec<String> = source_attrs(open)?.into_iter().map(|(name, _)| name).collect();
    let now: Vec<&str> = n.attrs().iter().map(|a| a.name().local()).collect();
    let plain = n.attrs().iter().all(|a| a.name().prefix().is_none() && a.name().ns().is_empty() && known(a.name().local()));
    let unique = |v: &[&str]| v.iter().enumerate().all(|(i, x)| !v[..i].contains(x));
    let base_refs: Vec<&str> = base_names.iter().map(String::as_str).collect();
    if !plain || !base_refs.iter().all(|x| known(x)) || !unique(&now) || !unique(&base_refs) {
        return None;
    }
    let at = m.span()?;
    // the parsed node keeps its own form: self-closing iff the rename wrote it so
    let tag = match (open.ends_with("/>"), at.close.is_none()) {
        (false, true) => format!("{open}{}", src.get(base.close?.0..base.close?.1)?),
        (true, false) => format!("{}>", &open[..open.len() - 2]),
        _ => open.to_owned(),
    };
    Some(Restore { kind, path, open: (at.start, at.open_end), live: n, tag })
}

/// Sets the attributes of the restored node at `r.path` to the live node's (values and
/// order), its own dirt, and its spelling preference. `None` on any failure.
fn write_back<E: ElementSpec>(doc: &mut XmlDocument, r: &Restore<'_>) -> Option<()> {
    let q = |local: &str| E::ATTRS.iter().find(|s| s.name.ns.is_empty() && s.name.local == local).map(|s| s.name);
    let want: Vec<(QName, &str)> = r.live.attrs().iter().map(|a| Some((q(a.name().local())?, a.value()))).collect::<Option<_>>()?;
    let mut lens = doc.lens_mut_at::<E>(&r.path).ok()?;
    let gone: Vec<QName> = lens
        .node()
        .attrs()
        .iter()
        .filter(|a| !want.iter().any(|(w, _)| w.local == a.name().local()))
        .map(|a| q(a.name().local()))
        .collect::<Option<_>>()?;
    for g in gone {
        lens.remove_attr(g).ok()?;
    }
    for (w, v) in &want {
        lens.set_attr(*w, v).ok()?;
    }
    lens.sort_attrs_by_key(|a| want.iter().position(|(w, _)| w.local == a.name().local()));
    // the rename re-rendered this tag: it stays re-rendered (one write and back marks it)
    if !lens.node().own_dirty() {
        let (w, v) = *want.first()?;
        lens.set_attr(w, &format!("{v}_")).ok()?;
        lens.set_attr(w, v).ok()?;
    }
    if r.live.preserves_attribute_spelling() {
        lens.preserve_attribute_spelling();
    }
    Some(())
}

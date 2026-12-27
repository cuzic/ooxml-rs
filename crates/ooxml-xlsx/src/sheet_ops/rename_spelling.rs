//! #674: a table rename re-parses the worksheets whose formulas it rewrites, from their
//! serialized text. A `col`, `row` or `c` the session had re-rendered (an edited open tag)
//! would then have the rendered text as its source: its Base spelling (quotes, spaces) and
//! its attribute-spelling preference are gone, so its saved bytes would depend on whether the
//! edit came before or after the rename. Under `CalcPolicy::Deferred` (the Journal's shadow,
//! or a sequential caller that chose it) the rename puts each such node's Base open tag back
//! in the text it parses, then sets the node's attributes, their order, its dirt and its
//! preference as they were: the tree is the one the rename would leave without re-parsing
//! that node.
//!
//! Best effort and deterministic: a node whose Base tag or attributes this cannot write back
//! keeps the re-parsed text. That is an unreadable Base tag, a repeated attribute, or an
//! attribute outside the schema list (prefixed such as `x14ac:dyDescent`, unknown, a
//! declaration) that is not in both the Base tag and the node with the same value. If the
//! restored text does not parse or a write-back fails, the rename keeps its own re-parse.
//! Nothing here refuses or fails the call.

use ooxml_core::{ElementSpec, ParseOptions, RawNode, XmlDocument};
use ooxml_schema::sml;

use crate::canonical::{qualified, source_attrs};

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
    // an attribute `write_back` can write: unprefixed and in the schema list
    let known = |name: &str| names.iter().any(|s| s.name.ns.is_empty() && s.name.local == name);
    let open = src.get(base.start..base.open_end)?;
    let was = source_attrs(open)?;
    let now: Vec<(String, &str)> = n.attrs().iter().map(|a| (qualified(a), a.value())).collect();
    let unique = |v: &[&str]| v.iter().enumerate().all(|(i, x)| !v[..i].contains(x));
    let now_names: Vec<&str> = now.iter().map(|(k, _)| k.as_str()).collect();
    let was_names: Vec<&str> = was.iter().map(|(k, _)| k.as_str()).collect();
    // any other attribute (prefixed such as `x14ac:dyDescent`, unknown, a declaration) is
    // left as the Base tag has it, so it must be there with the same value (PR #718 m1)
    let kept = |k: &str, v: &str| known(k) || (was.iter().any(|(w, x)| w == k && x == v) && now.iter().any(|(w, x)| w == k && *x == v));
    if !unique(&now_names)
        || !unique(&was_names)
        || !now.iter().all(|(k, v)| kept(k, v))
        || !was.iter().all(|(k, v)| kept(k, v))
        || !now_names.iter().any(|k| known(k))
    {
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
    // `restore` checked that every attribute this writes is unprefixed and in `E::ATTRS`
    let q = |name: &str| E::ATTRS.iter().find(|s| s.name.ns.is_empty() && s.name.local == name).map(|s| s.name);
    let want: Vec<(String, &str)> = r.live.attrs().iter().map(|a| (qualified(a), a.value())).collect();
    let mut lens = doc.lens_mut_at::<E>(&r.path).ok()?;
    let has: Vec<(String, String)> = lens.node().attrs().iter().map(|a| (qualified(a), a.value().to_owned())).collect();
    for (k, _) in has.iter().filter(|(k, _)| !want.iter().any(|(w, _)| w == k)) {
        lens.remove_attr(q(k)?).ok()?;
    }
    for (k, v) in want.iter().filter(|(k, v)| !has.iter().any(|(h, x)| h == k && x == v)) {
        lens.set_attr(q(k)?, v).ok()?;
    }
    lens.sort_attrs_by_key(|a| want.iter().position(|(w, _)| *w == qualified(a)));
    // the rename re-rendered this tag: it stays re-rendered. A write and back marks it;
    // `set_attr` does not check the value against the schema, so `{v}_` is taken (n1)
    if !lens.node().own_dirty() {
        let (w, v) = want.iter().find_map(|(k, v)| Some((q(k)?, *v)))?;
        lens.set_attr(w, &format!("{v}_")).ok()?;
        lens.set_attr(w, v).ok()?;
    }
    if r.live.preserves_attribute_spelling() {
        lens.preserve_attribute_spelling();
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use ooxml_core::{ParseOptions, QName, XmlDocument};
    use ooxml_schema::sml;

    use super::restore_base_spelling;

    const X14AC: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac";

    /// PR #718 m1/m3: a node with an unchanged prefixed attribute is restored; a node whose
    /// prefixed attribute the session changed is skipped and keeps the re-parsed text, and the
    /// other nodes of the part are still restored (the skip is per node, not the part's fallback).
    #[test]
    fn a_node_that_cannot_be_written_back_is_skipped_alone() {
        let text = concat!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac">"#,
            r#"<cols><col min="1" max="1" width="9"  customWidth='1'/></cols><sheetData>"#,
            r#"<row r="1"  ht='15' x14ac:dyDescent='0.25'/><row r="2"  ht='15' x14ac:dyDescent='0.25'/>"#,
            r#"</sheetData></worksheet>"#,
        );
        let mut live = XmlDocument::parse(text.as_bytes()).unwrap();
        let hidden = QName { ns: "", local: "hidden" };
        let mut col = live.lens_mut_at::<sml::Column>(&[0, 0]).unwrap();
        col.preserve_attribute_spelling();
        col.set_attr(hidden, "1").unwrap();
        let mut row1 = live.lens_mut_at::<sml::Row>(&[1, 0]).unwrap();
        row1.preserve_attribute_spelling();
        row1.set_attr(hidden, "1").unwrap();
        let mut row2 = live.lens_mut_at::<sml::Row>(&[1, 1]).unwrap();
        row2.preserve_attribute_spelling();
        row2.set_attr(QName { ns: X14AC, local: "dyDescent" }, "0.3").unwrap();
        let options = ParseOptions::default();
        let parsed = XmlDocument::parse_with(live.serialize().as_bytes(), &options).unwrap();
        let restored = restore_base_spelling(&live, parsed, &options);
        let src = restored.source();
        assert!(src.contains(r#"<col min="1" max="1" width="9"  customWidth='1'/>"#), "{src}");
        assert!(src.contains(r#"<row r="1"  ht='15' x14ac:dyDescent='0.25'/>"#), "{src}");
        // the skipped row is the re-parse of the live row's preserved rendering
        assert!(src.contains(r#"<row r="2"  ht='15' x14ac:dyDescent="0.3"/>"#), "{src}");
        let out = restored.serialize();
        assert!(out.contains(r#"<col min="1" max="1" width="9"  customWidth='1' hidden="1"/>"#), "{out}");
        assert!(out.contains(r#"<row r="1"  ht='15' x14ac:dyDescent='0.25' hidden="1"/>"#), "{out}");
        assert_eq!(out, live.serialize());
    }
}

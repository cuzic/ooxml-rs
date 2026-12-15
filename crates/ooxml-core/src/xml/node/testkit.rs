//! Random trees and edits shared by the C6 rebase oracles (Layer 2 and the
//! package). Test-only.

use std::ops::Range;
use std::sync::Arc;

use super::RawNode;
use crate::name::{QName, XName};
use crate::xml::{RawAttr, RawItem, RawText, SStr, XmlDocument, mark_path_dirty, node_at, node_at_mut};

pub(crate) const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
pub(crate) const COUNTED: &[QName] = &[QName::new("", "row"), QName::new("", "c"), QName::new("urn:x", "y"), QName::new(MC_NS, "AlternateContent")];

pub(crate) struct Rng(pub u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub(crate) fn coin(&mut self, n: u64) -> bool {
        self.next().is_multiple_of(n)
    }
}

fn gen_element(rng: &mut Rng, depth: usize, out: &mut String) {
    let names = ["row", "c", "v", "f", "x:y", "is", "t", "mc:AlternateContent"];
    let name = names[rng.below(names.len())];
    out.push('<');
    out.push_str(name);
    for i in 0..rng.below(3) {
        let q = if rng.coin(2) { '"' } else { '\'' };
        let sp = if rng.coin(5) { "  " } else { " " };
        let eq = if rng.coin(6) { " = " } else { "=" };
        let v = ["1", "A&amp;B", "x&#65;y", "a b", "&quot;q&quot;", "t\u{e9}", ""][rng.below(7)];
        out.push_str(&format!("{sp}a{i}{eq}{q}{v}{q}"));
    }
    if depth == 0 || rng.coin(4) {
        out.push_str(if rng.coin(3) { " />" } else { "/>" });
        return;
    }
    out.push_str(if rng.coin(8) { " >" } else { ">" });
    let n = rng.below(4);
    let mut last_text = false;
    for _ in 0..n {
        match rng.below(6) {
            0 if !last_text => {
                out.push_str(["t", "a &lt; b", " ", "\n  ", "x&amp;y", "\u{e9}\u{e9}"][rng.below(6)]);
                last_text = true;
            }
            1 if !last_text => {
                out.push_str("<![CDATA[a<b]]>");
                last_text = false;
            }
            2 => {
                out.push_str(if rng.coin(2) { "<!-- c -->" } else { "<?pi x?>" });
                last_text = false;
            }
            _ => {
                gen_element(rng, depth - 1, out);
                last_text = false;
            }
        }
    }
    out.push_str("</");
    out.push_str(name);
    out.push_str(if rng.coin(10) { " >" } else { ">" });
}

pub(crate) fn gen_doc(rng: &mut Rng) -> String {
    let mut body = String::new();
    for _ in 0..1 + rng.below(6) {
        gen_element(rng, 3, &mut body);
        body.push_str(if rng.coin(3) { "\n" } else { "" });
    }
    let head = if rng.coin(2) { "<?xml version=\"1.0\"?>\n" } else { "" };
    format!("{head}<root xmlns:x=\"urn:x\" xmlns:mc=\"{MC_NS}\" xmlns='urn:d'>{body}</root>\n")
}

fn all_paths(n: &RawNode, p: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    out.push(p.clone());
    for (i, c) in n.indexed_elements() {
        p.push(i);
        all_paths(c, p, out);
        p.pop();
    }
}

fn pick(rng: &mut Rng, doc: &XmlDocument) -> Vec<usize> {
    let mut v = Vec::new();
    all_paths(doc.root(), &mut Vec::new(), &mut v);
    v[rng.below(v.len())].clone()
}

fn attr(rng: &mut Rng, k: usize) -> RawAttr {
    let v = ["7", "a&b", "q\"r", "l\nm", "s<t", "\u{e9}"][rng.below(6)];
    RawAttr { name: XName::new("".into(), &format!("n{k}"), None), value: SStr::from(v) }
}

/// One random edit; the same call sequence applies to two trees of equal shape.
pub(crate) fn edit(rng: &mut Rng, doc: &mut XmlDocument, k: usize, with_odd_text: bool, safe_names: bool) {
    let p = pick(rng, doc);
    match rng.below(7) {
        0 => {
            let a = attr(rng, k);
            let n = node_at_mut(doc.root_mut(), &p);
            let plain = n.attrs.iter().position(|x| !x.name.local().starts_with("xmlns") && x.name.prefix() != Some("xmlns"));
            if let Some(i) = plain.filter(|_| rng.coin(2)) {
                let mut attrs = std::mem::take(&mut n.attrs).into_vec();
                attrs[i].value = a.value.clone();
                n.attrs = attrs.into_boxed_slice();
            } else {
                n.push_attr(a);
            }
            mark_path_dirty(doc.root_mut(), &p).mark_own_dirty();
        }
        1 => {
            // replace the children of a node by one written text
            let selfclosing = node_at(doc.root(), &p).span().is_some_and(|s| s.close.is_none());
            let text = ["new", "a<b>&c", "cr\nlf", "  ", "\u{e9}x"][rng.below(5)];
            let item = RawItem::Text(RawText::written(SStr::from(text), rng.coin(4)));
            let mut items = vec![item];
            if with_odd_text && rng.coin(2) {
                items.push(RawItem::Text(RawText::written(SStr::from(""), false)));
            }
            mark_path_dirty(doc.root_mut(), &p);
            let n = node_at_mut(doc.root_mut(), &p);
            if selfclosing {
                n.mark_own_dirty();
            }
            n.set_children(items);
        }
        2 => {
            let mut names = Vec::new();
            all_paths(doc.root(), &mut Vec::new(), &mut names);
            // `safe_names`: the parent's own name is in scope for its children
            let donor = if safe_names { node_at(doc.root(), &p).name.clone() } else { node_at(doc.root(), &names[rng.below(names.len())]).name.clone() };
            let mut node = RawNode::new_created(donor);
            if rng.coin(2) {
                node.push_attr(attr(rng, k));
            }
            if rng.coin(2) {
                node.insert_child(0, RawItem::Text(RawText::written(SStr::from("ins<"), false)));
            }
            let len = node_at(doc.root(), &p).children().len();
            let at = rng.below(len + 1);
            doc.insert_element_at(&p, at, node);
        }
        3 => {
            if p.is_empty() {
                return;
            }
            let (&last, parent_path) = p.split_last().unwrap();
            let parent = node_at(doc.root(), parent_path);
            let items = parent.children();
            let before_text = last > 0 && matches!(items[last - 1], RawItem::Text(_));
            let after_text = matches!(items.get(last + 1), Some(RawItem::Text(_)));
            if before_text && after_text && !with_odd_text {
                return;
            }
            doc.remove_element_at(&p, |_, _| false);
        }
        4 => {
            // as every format-crate caller does: the flag comes with an edit
            let n = node_at_mut(doc.root_mut(), &p);
            n.preserve_attribute_spelling();
            let a = attr(rng, k);
            let n = node_at_mut(doc.root_mut(), &p);
            if rng.coin(2) {
                n.push_attr(a);
            }
            mark_path_dirty(doc.root_mut(), &p).mark_own_dirty();
        }
        5 => {
            // a no-op "touch": own flags only, no change of content
            mark_path_dirty(doc.root_mut(), &p).mark_own_dirty();
        }
        _ => {
            if rng.coin(8) {
                mark_path_dirty(doc.root_mut(), &p).force_rerender();
            }
        }
    }
}

/// Merge adjacent text items and drop empty ones: what a reparse would show.
fn normalized(n: &RawNode) -> Vec<RawItem> {
    let mut out: Vec<RawItem> = Vec::new();
    for c in n.children() {
        match c {
            RawItem::Text(t) if t.value.is_empty() && !t.cdata => {}
            RawItem::Text(t) => {
                if let Some(RawItem::Text(prev)) = out.last_mut()
                    && !prev.cdata
                    && !t.cdata
                {
                    let mut v = prev.value().to_owned();
                    v.push_str(t.value());
                    prev.value = SStr::from(v.as_str());
                    if let (Some(a), Some(b)) = (prev.span(), t.span()) {
                        prev.span = [a.start as u32, b.end as u32];
                    }
                    continue;
                }
                out.push(c.clone());
            }
            other => out.push(other.clone()),
        }
    }
    out
}

fn span_of(t: &RawText) -> Option<Range<usize>> {
    t.span()
}

/// The raw span words of a node: offsets, flag bits and all.
fn words(n: &RawNode) -> [u32; 4] {
    [n.span.start, n.span.open_end, n.span.close_start, n.span.close_end]
}

/// Rebased tree against a fresh parse of the output, everything compared.
pub(crate) fn same_tree(a: &RawNode, b: &RawNode, at: &str) -> Result<(), String> {
    if a.name != b.name || a.attrs != b.attrs {
        return Err(format!("{at}: name/attrs {:?} vs {:?}", a.name, b.name));
    }
    if words(a) != words(b) {
        return Err(format!("{at}: span words {:?} vs {:?}", words(a), words(b)));
    }
    if a.dirty_children != 0 || a.elem_delta != 0 || a.own_dirty() || a.subtree_dirty() || a.preserves_attribute_spelling() {
        return Err(format!("{at}: dirty state kept"));
    }
    let (ca, cb) = (normalized(a), b.children());
    if ca.len() != cb.len() {
        return Err(format!("{at}: {} vs {} items", ca.len(), cb.len()));
    }
    for (i, (x, y)) in ca.iter().zip(cb).enumerate() {
        let here = format!("{at}/{i}");
        match (x, y) {
            (RawItem::Element(x), RawItem::Element(y)) => same_tree(x, y, &here)?,
            (RawItem::Text(x), RawItem::Text(y)) => {
                if x.value() != y.value() || x.cdata != y.cdata || span_of(x) != span_of(y) {
                    return Err(format!("{here}: text {:?}@{:?} vs {:?}@{:?}", x.value(), span_of(x), y.value(), span_of(y)));
                }
            }
            (RawItem::Markup(x), RawItem::Markup(y)) => {
                if x != y {
                    return Err(format!("{here}: markup"));
                }
            }
            _ => return Err(format!("{here}: item kind")),
        }
    }
    Ok(())
}

/// Does any value of the tree still borrow from `old`?
pub(crate) fn borrows(n: &RawNode, old: &Arc<str>) -> bool {
    n.attrs.iter().any(|a| a.value.is_slice_of(old))
        || n.children().iter().any(|c| match c {
            RawItem::Element(e) => borrows(e, old),
            RawItem::Text(t) => t.value.is_slice_of(old),
            RawItem::Markup(m) => m.raw.is_slice_of(old),
        })
}


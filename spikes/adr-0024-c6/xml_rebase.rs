//! ADR-0024 C6 span-walk spike, Layer 2 half (throwaway). Mounted as
//! `xml::node::spike_c6` by `#[path]` under the `spike-c6` feature, so it can see
//! `RawNode`'s private fields. The default build does not compile this file.
//!
//! `XmlDocument::rebase_serialize` is `write::serialize` plus a mutation of the
//! tree in the same walk: every node and text gets the span it occupies in the
//! output, every dirty flag is cleared, and the output becomes the document's
//! source. A clean subtree is copied from `src[span]` and then shifted by the
//! offset delta (one visit per node, no per-node write).

use std::sync::Arc;

use super::*;
use std::fmt::Write as _;
use quick_xml::{XmlVersion, events::BytesStart};
use crate::name::XName;
use crate::xml::XmlDocument;

/// What the walk touched (the spike's cost model).
#[derive(Clone, Copy, Debug, Default)]
pub struct WalkStats {
    /// Element nodes whose spans were set by a re-render.
    pub rerendered: usize,
    /// Element nodes inside clean subtrees (shifted, not re-rendered).
    pub shifted: usize,
    /// Clean subtree roots copied from the source (one memcpy each).
    pub copied_roots: usize,
    /// Bytes copied from the old source.
    pub copied_bytes: usize,
    /// Text items whose span was set.
    pub texts: usize,
    /// Output length.
    pub out_len: usize,
}

fn add(x: u32, delta: i64) -> u32 {
    let flag = x & FLAG_BIT;
    let v = (x & MAX_SPAN_OFFSET) as i64 + delta;
    debug_assert!((0..=MAX_SPAN_OFFSET as i64).contains(&v));
    flag | v as u32
}

impl RawNode {
    fn built_children(&mut self) -> Option<&mut Vec<RawItem>> {
        match &mut self.children {
            Children::Built(c) => Some(c),
            Children::Deferred(_) => None,
        }
    }

    /// Adds `delta` to every span of this clean subtree. `false` if it holds a
    /// deferred node (the spike does not support them: no product format defers).
    fn shift_subtree(&mut self, delta: i64, st: &mut WalkStats) -> bool {
        st.shifted += 1;
        if self.span.open_end & MAX_SPAN_OFFSET != 0 {
            self.span.start = add(self.span.start, delta) & MAX_SPAN_OFFSET; // and the spelling flag
            self.span.open_end = add(self.span.open_end, delta);
            if self.span.close_end & MAX_SPAN_OFFSET != 0 {
                self.span.close_start = add(self.span.close_start, delta);
                self.span.close_end = add(self.span.close_end, delta);
            }
        }
        let Some(children) = self.built_children() else { return false };
        let mut ok = true;
        for item in children {
            match item {
                RawItem::Element(n) => ok &= n.shift_subtree(delta, st),
                RawItem::Text(t) => {
                    if t.span[0] <= t.span[1] {
                        t.span = [add(t.span[0], delta), add(t.span[1], delta)];
                    }
                }
                RawItem::Markup(_) => {}
            }
        }
        ok
    }

    /// `write::write_node` that also rebuilds this node's spans (and its
    /// descendants') against `out`. `false` on a deferred node.
    fn rebase_write(&mut self, out: &mut String, src: &str, st: &mut WalkStats) -> bool {
        let old = self.span.expand();
        let new_start = out.len();
        if let Some(span) = old
            && !self.subtree_dirty()
        {
            let delta = new_start as i64 - span.start as i64;
            out.push_str(&src[span.start..span.end()]);
            st.copied_roots += 1;
            st.copied_bytes += span.end() - span.start;
            return delta == 0 || self.shift_subtree(delta, st);
        }
        if matches!(self.children, Children::Deferred(_)) {
            return false;
        }
        st.rerendered += 1;
        let empty = self.children().is_empty();
        let rerender = self.own_dirty() || old.is_none_or(|s| s.close.is_none() && !empty);
        let preserved = rerender
            && self.preserves_attribute_spelling()
            && old.is_some_and(|s| render_preserved_tag(out, &src[s.start..s.open_end], self, || empty).is_some());
        if rerender {
            if !preserved {
                render_open_tag(out, self, empty);
            }
        } else {
            let s = old.expect("a clean-tag node has a span");
            out.push_str(&src[s.start..s.open_end]);
        }
        let open_end = out.len();
        let mut ok = true;
        let children = self.built_children().expect("checked above");
        for child in children {
            match child {
                RawItem::Element(n) => ok &= n.rebase_write(out, src, st),
                RawItem::Text(t) => {
                    let start = out.len();
                    match t.span() {
                        Some(r) => out.push_str(&src[r]),
                        None if t.cdata => {
                            out.push_str("<![CDATA[");
                            out.push_str(&t.value.replace("]]>", "]]]]><![CDATA[>"));
                            out.push_str("]]>");
                        }
                        None => escape_text(out, &t.value),
                    }
                    t.span = [start as u32, out.len() as u32];
                    st.texts += 1;
                }
                RawItem::Markup(m) => out.push_str(&m.raw),
            }
        }
        let close = match old.and_then(|s| s.close) {
            Some((s, e)) if preserved || !rerender => {
                let at = out.len();
                out.push_str(&src[s..e]);
                Some((at, out.len()))
            }
            _ if rerender && !empty => {
                let at = out.len();
                let _ = write!(out, "</{}>", self.name.display());
                Some((at, out.len()))
            }
            _ => None,
        };
        // the node is now "parsed from the output"
        // the spelling preference is edit-time state (a reopened tree has none): cleared
        let ac = self.span.close_start & FLAG_BIT;
        self.span = CompactSpan {
            start: new_start as u32,
            open_end: open_end as u32,
            close_start: ac | close.map_or(0, |c| c.0 as u32),
            close_end: close.map_or(0, |c| c.1 as u32),
        };
        self.dirty_children = 0;
        self.elem_delta = 0;
        ok
    }

}

impl XmlDocument {
    /// Serializes like [`XmlDocument::serialize`] and rebases the tree on the
    /// output (spans, dirty flags, source). `None` (tree unusable) if the
    /// document holds a deferred node or the output exceeds the span limit.
    pub fn rebase_serialize(&mut self) -> Option<(Arc<str>, WalkStats)> {
        let src = self.source.clone();
        let mut st = WalkStats::default();
        let mut out = String::with_capacity(src.len() + 64);
        let span = self.root.span().expect("the root element is always parsed");
        out.push_str(&src[..span.start]);
        if !self.root.rebase_write(&mut out, &src, &mut st) {
            return None;
        }
        out.push_str(&src[span.end()..]);
        if out.len() > MAX_SPAN_OFFSET as usize {
            return None;
        }
        st.out_len = out.len();
        let new: Arc<str> = Arc::from(out);
        self.source = new.clone();
        Some((new, st))
    }
}

// ---- copied unchanged from write.rs (private there) ----
fn render_open_tag(out: &mut String, node: &RawNode, self_closing: bool) {
    let _ = write!(out, "<{}", node.name.display());
    for a in &node.attrs {
        render_attr(out, a);
    }
    out.push_str(if self_closing { "/>" } else { ">" });
}

fn render_attr(out: &mut String, attr: &RawAttr) {
    let _ = write!(out, " {}=\"", attr.name.display());
    escape_attr(out, &attr.value);
    out.push('"');
}

fn render_preserved_tag(out: &mut String, original: &str, node: &RawNode, empty: impl FnOnce() -> bool) -> Option<()> {
    let tag = original.strip_prefix('<')?.strip_suffix('>')?;
    let self_closing = tag.ends_with('/');
    let body = tag.strip_suffix('/').unwrap_or(tag);
    let name_end = body.find([' ', '\t', '\r', '\n']).unwrap_or(body.len());
    if !spells_name(&body[..name_end], &node.name) {
        return None;
    }
    let tag = BytesStart::from_content(body, name_end);
    let mut previous_end = name_end;
    let mut spellings = Vec::new();
    for attr in tag.attributes() {
        let attr = attr.ok()?;
        let key = attr.key.into_inner();
        let value_end = body.substr_range(attr.value.as_ref())?.end + 1;
        let value = attr.normalized_value(XmlVersion::Implicit1_0).ok()?;
        spellings.push((key, value, &body[previous_end..value_end]));
        previous_end = value_end;
    }

    out.push_str(&original[..name_end + 1]);
    for attr in node.attrs() {
        if let Some((_, _, spelling)) = spellings
            .iter()
            .find(|(key, value, _)| spells_name(key, &attr.name) && value.as_ref() == attr.value())
        {
            out.push_str(spelling);
        } else {
            render_attr(out, attr);
        }
    }
    out.push_str(&body[previous_end..]);
    out.push_str(if self_closing && empty() {
        "/>"
    } else {
        ">"
    });
    Some(())
}

fn spells_name(raw: &str, name: &XName) -> bool {
    match raw.split_once(':') {
        Some((prefix, local)) => name.prefix() == Some(prefix) && name.local() == local,
        None => name.prefix().is_none() && name.local() == raw,
    }
}

fn escape_text(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
}

fn escape_attr(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
}

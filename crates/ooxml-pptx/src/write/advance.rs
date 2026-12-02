//! Slide-local click and timer triggers (ADR-0026).

use std::fmt::NumBuffer;

use ooxml_core::name::{MC_ALTERNATE_CONTENT, MC_NS, PACKAGE_RELATIONSHIPS_NS, XMLNS_NS};
use ooxml_core::opc::{rels_part_name, resolve_target};
use ooxml_core::{ElementSpec, LensMut, Package, QName, RawItem, RawNode, XmlDocument};
use ooxml_schema::pml;

use super::{EditPart, SlideMut, node_at};
use crate::error::{Error, Result};
use crate::names::REL_SLIDE_LAYOUT;

const MAX_DELAY: u32 = 2_147_483_646;
const CLICK: QName = QName::new("", "advClick");
const TIME: QName = QName::new("", "advTm");
const CHOICE: QName = QName::new(MC_NS, "Choice");
const FALLBACK: QName = QName::new(MC_NS, "Fallback");
const REQUIRES: QName = QName::new("", "Requires");
const REL_SLIDE_MASTER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster";

/// The slide's click and timed advance triggers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Advance {
    /// Advance when the viewer clicks.
    pub on_click: bool,
    /// Delay in milliseconds. `None` disables the timer; zero advances immediately.
    pub after_ms: Option<u32>,
}

const DEFAULT_ADVANCE: Advance = Advance {
    on_click: true,
    after_ms: None,
};

impl SlideMut<'_> {
    /// Set both slide-local triggers atomically. A complete compatibility
    /// wrapper receives the same change in each branch.
    ///
    /// A slide with no transition requires a resolvable, transition-free
    /// layout and master. The maximum requested delay is 2,147,483,646 ms.
    pub fn set_advance(&mut self, advance: Advance) -> Result<()> {
        if advance.after_ms.is_some_and(|delay| delay > MAX_DELAY) {
            return Err(Error::ValueOutOfRange { what: "advTm" });
        }

        let root = self.doc.root();
        let Some(paths) = carrier_paths(root)? else {
            let EditPart::Package { package, name, .. } = &mut self.doc else {
                return Err(unsupported("cannot verify the slide layout and master"));
            };
            verify_ancestors(package, name)?;
            if advance != DEFAULT_ADVANCE {
                let mut staged = XmlDocument::clone(&self.doc);
                let mut slide = staged.lens_mut::<pml::Slide>()?;
                let mut transition = slide.get_or_insert::<pml::Transition>()?;
                write_pair(&mut transition, DEFAULT_ADVANCE, advance)?;
                *self.doc = staged;
            }
            return Ok(());
        };

        let mut current = None;
        for path in &paths {
            let node = node_at(root, path).expect("preflight paths describe the current slide");
            let pair = read_pair(node)?;
            if current
                .replace(pair)
                .is_some_and(|previous| pair != previous)
            {
                return Err(unsupported(
                    "transition branches disagree on advance triggers",
                ));
            }
        }
        let current = current.expect("a carrier supplies at least one transition");
        if current != advance {
            let mut staged = XmlDocument::clone(&self.doc);
            for path in paths {
                let mut transition = staged.lens_mut_at::<pml::Transition>(&path)?;
                transition.preserve_attribute_spelling();
                write_pair(&mut transition, current, advance)?;
            }
            *self.doc = staged;
        }
        Ok(())
    }
}

fn unsupported(reason: &str) -> Error {
    Error::UnsupportedContent(reason.into())
}

fn contains_transition(node: &RawNode) -> bool {
    node.is(pml::Transition::QNAME) || node.elements().any(contains_transition)
}

fn is_carrier(node: &RawNode) -> bool {
    node.is(pml::Transition::QNAME)
        || (node.is(MC_ALTERNATE_CONTENT) && node.elements().any(contains_transition))
}

fn carrier_paths(root: &RawNode) -> Result<Option<Vec<Vec<usize>>>> {
    let mut carriers = root.indexed_elements().filter(|(_, node)| is_carrier(node));
    let Some((index, node)) = carriers.next() else {
        return Ok(None);
    };
    if carriers.next().is_some() {
        return Err(unsupported("multiple slide transition carriers"));
    }
    if node.is(pml::Transition::QNAME) {
        return Ok(Some(vec![vec![index]]));
    }

    let mut paths = Vec::new();
    let scope = [root, node];
    for (branch_index, branch) in wrapper_branches(node, &scope, true)? {
        let mut children = branch.indexed_elements();
        let Some((child_index, child)) = children.next() else {
            return Err(unsupported("transition branch is empty"));
        };
        if !child.is(pml::Transition::QNAME)
            || children.next().is_some()
            || child.elements().any(contains_transition)
        {
            return Err(unsupported(
                "transition branch must contain one direct transition",
            ));
        }
        paths.push(vec![index, branch_index, child_index]);
    }
    Ok(Some(paths))
}

fn binding_exists(scope: &[&RawNode], branch: &RawNode, prefix: &str) -> bool {
    prefix == "xml"
        || std::iter::once(branch)
            .chain(scope.iter().rev().copied())
            .find_map(|node| {
                node.attrs().iter().find(|attr| {
                    attr.name().ns() == XMLNS_NS && attr.name().declared_prefix() == Some(prefix)
                })
            })
            .is_some_and(|attr| !attr.value().is_empty())
}

fn has_no_non_whitespace_text(node: &RawNode) -> bool {
    node.children().iter().all(|item| {
        !matches!(item, RawItem::Text(text) if !text.value().bytes().all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n')))
    })
}

fn wrapper_branches<'a>(
    wrapper: &'a RawNode,
    scope: &[&RawNode],
    complete: bool,
) -> Result<Vec<(usize, &'a RawNode)>> {
    if !has_no_non_whitespace_text(wrapper) {
        return Err(unsupported("alternate content wrapper contains text"));
    }
    let mut branches = Vec::new();
    let mut choice = false;
    let mut fallback = false;
    for (index, branch) in wrapper.indexed_elements() {
        if fallback || !has_no_non_whitespace_text(branch) {
            return Err(unsupported("malformed alternate content branch"));
        }
        if branch.is(CHOICE) {
            let mut prefixes = branch
                .attr(REQUIRES)
                .unwrap_or_default()
                .split_ascii_whitespace()
                .peekable();
            if prefixes.peek().is_none()
                || prefixes.any(|prefix| !binding_exists(scope, branch, prefix))
            {
                return Err(unsupported(
                    "alternate content Choice has malformed Requires",
                ));
            }
            choice = true;
        } else if branch.is(FALLBACK) && choice {
            fallback = true;
        } else {
            return Err(unsupported("invalid alternate content branch order"));
        }
        branches.push((index, branch));
    }
    if !choice || (complete && !fallback) {
        return Err(unsupported("unsupported alternate content branch set"));
    }
    Ok(branches)
}

fn verify_wrapper<'a>(wrapper: &'a RawNode, scope: &mut Vec<&'a RawNode>) -> Result<()> {
    scope.push(wrapper);
    for (_, branch) in wrapper_branches(wrapper, scope, false)? {
        scope.push(branch);
        for nested in branch
            .elements()
            .filter(|node| node.is(MC_ALTERNATE_CONTENT))
        {
            verify_wrapper(nested, scope)?;
        }
        scope.pop();
    }
    scope.pop();
    Ok(())
}

fn verify_ancestors(package: &mut Package, slide: &str) -> Result<()> {
    let layout = ancestor_target(package, slide, REL_SLIDE_LAYOUT)?;
    let master = ancestor_target(package, &layout, REL_SLIDE_MASTER)?;
    for (part, qname) in [
        (layout, pml::SlideLayout::QNAME),
        (master, pml::SlideMaster::QNAME),
    ] {
        let doc = package
            .xml_part(&part)
            .map_err(|_| unsupported("cannot read transition ancestor"))?;
        let root = doc.root();
        if !root.is(qname) || root.elements().any(is_carrier) {
            return Err(unsupported(
                "slide layout or master has a transition or wrong root",
            ));
        }
        let mut scope = vec![root];
        for wrapper in root.elements().filter(|node| node.is(MC_ALTERNATE_CONTENT)) {
            verify_wrapper(wrapper, &mut scope)?;
        }
    }
    Ok(())
}

fn ancestor_target(package: &Package, source: &str, kind: &str) -> Result<String> {
    let unavailable = || unsupported("cannot resolve a unique internal transition ancestor");
    let rels_name = rels_part_name(Some(source));
    let actual = package.part_name(&rels_name).ok_or_else(unavailable)?;
    let bytes = package.read_part(actual).map_err(|_| unavailable())?;
    let doc =
        XmlDocument::parse_with(&bytes, &package.parse_options()).map_err(|_| unavailable())?;
    let root = doc.root();
    let rel_qname = QName::new(PACKAGE_RELATIONSHIPS_NS, "Relationship");
    let id_name = QName::new("", "Id");
    let type_name = QName::new("", "Type");
    let target_name = QName::new("", "Target");
    let mode_name = QName::new("", "TargetMode");
    if !root.is(QName::new(PACKAGE_RELATIONSHIPS_NS, "Relationships"))
        || !has_no_non_whitespace_text(root)
    {
        return Err(unavailable());
    }
    let mut relations = root.elements();
    let mut target = None;
    let mut ids = std::collections::HashSet::new();
    relations.try_for_each(|node| {
        if !node.is(rel_qname)
            || !has_no_non_whitespace_text(node)
            || node.elements().next().is_some()
        {
            return Err(unavailable());
        }
        let id = node
            .attr(id_name)
            .filter(|id| !id.is_empty())
            .ok_or_else(unavailable)?;
        let relation_type = node
            .attr(type_name)
            .filter(|value| !value.is_empty())
            .ok_or_else(unavailable)?;
        let value = node
            .attr(target_name)
            .filter(|value| !value.is_empty())
            .ok_or_else(unavailable)?;
        let mode = node.attr(mode_name);
        if !ids.insert(id) || !matches!(mode, None | Some("Internal" | "External")) {
            return Err(unavailable());
        }
        if relation_type == kind && (mode == Some("External") || target.replace(value).is_some()) {
            return Err(unavailable());
        }
        Ok(())
    })?;
    let resolved = resolve_target(Some(source), target.ok_or_else(unavailable)?);
    package
        .part_name(&resolved)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn read_pair(node: &RawNode) -> Result<Advance> {
    let on_click = match node.attr(CLICK) {
        None | Some("1" | "true") => true,
        Some("0" | "false") => false,
        Some(_) => return Err(unsupported("invalid transition advClick")),
    };
    let after_ms = node
        .attr(TIME)
        .map(|value| {
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(unsupported("invalid transition advTm"));
            }
            value
                .parse()
                .map_err(|_| unsupported("invalid transition advTm"))
        })
        .transpose()?;
    Ok(Advance { on_click, after_ms })
}

fn write_pair(
    transition: &mut LensMut<'_, pml::Transition>,
    current: Advance,
    next: Advance,
) -> Result<()> {
    if current.on_click != next.on_click {
        if next.on_click {
            transition.remove_attr(CLICK)?;
        } else {
            transition.set_attr(CLICK, "0")?;
        }
    }
    if current.after_ms != next.after_ms {
        if let Some(delay) = next.after_ms {
            transition.set_attr(TIME, delay.format_into(&mut NumBuffer::new()))?;
        } else {
            transition.remove_attr(TIME)?;
        }
    }
    Ok(())
}

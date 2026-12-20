//! ADR-0009 §9. Stage the name, filter and Phase1 strips together.
use super::{Change, Keep};
use crate::defined_names::raw_defined_names;
use crate::formula::lexer::{TokKind, is_name_char, lex};
use crate::formula::precedents::{NameDef, Scope, fold};
use crate::graph::Graph;
use crate::{Error, Result, Workbook};
use ooxml_core::{ElementSpec, RawNode, XmlDocument};
use ooxml_schema::sml;
use std::collections::{BTreeMap, HashSet};

type Key = (String, Option<u32>);

fn definitions(doc: &XmlDocument) -> BTreeMap<Key, Vec<String>> {
    let mut out = BTreeMap::new();
    for (_, raw) in raw_defined_names(doc) {
        out.entry((fold(&raw.name), raw.local_id()))
            .or_insert_with(Vec::new)
            .push(raw.text);
    }
    out
}

impl Workbook {
    pub(crate) fn commit_filter_edit(
        &mut self,
        doc: XmlDocument,
        part: String,
        sheet: XmlDocument,
    ) -> Result<()> {
        self.commit_name_edit(doc, Some((part, sheet)), Keep::ALL, false)
    }

    pub(super) fn commit_name_edit(
        &mut self,
        doc: XmlDocument,
        sheet: Option<(String, XmlDocument)>,
        keep: Keep,
        print_refs: bool,
    ) -> Result<()> {
        // a refused edit leaves no record (ADR-0024 C3c)
        self.structural_calc = None;
        let before = definitions(self.pkg.xml_part(&self.workbook_part)?);
        let after = definitions(&doc);
        let changed: HashSet<_> = before
            .keys()
            .chain(after.keys())
            .filter(|k| before.get(*k) != after.get(*k))
            .collect();
        // the identity map (ADR-0031 §3): a name edit moves no sheet and stages the workbook part
        // (and `set_autofilter`'s sheet, or a sheet `invalidate` strips, which `commit` marks touched)
        let mut change = Change {
            filter_edit: sheet.is_some(),
            keep,
            narrow: Some((0..self.sheets.len()).map(Some).collect()),
            ..Change::default()
        };
        // #628 (owner 2026-12-19): print references refuse nothing they did not; this is
        // their old change (the workbook part only, no strip, no record)
        let fallback = print_refs.then(|| (doc.clone(), Change { keep: change.keep, narrow: change.narrow.clone(), ..Change::default() }));
        change.docs.insert(self.workbook_part.clone(), doc);
        change.docs.extend(sheet);
        let mut inv = None;
        if !changed.is_empty() {
            let mut names: HashSet<_> = changed.iter().map(|k| k.0.clone()).collect();
            // Follow aliases even when their only consumer is outside the census.
            let mut aliases = BTreeMap::<String, Vec<&String>>::new();
            for ((name, _), bodies) in &before {
                for body in bodies {
                    for used in references(body) {
                        aliases.entry(fold(&used)).or_default().push(name);
                    }
                }
            }
            let mut pending: Vec<_> = names.iter().cloned().collect();
            while let Some(key) = pending.pop() {
                for alias in aliases.remove(&key).unwrap_or_default() {
                    if names.insert(alias.clone()) {
                        pending.push(alias.clone());
                    }
                }
            }
            // Reuse opened trees, but do not retain every XML part in memory. Print references
            // skip the scan: it could refuse where they never did (#628 M1).
            for part in self.pkg.part_names().filter(|_| !print_refs) {
                let ct = self
                    .pkg
                    .content_type(part)
                    .unwrap_or_default()
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                if !(ct.ends_with("+xml")
                    || ct.ends_with("/xml")
                    || ct.ends_with("vmldrawing")
                    || part.ends_with(".xml"))
                {
                    continue;
                }
                let parsed;
                let doc = match self.pkg.parsed_part(part) {
                    Some(doc) => doc,
                    None => {
                        parsed = self.pkg.parse_part(part)?;
                        &parsed
                    }
                };
                check_formulas(doc.root(), part, &names, false)?;
            }

            // #628 m4: no formula can read a changed print reference (none is `Everything`
            // and none names one or an alias): skip the masked graph, keeping the empty
            // record it would give (whether the graph is built must not change the record).
            // `has_everything` cannot leave a stale value under the strip policy (the write that
            // built the graph stripped every `Everything` cache); it keeps `needs_full_calc`
            let unread = print_refs
                && self.graph.as_ref().is_some_and(|g| !g.has_everything())
                && !self.census.alive().any(|(_, c)| {
                    let text = fold(&c.text);
                    names.iter().any(|n| text.contains(n.strip_prefix("_xlnm.").unwrap_or(n)))
                });
            if unread {
                inv = Some(Default::default());
            } else {
                // Mask the changed bindings in a temporary graph. A use now
                // resolves to an unparseable definition (or an ambiguous one),
                // so Phase1 seeds it as Everything, including shared members,
                // aliases and new locals shadowing globals. Restore the original
                // graph even on refusal.
                let mut env = self.env.clone();
                for (name, local) in changed {
                    let scope = local.map_or(Scope::Global, |i| Scope::Local(i as usize));
                    env.names.push(NameDef {
                        name_lc: name.clone(),
                        scope,
                        expr: None,
                    });
                }
                let old = self.graph.replace(Graph::build(&env, &self.census));
                let result = self.invalidate(&mut change, &[], Vec::new(), &[]);
                self.graph = old;
                match (result, fallback) {
                    (Ok(result), _) => inv = Some(result),
                    (Err(_), Some((doc, old))) => {
                        change = old;
                        change.docs.insert(self.workbook_part.clone(), doc);
                    }
                    (Err(e), None) => return Err(e),
                }
            }
        }
        self.commit(change, |_, _| Ok(()))?;
        // No cell is deleted: calcChain stays and `sst_cells_removed` is 0, as for
        // `add_sheet`; a stripped `t="s"` cache is in `strips`.
        if let Some(inv) = inv {
            self.record_structural(inv, false, 0);
        }
        Ok(())
    }
}

// Outside the graph, retain possible names in opaque syntax and dynamic
// references. Ordinary formula strings are data, not name tokens.
fn references(text: &str) -> Vec<String> {
    let text = crate::escape::decode(text);
    if let Ok(tokens) = lex(&text)
        && !tokens.iter().any(|t| {
            matches!(&t.kind, TokKind::Opaque)
                || matches!(&t.kind, TokKind::Func(f) if f.eq_ignore_ascii_case("INDIRECT"))
        })
    {
        return tokens
            .into_iter()
            .filter_map(|t| match t.kind {
                TokKind::Name { name, .. } | TokKind::Func(name) => Some(name),
                _ => None,
            })
            .collect();
    }
    text.split(|c| !is_name_char(c))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn check_formulas(node: &RawNode, part: &str, names: &HashSet<String>, cell: bool) -> Result<()> {
    let check = |text: &str| {
        if let Some(name) = references(text)
            .into_iter()
            .find(|n| names.contains(&fold(n)))
        {
            return Err(Error::NameInUse {
                name,
                cell: format!("{part} <{}>", node.name().local()),
            });
        }
        Ok(())
    };
    let local = node.name().local();
    if !(cell && node.is(sml::CellFormula::QNAME))
        && (matches!(
            local,
            "f" | "formula"
                | "formula1"
                | "formula2"
                | "calculatedColumnFormula"
                | "totalsRowFormula"
                | "oldFormula"
        ) || local.starts_with("Fmla"))
    {
        check(&node.text())?;
    }
    for attr in node.attrs() {
        match attr.name().local() {
            "val" if local == "cfvo" => check(attr.value())?,
            "cell" if local == "parameter" => check(attr.value())?,
            "linkTarget" if local == "property" => check(attr.value())?,
            "linkedCell" | "listFillRange" | "textlink" | "formula" => check(attr.value())?,
            s if s.starts_with("fmla") => check(attr.value())?,
            _ => {}
        }
    }
    for child in node.elements() {
        check_formulas(child, part, names, node.is(sml::Cell::QNAME))?;
    }
    Ok(())
}

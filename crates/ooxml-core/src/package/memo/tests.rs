//! ADR-0032 G1: the revision of every part follows §2's definition after every
//! `&mut self` method of `Package`, and a source id names one text.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::*;
use crate::opc::CONTENT_TYPES_PART;
use crate::package::{PartState, Target};
use crate::xml::mutant::{Mutant, panics_with};
use crate::xml::testkit::{Rng, edit};
use crate::xml::{ParseOptions, XmlDocument};
use crate::{PartContent, PartNameRequest, RegistryPlan};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const WB: &str = "xl/workbook.xml";
const WB_RELS: &str = "xl/_rels/workbook.xml.rels";
const STYLES: &str = "xl/styles.xml";
const APP: &str = "docProps/app.xml";
const CORE: &str = "docProps/core.xml";
const REL_CUSTOM: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures").join(rel)).unwrap()
}

fn book() -> Package {
    Package::from_bytes(fixture("xlsx/poi/shared_formulas.xlsx")).unwrap()
}

/// An edit that changes the tree's bytes.
fn change(doc: &mut XmlDocument, k: usize) {
    let before = doc.serialize();
    let mut rng = Rng(k as u64 * 7919 + 1);
    for j in 0.. {
        edit(&mut rng, doc, k * 100 + j, false, true);
        if doc.serialize() != before {
            return;
        }
    }
}

/// Per part: its revision, its revision number and its current bytes.
type Snap = HashMap<String, (PartRev, u64, Vec<u8>)>;

fn snap(pkg: &Package) -> Snap {
    pkg.parts.iter().map(|p| (p.name.clone(), (pkg.part_rev(&p.name).unwrap(), p.rev.n, pkg.read_part(&p.name).unwrap()))).collect()
}

/// §2's definition: `Original(the part's entry)` exactly when `write_to`
/// raw-copies the part, and then the part's bytes are that entry's.
fn assert_definition(pkg: &Package, at: &str) {
    for p in &pkg.parts {
        let raw_copied = match &p.state {
            PartState::Raw => true,
            PartState::Parsed(d) => !d.is_dirty() && !p.detached,
            PartState::Replaced(_) => false,
        };
        let rev = pkg.part_rev(&p.name).unwrap();
        if raw_copied {
            assert_eq!(rev, PartRev::Original(SourceId::entry(pkg.archive_id, p.index)), "{at}: {}", p.name);
            assert_eq!(pkg.read_part(&p.name).unwrap(), pkg.read_original(p).unwrap(), "{at}: {}", p.name);
        } else {
            assert_eq!(rev, PartRev::Edited(p.rev.n), "{at}: {}", p.name);
            assert_ne!(p.rev.n, 0, "{at}: {} is edited without ever drawing a number", p.name);
        }
    }
}

struct Walk {
    pkg: Package,
    held: HashSet<u64>,
    walked: BTreeSet<&'static str>,
}

impl Walk {
    /// Runs one method and checks every part against the state before it:
    /// the same revision means the same bytes; a new number was never held;
    /// each target drew a new number.
    fn step(&mut self, method: &'static str, targets: &[&str], f: impl FnOnce(&mut Package)) {
        let before = snap(&self.pkg);
        f(&mut self.pkg);
        self.walked.insert(method);
        assert_definition(&self.pkg, method);
        for p in &self.pkg.parts {
            let rev = self.pkg.part_rev(&p.name).unwrap();
            match before.get(&p.name) {
                Some((rev0, n0, bytes0)) => {
                    if rev == *rev0 {
                        assert_eq!(&self.pkg.read_part(&p.name).unwrap(), bytes0, "{method}: {} changed under the same revision", p.name);
                    }
                    if p.rev.n == *n0 {
                        assert!(!targets.contains(&p.name.as_str()), "{method}: {} kept its revision number", p.name);
                    } else {
                        assert!(self.held.insert(p.rev.n), "{method}: {} drew a number held before", p.name);
                    }
                }
                None => assert!(self.held.insert(p.rev.n), "{method}: new part {} drew a number held before", p.name),
            }
        }
        for t in targets {
            assert!(self.pkg.contains(t), "{method}: {t}");
        }
    }

    /// A refused call changes nothing: revisions, numbers, bytes, output.
    fn refused(&mut self, method: &'static str, f: impl FnOnce(&mut Package) -> crate::Result<()>) {
        let before = snap(&self.pkg);
        let out = self.pkg.to_bytes().unwrap();
        assert!(f(&mut self.pkg).is_err(), "{method} should refuse");
        self.walked.insert(method);
        assert_eq!(snap(&self.pkg), before, "{method}: a refusal changed a part");
        assert_eq!(self.pkg.to_bytes().unwrap(), out, "{method}: Err ⇒ byte-identical");
    }
}

/// Every `&mut self` method of `Package` (§7), in an order that reaches each
/// kind of change. Returns the methods it called.
fn walk() -> BTreeSet<&'static str> {
    let mut w = Walk { pkg: book(), held: HashSet::new(), walked: BTreeSet::new() };
    let opts = ParseOptions::default();
    // reads
    w.step("xml_part", &[], |p| { p.xml_part(SHEET).unwrap(); });
    w.step("xml_part_with", &[], |p| { p.xml_part_with(WB, &opts).unwrap(); });
    // a borrow that edits nothing: a new number, and still `Original` (the definition decides)
    w.step("xml_part_mut", &[SHEET], |p| { p.xml_part_mut(SHEET).unwrap(); });
    assert!(matches!(w.pkg.part_rev(SHEET), Some(PartRev::Original(_))));
    w.step("xml_part_mut", &[SHEET], |p| change(p.xml_part_mut(SHEET).unwrap(), 1));
    // an edited part edited again
    w.step("xml_part_mut", &[SHEET], |p| change(p.xml_part_mut(SHEET).unwrap(), 2));
    w.step("reset_part", &[SHEET], |p| p.reset_part(SHEET).unwrap());
    assert!(matches!(w.pkg.part_rev(SHEET), Some(PartRev::Original(_))));
    w.step("release_part", &[WB], |p| assert!(p.release_part(WB)));
    w.step("set_part", &[APP], |p| p.set_part(APP, b"<Properties/>".to_vec()).unwrap());
    w.step("set_part", &[APP], |p| p.set_part(APP, b"<Properties><x/></Properties>".to_vec()).unwrap());
    w.step("set_chunk_boundaries", &[], |p| p.set_chunk_boundaries("application/xml", |_| Vec::new()));
    // the level changes no content: no part draws a number
    w.step("set_deflate_level", &[], |p| {
        let before = snap(p);
        p.set_deflate_level(1).unwrap();
        p.set_deflate_level(6).unwrap();
        assert_eq!(snap(p), before);
    });
    // `apply` with a plan of each kind
    w.step("apply", &[WB_RELS], |p| {
        let mut plan = RegistryPlan::new(p);
        plan.add_relationship(p, Some(WB), REL_CUSTOM, Target::External("https://example.invalid/a".into())).unwrap();
        p.apply(plan).unwrap();
    });
    w.step("apply", &[SHEET], |p| {
        let mut doc = p.xml_part(SHEET).unwrap().clone();
        change(&mut doc, 3);
        let mut plan = RegistryPlan::new(p);
        plan.stage_part(p, SHEET, doc).unwrap();
        p.apply(plan).unwrap();
    });
    assert!(w.pkg.is_detached(SHEET));
    // a staged clean copy of the original is not detached: `Original` again, with a new number
    w.step("apply", &[STYLES], |p| {
        let doc = p.xml_part(STYLES).unwrap().clone();
        let mut plan = RegistryPlan::new(p);
        plan.stage_part(p, STYLES, doc).unwrap();
        p.apply(plan).unwrap();
    });
    assert!(matches!(w.pkg.part_rev(STYLES), Some(PartRev::Original(_))));
    let mut added = String::new();
    w.step("apply", &[], |p| {
        let mut plan = RegistryPlan::new(p);
        added = plan.add_part(p, PartNameRequest::Numbered("customXml/item{}.xml".into()), "application/xml", PartContent::Xml(XmlDocument::parse(b"<r/>").unwrap())).unwrap();
        p.apply(plan).unwrap();
    });
    assert!(matches!(w.pkg.part_rev(&added), Some(PartRev::Edited(_))));
    w.step("apply", &[], |p| {
        let mut plan = RegistryPlan::new(p);
        plan.remove_parts(p, &[added.as_str()], &[]).unwrap();
        p.apply(plan).unwrap();
    });
    assert!(!w.pkg.contains(&added));
    // the one-step wrappers of a plan
    let mut added = String::new();
    w.step("add_part", &[], |p| {
        added = p.add_part(PartNameRequest::Numbered("customXml/item{}.xml".into()), "application/xml", PartContent::Xml(XmlDocument::parse(b"<r/>").unwrap())).unwrap();
    });
    let mut id = String::new();
    w.step("add_relationship", &[WB_RELS], |p| id = p.add_relationship(Some(WB), REL_CUSTOM, Target::Part(added.clone())).unwrap());
    w.step("set_relationship_target", &[WB_RELS], |p| p.set_relationship_target(Some(WB), &id, "styles.xml").unwrap());
    w.step("remove_relationship", &[WB_RELS], |p| p.remove_relationship(Some(WB), &id, &[REL_CUSTOM]).unwrap());
    w.step("add_default_content_type", &[CONTENT_TYPES_PART], |p| assert!(p.add_default_content_type("zzz", "application/x-zzz").unwrap()));
    w.step("set_content_type", &[CONTENT_TYPES_PART], |p| p.set_content_type(&added, "application/x-item+xml").unwrap());
    w.step("remove_part", &[], |p| drop(p.remove_part(&added, &[]).unwrap()));
    let mut added = String::new();
    w.step("add_part", &[], |p| {
        added = p.add_part(PartNameRequest::Numbered("customXml/item{}.xml".into()), "application/xml", PartContent::Xml(XmlDocument::parse(b"<r/>").unwrap())).unwrap();
    });
    w.step("remove_parts", &[], |p| drop(p.remove_parts(&[added.as_str()], &[]).unwrap()));
    w.step("add_related_part", &[WB_RELS], |p| {
        let xml = PartContent::Xml(XmlDocument::parse(b"<r/>").unwrap());
        p.add_related_part(Some(WB), REL_CUSTOM, PartNameRequest::Numbered("customXml/item{}.xml".into()), "application/xml", xml).unwrap();
    });
    // refusals change nothing
    w.refused("reset_part", |p| p.reset_part(SHEET));
    w.refused("set_part", |p| p.set_part("xl/none.xml", b"<x/>".to_vec()));
    w.refused("set_deflate_level", |p| p.set_deflate_level(10));
    // a plan and a rebase made before a change are stale
    let mut plan = RegistryPlan::new(&w.pkg);
    plan.add_relationship(&w.pkg, Some(WB), REL_CUSTOM, Target::External("https://example.invalid/c".into())).unwrap();
    let (_, rebase) = w.pkg.to_bytes_rebasable().unwrap();
    w.step("xml_part_mut", &[CORE], |p| change(p.xml_part_mut(CORE).unwrap(), 4));
    w.refused("apply", |p| p.apply(plan));
    w.refused("rebase_after_save", |p| p.rebase_after_save(rebase.unwrap()));
    // the rebase: every part `Original` under the output's id, every tree repointed
    let mut output = None;
    w.step("rebase_after_save", &[], |p| {
        let (out, rebase) = p.to_bytes_rebasable().unwrap();
        let rebase = rebase.unwrap();
        let id = rebase.archive_id();
        assert_ne!(id, p.archive_id());
        p.rebase_after_save(rebase).unwrap();
        assert_eq!(p.archive_id(), id);
        output = Some((out, id));
    });
    let (out, id) = output.unwrap();
    assert_rebased(&w.pkg, &out, id);
    w.walked
}

/// A rebased package is, in its keys, the output opened under the rebase's id.
fn assert_rebased(pkg: &Package, out: &std::sync::Arc<[u8]>, id: ArchiveId) {
    let fresh = Package::from_bytes_under(out.clone(), ParseOptions::default(), id).unwrap();
    for p in &pkg.parts {
        let rev = pkg.part_rev(&p.name).unwrap();
        assert!(matches!(rev, PartRev::Original(s) if s.archive() == id), "{}", p.name);
        assert_eq!(fresh.part_rev(&p.name), Some(rev), "{}", p.name);
        if let PartState::Parsed(d) = &p.state {
            let reparsed = fresh.parse_part(&p.name).unwrap();
            assert_eq!(d.source_id(), reparsed.source_id(), "{}", p.name);
            assert_eq!(d.source(), reparsed.source(), "{}", p.name);
        }
    }
}

/// The names of the `&mut self` methods in every `impl Package` block of the crate.
/// The `&mut self` methods of `Package` in one source file, and a naive count
/// of `&mut self` receivers in its `impl Package` blocks to check the
/// extraction against (PR #635 m2). A block starts at a line `impl … Package`
/// or `impl … for Package` (any indent, generics, `where`) and ends at the `}`
/// with the same indent; a signature runs to its `{` or `;`.
fn mut_methods_in(src: &str) -> (Vec<String>, usize) {
    fn is_package_impl(line: &str) -> bool {
        let Some(rest) = line.strip_prefix("impl") else { return false };
        let rest = rest.split(" where").next().unwrap().trim_end_matches(['{', ' ']);
        let self_ty = match rest.rsplit_once(" for ") {
            Some((_, ty)) => ty,
            // skip `impl<…>`
            None if rest.starts_with('<') => &rest[rest.find("> ").map_or(rest.len(), |i| i + 1)..],
            None => rest,
        };
        let path = self_ty.trim().split(['<', ' ', '{']).next().unwrap();
        path.rsplit("::").next() == Some("Package")
    }
    let lines: Vec<&str> = src.lines().collect();
    let (mut names, mut naive) = (Vec::new(), 0);
    let mut block_end: Option<String> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        match &block_end {
            None if is_package_impl(trimmed) => block_end = Some(format!("{indent}}}")),
            Some(close) if line == close => block_end = None,
            Some(_) if !trimmed.starts_with("//") => {
                naive += line.matches("&mut self").count() - line.matches("&mut self.").count()
                    + line.matches("self: &mut Self").count();
                if let Some(f) = trimmed.find("fn ").filter(|&f| trimmed[..f].split_whitespace().all(|w| w.starts_with("pub") || ["const", "async", "unsafe"].contains(&w))) {
                    let mut sig = String::from(&trimmed[f + 3..]);
                    let mut j = i;
                    while !sig.contains('{') && !sig.contains(';') && j + 1 < lines.len() {
                        j += 1;
                        naive += lines[j].matches("&mut self").count() - lines[j].matches("&mut self.").count()
                            + lines[j].matches("self: &mut Self").count();
                        sig.push(' ');
                        sig.push_str(lines[j].trim());
                    }
                    i = j;
                    let params = sig.split_once('(').map_or("", |(_, p)| p).trim_start();
                    if params.starts_with("&mut self") || params.starts_with("mut self: &mut Self") || params.starts_with("self: &mut Self") {
                        names.push(sig.split(['(', '<']).next().unwrap().trim().to_owned());
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    (names, naive)
}

fn package_mut_methods() -> BTreeSet<String> {
    fn files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut paths = Vec::new();
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut paths);
    let mut names = BTreeSet::new();
    // this file holds the extractor's fixture, not code
    for path in paths.into_iter().filter(|p| !p.ends_with("package/memo/tests.rs")) {
        let (found, naive) = mut_methods_in(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(found.len(), naive, "{}: the extraction missed a `&mut self` method", path.display());
        names.extend(found);
    }
    names
}

/// m2: the shapes a line-based extraction misses.
#[test]
fn the_extraction_finds_every_shape_of_mut_method() {
    let src = r#"
impl Package {
    pub fn one(&mut self) {}
    pub fn shared(&self) -> u8 { 0 }
    pub(crate) fn two(
        &mut self,
        x: u8,
    ) -> Result<()> {
        self.helper(&mut self.parts);
    }
    fn three<T>(self: &mut Self, t: T) {}
    // fn commented(&mut self) {}
}
impl<'a> Package
where
    Self: Sized,
{
    fn four(&mut self) {}
}
mod inner {
    #[cfg(test)]
    impl super::Package {
        fn by_path(&mut self) {}
    }
    impl Package {
        fn five(&mut self) {}
    }
}
impl Clone for Package {
    fn clone_from(&mut self, o: &Self) {}
}
impl From<Package> for Other {
    fn from_mut(&mut self) {}
}
impl PartView<'_> {
    fn six(&mut self) {}
}
"#;
    let (names, naive) = mut_methods_in(src);
    assert_eq!(names, ["one", "two", "three", "four", "by_path", "five", "clone_from"]);
    assert_eq!(naive, names.len());
}

/// §7: the walk reaches every `&mut self` method of `Package`; a new method
/// fails here until the walk calls it.
#[test]
fn the_walk_covers_every_mut_method_of_package() {
    let mut walked: BTreeSet<String> = walk().into_iter().map(str::to_owned).collect();
    // private helpers, reached through the methods above
    walked.extend(["ensure_parsed", "touch", "changed"].map(str::to_owned));
    assert_eq!(package_mut_methods(), walked);
}

/// Mutant: each method that changes a part without drawing a number.
#[test]
fn each_change_draws_a_revision_number() {
    for by in ["xml_part_mut", "set_part", "reset_part", "release_part", "apply: edit", "apply: staged", "apply: new"] {
        assert!(panics_with(Mutant::RevSkipped(by), || drop(walk())), "RevSkipped({by}) survives");
    }
}

/// §1: the counter is process-wide, so two forks that change the same part
/// draw different numbers, and a memo cloned with the fork is not taken for
/// the other side's content. Mutant `RevPerPackage`.
#[test]
fn forks_that_change_a_part_diverge() {
    fn run() {
        let mut a = book();
        let mut memo = PartMemo::default();
        let read = |p: PartView<'_>| p.read().unwrap();
        let mut b = a.fork();
        assert_eq!(a.part_rev(SHEET), b.part_rev(SHEET), "a fork copies the revisions");
        assert_eq!(a.archive_id(), b.archive_id());
        change(a.xml_part_mut(SHEET).unwrap(), 1);
        assert_eq!(memo.get_or_insert_with(&a, SHEET, read), Some(&a.read_part(SHEET).unwrap()));
        let mut memo_b = memo.clone();
        change(b.xml_part_mut(SHEET).unwrap(), 2);
        assert_ne!(a.part_rev(SHEET), b.part_rev(SHEET));
        assert_eq!(memo_b.get_or_insert_with(&b, SHEET, read), Some(&b.read_part(SHEET).unwrap()));
    }
    run();
    assert!(panics_with(Mutant::RevPerPackage, run), "RevPerPackage survives");
}

/// `PartMemo` recomputes after a change, and keeps its value across reads.
#[test]
fn part_memo_follows_the_revision() {
    let mut pkg = book();
    let mut memo = PartMemo::default();
    let mut calls = 0;
    let mut get = |pkg: &Package, memo: &mut PartMemo<Vec<u8>>| {
        memo.get_or_insert_with(pkg, SHEET, |p| {
            calls += 1;
            assert_eq!(p.name(), SHEET);
            p.read().unwrap()
        })
        .cloned()
    };
    let first = get(&pkg, &mut memo).unwrap();
    pkg.xml_part(SHEET).unwrap();
    assert_eq!(get(&pkg, &mut memo).unwrap(), first);
    change(pkg.xml_part_mut(SHEET).unwrap(), 1);
    let edited = get(&pkg, &mut memo).unwrap();
    assert_ne!(edited, first);
    pkg.reset_part(SHEET).unwrap();
    assert_eq!(get(&pkg, &mut memo).unwrap(), first);
    assert_eq!(calls, 3);
    assert_eq!(memo.get_or_insert_with(&pkg, "xl/none.xml", |_| Vec::new()), None);
}

/// ADR-0032 §3, owner decision 2: the same bytes opened again under their id
/// (a replay or a recover) have the same source ids and revisions; another id
/// gives other ones. Mutant `ArchiveIdIgnored`.
#[test]
fn a_replay_under_the_base_id_keeps_the_keys() {
    fn run() {
        let data: std::sync::Arc<[u8]> = fixture("xlsx/poi/shared_formulas.xlsx").into();
        let mut base = Package::from_bytes(data.clone()).unwrap();
        let id = base.archive_id();
        let mut shadow = Package::from_bytes_under(data.clone(), ParseOptions::default(), id).unwrap();
        let other = Package::from_bytes(data).unwrap();
        assert_ne!(other.archive_id(), id);
        for name in base.part_names().map(str::to_owned).collect::<Vec<_>>() {
            assert_eq!(base.part_rev(&name), shadow.part_rev(&name), "{name}");
            assert_ne!(base.part_rev(&name), other.part_rev(&name), "{name}");
        }
        assert_eq!(base.xml_part(SHEET).unwrap().source_id(), shadow.xml_part(SHEET).unwrap().source_id());
    }
    run();
    assert!(panics_with(Mutant::ArchiveIdIgnored, run), "ArchiveIdIgnored survives");
}

/// A clone keeps the source id (it shares the source text); a tree parsed
/// from other bytes, or from a part's current content that is not its
/// original entry, has a fresh one. Mutant `CloneDropsSourceId`.
#[test]
fn a_clone_keeps_the_source_id_and_other_text_gets_a_fresh_one() {
    fn run() {
        let mut pkg = book();
        let doc = pkg.xml_part(SHEET).unwrap().clone();
        let doc = &doc;
        let id = doc.source_id();
        assert_eq!(pkg.part_rev(SHEET), Some(PartRev::Original(id)));
        assert_eq!(pkg.parsed_part(SHEET).unwrap().source_id(), id);
        let copy = pkg.parsed_part(SHEET).unwrap().clone();
        assert_eq!(copy.source_id(), id);
        assert_ne!(copy.tree_id(), pkg.parsed_part(SHEET).unwrap().tree_id());
        assert_ne!(XmlDocument::parse(doc.source().as_bytes()).unwrap().source_id(), id);
        change(pkg.xml_part_mut(SHEET).unwrap(), 1);
        let tree_id = pkg.parsed_part(SHEET).unwrap().tree_id();
        change(pkg.xml_part_mut(SHEET).unwrap(), 2);
        assert_eq!(pkg.parsed_part(SHEET).unwrap().tree_id(), tree_id, "lens edits keep the tree's identity");
        assert_eq!(pkg.parsed_part(SHEET).unwrap().source_id(), id, "an edited tree keeps its source");
        assert_ne!(pkg.parse_part(SHEET).unwrap().source_id(), id, "the serialized edit is another text");
    }
    run();
    assert!(panics_with(Mutant::CloneDropsSourceId, run), "CloneDropsSourceId survives");
}

/// §1: a source id names one text. Over every fixture, with edits, a stage, a
/// replacement and a rebase, and a replay under the Base's id: every tree
/// with the same source id has the same source text, and every `Original`
/// part with that id has those bytes. Mutants `ArchiveIdKept` and
/// `SourceIdKeptOnTree` (the old id on the output's text).
#[test]
fn the_same_source_id_is_the_same_bytes() {
    fn run() {
        let mut seen: HashMap<SourceId, Vec<u8>> = HashMap::new();
        let mut note = |id: SourceId, bytes: &[u8], at: &str| {
            let had = seen.entry(id).or_insert_with(|| bytes.to_vec());
            assert!(had == bytes, "{at}: {id:?} names two texts");
        };
        let mut record = |pkg: &mut Package, at: &str| {
            for name in pkg.part_names().map(str::to_owned).collect::<Vec<_>>() {
                if let Some(PartRev::Original(id)) = pkg.part_rev(&name) {
                    note(id, &pkg.read_part(&name).unwrap(), at);
                }
                if let Ok(d) = pkg.parse_part(&name) {
                    note(d.source_id(), d.source().as_bytes(), at);
                }
                if let Some(d) = pkg.parsed_part(&name) {
                    note(d.source_id(), d.source().as_bytes(), at);
                }
            }
        };
        for path in ["xlsx/poi/shared_formulas.xlsx", "docx/poi-Headers.docx", "pptx/poi/bar-chart.pptx"] {
            let mut pkg = Package::from_bytes(fixture(path)).unwrap();
            let xml: Vec<String> = pkg.part_names().filter(|n| n.ends_with(".xml") && !n.ends_with(".rels") && *n != CONTENT_TYPES_PART).map(str::to_owned).collect();
            for n in &xml {
                pkg.xml_part(n).unwrap();
            }
            record(&mut pkg, path);
            for (k, n) in xml.iter().enumerate().take(3) {
                change(pkg.xml_part_mut(n).unwrap(), k + 1);
            }
            if let Some(n) = xml.get(3) {
                let mut doc = pkg.xml_part(n).unwrap().clone();
                change(&mut doc, 9);
                let mut plan = RegistryPlan::new(&pkg);
                plan.stage_part(&pkg, n, doc).unwrap();
                pkg.apply(plan).unwrap();
            }
            record(&mut pkg, path);
            let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
            let rebase = rebase.unwrap();
            let id = rebase.archive_id();
            pkg.rebase_after_save(rebase).unwrap();
            record(&mut pkg, path);
            let mut replay = Package::from_bytes_under(out.clone(), ParseOptions::default(), id).unwrap();
            for n in &xml {
                replay.xml_part(n).unwrap();
            }
            record(&mut replay, path);
        }
    }
    run();
    for m in [Mutant::ArchiveIdKept, Mutant::SourceIdKeptOnTree] {
        assert!(panics_with(m, run), "{m:?} survives");
    }
}

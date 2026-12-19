//! ADR-0024 C6 at the package: a saved output becomes the original without a
//! reparse, and the package is then indistinguishable from one opened from
//! that output (state, trees, and the bytes of every later save).

use std::path::{Path, PathBuf};

use super::*;
use crate::xml::mutant::{Mutant, panics_with};
use crate::xml::testkit::{Rng, edit, same_tree};
use crate::xml::{ParseOptions, RawNode, XmlDocument};
use crate::{PartContent, PartNameRequest, QName, RegistryPlan, RegistryRefusal};

fn fixtures() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x, "xlsx" | "docx" | "pptx")) {
                out.push(p);
            }
        }
    }
    let mut v = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures"), &mut v);
    v.sort();
    v
}

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures").join(rel)).unwrap()
}

/// Fixtures that are not packages (an encrypted one) are skipped.
fn open(data: &[u8]) -> Option<Package> {
    Package::from_bytes(data).ok()
}

fn editable_parts(pkg: &Package) -> Vec<String> {
    pkg.part_names()
        .filter(|n| n.ends_with(".xml") && *n != CONTENT_TYPES_PART && !is_rels_part(&normalize_part_name(n)))
        .map(str::to_owned)
        .collect()
}

/// What one round of edits did, for the counters.
#[derive(Default, Debug, Clone, Copy)]
struct Tally {
    trees: usize,
    replaced: usize,
    detached: usize,
    added: usize,
    removed: usize,
}

/// An attribute name unique across rounds (a duplicate would not parse).
fn uid(seed: u64, k: usize, j: usize) -> usize {
    ((seed >> 4) as usize % 1_000_000) * 100 + k * 10 + j
}

/// A random round of edits, deterministic in `seed` and the package's state:
/// applied to a package and to its reopened twin it does the same thing.
fn ops(pkg: &mut Package, seed: u64, tally: &mut Tally) {
    let mut rng = Rng(seed | 1);
    let names = editable_parts(pkg);
    if names.is_empty() {
        return;
    }
    for k in 0..1 + rng.below(3) {
        let name = names[rng.below(names.len())].clone();
        match rng.below(10) {
            0..=6 => {
                let mut r = Rng(rng.next() | 1);
                if let Ok(doc) = pkg.xml_part_mut(&name) {
                    for j in 0..1 + r.below(4) {
                        edit(&mut r, doc, uid(seed, k, j), false, true);
                    }
                }
            }
            7 => {
                if let Ok(mut bytes) = pkg.read_part(&name) {
                    bytes.extend_from_slice(b"<!-- r -->");
                    if XmlDocument::parse(&bytes).is_ok() && pkg.set_part(&name, bytes).is_ok() {
                        tally.replaced += 1;
                    }
                }
            }
            8 => {
                let mut r = Rng(rng.next() | 1);
                if let Ok(doc) = pkg.xml_part(&name) {
                    let mut doc = doc.clone();
                    for j in 0..1 + r.below(3) {
                        edit(&mut r, &mut doc, uid(seed, k, j), false, true);
                    }
                    let mut plan = RegistryPlan::new(pkg);
                    if plan.stage_part(pkg, &name, doc).is_ok() && pkg.apply(plan).is_ok() {
                        tally.detached += 1;
                    }
                }
            }
            _ => {
                let doc = XmlDocument::parse(b"<?xml version=\"1.0\"?>\n<r xmlns=\"urn:rebase\"><i>1</i></r>").unwrap();
                if pkg.add_part(PartNameRequest::Numbered("customXml/rebase{}.xml".into()), "application/xml", PartContent::Xml(doc)).is_ok() {
                    tally.added += 1;
                    let added: Vec<String> = pkg.part_names().filter(|n| n.starts_with("customXml/rebase")).map(str::to_owned).collect();
                    if rng.coin(2) && pkg.remove_part(&added[rng.below(added.len())], &[]).is_ok() {
                        tally.removed += 1;
                    }
                }
            }
        }
    }
}

/// `rebased` (made by `rebase_after_save` on `output`) against `reopened`
/// (opened from `output`): everything observable is equal.
fn same_package(rebased: &Package, reopened: &Package, output: &Arc<[u8]>) -> Result<(), String> {
    let archive_bytes = rebased.archive.clone().into_inner().into_inner();
    if !Arc::ptr_eq(&archive_bytes, output) {
        return Err("the original is not the one allocation the save returned".into());
    }
    let names: Vec<_> = rebased.part_names().collect();
    if names != reopened.part_names().collect::<Vec<_>>() {
        return Err("part names".into());
    }
    for (p, q) in rebased.parts.iter().zip(&reopened.parts) {
        let n = &p.name;
        if p.index != q.index || p.compression != q.compression || p.detached != q.detached || p.detached {
            return Err(format!("{n}: index/compression/detached {} {:?} {} vs {} {:?} {}", p.index, p.compression, p.detached, q.index, q.compression, q.detached));
        }
        if rebased.part_modified(n) != reopened.part_modified(n) {
            return Err(format!("{n}: modified time"));
        }
        let bytes = reopened.read_part(n).map_err(|e| e.to_string())?;
        if rebased.read_part(n).map_err(|e| e.to_string())? != bytes {
            return Err(format!("{n}: bytes"));
        }
        match &p.state {
            PartState::Replaced(_) => return Err(format!("{n}: still replaced")),
            PartState::Parsed(d) => {
                if d.is_dirty() || !d.dirty_counts_consistent() || d.source().as_bytes() != bytes {
                    return Err(format!("{n}: tree not clean or not the output's"));
                }
                let fresh = XmlDocument::parse_with(&bytes, &rebased.parse_options).map_err(|e| e.to_string())?;
                same_tree(d.root(), fresh.root(), "").map_err(|e| format!("{n}: {e}"))?;
            }
            PartState::Raw => {}
        }
    }
    if format!("{:?}", rebased.content_types) != format!("{:?}", reopened.content_types)
        || format!("{:?}", rebased.package_rels) != format!("{:?}", reopened.package_rels)
    {
        return Err("registries".into());
    }
    if !rebased.removed_names.is_empty() || !rebased.removed_rel_ids.is_empty() {
        return Err("removal history kept".into());
    }
    Ok(())
}

/// One package through `rounds` rounds of random edits, each followed by a
/// save and a rebase. Returns what was rebased.
fn run(data: &[u8], seed: u64, rounds: usize) -> Tally {
    let mut rng = Rng(seed | 1);
    let (Some(mut pkg), Some(mut reopened)) = (open(data), open(data)) else { return Tally::default() };
    let mut tally = Tally::default();
    for round in 0..rounds {
        let s = rng.next();
        ops(&mut pkg, s, &mut tally);
        ops(&mut reopened, s, &mut Tally::default());
        let expected = pkg.to_bytes().unwrap();
        assert_eq!(expected, reopened.to_bytes().unwrap(), "seed {seed} round {round}: the twins diverged");
        let before = pkg.generation();
        let (output, rebase) = pkg.to_bytes_rebasable().unwrap();
        assert_eq!(&*output, &expected[..], "seed {seed} round {round}: not the bytes of to_bytes()");
        let rebase = rebase.unwrap();
        tally.trees += rebase.parts.iter().filter(|p| matches!(p, PartPlan::Tree(_))).count();
        let olds: Vec<(usize, Arc<str>)> = rebase
            .parts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| match p {
                PartPlan::Tree(t) if t.moves_source() => Some((i, t.old_source().clone())),
                _ => None,
            })
            .collect();
        pkg.rebase_after_save(rebase).unwrap();
        for (i, old) in olds {
            // only this copy is left: the tree, its values and the plan let go
            assert_eq!(Arc::strong_count(&old), 1, "seed {seed} round {round}: {} still holds its old source", pkg.parts[i].name);
        }
        assert!(pkg.generation() > before);
        reopened = Package::from_bytes(output.clone()).unwrap();
        if let Err(e) = same_package(&pkg, &reopened, &output) {
            panic!("seed {seed} round {round}: rebased package != reopened package: {e}");
        }
        assert_eq!(pkg.to_bytes().unwrap(), &output[..], "seed {seed} round {round}: a clean rebased package saves its output");
    }
    tally
}

/// Seeds per fixture: 3 in CI; `OOXML_C6_SEEDS=20` for the by-hand run that
/// rebases more than 6,000 fixture trees.
fn seeds_per_fixture() -> u64 {
    std::env::var("OOXML_C6_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3)
}

/// The oracle: random edits (trees, replaced bytes, staged trees, added and
/// removed parts) + save + rebase + further edits + save equals reopening,
/// on every fixture of all three formats.
#[test]
fn package_rebase_equals_reopen_on_fixtures() {
    let files = fixtures();
    assert!(files.len() > 100);
    let mut total = Tally::default();
    for (i, path) in files.iter().enumerate() {
        let data = std::fs::read(path).unwrap();
        for s in 0..seeds_per_fixture() {
            let t = run(&data, (i as u64 + 1) * 1_000 + s, 3);
            total.trees += t.trees;
            total.replaced += t.replaced;
            total.detached += t.detached;
            total.added += t.added;
            total.removed += t.removed;
        }
    }
    eprintln!("package oracle: {} fixtures x {} seeds x 3 rounds: {total:?}", files.len(), seeds_per_fixture());
    assert!(total.trees >= 300 * seeds_per_fixture() as usize, "documents rebased: {}", total.trees);
    assert!(total.replaced > 50 && total.detached > 50 && total.added > 50 && total.removed > 10, "{total:?}");
}

#[test]
fn rebasable_bytes_equal_to_bytes_on_every_fixture_with_and_without_edits() {
    for (i, path) in fixtures().iter().enumerate() {
        let data = std::fs::read(path).unwrap();
        let Some(mut pkg) = open(&data) else { continue };
        for edited in [false, true] {
            if edited {
                ops(&mut pkg, i as u64 + 7, &mut Tally::default());
            }
            let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
            assert_eq!(&*out, &pkg.to_bytes().unwrap()[..], "{}", path.display());
            assert!(rebase.is_ok());
        }
    }
}

const SHEET: &str = "xl/worksheets/sheet1.xml";

fn edited_xlsx() -> Package {
    let mut pkg = Package::from_bytes(fixture("xlsx/poi/shared_formulas.xlsx")).unwrap();
    let doc = pkg.xml_part_mut(SHEET).unwrap();
    crate::xml::mark_path_dirty(doc.root_mut(), &[]).mark_own_dirty();
    let mut rng = Rng(5);
    for k in 0..4 {
        edit(&mut rng, doc, k, false, true);
    }
    pkg
}

/// Err and decline change nothing (`Err => byte-identical`).
#[test]
fn a_stale_rebase_is_refused_and_changes_nothing() {
    let mut pkg = edited_xlsx();
    let (out, first) = pkg.to_bytes_rebasable().unwrap();
    let (_, second) = pkg.to_bytes_rebasable().unwrap();
    // an edit after the save makes the first rebase stale
    pkg.xml_part_mut("xl/workbook.xml").unwrap();
    let edited = pkg.to_bytes().unwrap();
    assert_matches_err(pkg.rebase_after_save(first.unwrap()));
    assert_eq!(pkg.to_bytes().unwrap(), edited, "an Err leaves the package as it was");
    // a rebase is spent once: the generation moved
    let (out2, third) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(third.unwrap()).unwrap();
    assert_matches_err(pkg.rebase_after_save(second.unwrap()));
    assert_eq!(pkg.to_bytes().unwrap(), &out2[..]);
    // another package's rebase
    let other = edited_xlsx();
    let (_, foreign) = other.to_bytes_rebasable().unwrap();
    let before = pkg.to_bytes().unwrap();
    assert_matches_err(pkg.rebase_after_save(foreign.unwrap()));
    assert_eq!(pkg.to_bytes().unwrap(), before);
    let _ = out;
}

fn assert_matches_err(r: Result<()>) {
    std::assert_matches!(r, Err(Error::Package(m)) if m.contains("another state"));
}

/// A registry plan names parts by index: a rebase renumbers them, so a plan
/// made before it is stale after it.
#[test]
fn a_registry_plan_made_before_a_rebase_is_stale_after_it() {
    let mut pkg = edited_xlsx();
    let plan = RegistryPlan::new(&pkg);
    let (_, r) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(r.unwrap()).unwrap();
    std::assert_matches!(pkg.apply(plan), Err(Error::RegistryRefused { reason: RegistryRefusal::StalePlan, .. }));
}

/// ADR-0024 C6 decision 3: a re-rendered part with deferred elements is
/// declined; the bytes are still `to_bytes()`'s and nothing changes.
#[test]
fn a_part_with_deferred_elements_is_declined_and_the_bytes_are_still_right() {
    const DEFER: &[QName] = &[QName::new("http://schemas.openxmlformats.org/spreadsheetml/2006/main", "row")];
    let options = ParseOptions::default().with_defer(DEFER);
    let mut pkg = Package::from_bytes_with(fixture("xlsx/poi/shared_formulas.xlsx"), options).unwrap();
    let doc = pkg.xml_part_mut(SHEET).unwrap();
    fn any_deferred(n: &RawNode) -> bool {
        n.is_deferred() || n.elements().any(any_deferred)
    }
    assert!(any_deferred(doc.root()), "the fixture's rows are deferred");
    crate::xml::mark_path_dirty(doc.root_mut(), &[]).mark_own_dirty();
    let expected = pkg.to_bytes().unwrap();
    let revs = |p: &Package| p.part_names().map(|n| (p.part_rev(n), p.parsed_part(n).map(XmlDocument::source_id))).collect::<Vec<_>>();
    let (revs_before, id_before) = (revs(&pkg), pkg.archive_id());
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    assert_eq!(&*out, &expected[..]);
    let declined = rebase.unwrap_err();
    // ADR-0032 G1: a declined rebase changes no key
    assert_eq!((revs(&pkg), pkg.archive_id()), (revs_before, id_before));
    assert_eq!((declined.part.as_str(), declined.reason), (SHEET, crate::RebaseDeclineReason::DeferredNodes));
    assert_eq!(pkg.to_bytes().unwrap(), expected);
    assert!(pkg.state(SHEET) == Some(PartStateKind::Parsed { dirty: true }));
    // a package that parsed the same part without deferral rebases
    let mut plain = Package::from_bytes(fixture("xlsx/poi/shared_formulas.xlsx")).unwrap();
    crate::xml::mark_path_dirty(plain.xml_part_mut(SHEET).unwrap().root_mut(), &[]).mark_own_dirty();
    assert!(plain.to_bytes_rebasable().unwrap().1.is_ok());
}

/// Decision 2: a part re-registered by a registry plan (detached), a replaced
/// part and an added one are ordinary parts of the new original.
#[test]
fn detached_replaced_and_added_parts_become_ordinary_parts_of_the_new_original() {
    let data = fixture("xlsx/poi/shared_formulas.xlsx");
    let mut pkg = Package::from_bytes(data).unwrap();
    let mut doc = pkg.xml_part(SHEET).unwrap().clone();
    crate::xml::mark_path_dirty(doc.root_mut(), &[]).mark_own_dirty();
    let mut rng = Rng(11);
    edit(&mut rng, &mut doc, 1, false, true);
    let mut plan = RegistryPlan::new(&pkg);
    plan.stage_part(&pkg, SHEET, doc).unwrap();
    pkg.apply(plan).unwrap();
    pkg.set_part("docProps/app.xml", b"<Properties/>".to_vec()).unwrap();
    let added = pkg
        .add_part(PartNameRequest::Numbered("customXml/item{}.xml".into()), "application/xml", PartContent::Xml(XmlDocument::parse(b"<r/>").unwrap()))
        .unwrap();
    assert!(pkg.is_detached(SHEET) && pkg.is_detached(&added));
    assert_eq!(pkg.state("docProps/app.xml"), Some(PartStateKind::Replaced));
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(rebase.unwrap()).unwrap();
    for n in [SHEET, added.as_str(), "docProps/app.xml"] {
        assert!(!pkg.is_detached(n), "{n}");
    }
    assert_eq!(pkg.state("docProps/app.xml"), Some(PartStateKind::Raw));
    assert_eq!(pkg.state(SHEET), Some(PartStateKind::Parsed { dirty: false }));
    // a detached part has no original to go back to; now every part has
    pkg.reset_part(SHEET).unwrap();
    assert_eq!(pkg.read_part(SHEET).unwrap(), Package::from_bytes(out.clone()).unwrap().read_part(SHEET).unwrap());
    assert_eq!(pkg.to_bytes().unwrap(), &out[..]);
    let reopened = Package::from_bytes(out.clone()).unwrap();
    same_package(&pkg, &reopened, &out).unwrap();
}

/// Parts after a removed one move up in the zip: indexes are the output's.
#[test]
fn removing_an_original_part_renumbers_the_zip_indexes() {
    let mut pkg = edited_xlsx();
    pkg.remove_part("xl/calcChain.xml", &[crate::opc::REL_CALC_CHAIN]).unwrap();
    let (out, r) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(r.unwrap()).unwrap();
    assert!(!pkg.contains("xl/calcChain.xml"));
    same_package(&pkg, &Package::from_bytes(out.clone()).unwrap(), &out).unwrap();
    // later saves raw-copy the right entries
    assert_eq!(pkg.to_bytes().unwrap(), &out[..]);
}

/// The session's removal history is forgotten, as a fresh open has none: a
/// removed part's number is free again.
#[test]
fn numbering_after_a_rebase_is_a_reopens() {
    let mut names = [Vec::new(), Vec::new()];
    for (i, rebase) in [true, false].into_iter().enumerate() {
        let mut pkg = Package::from_bytes(fixture("xlsx/poi/shared_formulas.xlsx")).unwrap();
        let mk = || PartContent::Xml(XmlDocument::parse(b"<r/>").unwrap());
        let a = pkg.add_part(PartNameRequest::Numbered("customXml/item{}.xml".into()), "application/xml", mk()).unwrap();
        pkg.remove_part(&a, &[]).unwrap();
        if rebase {
            let (_, r) = pkg.to_bytes_rebasable().unwrap();
            pkg.rebase_after_save(r.unwrap()).unwrap();
        } else {
            pkg = Package::from_bytes(pkg.to_bytes().unwrap()).unwrap();
        }
        names[i].push(pkg.add_part(PartNameRequest::Numbered("customXml/item{}.xml".into()), "application/xml", mk()).unwrap());
    }
    assert_eq!(names[0], names[1]);
}

/// A registry part replaced wholesale is what a reopen reads.
#[test]
fn registries_are_read_from_the_output() {
    let mut pkg = Package::from_bytes(fixture("xlsx/poi/shared_formulas.xlsx")).unwrap();
    let mut ct = String::from_utf8(pkg.read_part(CONTENT_TYPES_PART).unwrap()).unwrap();
    ct = ct.replace("</Types>", "<Default Extension=\"zzz\" ContentType=\"application/x-zzz\"/></Types>");
    pkg.set_part(CONTENT_TYPES_PART, ct.into_bytes()).unwrap();
    assert!(pkg.content_type("a/b.zzz").is_none(), "as opened");
    let (out, r) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(r.unwrap()).unwrap();
    assert_eq!(pkg.content_type("a/b.zzz"), Some("application/x-zzz"));
    same_package(&pkg, &Package::from_bytes(out.clone()).unwrap(), &out).unwrap();
}

/// Review round 1, m1 of #532: a registry part that cannot be read is a
/// decline, not an `Err`: the bytes are `to_bytes()`'s, nothing changes, and
/// the caller reopens (which reports the same error).
#[test]
fn an_unreadable_registry_part_declines_and_changes_nothing() {
    for (part, why) in [(CONTENT_TYPES_PART, "content types"), ("_rels/.rels", "package relationships")] {
        let mut pkg = Package::from_bytes(fixture("xlsx/poi/shared_formulas.xlsx")).unwrap();
        pkg.set_part(part, b"not xml".to_vec()).unwrap();
        let before = pkg.to_bytes().unwrap();
        let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
        assert_eq!(&out[..], &before[..], "{why}: the bytes are still to_bytes()'s");
        let declined = rebase.unwrap_err();
        assert_eq!(declined.reason, RebaseDeclineReason::RegistryUnreadable, "{why}");
        assert_eq!(declined.part, part);
        assert_eq!(pkg.to_bytes().unwrap(), before, "{why}: nothing changed");
        assert!(Package::from_bytes(out.clone()).is_err(), "{why}: a reopen refuses it too");
    }
}

/// Review round 1, m2 of #532: a reopen refuses an output whose parts add up
/// to more than `max_package_bytes`; the rebase declines it.
#[test]
fn an_output_over_max_package_bytes_is_declined_like_a_reopen_refuses_it() {
    let data = fixture("xlsx/poi/shared_formulas.xlsx");
    let total: u64 = {
        let mut a = ZipArchive::new(Cursor::new(data.clone())).unwrap();
        (0..a.len()).map(|i| a.by_index_raw(i).unwrap().size()).sum()
    };
    let options = ParseOptions::default().with_max_package_bytes(total + 1_000);
    let mut pkg = Package::from_bytes_with(data, options).unwrap();
    // within the limit: rebased
    pkg.set_part(SHEET, b"<worksheet/>".to_vec()).unwrap();
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    Package::from_bytes_with(out.clone(), options).unwrap();
    pkg.rebase_after_save(rebase.unwrap()).unwrap();
    // over it: the same output a reopen refuses
    pkg.set_part(SHEET, vec![b' '; total as usize + 2_000]).unwrap();
    let before = pkg.to_bytes().unwrap();
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    assert_eq!(&out[..], &before[..]);
    assert_eq!(rebase.unwrap_err().reason, RebaseDeclineReason::PackageTooLarge);
    std::assert_matches!(Package::from_bytes_with(out, options), Err(Error::PackageTooLarge { .. }));
    assert_eq!(pkg.to_bytes().unwrap(), before, "a decline changes nothing");
}

/// Review round 1, M1 of #532 at the package: a lens can set the
/// attribute-spelling preference on a part that is parsed but clean, which the
/// rebase keeps as it is. A reopen has no preference, so the next edit of that
/// part must render as it does after a reopen.
#[test]
fn a_spelling_preference_on_a_clean_kept_part_does_not_survive_a_rebase() {
    clean_kept_part_spelling_case();
}

fn clean_kept_part_spelling_case() {
    use crate::xml::{RawAttr, SStr, mark_path_dirty, node_at_mut};
    let mut pkg = edited_xlsx();
    // workbook.xml: parsed, clean, flagged (no edit, so the part is kept)
    let name = "xl/workbook.xml";
    node_at_mut(pkg.xml_part_mut(name).unwrap().root_mut(), &[]).preserve_attribute_spelling();
    assert!(!pkg.xml_part(name).unwrap().is_dirty());
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(rebase.unwrap()).unwrap();
    let mut reopened = Package::from_bytes(out.clone()).unwrap();
    same_package(&pkg, &reopened, &out).unwrap();
    // and the next edit renders the same
    let mut renders = Vec::new();
    for p in [&mut pkg, &mut reopened] {
        let doc = p.xml_part_mut(name).unwrap();
        node_at_mut(doc.root_mut(), &[]).push_attr(RawAttr { name: crate::name::XName::new("".into(), "zz", None), value: SStr::from("1") });
        mark_path_dirty(doc.root_mut(), &[]).mark_own_dirty();
        renders.push(p.to_bytes().unwrap());
    }
    assert_eq!(renders[0], renders[1]);
}

/// Review round 1, n1 of #533: the rebase reads each part's compression from
/// the output. A part held with a method the writer does not use (it writes
/// Deflated unless Stored) is the case where the old value and the output's differ.
#[test]
fn a_rebased_part_has_the_compression_of_the_output() {
    let mut pkg = Package::from_bytes(fixture("xlsx/poi/shared_formulas.xlsx")).unwrap();
    pkg.set_part(SHEET, b"<worksheet/>".to_vec()).unwrap();
    let i = pkg.find(SHEET).unwrap();
    #[expect(deprecated, reason = "the only way to name a method the writer does not use")]
    let other = CompressionMethod::Unsupported(99);
    pkg.parts[i].compression = other;
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(rebase.unwrap()).unwrap();
    let reopened = Package::from_bytes(out.clone()).unwrap();
    assert_eq!(pkg.parts[i].compression, reopened.parts[i].compression);
    assert_eq!(pkg.parts[i].compression, CompressionMethod::Deflated);
    same_package(&pkg, &reopened, &out).unwrap();
}

/// The declared size of `name` in `data`'s zip.
fn entry_size(data: &[u8], name: &str) -> u64 {
    ZipArchive::new(Cursor::new(data.to_vec())).unwrap().by_name(name).unwrap().size()
}

/// ADR-0029 §4 (owner decision 4): a part the save wrote above `max_part_bytes`
/// declines with `PartTooLarge`, both a re-rendered tree and replaced bytes. The
/// bytes are `to_bytes()`'s; an open of them reads the metadata, and a read of
/// that part is refused as the decline says.
#[test]
fn a_written_part_over_max_part_bytes_is_declined_like_a_read_refuses_it() {
    use crate::xml::{RawAttr, SStr, mark_path_dirty, node_at_mut};
    let data = fixture("xlsx/poi/shared_formulas.xlsx");
    let limit = entry_size(&data, SHEET) + 10;
    let options = ParseOptions::default().with_max_part_bytes(limit);
    for tree in [true, false] {
        let mut pkg = Package::from_bytes_with(data.clone(), options).unwrap();
        if tree {
            let doc = pkg.xml_part_mut(SHEET).unwrap();
            node_at_mut(doc.root_mut(), &[]).push_attr(RawAttr { name: crate::name::XName::new("".into(), "zz", None), value: SStr::from("x".repeat(100).as_str()) });
            mark_path_dirty(doc.root_mut(), &[]).mark_own_dirty();
        } else {
            pkg.set_part(SHEET, vec![b' '; usize::try_from(limit).unwrap() + 1]).unwrap();
        }
        let before = pkg.to_bytes().unwrap();
        let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
        assert_eq!(&out[..], &before[..], "tree {tree}");
        let declined = rebase.unwrap_err();
        assert_eq!((declined.reason, declined.part.as_str()), (RebaseDeclineReason::PartTooLarge, SHEET), "tree {tree}");
        assert_eq!(pkg.to_bytes().unwrap(), before, "tree {tree}: a decline changes nothing");
        let reopened = Package::from_bytes_with(out, options).unwrap();
        std::assert_matches!(reopened.read_part(SHEET), Err(Error::PartTooLarge { part, limit: l }) if part == SHEET && l == limit);
    }
}

/// PR #629 m1: the check is the read's (`declared > limit`): a written part of exactly
/// `max_part_bytes` rebases and reads back, one byte more declines.
#[test]
fn a_written_part_of_exactly_max_part_bytes_rebases() {
    let data = fixture("xlsx/poi/shared_formulas.xlsx");
    let limit = entry_size(&data, SHEET) + 10;
    let options = ParseOptions::default().with_max_part_bytes(limit);
    let len = usize::try_from(limit).unwrap();
    let mut pkg = Package::from_bytes_with(data.clone(), options).unwrap();
    pkg.set_part(SHEET, vec![b' '; len]).unwrap();
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(rebase.expect("a part of exactly the limit rebases")).unwrap();
    assert_eq!(pkg.read_part(SHEET).unwrap().len(), len);
    assert_eq!(Package::from_bytes_with(out, options).unwrap().read_part(SHEET).unwrap().len(), len);
    let mut pkg = Package::from_bytes_with(data, options).unwrap();
    pkg.set_part(SHEET, vec![b' '; len + 1]).unwrap();
    assert_eq!(pkg.to_bytes_rebasable().unwrap().1.unwrap_err().reason, RebaseDeclineReason::PartTooLarge);
}

/// ADR-0029 round 2 M1: a part copied from the original unchanged is not checked,
/// however large: the output's copy is the original's, and opens as it did.
#[test]
fn a_copied_part_over_max_part_bytes_is_not_declined() {
    let data = fixture("xlsx/poi/shared_formulas.xlsx");
    let options = ParseOptions::default().with_max_part_bytes(entry_size(&data, SHEET) - 1);
    let mut pkg = Package::from_bytes_with(data, options).unwrap();
    pkg.set_part("docProps/app.xml", b"<Properties/>".to_vec()).unwrap();
    let (out, rebase) = pkg.to_bytes_rebasable().unwrap();
    pkg.rebase_after_save(rebase.expect("a copied part is not checked")).unwrap();
    Package::from_bytes_with(out, options).unwrap();
}

/// ADR-0029 round 2 m2: `PartTooLarge` is declined after the metadata checks, in a
/// reopen's order.
#[test]
fn a_written_part_over_the_limit_declines_after_the_metadata_checks() {
    let data = fixture("xlsx/poi/shared_formulas.xlsx");
    let total: u64 = {
        let mut a = ZipArchive::new(Cursor::new(data.clone())).unwrap();
        (0..a.len()).map(|i| a.by_index_raw(i).unwrap().size()).sum()
    };
    let big = vec![b' '; usize::try_from(total).unwrap() + 2_000];
    // Strict, with a written part above the limit
    let options = ParseOptions::default().with_max_part_bytes(entry_size(&data, SHEET) + 10);
    let mut pkg = Package::from_bytes_with(data.clone(), options).unwrap();
    let rels = String::from_utf8(pkg.read_part("_rels/.rels").unwrap()).unwrap();
    let strict = rels.replace("http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument", "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument");
    assert_ne!(strict, rels);
    pkg.set_part("_rels/.rels", strict.into_bytes()).unwrap();
    pkg.set_part(SHEET, big.clone()).unwrap();
    assert_eq!(pkg.to_bytes_rebasable().unwrap().1.unwrap_err().reason, RebaseDeclineReason::StrictPackage);
    // above `max_package_bytes`, with a written part above the part limit
    let options = options.with_max_package_bytes(total + 1_000);
    let mut pkg = Package::from_bytes_with(data, options).unwrap();
    pkg.set_part(SHEET, big).unwrap();
    assert_eq!(pkg.to_bytes_rebasable().unwrap().1.unwrap_err().reason, RebaseDeclineReason::PackageTooLarge);
}

/// Every hand mutant of the package half, with the test that kills it.
#[test]
fn package_mutants_are_killed() {
    let small = || {
        let data = fixture("xlsx/poi/shared_formulas.xlsx");
        for s in 0..6 {
            run(&data, 100 + s, 3);
        }
    };
    type Killer = Box<dyn Fn() + std::panic::RefUnwindSafe>;
    let cases: [(Mutant, &str, Killer); 13] = [
        (Mutant::OldArchiveKept, "package_rebase_equals_reopen_on_fixtures", Box::new(small)),
        (Mutant::IndexesKept, "removing_an_original_part_renumbers_the_zip_indexes", Box::new(removing_an_original_part_renumbers_the_zip_indexes)),
        (Mutant::DetachedKept, "detached_replaced_and_added_parts_become_ordinary_parts_of_the_new_original", Box::new(detached_replaced_and_added_parts_become_ordinary_parts_of_the_new_original)),
        (Mutant::ReplacedKept, "detached_replaced_and_added_parts_become_ordinary_parts_of_the_new_original", Box::new(detached_replaced_and_added_parts_become_ordinary_parts_of_the_new_original)),
        (Mutant::RemovalHistoryKept, "numbering_after_a_rebase_is_a_reopens", Box::new(numbering_after_a_rebase_is_a_reopens)),
        (Mutant::RegistriesKept, "registries_are_read_from_the_output", Box::new(registries_are_read_from_the_output)),
        (Mutant::StaleAccepted, "a_stale_rebase_is_refused_and_changes_nothing", Box::new(a_stale_rebase_is_refused_and_changes_nothing)),
        (Mutant::GenerationKept, "a_registry_plan_made_before_a_rebase_is_stale_after_it", Box::new(a_registry_plan_made_before_a_rebase_is_stale_after_it)),
        (Mutant::SpellingKeptOnKeep, "a_spelling_preference_on_a_clean_kept_part_does_not_survive_a_rebase", Box::new(clean_kept_part_spelling_case)),
        (Mutant::SpellingFlagKept, "a_spelling_preference_on_a_clean_kept_part_does_not_survive_a_rebase", Box::new(clean_kept_part_spelling_case)),
        (Mutant::SizeLimitIgnored, "an_output_over_max_package_bytes_is_declined_like_a_reopen_refuses_it", Box::new(an_output_over_max_package_bytes_is_declined_like_a_reopen_refuses_it)),
        (Mutant::CompressionKept, "a_rebased_part_has_the_compression_of_the_output", Box::new(a_rebased_part_has_the_compression_of_the_output)),
        (Mutant::PartLimitOnKeep, "a_copied_part_over_max_part_bytes_is_not_declined", Box::new(a_copied_part_over_max_part_bytes_is_not_declined)),
    ];
    for (m, killer, f) in cases {
        assert!(panics_with(m, &*f), "{m:?} survives {killer}");
    }
}

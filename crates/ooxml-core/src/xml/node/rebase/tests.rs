//! Q2 oracle of ADR-0024 C6 at Layer 2: random edits, `serialize_for_rebase` +
//! `apply_rebase`, then
//! (a) the output equals `serialize()`,
//! (b) the rebased tree equals a fresh parse of the output (names, attributes,
//!     every span, every flag and count, the census, the `AlternateContent`
//!     hint) and nothing refers to the old source (it is freed),
//! (c) the same further edits on the rebased tree and on the reparsed one
//!     serialize identically, round after round.

use std::sync::Arc;

use super::*;
use crate::xml::mutant::{Mutant, panics_with};
use crate::xml::node::testkit::{COUNTED, Rng, borrows, edit, gen_doc, same_tree};
use crate::xml::{ParseOptions, XmlDocument, mark_path_dirty};
use crate::xml::node::testkit::MC_NS;

fn options(counted: bool) -> ParseOptions {
    if counted { ParseOptions::default().with_count(COUNTED) } else { ParseOptions::default() }
}

/// One document through four rounds. Returns the rounds that rebased something.
fn run(seed: u64, with_odd_text: bool) -> usize {
    let mut rng = Rng(seed | 1);
    let src = gen_doc(&mut rng);
    let counted = rng.coin(2);
    let mut doc = XmlDocument::parse_with(src.as_bytes(), &options(counted)).unwrap_or_else(|e| panic!("generator: {e}\n{src}"));
    let mut uid = 0;
    let mut rebased = 0;
    for round in 0..4 {
        for _k in 0..1 + rng.below(8) {
            uid += 1;
            edit(&mut rng, &mut doc, uid, with_odd_text, false);
        }
        let expected = doc.serialize();
        let old = doc.source_arc().clone();
        let token = doc.token();
        let (out, plan) = doc.serialize_for_rebase().expect("rebase");
        assert_eq!(&*out, expected, "seed {seed} round {round}: output differs from serialize()");
        doc.apply_rebase(plan);
        assert!(Arc::ptr_eq(doc.source_arc(), &out), "seed {seed} round {round}: the output is not the source");
        assert!(!doc.is_dirty());
        assert!(doc.dirty_counts_consistent());
        assert_eq!(doc.serialize(), *out, "seed {seed}: a clean rebased tree must reproduce its source");
        let fresh = XmlDocument::parse_with(out.as_bytes(), &options(counted)).expect("output parses");
        if let Err(e) = same_tree(doc.root(), fresh.root(), "") {
            panic!("seed {seed} round {round}: rebased tree != reparsed tree: {e}\nsource: {src}\noutput: {out}");
        }
        assert_eq!(doc.census, fresh.census, "seed {seed} round {round}: census");
        if !Arc::ptr_eq(&old, &out) {
            rebased += 1;
            assert_ne!(doc.token(), token, "seed {seed} round {round}: the tree keeps its identity");
            assert!(!borrows(doc.root(), &old), "seed {seed} round {round}: a value still borrows from the old source");
            assert_eq!(Arc::strong_count(&old), 1, "seed {seed} round {round}: the old source is still held");
        }
        if with_odd_text {
            // byte equivalence of the next save only: edits by path need equal shapes
            continue;
        }
        // (c) the same next edits on the rebased tree and on the reparsed one
        let mut twin = fresh;
        let mut a = Rng(rng.0);
        let mut b = Rng(rng.0);
        for _k in 0..1 + rng.below(8) {
            uid += 1;
            edit(&mut a, &mut doc, uid, false, false);
            edit(&mut b, &mut twin, uid, false, false);
        }
        assert_eq!(doc.serialize(), twin.serialize(), "seed {seed} round {round}: next save differs from the reopened one");
        let _ = rng.next();
    }
    rebased
}

pub(super) fn seeds(range: std::ops::RangeInclusive<u64>, mul: u64, odd: bool) -> usize {
    range.map(|seed| run(seed.wrapping_mul(mul), odd)).sum()
}

const MUL_A: u64 = 0x9E37_79B9_7F4A_7C15;
const MUL_B: u64 = 0x2545_F491_4F6C_DD1D;

/// Oracle (a)-(c) on 4,000 documents x 4 rounds.
#[test]
fn rebase_equals_reparse() {
    let rebased = seeds(1..=4000, MUL_A, false);
    assert!(rebased > 8000, "the generator exercises the rebase ({rebased} rebased rounds)");
}

/// Empty and adjacent text items: bytes agree and the tree differs from a
/// reparse only in those items (documented in the C6 note).
#[test]
fn rebase_with_empty_and_adjacent_text_differs_only_in_tree_shape() {
    let rebased = seeds(1..=2000, MUL_B, true);
    assert!(rebased > 4000, "{rebased}");
}

#[test]
fn clean_tree_records_nothing_and_changes_nothing() {
    let doc = XmlDocument::parse(b"<a><b x='1'/></a>").unwrap();
    let (out, plan) = doc.serialize_for_rebase().unwrap();
    assert!(Arc::ptr_eq(&out, doc.source_arc()));
    let mut doc2 = doc.clone();
    let token = doc2.token();
    doc2.apply_rebase(plan);
    assert_eq!(doc2.token(), token);
    assert_eq!(doc2.serialize(), doc.serialize());
}

#[test]
fn an_edit_that_changes_nothing_keeps_the_allocation_of_the_source() {
    let mut doc = XmlDocument::parse(br#"<a><b x="1"/></a>"#).unwrap();
    mark_path_dirty(doc.root_mut(), &[0]).mark_own_dirty();
    let old = doc.source_arc().clone();
    let (out, plan) = doc.serialize_for_rebase().unwrap();
    assert_eq!(*out, *old);
    assert!(Arc::ptr_eq(&out, &old), "no second copy of an unchanged source");
    doc.apply_rebase(plan);
    assert!(!doc.is_dirty() && doc.dirty_counts_consistent());
}

/// Decision 3 (ADR-0024 C6): a tree with deferred elements is declined, and
/// declining changes nothing.
#[test]
fn deferred_elements_decline_and_nothing_changes() {
    const DEFER: &[QName] = &[QName::new("", "row")];
    let src = "<sheet><row r='1'><c/></row><row r='2'><c/></row></sheet>";
    let opts = ParseOptions::default().with_defer(DEFER);
    let mut doc = XmlDocument::parse_with(src.as_bytes(), &opts).unwrap();
    assert!(doc.has_deferred);
    mark_path_dirty(doc.root_mut(), &[0]).mark_own_dirty();
    let before = doc.serialize();
    assert_eq!(doc.serialize_for_rebase().unwrap_err(), RebaseDeclineReason::DeferredNodes);
    assert!(doc.is_dirty());
    assert_eq!(doc.serialize(), before);
    // a clean tree needs no rebase, deferred or not
    let clean = XmlDocument::parse_with(src.as_bytes(), &opts).unwrap();
    assert!(clean.serialize_for_rebase().is_ok());
    // the option alone is not a reason: nothing matched, nothing deferred
    let none = XmlDocument::parse_with(b"<sheet><c/></sheet>", &opts).unwrap();
    assert!(!none.has_deferred);
    let mut none = none;
    mark_path_dirty(none.root_mut(), &[0]).mark_own_dirty();
    assert!(none.serialize_for_rebase().is_ok());
}

/// Review round 1, M1 of #532: a lens can set the attribute-spelling preference
/// on a tree with no edits (it does not dirty the tree), the rebase does not walk
/// such a tree, and the flag used to survive it. A reopen has no flag, so the
/// next edit must render as it does after a reopen.
#[test]
fn a_spelling_preference_on_a_clean_tree_does_not_survive_a_rebase() {
    clean_tree_spelling_case();
}

fn clean_tree_spelling_case() {
    use crate::name::XName;
    use crate::xml::{RawAttr, SStr, node_at_mut};
    for defer in [false, true] {
        let src = "<a><b  x = '1'><d  z = '3'/></b><c/></a>";
        const DEFER_B: &[QName] = &[QName::new("", "b")];
        let opts = if defer { ParseOptions::default().with_defer(DEFER_B) } else { ParseOptions::default() };
        let mut doc = XmlDocument::parse_with(src.as_bytes(), &opts).unwrap();
        // the flag on b and on a descendant of b (expanding a deferred b first)
        node_at_mut(doc.root_mut(), &[0]).preserve_attribute_spelling();
        node_at_mut(doc.root_mut(), &[0, 0]).preserve_attribute_spelling();
        assert!(!doc.is_dirty());
        let (out, plan) = doc.serialize_for_rebase().unwrap();
        assert_eq!(&*out, src);
        doc.apply_rebase(plan);
        let mut twin = XmlDocument::parse_with(out.as_bytes(), &opts).unwrap();
        for d in [&mut doc, &mut twin] {
            for path in [&[0usize][..], &[0, 0]] {
                let n = node_at_mut(d.root_mut(), path);
                n.push_attr(RawAttr { name: XName::new("".into(), "y", None), value: SStr::from("2") });
                mark_path_dirty(d.root_mut(), path).mark_own_dirty();
            }
        }
        assert_eq!(doc.serialize(), twin.serialize(), "defer: {defer}");
        assert!(doc.serialize().contains("<b x=\"1\" y=\"2\">"), "{}", doc.serialize());
    }
}

/// Fixed cases (regression seeds of the review of this slice): the
/// `AlternateContent` hint of a copied subtree survives the move; the hint of
/// a re-rendered node is exact again once its `AlternateContent` child is gone.
#[test]
fn alternate_content_hint_after_a_rebase() {
    let src = format!("<r xmlns:mc=\"{MC_NS}\"><a><mc:AlternateContent/></a><b><mc:AlternateContent/></b><c/></r>");
    let mut doc = XmlDocument::parse(src.as_bytes()).unwrap();
    // b loses its AlternateContent; c is touched so that a is copied after a shift
    mark_path_dirty(doc.root_mut(), &[1]);
    doc.remove_element_at(&[1, 0], |_, _| false);
    mark_path_dirty(doc.root_mut(), &[2]).mark_own_dirty();
    let (out, plan) = doc.serialize_for_rebase().unwrap();
    assert!(node_hint(&doc, 1), "the hint is conservative before the rebase");
    doc.apply_rebase(plan);
    let fresh = XmlDocument::parse(out.as_bytes()).unwrap();
    for i in 0..3 {
        assert_eq!(node_hint(&doc, i), node_hint(&fresh, i), "child {i}");
    }
    assert!(node_hint(&doc, 0) && !node_hint(&doc, 1));
}

fn node_hint(d: &XmlDocument, i: usize) -> bool {
    d.root().children()[i].as_element().unwrap().may_have_alternate_content()
}

/// Every hand mutant of the Layer 2 half is caught by the oracle above.
#[test]
fn layer2_mutants_are_killed() {
    // M1 of review round 1: the flag on a tree the rebase does not walk
    assert!(panics_with(Mutant::SpellingFlagKept, clean_tree_spelling_case), "SpellingFlagKept survives the clean-tree case");
    for (m, killer) in [
        (Mutant::TextNotShifted, "rebase_equals_reparse"),
        (Mutant::CloseNotShifted, "rebase_equals_reparse"),
        (Mutant::ShiftSkipped, "rebase_equals_reparse"),
        (Mutant::AttrsNotRelocated, "rebase_equals_reparse"),
        (Mutant::OldSourceKept, "rebase_equals_reparse"),
        (Mutant::DirtyCountKept, "rebase_equals_reparse"),
        (Mutant::SpellingFlagKept, "rebase_equals_reparse"),
        (Mutant::AcHintKept, "rebase_equals_reparse"),
        (Mutant::SourceNotSwapped, "rebase_equals_reparse"),
        (Mutant::CensusKept, "rebase_equals_reparse"),
        (Mutant::TokenKept, "rebase_equals_reparse"),
    ] {
        assert!(panics_with(m, || {
            seeds(1..=300, MUL_A, false);
        }), "{m:?} survives {killer}");
    }
}

/// Cost of the recording and the swap on a `large_workbook`-shaped sheet (ADR-0024
/// §7.3: columns A-J numbers, K a formula with its cached value; 2,000 cell
/// edits). Release, median of 3:
/// `OOXML_C6_ROWS=10000 cargo test -p ooxml-core --release --lib measure_rebase_cost -- --ignored --nocapture`
#[test]
#[ignore = "measurement"]
fn measure_rebase_cost() {
    use std::time::Instant;
    let rows: usize = std::env::var("OOXML_C6_ROWS").ok().and_then(|v| v.parse().ok()).unwrap_or(10_000);
    let mut src = String::from("<?xml version=\"1.0\"?>\n<worksheet xmlns=\"urn:s\"><sheetData>");
    for r in 1..=rows {
        src.push_str(&format!("<row r=\"{r}\">"));
        for (c, col) in "ABCDEFGHIJ".chars().enumerate() {
            src.push_str(&format!("<c r=\"{col}{r}\"><v>{}</v></c>", r * 10 + c));
        }
        src.push_str(&format!("<c r=\"K{r}\"><f>A{r}*2</f><v>{}</v></c></row>", r * 20));
    }
    src.push_str("</sheetData></worksheet>");
    let mut base = XmlDocument::parse(src.as_bytes()).unwrap();
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for _ in 0..2000 {
        let (row, col) = (rng.below(rows), rng.below(10));
        let path = [0, row, col, 0];
        mark_path_dirty(base.root_mut(), &path);
        crate::xml::node_at_mut(base.root_mut(), &path).set_children(vec![RawItem::Text(crate::xml::RawText::written(crate::xml::SStr::from("12345"), false))]);
    }
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[1]
    };
    let (mut plain, mut record, mut swap) = (vec![], vec![], vec![]);
    let mut recs = 0;
    for _ in 0..3 {
        let a = base.clone();
        let t = Instant::now();
        let out = a.serialize();
        plain.push(t.elapsed().as_secs_f64() * 1e3);
        let mut b = base.clone();
        let t = Instant::now();
        let (o, plan) = b.serialize_for_rebase().unwrap();
        record.push(t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(*o, out);
        recs = plan.recs.len();
        let t = Instant::now();
        b.apply_rebase(plan);
        swap.push(t.elapsed().as_secs_f64() * 1e3);
    }
    eprintln!(
        "rows {rows}: serialize {:.1} ms, serialize_for_rebase {:.1} ms, apply_rebase {:.1} ms; {} records x {} bytes",
        median(plain),
        median(record),
        median(swap),
        recs,
        size_of::<Rec>(),
    );
}

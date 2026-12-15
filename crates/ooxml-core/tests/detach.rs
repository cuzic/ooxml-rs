//! `Lens::detach_as` / `LensMut::insert_detached[_by]` (ADR-0002
//! post-acceptance note "detach/insert") with small hand-written specs:
//! renaming through `SameType`, `skip`, refusals before any change, prefix
//! re-selection at the destination, slot placement, dirty duties and
//! T2-style locality (the output is the input plus exactly one insertion).

use std::assert_matches;

use ooxml_core::{
    ChildOf, Content, DetachRefusal, Detachable, ElementSpec, Error, Lens, ParseOptions, QName, SameType, Slot, Wildcard, XmlDocument,
};

const NS: &str = "urn:t";
const fn q(l: &'static str) -> QName {
    QName::new(NS, l)
}
const fn one(n: &'static [QName]) -> Slot {
    Slot { names: n, wildcard: None, max_each: Some(1), max_total: Some(1) }
}
const fn many(n: &'static [QName]) -> Slot {
    Slot { names: n, wildcard: None, max_each: None, max_total: None }
}
const ANY: Slot = Slot { names: &[], wildcard: Some(Wildcard::Any), max_each: None, max_total: None };

macro_rules! spec {
    ($t:ident, $l:literal, $content:expr) => {
        #[derive(Debug)]
        enum $t {}
        impl ElementSpec for $t {
            const QNAME: QName = q($l);
            const SDK_NAME: &'static str = concat!("t:", $l);
            const ATTRS: &'static [ooxml_core::AttrSpec] = &[];
            const CONTENT: Content = $content;
        }
    };
}

// <p> : pPr? r* end?      <r> : rPr? t      rPr / end : any*
spec!(P, "p", Content::Slots(&[one(&[q("pPr")]), many(&[q("r")]), one(&[q("end")])]));
spec!(R, "r", Content::Slots(&[one(&[q("rPr")]), one(&[q("t")])]));
spec!(RPr, "rPr", Content::Slots(&[ANY]));
spec!(End, "end", Content::Slots(&[ANY]));
impl ChildOf<P> for R {}
impl ChildOf<P> for End {}
impl ChildOf<R> for RPr {}
// like a:endParaRPr / a:rPr (both a:CT_TextCharacterProperties)
impl SameType<RPr> for End {}
impl SameType<End> for RPr {}
// Hand-written opt-in (tests only; see `Detachable`'s seal). RPr lists one
// unique attribute, like the generated a:rPr (smtId).
const UNIQUE: &[ooxml_core::UniqueAttr] = &[
    ooxml_core::UniqueAttr { element: q("rPr"), attr: QName::new("", "uid"), default: Some("0") },
    ooxml_core::UniqueAttr { element: q("end"), attr: QName::new("", "uid"), default: Some("0") },
];
impl ooxml_core::schema::__private::Sealed for RPr {}
impl ooxml_core::schema::__private::Sealed for End {}
impl ooxml_core::schema::__private::Sealed for R {}
impl Detachable for RPr {
    const UNIQUE_ATTRS: &'static [ooxml_core::UniqueAttr] = UNIQUE;
}
impl Detachable for End {
    const UNIQUE_ATTRS: &'static [ooxml_core::UniqueAttr] = UNIQUE;
}
impl Detachable for R {
    const UNIQUE_ATTRS: &'static [ooxml_core::UniqueAttr] = UNIQUE;
}

fn doc(s: &str) -> XmlDocument {
    XmlDocument::parse(s.as_bytes()).unwrap()
}

/// T2-style locality: `after` is `before` with exactly `inserted` added at
/// one offset; returns that offset.
fn pure_insertion(before: &str, after: &str, inserted: &str) -> usize {
    assert_eq!(after.len(), before.len() + inserted.len(), "\nbefore: {before}\nafter:  {after}");
    let at = before.bytes().zip(after.bytes()).position(|(a, b)| a != b).unwrap_or(before.len());
    // the insertion may be ambiguous by a few bytes when its edges repeat; find one that fits
    let fits = |k: usize| after[..k] == before[..k] && &after[k..k + inserted.len()] == inserted && after[k + inserted.len()..] == before[k..];
    (at.saturating_sub(inserted.len())..=at).find(|&k| after.is_char_boundary(k) && fits(k)).unwrap_or_else(|| {
        panic!("not a pure insertion of {inserted:?}\nbefore: {before}\nafter:  {after}")
    })
}

const SRC: &str = concat!(
    r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
    r#"<x:r><x:rPr b="1" y:k="v" xml:lang="en"><x:fill><x:c v="1"/></x:fill><!--keep--><x:link r:id="rId1"/><y:ext>t &amp; u</y:ext></x:rPr><x:t>a</x:t></x:r>"#,
    r#"<x:r><x:t>b</x:t></x:r>"#,
    r#"<x:end sz="2"><x:fill/></x:end>"#,
    r#"</x:p>"#
);

fn first_rpr(d: &XmlDocument) -> Lens<'_, RPr> {
    d.lens::<P>().unwrap().children::<R>().next().unwrap().child::<RPr>().unwrap()
}

#[test]
fn copy_into_another_run_is_a_pure_insertion() {
    let mut d = doc(SRC);
    let copy = first_rpr(&d).detach_as::<RPr>(&[q("link")]).unwrap();
    assert!(copy.raw().name().prefix().is_none(), "a detached copy carries no prefixes");
    let mut p = d.lens_mut::<P>().unwrap();
    let mut r = p.nth_child_mut::<R>(1).unwrap();
    let new = r.insert_detached(&copy).unwrap();
    assert!(new.node().own_dirty());
    let out = d.serialize();
    let inserted = r#"<x:rPr b="1" y:k="v" xml:lang="en"><x:fill><x:c v="1"/></x:fill><!--keep--><y:ext>t &amp; u</y:ext></x:rPr>"#;
    let at = pure_insertion(SRC, &out, inserted);
    assert_eq!(at, SRC.find("<x:r><x:t>b").unwrap() + "<x:r>".len(), "before a:t, in rPr's slot");
    // the untouched first run and end are emitted verbatim (not dirty)
    let root = d.root();
    assert!(!root.elements().next().unwrap().subtree_dirty());
    assert!(!root.elements().last().unwrap().subtree_dirty());
    // and the output re-parses to the same copy
    let again = doc(&out);
    let a = again.lens::<P>().unwrap().children::<R>().nth(1).unwrap().child::<RPr>().unwrap().detach_as::<RPr>(&[]).unwrap();
    let b = first_rpr(&again).detach_as::<RPr>(&[q("link")]).unwrap();
    assert_eq!(format!("{:?}", a.raw()), format!("{:?}", b.raw()));
}

#[test]
fn same_type_renames_and_slot_placement() {
    // end → rPr (SameType<End> for RPr) into the second run; rPr → end
    // into a paragraph that has none, placed after the runs.
    let mut d = doc(SRC);
    let end = d.lens::<P>().unwrap().child::<End>().unwrap().detach_as::<RPr>(&[]).unwrap();
    assert!(end.raw().is(q("rPr")));
    d.lens_mut::<P>().unwrap().nth_child_mut::<R>(1).unwrap().insert_detached(&end).unwrap();
    let out = d.serialize();
    pure_insertion(SRC, &out, r#"<x:rPr sz="2"><x:fill/></x:rPr>"#);

    let src2 = r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r><x:t>a</x:t></x:r></x:p>"#;
    let rpr = first_rpr(&doc(SRC)).detach_as::<End>(&[q("link"), q("fill")]).unwrap();
    let mut d2 = doc(src2);
    d2.lens_mut::<P>().unwrap().insert_detached(&rpr).unwrap();
    let out2 = d2.serialize();
    let at = pure_insertion(src2, &out2, r#"<x:end b="1" y:k="v" xml:lang="en"><!--keep--><y:ext>t &amp; u</y:ext></x:end>"#);
    assert_eq!(at, src2.find("</x:p>").unwrap());
}

#[test]
fn prefixes_are_chosen_at_the_destination() {
    // The destination binds urn:t as the default namespace and urn:y as `q`.
    let copy = first_rpr(&doc(SRC)).detach_as::<RPr>(&[q("link")]).unwrap();
    let dst = r#"<p xmlns="urn:t" xmlns:q="urn:y"><r><t>b</t></r></p>"#;
    let mut d = doc(dst);
    d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap();
    pure_insertion(dst, &d.serialize(), r#"<rPr b="1" q:k="v" xml:lang="en"><fill><c v="1"/></fill><!--keep--><q:ext>t &amp; u</q:ext></rPr>"#);
    // the same copy inserted twice (Detached is Clone)
    let dst2 = r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r><x:t>1</x:t></x:r><x:r><x:t>2</x:t></x:r></x:p>"#;
    let mut d = doc(dst2);
    for i in 0..2 {
        d.lens_mut::<P>().unwrap().nth_child_mut::<R>(i).unwrap().insert_detached(&copy).unwrap();
    }
    assert_eq!(d.serialize().matches(r#"<x:rPr b="1" y:k="v""#).count(), 2);
}

#[test]
fn missing_namespace_at_destination_changes_nothing() {
    let copy = first_rpr(&doc(SRC)).detach_as::<RPr>(&[q("link")]).unwrap();
    let dst = r#"<x:p xmlns:x="urn:t"><x:r><x:t>b</x:t></x:r></x:p>"#; // urn:y not bound
    let mut d = doc(dst);
    let e = d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap_err();
    assert_matches!(e, Error::NamespaceNotInScope(ref u) if u == "urn:y");
    assert_eq!(d.serialize(), dst);
    assert!(!d.root().subtree_dirty(), "nothing was marked");
}

#[test]
fn slot_rules_apply() {
    // the first run already has an rPr (max 1): refused, unchanged
    let mut d = doc(SRC);
    let copy = first_rpr(&d).detach_as::<RPr>(&[q("link")]).unwrap();
    let e = d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap_err();
    assert_matches!(e, Error::AlreadyPresent(_));
    assert_eq!(d.serialize(), SRC);
    // a self-closing parent gaining its first child is re-rendered
    let copy = first_rpr(&doc(SRC)).detach_as::<RPr>(&[q("link"), q("fill"), QName::new("urn:y", "ext")]).unwrap();
    let dst = r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r/></x:p>"#;
    let mut d = doc(dst);
    d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap();
    assert!(d.root().elements().next().unwrap().own_dirty());
    assert_eq!(d.serialize(), r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r><x:rPr b="1" y:k="v" xml:lang="en"><!--keep--></x:rPr></x:r></x:p>"#);
    // insert_detached_by: caller order within a repeating slot
    let mut d = doc(SRC);
    let first = d.lens::<P>().unwrap().children::<R>().next().unwrap().detach_as::<R>(&[]).unwrap_err();
    assert_matches!(first, Error::NotDetachable { reason: DetachRefusal::RelationshipAttribute, .. });
    let second = d.lens::<P>().unwrap().children::<R>().nth(1).unwrap().detach_as::<R>(&[]).unwrap();
    d.lens_mut::<P>().unwrap().insert_detached_by(&second, |k, _| k == 0).unwrap();
    pure_insertion(SRC, &d.serialize(), r#"<x:r><x:t>b</x:t></x:r>"#);
    assert!(d.serialize().starts_with(r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><x:r><x:t>b</x:t></x:r><x:r><x:rPr"#));
}

#[test]
fn refusals_happen_before_anything_is_copied() {
    // (subtree under <x:rPr>, declarations on the wrapper <x:p>)
    const HEAD: &str = r#"<x:p xmlns:x="urn:t" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><x:r><x:rPr>"#;
    let cases: &[(&str, DetachRefusal, &str)] = &[
        (r#"<x:link r:id="rId1"/>"#, DetachRefusal::RelationshipAttribute, "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}id"),
        (r#"<x:fill><mc:AlternateContent/></x:fill>"#, DetachRefusal::AlternateContent, "{http://schemas.openxmlformats.org/markup-compatibility/2006}AlternateContent"),
        (r#"<x:fill mc:Ignorable="z"/>"#, DetachRefusal::MarkupCompatibility, "{http://schemas.openxmlformats.org/markup-compatibility/2006}Ignorable"),
        (r#"<x:fill><x:c xmlns:z="urn:z"/></x:fill>"#, DetachRefusal::NamespaceDeclaration, "{http://www.w3.org/2000/xmlns/}z"),
    ];
    for (inner, reason, name) in cases {
        let xml = format!("{HEAD}{inner}</x:rPr></x:r></x:p>");
        let d = doc(&xml);
        let e = first_rpr(&d).detach_as::<End>(&[]).unwrap_err();
        assert_matches!(e, Error::NotDetachable { reason: r, name: ref n } if r == *reason && n == name, "{xml}");
    }
    // a declaration on the detached element itself is refused too
    let d = doc(r#"<rPr xmlns="urn:t"/>"#);
    let e = d.lens::<RPr>().unwrap().detach_as::<End>(&[]).unwrap_err();
    assert_matches!(e, Error::NotDetachable { reason: DetachRefusal::NamespaceDeclaration, .. });
    // a relationship attribute inside a skipped child is fine
    let d = doc(&format!(r#"{HEAD}<x:link r:id="rId1"/></x:rPr></x:r></x:p>"#));
    let c = first_rpr(&d).detach_as::<End>(&[q("link")]).unwrap();
    assert_eq!(c.raw().elements().count(), 0);
}

// ---- review round 1 (F2, m1, m2, m3, m4) ----

#[test]
fn ancestor_ignorable_namespaces_are_refused() {
    // F2: urn:ext is ignorable at the source (mc:Ignorable="e" on an
    // ancestor); a copy would not be ignorable at a destination without it.
    let s = r#"<x:p xmlns:x="urn:t" xmlns:e="urn:ext" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="e"><x:r><x:rPr e:new="1"/><x:t>a</x:t></x:r><x:r><x:rPr><e:fx/></x:rPr><x:t>b</x:t></x:r><x:r><x:rPr b="1"><x:c/></x:rPr><x:t>c</x:t></x:r></x:p>"#;
    let d = doc(s);
    let runs: Vec<_> = d.lens::<P>().unwrap().children::<R>().collect();
    let rpr = |i: usize| runs[i].child::<RPr>().unwrap();
    assert_matches!(rpr(0).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, ref name }) if name == "{urn:ext}new");
    assert_matches!(rpr(1).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, ref name }) if name == "{urn:ext}fx");
    // a subtree that does not use the ignorable namespace is fine
    rpr(2).detach_as::<RPr>(&[]).unwrap();
    // without the ancestor context (Lens::root on the inner node) the
    // ancestors are invisible; Lens::at keeps them
    let inner = d.root().elements().nth(1).unwrap().elements().next().unwrap();
    assert!(Lens::<RPr>::root(inner).unwrap().detach_as::<RPr>(&[]).is_ok());
    assert_matches!(
        Lens::<RPr>::at(d.root(), &[1, 0]).unwrap().detach_as::<RPr>(&[]),
        Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, .. })
    );
}

#[test]
fn relationship_ids_in_any_known_form_are_refused() {
    // m1: Strict relationships namespace and VML o:relid, besides r:
    for (decl, attr, name) in [
        (r#"xmlns:sr="http://purl.oclc.org/ooxml/officeDocument/relationships""#, r#"sr:id="rId1""#, "{http://purl.oclc.org/ooxml/officeDocument/relationships}id"),
        (r#"xmlns:o="urn:schemas-microsoft-com:office:office""#, r#"o:relid="rId2""#, "{urn:schemas-microsoft-com:office:office}relid"),
        (r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#, r#"r:embed="rId3""#, "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}embed"),
    ] {
        let s = format!(r#"<x:p xmlns:x="urn:t" {decl}><x:r><x:rPr><x:img {attr}/></x:rPr><x:t>a</x:t></x:r></x:p>"#);
        let d = doc(&s);
        assert_matches!(first_rpr(&d).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::RelationshipAttribute, name: ref n }) if n == name);
    }
    // another attribute in the VML o: namespace is not a relationship id
    let d = doc(r#"<x:p xmlns:x="urn:t" xmlns:o="urn:schemas-microsoft-com:office:office"><x:r><x:rPr><x:img o:title="t"/></x:rPr><x:t>a</x:t></x:r></x:p>"#);
    first_rpr(&d).detach_as::<RPr>(&[]).unwrap();
}

#[test]
fn inherited_xml_space_with_text_is_refused() {
    // m2 decision: refuse (carrying xml:space onto the copy's root would add
    // an attribute its schema type may not declare).
    let d = doc(r#"<x:p xmlns:x="urn:t" xml:space="preserve"><x:r><x:rPr><x:c>  </x:c></x:rPr><x:t>a</x:t></x:r></x:p>"#);
    assert_matches!(first_rpr(&d).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::InheritedXmlSpace, .. }));
    // no text: nothing depends on it
    let d = doc(r#"<x:p xmlns:x="urn:t" xml:space="preserve"><x:r><x:rPr b="1"><x:c/></x:rPr><x:t>a</x:t></x:r></x:p>"#);
    first_rpr(&d).detach_as::<RPr>(&[]).unwrap();
    // the subtree states its own xml:space: copied with it
    let d = doc(r#"<x:p xmlns:x="urn:t" xml:space="preserve"><x:r><x:rPr><x:c xml:space="preserve">  </x:c></x:rPr><x:t>a</x:t></x:r></x:p>"#);
    let c = first_rpr(&d).detach_as::<RPr>(&[]).unwrap();
    assert_eq!(c.raw().elements().next().unwrap().attr(QName::new("http://www.w3.org/XML/1998/namespace", "space")), Some("preserve"));
}

#[test]
fn skip_applies_to_direct_children_only_and_copies_have_no_prefixes() {
    // m3 (M1, M11)
    let d = doc(r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r><x:rPr><x:link/><x:fill><x:link v="1"/><y:e y:k="2"/></x:fill></x:rPr><x:t>a</x:t></x:r></x:p>"#);
    let c = first_rpr(&d).detach_as::<RPr>(&[q("link")]).unwrap();
    let fill = c.raw().elements().next().unwrap();
    assert!(fill.is(q("fill")), "the direct x:link is skipped");
    assert_eq!(fill.elements().filter(|e| e.is(q("link"))).count(), 1, "the grandchild x:link is kept");
    fn no_prefix(n: &ooxml_core::RawNode) -> bool {
        n.name().prefix().is_none() && n.attrs().iter().all(|a| a.name().prefix().is_none()) && n.elements().all(no_prefix)
    }
    assert!(no_prefix(c.raw()));
}

#[test]
fn each_copied_element_takes_its_own_parents_prefix_rule() {
    // m3 (M2): urn:t is bound to x (on p) and z (on r, innermost). The copy's
    // root goes under x:r, whose prefix x binds urn:t: x:rPr. Its child y:ext
    // is urn:y. The grandchild in urn:t is under y:ext, whose prefix does not
    // bind urn:t, so it takes the innermost binding, z.
    let copy = {
        let d = doc(r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r><x:rPr><y:ext><x:c/></y:ext></x:rPr><x:t>a</x:t></x:r></x:p>"#);
        first_rpr(&d).detach_as::<RPr>(&[]).unwrap()
    };
    let dst = r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r xmlns:z="urn:t"><x:t>b</x:t></x:r></x:p>"#;
    let mut d = doc(dst);
    d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap();
    pure_insertion(dst, &d.serialize(), "<x:rPr><y:ext><z:c/></y:ext></x:rPr>");
}

#[test]
fn check_insert_under_matches_insert_and_changes_nothing() {
    // m4
    let copy = first_rpr(&doc(SRC)).detach_as::<RPr>(&[q("link")]).unwrap(); // uses urn:y
    let ok = doc(r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r><x:t>b</x:t></x:r></x:p>"#);
    copy.check_insert_under(&ok, &[0], 0).unwrap();
    copy.check_insert_under(&ok, &[], 1).unwrap(); // under a run created below p
    let bad = doc(r#"<x:p xmlns:x="urn:t"><x:r xmlns:y="urn:y"><x:t>b</x:t></x:r></x:p>"#);
    copy.check_insert_under(&bad, &[0], 0).unwrap(); // bound on the run itself
    assert_matches!(copy.check_insert_under(&bad, &[], 1), Err(Error::NamespaceNotInScope(ref u)) if u == "urn:y");
    assert!(!bad.root().subtree_dirty());
}

#[test]
fn the_whole_copy_respects_the_depth_limit() {
    // PR #16: inserts beyond the parsed document's depth limit are TooDeep;
    // for a copy, its deepest element counts. Copy height 3 (rPr/fill/c).
    let copy = first_rpr(&doc(SRC)).detach_as::<RPr>(&[q("link"), QName::new("urn:y", "ext")]).unwrap();
    assert_eq!(copy.height(), 3);
    let dst = r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r><x:t>b</x:t></x:r></x:p>"#; // run at depth 2
    // limit 5 fits exactly (rPr 3, fill 4, c 5); limit 4 does not
    let mut d = XmlDocument::parse_with(dst.as_bytes(), &ooxml_core::ParseOptions::default().with_max_depth(4)).unwrap();
    assert_matches!(copy.check_insert_under(&d, &[0], 0), Err(Error::TooDeep { limit: 4, .. }));
    let e = d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap_err();
    assert_matches!(e, Error::TooDeep { limit: 4, .. });
    assert!(!d.root().subtree_dirty(), "refused before any change");
    let mut d = XmlDocument::parse_with(dst.as_bytes(), &ooxml_core::ParseOptions::default().with_max_depth(5)).unwrap();
    copy.check_insert_under(&d, &[0], 0).unwrap();
    assert_matches!(copy.check_insert_under(&d, &[0], 1), Err(Error::TooDeep { .. }), "one created level in between");
    d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap();
    XmlDocument::parse_with(d.serialize().as_bytes(), &ooxml_core::ParseOptions::default().with_max_depth(5)).unwrap();
}

// ---- review round 2 (R2-1 .. R2-5) ----

#[test]
fn unique_attributes_with_a_non_default_value_are_refused() {
    // R2-1: like DrawingML smtId ("unique throughout the presentation",
    // ECMA-376 Part 1 §21.1.2.3.9), on the root or on a descendant of a
    // listed element type; the default value ("0") is not an id.
    let d = doc(r#"<x:p xmlns:x="urn:t"><x:r><x:rPr uid="7"/><x:t>a</x:t></x:r><x:r><x:rPr uid="0" b="1"/><x:t>b</x:t></x:r><x:r><x:rPr><x:fill><x:rPr uid="9"/></x:fill></x:rPr><x:t>c</x:t></x:r><x:r><x:rPr><x:fill uid="5"/></x:rPr><x:t>d</x:t></x:r></x:p>"#);
    let runs: Vec<_> = d.lens::<P>().unwrap().children::<R>().collect();
    let rpr = |i: usize| runs[i].child::<RPr>().unwrap();
    assert_matches!(rpr(0).detach_as::<End>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::UniqueAttribute, ref name }) if name == "uid");
    rpr(1).detach_as::<End>(&[]).unwrap();
    assert_matches!(rpr(2).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::UniqueAttribute, .. }), "nested element of a listed type");
    rpr(3).detach_as::<RPr>(&[]).unwrap(); // `uid` on an unlisted element type is not that id
}

#[test]
fn extension_lists_are_refused_unless_skipped() {
    // R2-2: extLst content is open; ids in any namespace cannot be reviewed.
    let d = doc(r#"<x:p xmlns:x="urn:t" xmlns:q="urn:q"><x:r><x:rPr b="1"><x:extLst><x:ext uri="{X}"><q:tag q:id="77"/></x:ext></x:extLst></x:rPr><x:t>a</x:t></x:r></x:p>"#);
    assert_matches!(first_rpr(&d).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::ExtensionList, ref name }) if name == "{urn:t}extLst");
    let c = first_rpr(&d).detach_as::<RPr>(&[q("extLst")]).unwrap();
    assert_eq!(c.raw().elements().count(), 0);
}

#[test]
fn destination_ignorability_and_xml_space_are_checked() {
    // R2-3: the symmetric cases at the destination.
    let src = doc(r#"<x:p xmlns:x="urn:t" xmlns:e="urn:ext"><x:r><x:rPr e:new="1"><x:c>  </x:c></x:rPr><x:t>a</x:t></x:r></x:p>"#);
    let copy = first_rpr(&src).detach_as::<RPr>(&[]).unwrap();
    // urn:ext is ignorable at the destination (and bound there)
    let dst = r#"<x:p xmlns:x="urn:t" xmlns:f="urn:ext" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="f"><x:r><x:t>b</x:t></x:r></x:p>"#;
    let mut d = doc(dst);
    assert_matches!(copy.check_insert_under(&d, &[0], 0), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, .. }));
    let e = d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap_err();
    assert_matches!(e, Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, .. });
    assert_eq!(d.serialize(), dst);
    // text copied from a default-space source into a preserve destination
    let dst = r#"<x:p xmlns:x="urn:t" xmlns:e="urn:ext" xml:space="preserve"><x:r><x:t>b</x:t></x:r></x:p>"#;
    let mut d = doc(dst);
    assert_matches!(copy.check_insert_under(&d, &[0], 0), Err(Error::NotDetachable { reason: DetachRefusal::InheritedXmlSpace, .. }));
    let e = d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap_err();
    assert_matches!(e, Error::NotDetachable { reason: DetachRefusal::InheritedXmlSpace, .. });
    assert_eq!(d.serialize(), dst);
    // without text, a preserve destination is fine
    let plain = first_rpr(&doc(r#"<x:p xmlns:x="urn:t"><x:r><x:rPr b="1"><x:c/></x:rPr><x:t>a</x:t></x:r></x:p>"#)).detach_as::<RPr>(&[]).unwrap();
    let mut d = doc(r#"<x:p xmlns:x="urn:t" xml:space="preserve"><x:r><x:t>b</x:t></x:r></x:p>"#);
    d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&plain).unwrap();
}

#[test]
fn ignorable_prefixes_resolve_to_the_innermost_binding() {
    // R2-4 (N7): e -> urn:A is ignorable on p; the run rebinds e -> urn:B.
    let s = r#"<x:p xmlns:x="urn:t" xmlns:e="urn:A" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="e"><x:r xmlns:e="urn:B" xmlns:a2="urn:A"><x:rPr e:k="1"/><x:t>a</x:t></x:r><x:r xmlns:e="urn:B" xmlns:a2="urn:A"><x:rPr a2:k="1"/><x:t>a</x:t></x:r></x:p>"#;
    let d = doc(s);
    let runs: Vec<_> = d.lens::<P>().unwrap().children::<R>().collect();
    runs[0].child::<RPr>().unwrap().detach_as::<RPr>(&[]).expect("urn:B is not ignorable");
    assert_matches!(runs[1].child::<RPr>().unwrap().detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, .. }));
    // the element carrying mc:Ignorable re-declares e: its own (innermost)
    // binding urn:B is the ignorable one, not the outer urn:A
    let d = doc(r#"<x:p xmlns:x="urn:t" xmlns:e="urn:A" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><x:r xmlns:e="urn:B" xmlns:a2="urn:A" mc:Ignorable="e"><x:rPr a2:k="1"/><x:t>a</x:t></x:r><x:r xmlns:e="urn:B" mc:Ignorable="e"><x:rPr e:k="1"/><x:t>b</x:t></x:r></x:p>"#);
    let runs: Vec<_> = d.lens::<P>().unwrap().children::<R>().collect();
    runs[0].child::<RPr>().unwrap().detach_as::<RPr>(&[]).expect("urn:A is not the ignorable one here");
    assert_matches!(runs[1].child::<RPr>().unwrap().detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, .. }));
    // mc:Ignorable on the parent run itself, with its own declaration
    let d = doc(r#"<x:p xmlns:x="urn:t" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><x:r xmlns:e="urn:C" mc:Ignorable="e"><x:rPr><e:z/></x:rPr><x:t>a</x:t></x:r></x:p>"#);
    assert_matches!(first_rpr(&d).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, .. }));
}

#[test]
fn xml_space_in_effect_is_the_nearest_ancestors() {
    // R2-4 (N6, N9, N17): preserve on an intermediate ancestor counts;
    // xml:space="default" below a preserve resets it; the node's own
    // xml:space is carried, so it is not "inherited".
    let refused = |s: &str| matches!(first_rpr(&doc(s)).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::InheritedXmlSpace, .. }));
    assert!(refused(r#"<x:p xmlns:x="urn:t"><x:r xml:space="preserve"><x:rPr><x:c>  </x:c></x:rPr><x:t>a</x:t></x:r></x:p>"#), "intermediate ancestor");
    assert!(!refused(r#"<x:p xmlns:x="urn:t" xml:space="preserve"><x:r xml:space="default"><x:rPr><x:c>  </x:c></x:rPr><x:t>a</x:t></x:r></x:p>"#), "reset below");
    assert!(!refused(r#"<x:p xmlns:x="urn:t" xml:space="preserve"><x:r><x:rPr xml:space="default"><x:c>  </x:c></x:rPr><x:t>a</x:t></x:r></x:p>"#), "own xml:space");
}

#[test]
fn lens_at_checks_the_element_and_check_insert_under_never_panics() {
    // R2-4 (N11) and R2-5
    let d = doc(SRC);
    assert_matches!(Lens::<RPr>::at(d.root(), &[0]), Err(Error::WrongElement { .. }), "x:r is not x:rPr");
    assert_matches!(Lens::<RPr>::at(d.root(), &[0, 1, 0]), Err(Error::WrongElement { .. }), "a text item");
    assert_matches!(Lens::<RPr>::at(d.root(), &[9]), Err(Error::WrongElement { .. }), "out of range");
    Lens::<RPr>::at(d.root(), &[0, 0]).unwrap();
    let copy = first_rpr(&d).detach_as::<RPr>(&[q("link")]).unwrap();
    for bad in [&[9][..], &[0, 1, 0], &[0, 0, 0, 0, 0, 0]] {
        assert_matches!(copy.check_insert_under(&d, bad, 0), Err(Error::WrongElement { .. }), "{bad:?}");
    }
}

// ---- review round 3 (R3-3, n2, n3) ----

#[test]
fn destination_checks_cover_the_parent_itself_and_descendants() {
    // DS6: mc:Ignorable on the destination parent itself (the x:r)
    let copy = first_rpr(&doc(r#"<x:p xmlns:x="urn:t" xmlns:e="urn:ext"><x:r><x:rPr e:new="1"/><x:t>a</x:t></x:r></x:p>"#)).detach_as::<RPr>(&[]).unwrap();
    let dst = r#"<x:p xmlns:x="urn:t" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><x:r xmlns:f="urn:ext" mc:Ignorable="f"><x:t>b</x:t></x:r></x:p>"#;
    let mut d = doc(dst);
    assert_matches!(copy.check_insert_under(&d, &[0], 0), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, .. }));
    assert_matches!(d.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, .. }));
    assert_eq!(d.serialize(), dst);
    // DS5, DS8: an *element* deep in the copy, in a namespace ignorable at the destination
    let copy = first_rpr(&doc(r#"<x:p xmlns:x="urn:t" xmlns:e="urn:ext"><x:r><x:rPr b="1"><x:fill><e:z/></x:fill></x:rPr><x:t>a</x:t></x:r></x:p>"#)).detach_as::<RPr>(&[]).unwrap();
    let dst = r#"<x:p xmlns:x="urn:t" xmlns:f="urn:ext" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="f"><x:r><x:t>b</x:t></x:r></x:p>"#;
    let d = doc(dst);
    assert_matches!(copy.check_insert_under(&d, &[0], 0), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, ref name }) if name == "{urn:ext}z");
}

#[test]
fn the_ancestor_walk_does_not_stop_at_an_ignorable() {
    // N17: mc:Ignorable high up, xml:space="preserve" further down, text in the copy
    let s = r#"<x:p xmlns:x="urn:t" xmlns:e="urn:ext" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="e"><x:r xml:space="preserve"><x:rPr><x:c>  </x:c></x:rPr><x:t>a</x:t></x:r></x:p>"#;
    assert_matches!(first_rpr(&doc(s)).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::InheritedXmlSpace, .. }));
    // and an Ignorable below another Ignorable is still seen
    let s = r#"<x:p xmlns:x="urn:t" xmlns:e="urn:ext" xmlns:g="urn:g" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="e"><x:r mc:Ignorable="g"><x:rPr g:k="1"/><x:t>a</x:t></x:r></x:p>"#;
    assert_matches!(first_rpr(&doc(s)).detach_as::<RPr>(&[]), Err(Error::NotDetachable { reason: DetachRefusal::IgnorableNamespace, ref name }) if name == "{urn:g}k");
}

#[test]
fn check_insert_under_saturates_and_names_the_parent() {
    let d = doc(SRC);
    let copy = first_rpr(&d).detach_as::<RPr>(&[q("link")]).unwrap();
    assert_matches!(copy.check_insert_under(&d, &[0], usize::MAX), Err(Error::TooDeep { .. }), "no overflow");
    assert_matches!(copy.check_insert_under(&d, &[9], 0), Err(Error::WrongElement { expected, .. }) if expected.local == "(parent element at parent_path)");
}

#[test]
fn deferred_detach_rebinds_nested_prefixes() {
    const DEFER: &[QName] = &[q("rPr"), q("fill")];
    // The explicit xml:space skips detach_as's text scan, so the copy itself
    // must expand the deferred nodes.
    let src = concat!(
        r#"<x:p xmlns:x="urn:t" xmlns:y="urn:y"><x:r><x:rPr xml:space="default">"#,
        r#"<x:fill><!--keep--><y:c y:k="v">text</y:c></x:fill></x:rPr><x:t>a</x:t></x:r></x:p>"#,
    );
    let opts = ParseOptions::default().with_defer(DEFER);
    // Inspect a separate parse so the copy below starts with unexpanded nodes.
    let probe = XmlDocument::parse_with(src.as_bytes(), &opts).unwrap();
    let probe_rpr = first_rpr(&probe);
    assert!(probe_rpr.raw().is_deferred());
    let fill = probe_rpr.raw().elements().next().unwrap();
    assert!(fill.is(q("fill")) && fill.is_deferred());

    let deferred = XmlDocument::parse_with(src.as_bytes(), &opts).unwrap();
    assert!(first_rpr(&deferred).raw().is_deferred());
    let eager = doc(src);
    let dst = r#"<p xmlns="urn:t" xmlns:q="urn:y"><r><t>b</t></r></p>"#;
    let inserted = r#"<rPr xml:space="default"><fill><!--keep--><q:c q:k="v">text</q:c></fill></rPr>"#;
    for source in [&deferred, &eager] {
        let copy = first_rpr(source).detach_as::<RPr>(&[]).unwrap();
        let mut target = doc(dst);
        target.lens_mut::<P>().unwrap().nth_child_mut::<R>(0).unwrap().insert_detached(&copy).unwrap();
        let at = pure_insertion(dst, &target.serialize(), inserted);
        assert_eq!(at, dst.find("<t>b</t>").unwrap());
        assert_eq!(source.serialize(), src);
    }
}

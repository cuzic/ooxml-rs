//! Explicit slide-number placeholders (ADR-0012 follow-up, #681):
//! `SlideMut::add_slide_number`, its refusals (`Err ⇒ byte-identical`),
//! and locality (only the edited slide part changes).

use std::assert_matches;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::time::{Duration, UNIX_EPOCH};

use ooxml_core::QName;
use ooxml_pptx::{Error, MatchKind, NewOptions, Presentation, Rect, ShapeRef, TextItem};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{FIX}/{rel}")).unwrap()
}

fn is_slide_number(shape: &ShapeRef<'_>) -> bool {
    shape.placeholder().is_some_and(|ph| ph.kind().as_str() == "sldNum")
}

/// `name -> (compression method, crc32, compressed bytes)`.
type RawEntry = (zip::CompressionMethod, u32, Vec<u8>);

fn raw_entries(b: &[u8]) -> BTreeMap<String, RawEntry> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index_raw(i).unwrap();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        out.insert(f.name().unwrap().into_owned(), (f.compression(), f.crc32(), v));
    }
    out
}

/// Rewrites one entry in a package.
fn patch(b: &[u8], name: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let n = e.name().unwrap().into_owned();
        let mut s = Vec::new();
        e.read_to_end(&mut s).unwrap();
        if n == name {
            s = f(String::from_utf8(s).unwrap()).into_bytes();
        }
        w.start_file(n, opts).unwrap();
        w.write_all(&s).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// Every part except `changed` keeps its compressed bytes.
fn assert_local(before: &[u8], after: &[u8], changed: &[&str]) {
    let a = raw_entries(before);
    let b = raw_entries(after);
    for (name, v) in &a {
        if changed.contains(&name.as_str()) {
            continue;
        }
        assert_eq!(b.get(name), Some(v), "untouched part {name}");
    }
    for name in changed {
        assert!(a.contains_key(*name) && b.contains_key(*name), "changed part {name}");
    }
}

fn guid_shape() -> regex::Regex {
    regex::Regex::new(r"^\{[0-9A-F]{8}-[0-9A-F]{4}-8[0-9A-F]{3}-[89AB][0-9A-F]{3}-[0-9A-F]{12}\}$")
        .unwrap()
}

#[test]
fn template_layouts_inherit_slide_number_rect() {
    let mut p = Presentation::new().unwrap();
    let layouts = p.layouts().unwrap();
    assert_eq!(layouts.len(), 11);
    for l in &layouts {
        p.add_slide(l, None).unwrap();
    }
    for i in 0..11 {
        p.slide_mut(i).unwrap().add_slide_number(None).unwrap();
    }
    let bytes = p.to_bytes().unwrap();

    let mut q = Presentation::from_bytes(bytes).unwrap();
    let deck = q.deck().unwrap();
    // The template master's sldNum geometry, inherited through every layout.
    let master = Rect { x: 8610600, y: 6356350, cx: 2743200, cy: 365125 };
    for i in 0..11 {
        let s = deck.slide(i).unwrap();
        let found: Vec<_> = s.slide().placeholders().into_iter().filter(is_slide_number).collect();
        assert_eq!(found.len(), 1, "slide {i}");
        let num = &found[0];
        let ph = num.placeholder().unwrap();
        assert_eq!(ph.idx().unwrap(), 12, "slide {i}");
        let id = num.id().unwrap();
        let want = format!("Slide Number Placeholder {}", id - 1);
        assert_eq!(num.name(), Some(want.as_str()), "slide {i}");
        let body = num.text_body().unwrap();
        assert_eq!(body.text(), (i + 1).to_string(), "slide {i}");
        let paras = body.paragraphs();
        assert_eq!(paras.len(), 1, "slide {i}");
        let items = paras[0].items();
        assert_eq!(items.len(), 1, "slide {i}");
        let TextItem::Field(f) = items[0] else { panic!("slide {i}: not a field") };
        assert_eq!(f.field_type(), Some("slidenum"), "slide {i}");
        assert_eq!(f.text(), (i + 1).to_string(), "slide {i}");
        let fid = f.raw().attr(QName::new("", "id")).unwrap();
        assert!(guid_shape().is_match(fid), "slide {i}: {fid}");
        let m = s.placeholder_match(num).unwrap().expect("matched");
        assert_eq!(m.kind, MatchKind::Idx, "slide {i}");
        assert_eq!(s.slide_rect(num).unwrap(), Some(master), "slide {i}");
    }
}

#[test]
fn some_rect_uses_layout_sldnum_idx() {
    // picture-transparency has one layout whose sldNum idx is 2, not 12:
    // a fixed idx would fail here.
    let mut p = Presentation::from_bytes(fixture("poi/picture-transparency.pptx")).unwrap();
    let rect = Rect { x: 1000, y: 2000, cx: 3000, cy: 4000 };
    p.slide_mut(0).unwrap().add_slide_number(Some(rect)).unwrap();
    let out = p.to_bytes().unwrap();

    let mut q = Presentation::from_bytes(out).unwrap();
    let deck = q.deck().unwrap();
    let s = deck.slide(0).unwrap();
    let found: Vec<_> = s.slide().placeholders().into_iter().filter(is_slide_number).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].placeholder().unwrap().idx().unwrap(), 2);
    assert_eq!(found[0].text_body().unwrap().text(), "1");
    assert_eq!(s.slide_rect(&found[0]).unwrap(), Some(rect));
}

#[test]
fn duplicate_layout_sldnum_takes_the_first() {
    // Every sample.pptx layout carries sldNum idx 12 and 15.
    let mut p = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    p.slide_mut(0).unwrap().add_slide_number(None).unwrap();
    let out = p.to_bytes().unwrap();

    let mut q = Presentation::from_bytes(out).unwrap();
    let deck = q.deck().unwrap();
    let s = deck.slide(0).unwrap();
    let found: Vec<_> = s.slide().placeholders().into_iter().filter(is_slide_number).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].placeholder().unwrap().idx().unwrap(), 12);
    assert_eq!(found[0].text_body().unwrap().text(), "1");
}

#[test]
fn layout_without_sldnum_some_succeeds_none_refused() {
    let mut p = Presentation::from_bytes(fixture("libreoffice/slide-sections.pptx")).unwrap();
    let before = p.to_bytes().unwrap();
    let err = p.slide_mut(0).unwrap().add_slide_number(None).unwrap_err();
    assert_matches!(err, Error::NoSlideNumberPlaceholder);
    assert_eq!(p.to_bytes().unwrap(), before);

    let rect = Rect { x: 0, y: 0, cx: 914400, cy: 457200 };
    p.slide_mut(0).unwrap().add_slide_number(Some(rect)).unwrap();
    let out = p.to_bytes().unwrap();
    let mut q = Presentation::from_bytes(out).unwrap();
    let deck = q.deck().unwrap();
    let s = deck.slide(0).unwrap();
    let found: Vec<_> = s.slide().placeholders().into_iter().filter(is_slide_number).collect();
    assert_eq!(found.len(), 1);
    // The layout's placeholders use only idx 0, so 12 is free.
    assert_eq!(found[0].placeholder().unwrap().idx().unwrap(), 12);
    assert_eq!(s.slide_rect(&found[0]).unwrap(), Some(rect));
}

#[test]
fn free_idx_skips_used_layout_idx() {
    let mut b = fixture("libreoffice/slide-sections.pptx");
    for n in 1..=3 {
        let name = format!("ppt/slideLayouts/slideLayout{n}.xml");
        b = patch(&b, &name, |s| {
            s.replace("<p:ph type=\"title\"/>", "<p:ph type=\"title\" idx=\"12\"/>")
        });
    }
    let mut p = Presentation::from_bytes(b).unwrap();
    let rect = Rect { x: 0, y: 0, cx: 914400, cy: 457200 };
    p.slide_mut(0).unwrap().add_slide_number(Some(rect)).unwrap();
    let out = p.to_bytes().unwrap();
    let mut q = Presentation::from_bytes(out).unwrap();
    let deck = q.deck().unwrap();
    let s = deck.slide(0).unwrap();
    let found: Vec<_> = s.slide().placeholders().into_iter().filter(is_slide_number).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].placeholder().unwrap().idx().unwrap(), 13);
}

#[test]
fn second_add_is_refused() {
    let mut p = Presentation::new().unwrap();
    let layouts = p.layouts().unwrap();
    p.add_slide(&layouts[6], None).unwrap();
    p.slide_mut(0).unwrap().add_slide_number(None).unwrap();
    let before = p.to_bytes().unwrap();
    for rect in [None, Some(Rect { x: 0, y: 0, cx: 100, cy: 100 })] {
        let err = p.slide_mut(0).unwrap().add_slide_number(rect).unwrap_err();
        assert_matches!(err, Error::SlideNumberExists);
    }
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn preexisting_slide_number_is_refused() {
    let mut p = Presentation::from_bytes(fixture("poi/layouts.pptx")).unwrap();
    let n = p.slide_count();
    let mut at = None;
    for i in 0..n {
        if p.slide(i).unwrap().placeholders().into_iter().any(|s| is_slide_number(&s)) {
            at = Some(i);
            break;
        }
    }
    let i = at.expect("a fixture slide with a native sldNum");
    let before = p.to_bytes().unwrap();
    let err = p.slide_mut(i).unwrap().add_slide_number(None).unwrap_err();
    assert_matches!(err, Error::SlideNumberExists);
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn invalid_rect_is_refused_byte_identical() {
    let mut p = Presentation::new().unwrap();
    let layouts = p.layouts().unwrap();
    p.add_slide(&layouts[0], None).unwrap();
    let before = p.to_bytes().unwrap();
    for bad in [
        Rect { x: 0, y: 0, cx: -1, cy: 100 },
        Rect { x: 0, y: 0, cx: 100, cy: -1 },
        Rect { x: 27_273_042_316_901, y: 0, cx: 100, cy: 100 },
    ] {
        let err = p.slide_mut(0).unwrap().add_slide_number(Some(bad)).unwrap_err();
        assert_matches!(err, Error::ValueOutOfRange { .. });
    }
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn only_the_slide_part_changes() {
    let mut p = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let before = p.to_bytes().unwrap();
    let part = p.slides().nth(1).unwrap().unwrap().part_name.clone();
    p.slide_mut(1).unwrap().add_slide_number(Some(Rect { x: 0, y: 0, cx: 100, cy: 100 })).unwrap();
    let after = p.to_bytes().unwrap();
    assert_local(&before, &after, &[&part]);
}

#[test]
fn free_idx_skips_used_slide_idx() {
    // m1: an orphaned body placeholder with idx 12 on the slide itself
    // pushes the new sldNum to 13, though the layout lacks idx 12.
    let probe = Presentation::from_bytes(fixture("libreoffice/slide-sections.pptx")).unwrap();
    let part = probe.slides().next().unwrap().unwrap().part_name.clone();
    drop(probe);
    let input = patch(&fixture("libreoffice/slide-sections.pptx"), &part, |xml| {
        assert!(xml.contains("<p:ph type=\"title\"/>"), "patch anchor");
        xml.replacen("<p:ph type=\"title\"/>", "<p:ph type=\"body\" idx=\"12\"/>", 1)
    });
    let mut p = Presentation::from_bytes(input).unwrap();
    let rect = Rect { x: 0, y: 0, cx: 914400, cy: 457200 };
    p.slide_mut(0).unwrap().add_slide_number(Some(rect)).unwrap();
    let out = p.to_bytes().unwrap();
    let mut q = Presentation::from_bytes(out).unwrap();
    let deck = q.deck().unwrap();
    let s = deck.slide(0).unwrap();
    let found: Vec<_> = s.slide().placeholders().into_iter().filter(is_slide_number).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].placeholder().unwrap().idx().unwrap(), 13);
}

/// `Presentation::new()` bytes with layout 2's sldNum `p:ph` replaced.
fn template_layout2_sldnum(replacement: &str) -> Vec<u8> {
    let fresh = Presentation::new().unwrap().to_bytes().unwrap();
    let mut probe = Presentation::from_bytes(fresh.clone()).unwrap();
    let part = probe.layouts().unwrap()[1].part.clone();
    patch(&fresh, &part, |xml| {
        let anchor = "<p:ph type=\"sldNum\" sz=\"quarter\" idx=\"12\"/>";
        assert!(xml.contains(anchor), "patch anchor");
        xml.replacen(anchor, replacement, 1)
    })
}

#[test]
fn missing_layout_idx_is_omitted_and_still_resolves() {
    // m2: without a layout idx the new p:ph omits idx (no idx="0") and
    // still inherits the master's geometry.
    let input = template_layout2_sldnum("<p:ph type=\"sldNum\" sz=\"quarter\"/>");
    let mut p = Presentation::from_bytes(input).unwrap();
    let layouts = p.layouts().unwrap();
    p.add_slide(&layouts[1], None).unwrap();
    p.slide_mut(0).unwrap().add_slide_number(None).unwrap();
    let out = p.to_bytes().unwrap();

    let mut q = Presentation::from_bytes(out).unwrap();
    let deck = q.deck().unwrap();
    let s = deck.slide(0).unwrap();
    let found: Vec<_> = s.slide().placeholders().into_iter().filter(is_slide_number).collect();
    assert_eq!(found.len(), 1);
    let ph = found[0].placeholder().unwrap();
    assert_eq!(ph.view().raw().attr(QName::new("", "idx")), None);
    let master = Rect { x: 8610600, y: 6356350, cx: 2743200, cy: 365125 };
    assert_eq!(s.slide_rect(&found[0]).unwrap(), Some(master));
}

#[test]
fn unparsable_layout_idx_is_omitted_and_still_resolves() {
    // m2: resolve never matches an unparsable idx, so it is omitted too.
    let input = template_layout2_sldnum("<p:ph type=\"sldNum\" sz=\"quarter\" idx=\"abc\"/>");
    let mut p = Presentation::from_bytes(input).unwrap();
    let layouts = p.layouts().unwrap();
    p.add_slide(&layouts[1], None).unwrap();
    p.slide_mut(0).unwrap().add_slide_number(None).unwrap();
    let out = p.to_bytes().unwrap();

    let mut q = Presentation::from_bytes(out).unwrap();
    let deck = q.deck().unwrap();
    let s = deck.slide(0).unwrap();
    let found: Vec<_> = s.slide().placeholders().into_iter().filter(is_slide_number).collect();
    assert_eq!(found.len(), 1);
    let ph = found[0].placeholder().unwrap();
    assert_eq!(ph.view().raw().attr(QName::new("", "idx")), None);
    let master = Rect { x: 8610600, y: 6356350, cx: 2743200, cy: 365125 };
    assert_eq!(s.slide_rect(&found[0]).unwrap(), Some(master));
}

#[test]
fn trailing_alternate_content_with_a_shape_refuses_and_stays_identical() {
    // m3: the Fallback holds a p:pic and an extLst, so the ranked append
    // would place the new placeholder before the AC, leaving that shape
    // above it (same patch as the text-box/picture z-order tests).
    let anchor = "</mc:Fallback></mc:AlternateContent></p:spTree>";
    let input = patch(&fixture("open-xml-sdk/Of16-01.pptx"), "ppt/slides/slide1.xml", |xml| {
        assert!(xml.contains(anchor), "patch anchor");
        xml.replace(anchor, "<p:extLst/></mc:Fallback></mc:AlternateContent></p:spTree>")
    });
    let mut p = Presentation::from_bytes(input).unwrap();
    let before = p.to_bytes().unwrap();
    let result = p.slide_mut(0).unwrap().add_slide_number(None).map(|_| ());
    assert_matches!(result, Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_))));
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn same_edits_give_identical_bytes() {
    let build = || {
        let created = UNIX_EPOCH + Duration::from_secs(1_794_822_645);
        let mut p = Presentation::new_with(NewOptions { created, ..NewOptions::default() }).unwrap();
        let layouts = p.layouts().unwrap();
        p.add_slide(&layouts[0], None).unwrap();
        p.add_slide(&layouts[6], None).unwrap();
        p.slide_mut(0).unwrap().add_slide_number(None).unwrap();
        p.slide_mut(1).unwrap().add_slide_number(Some(Rect { x: 1, y: 2, cx: 3, cy: 4 })).unwrap();
        p.to_bytes().unwrap()
    };
    assert_eq!(build(), build());
}

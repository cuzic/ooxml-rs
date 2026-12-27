//! Slide size (ADR-0035, #695): sized creation and `set_slide_size`.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::time::{Duration, UNIX_EPOCH};

use ooxml_core::{QName, RawNode, XmlDocument};
use ooxml_pptx::{Error, NewOptions, Presentation};

const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");
const DEFAULT: (i64, i64) = (12_192_000, 6_858_000);
// PptxGenJS LAYOUT_16x9 and LAYOUT_4x3.
const WIDE_16X9: (i64, i64) = (9_144_000, 5_143_500);
const FOUR_X3: (i64, i64) = (9_144_000, 6_858_000);

fn fixed(size: Option<(i64, i64)>) -> NewOptions {
    NewOptions {
        created: UNIX_EPOCH + Duration::from_secs(1_794_822_645),
        slide_size: size,
    }
}

fn part(p: &mut Presentation, name: &str) -> Vec<u8> {
    p.package().read_part(name).unwrap()
}

fn child<'a>(n: &'a RawNode, ns: &'static str, local: &'static str) -> Option<&'a RawNode> {
    n.elements().find(|c| c.is(QName::new(ns, local)))
}

/// (placeholder type, rectangle) of every `p:sp`; rectangles are `None`
/// for placeholders without their own `a:xfrm` (they inherit the master's).
type Shapes = Vec<(Option<String>, Option<(i64, i64, i64, i64)>)>;

fn placeholders(xml: &[u8]) -> Shapes {
    let doc = XmlDocument::parse(xml).unwrap();
    let mut out = Vec::new();
    fn walk(n: &RawNode, out: &mut Shapes) {
        for shape in n.elements() {
            if shape.is(QName::new(P, "sp")) {
                let kind = child(shape, P, "nvSpPr")
                    .and_then(|nv| child(nv, P, "nvPr"))
                    .and_then(|nv| child(nv, P, "ph"))
                    .and_then(|ph| ph.attr(QName::new("", "type")))
                    .map(str::to_owned);
                let rect = child(shape, P, "spPr")
                    .and_then(|pr| child(pr, A, "xfrm"))
                    .and_then(|x| {
                        let off = child(x, A, "off")?;
                        let ext = child(x, A, "ext")?;
                        let num = |n: &RawNode, a: &'static str| n.attr(QName::new("", a))?.parse::<i64>().ok();
                        Some((num(off, "x")?, num(off, "y")?, num(ext, "cx")?, num(ext, "cy")?))
                    });
                out.push((kind, rect));
            }
            walk(shape, out);
        }
    }
    walk(doc.root(), &mut out);
    out
}

/// `round(v · t / o)`, half an EMU up (ADR-0035 §1).
fn expect(v: i64, t: i64, o: i64) -> i64 {
    ((i128::from(v) * i128::from(t) + i128::from(o) / 2) / i128::from(o)) as i64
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

fn notes_master_part(p: &Presentation) -> String {
    p.package()
        .part_names()
        .find(|n| n.contains("notesMaster") && n.ends_with(".xml"))
        .unwrap()
        .to_owned()
}

#[test]
fn default_size_matches_new_byte_for_byte() {
    let a = Presentation::new_with(fixed(None)).unwrap().to_bytes().unwrap();
    let b = Presentation::new_with(fixed(Some(DEFAULT))).unwrap().to_bytes().unwrap();
    assert_eq!(a, b);
    // And `new()` itself, modulo the `core.xml` time.
    let fresh = Presentation::new().unwrap().to_bytes().unwrap();
    let stamp = regex::Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z").unwrap();
    let entries = |b: &[u8]| {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        let mut out = BTreeMap::new();
        for i in 0..z.len() {
            let mut e = z.by_index(i).unwrap();
            let mut s = Vec::new();
            e.read_to_end(&mut s).unwrap();
            let mut s = String::from_utf8(s).unwrap_or_default();
            if e.name().unwrap().ends_with("core.xml") {
                s = stamp.replace_all(&s, "NORMALIZED").into_owned();
            }
            out.insert(e.name().unwrap().into_owned(), s);
        }
        out
    };
    assert_eq!(entries(&fresh), entries(&a));
    // The default keeps the template's metadata.
    let mut p = Presentation::from_bytes(a).unwrap();
    let pres = String::from_utf8(part(&mut p, "ppt/presentation.xml")).unwrap();
    assert!(pres.contains(r#"<p:sldSz cx="12192000" cy="6858000"/>"#), "{pres}");
    let app = String::from_utf8(part(&mut p, "docProps/app.xml")).unwrap();
    assert!(app.contains("<PresentationFormat>Widescreen</PresentationFormat>"), "{app}");
}

#[test]
fn new_with_rejects_out_of_range_sizes() {
    for (cx, cy) in [(914_399, 6_858_000), (51_206_401, 6_858_000), (12_192_000, 0), (0, 0)] {
        let err = Presentation::new_with(fixed(Some((cx, cy)))).unwrap_err();
        assert!(matches!(err, Error::ValueOutOfRange { .. }), "{err:?}");
    }
}

/// Checks one custom size end to end: `p:sldSz`, `app.xml`, the scaled
/// master and layouts, the refitted slide image, and slide/notes creation.
fn check_custom_size(size: (i64, i64), sld_img: (i64, i64, i64, i64)) {
    let mut p = Presentation::new_with(fixed(Some(size))).unwrap();
    let pres = String::from_utf8(part(&mut p, "ppt/presentation.xml")).unwrap();
    assert!(
        pres.contains(&format!(r#"<p:sldSz cx="{}" cy="{}"/>"#, size.0, size.1)),
        "{pres}"
    );
    assert!(pres.contains(r#"<p:notesSz cx="6858000" cy="9144000"/>"#), "{pres}");
    let app = String::from_utf8(part(&mut p, "docProps/app.xml")).unwrap();
    assert!(app.contains("<PresentationFormat>Custom</PresentationFormat>"), "{app}");

    // Every placeholder of the master and all 11 layouts moved per axis
    // and lies inside the new slide.
    let mut q = Presentation::new_with(fixed(None)).unwrap();
    let layouts: Vec<(String, String)> =
        p.layouts().unwrap().into_iter().map(|l| (l.master_part, l.part)).collect();
    assert_eq!(layouts.len(), 11);
    let mut parts = vec![layouts[0].0.clone()];
    parts.extend(layouts.iter().map(|(_, part)| part.clone()));
    for name in &parts {
        let scaled = placeholders(&part(&mut p, name));
        let original = placeholders(&part(&mut q, name));
        assert_eq!(scaled.len(), original.len(), "{name}");
        assert!(!scaled.is_empty(), "{name}");
        for ((kind, rect), (_, want)) in scaled.iter().zip(original.iter()) {
            let (Some((x, y, cx, cy)), Some((ox, oy, ocx, ocy))) = (rect, want) else {
                continue; // inherited geometry (dt/ftr/sldNum): the master moved
            };
            assert_eq!(
                (*x, *y, *cx, *cy),
                (
                    expect(*ox, size.0, DEFAULT.0),
                    expect(*oy, size.1, DEFAULT.1),
                    expect(*ocx, size.0, DEFAULT.0),
                    expect(*ocy, size.1, DEFAULT.1),
                ),
                "{name} {kind:?}"
            );
            assert!(
                *x >= 0 && *y >= 0 && *x + *cx <= size.0 && *y + *cy <= size.1,
                "{name} {kind:?} escapes the slide: {rect:?}"
            );
        }
    }

    // The notes master's slide image matches the new ratio; the rest of
    // the notes page is untouched.
    let nm = notes_master_part(&p);
    let shapes = placeholders(&part(&mut p, &nm));
    let img = shapes.iter().find(|(k, _)| k.as_deref() == Some("sldImg")).unwrap().1.unwrap();
    assert_eq!(img, sld_img, "{nm}");
    let body = shapes.iter().find(|(k, _)| k.as_deref() == Some("body")).unwrap().1.unwrap();
    assert_eq!(body, (685800, 4400550, 5486400, 3600450), "{nm}");

    // Slides and notes still work at the new size.
    for l in p.layouts().unwrap() {
        p.add_slide(&l, None).unwrap();
    }
    assert_eq!(p.slide_count(), 11);
    p.ensure_notes_slide(0).unwrap();
    Presentation::from_bytes(p.to_bytes().unwrap()).unwrap();
}

#[test]
fn new_with_pptxgenjs_16x9() {
    // 16:9 in, 16:9 out: the slide image keeps its box.
    check_custom_size(WIDE_16X9, (685800, 1143000, 5486400, 3086100));
}

#[test]
fn new_with_4x3() {
    // `fit` keeps the height and centres: 685800 + (5486400 − 4114800)/2.
    check_custom_size(FOUR_X3, (1371600, 1143000, 4114800, 3086100));
}

#[test]
fn new_with_scales_a_known_placeholder() {
    // Title Slide's title: 1524000,1122363 + 9144000×2387600 at 0.75.
    let mut p = Presentation::new_with(fixed(Some(WIDE_16X9))).unwrap();
    let layout = p.layouts().unwrap().into_iter().find(|l| l.name.as_deref() == Some("Title Slide")).unwrap().part;
    let shapes = placeholders(&part(&mut p, &layout));
    let title = shapes.iter().find(|(k, _)| k.as_deref() == Some("ctrTitle")).unwrap().1.unwrap();
    assert_eq!(title, (1143000, 841772, 6858000, 1790700));
}

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{FIX}/{rel}")).unwrap()
}

const SLD_NOTES: &str = "python-pptx/sld-notes.pptx";

#[test]
fn set_slide_size_changes_only_size_and_type() {
    // The fixture carries `type="screen4x3"`.
    let mut p = Presentation::from_bytes(fixture(SLD_NOTES)).unwrap();
    let before = p.to_bytes().unwrap();
    p.set_slide_size(12_192_000, 6_858_000).unwrap();
    let after = p.to_bytes().unwrap();
    // Every other part keeps its compressed bytes (`app.xml` included).
    let (a, b) = (raw_entries(&before), raw_entries(&after));
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for (name, entry) in &a {
        if name != "ppt/presentation.xml" {
            assert_eq!(entry, &b[name], "{name}");
        }
    }
    // …and `presentation.xml` differs only inside `p:sldSz`.
    let norm = |b: &[u8]| {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        let mut s = String::new();
        z.by_name("ppt/presentation.xml").unwrap().read_to_string(&mut s).unwrap();
        let re = regex::Regex::new(r"<p:sldSz[^>]*/>").unwrap();
        assert_eq!(re.find_iter(&s).count(), 1);
        (re.replace_all(&s, "<p:sldSz/>").into_owned(), re.find(&s).unwrap().as_str().to_owned())
    };
    let (norm_before, _) = norm(&before);
    let (norm_after, element) = norm(&after);
    assert_eq!(norm_before, norm_after);
    assert_eq!(element, r#"<p:sldSz cx="12192000" cy="6858000"/>"#, "{element}");
}

#[test]
fn set_slide_size_same_size_is_a_noop() {
    let mut p = Presentation::from_bytes(fixture(SLD_NOTES)).unwrap();
    let before = p.to_bytes().unwrap();
    p.set_slide_size(9_144_000, 6_858_000).unwrap();
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn set_slide_size_inserts_a_missing_element() {
    let bytes = patch(&fixture(SLD_NOTES), "ppt/presentation.xml", |s| {
        assert!(s.contains("<p:sldSz"), "{s}");
        let re = regex::Regex::new(r"<p:sldSz[^>]*/>").unwrap();
        re.replace_all(&s, "").into_owned()
    });
    let mut p = Presentation::from_bytes(bytes).unwrap();
    let before = p.to_bytes().unwrap();
    p.set_slide_size(12_192_000, 6_858_000).unwrap();
    let after = p.to_bytes().unwrap();
    let text = |b: &[u8]| {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        let mut s = String::new();
        z.by_name("ppt/presentation.xml").unwrap().read_to_string(&mut s).unwrap();
        s
    };
    let (before_text, after_text) = (text(&before), text(&after));
    assert!(!before_text.contains("sldSz"), "{before_text}");
    // Inserted once, at the schema position (before `p:notesSz`), and
    // nothing else in the part changed.
    let inserted = r#"<p:sldSz cx="12192000" cy="6858000"/>"#;
    assert_eq!(after_text.matches("<p:sldSz").count(), 1, "{after_text}");
    assert!(after_text.contains(inserted), "{after_text}");
    assert!(
        after_text.find("<p:sldSz").unwrap() < after_text.find("<p:notesSz").unwrap(),
        "{after_text}"
    );
    assert!(
        after_text.find("</p:sldIdLst>").unwrap() < after_text.find("<p:sldSz").unwrap(),
        "{after_text}"
    );
    assert_eq!(after_text.replacen(inserted, "", 1), before_text);
}

#[test]
fn set_slide_size_refusals_change_nothing() {
    let mut p = Presentation::from_bytes(fixture(SLD_NOTES)).unwrap();
    let before = p.to_bytes().unwrap();
    for (cx, cy) in [(914_399, 6_858_000), (51_206_401, 6_858_000), (0, 0)] {
        let err = p.set_slide_size(cx, cy).unwrap_err();
        assert!(matches!(err, Error::ValueOutOfRange { .. }), "{err:?}");
    }
    assert_eq!(p.to_bytes().unwrap(), before);

    let ac = patch(&fixture(SLD_NOTES), "ppt/presentation.xml", |s| {
        let re = regex::Regex::new(r"<p:sldSz[^>]*/>").unwrap();
        re.replace(
            &s,
            format!(
                "<mc:AlternateContent xmlns:mc=\"{MC}\" xmlns:f=\"urn:f\">\
                 <mc:Choice Requires=\"f\"><p:sldSz cx=\"9144000\" cy=\"6858000\"/></mc:Choice>\
                 <mc:Fallback/></mc:AlternateContent>"
            )
            .as_str(),
        )
        .into_owned()
    });
    let mut p = Presentation::from_bytes(ac).unwrap();
    let before = p.to_bytes().unwrap();
    let err = p.set_slide_size(12_192_000, 6_858_000).unwrap_err();
    assert!(matches!(err, Error::InsideAlternateContent), "{err:?}");
    assert_eq!(p.to_bytes().unwrap(), before);
}

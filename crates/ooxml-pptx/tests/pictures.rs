//! Pictures on slides (ADR-0012 §4.5, G1): `add_picture`, alt text, and click
//! links on `p:pic`. PNG/JPEG/GIF round-trip through existing decks and
//! `Presentation::new()`; media parts deduplicate by bytes; content types
//! follow review N7; refusals are byte-identical; untouched parts keep their
//! bytes.

use std::assert_matches;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use ooxml_pptx::{Error, LinkEvent, LinkSpec, LinkTarget, Presentation, Rect, ShapeKind};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");
const FIRST_SLIDE: &str = "ppt/slides/slide1.xml";
const SECOND_SLIDE: &str = "ppt/slides/slide2.xml";
const TYPES: &str = "[Content_Types].xml";
const IMAGE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const LINK_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

const RECT: Rect = Rect { x: 1_000, y: 2_000, cx: 300_000, cy: 400_000 };

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{FIX}/{rel}")).unwrap()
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

fn part(b: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// Rewrites one entry (or adds it) in a package.
fn patch(b: &[u8], name: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    let mut seen = false;
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let n = e.name().unwrap().into_owned();
        let mut s = Vec::new();
        e.read_to_end(&mut s).unwrap();
        if n == name {
            seen = true;
            s = f(String::from_utf8(s).unwrap()).into_bytes();
        }
        w.start_file(n, opts).unwrap();
        w.write_all(&s).unwrap();
    }
    if !seen {
        w.start_file(name, opts).unwrap();
        w.write_all(f(String::new()).as_bytes()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// The output of an untouched open → save, the reference for "nothing changed".
fn unchanged(b: &[u8]) -> Vec<u8> {
    Presentation::from_bytes(b.to_vec()).unwrap().to_bytes().unwrap()
}

/// A minimal PNG: IHDR `w`×`h`, optional `pHYs` in pixels per metre, IEND.
/// CRCs are zero: the sniffer only reads the structure.
fn png(w: u32, h: u32, ppm: Option<(u32, u32)>) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend(13u32.to_be_bytes());
    v.extend(b"IHDR");
    v.extend(w.to_be_bytes());
    v.extend(h.to_be_bytes());
    v.extend([8u8, 6, 0, 0, 0]);
    v.extend([0u8; 4]);
    if let Some((x, y)) = ppm {
        v.extend(9u32.to_be_bytes());
        v.extend(b"pHYs");
        v.extend(x.to_be_bytes());
        v.extend(y.to_be_bytes());
        v.push(1);
        v.extend([0u8; 4]);
    }
    v.extend(0u32.to_be_bytes());
    v.extend(b"IEND");
    v.extend([0u8; 4]);
    v
}

/// A minimal JPEG: SOI, optional JFIF APP0 with `dpi`, SOF0 `w`×`h`.
fn jpeg(w: u16, h: u16, dpi: Option<(u16, u16)>) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8];
    if let Some((x, y)) = dpi {
        v.extend([0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 1]);
        v.extend(x.to_be_bytes());
        v.extend(y.to_be_bytes());
        v.extend([0, 0]);
    }
    v.extend([0xFF, 0xC0, 0, 11, 8]);
    v.extend(h.to_be_bytes());
    v.extend(w.to_be_bytes());
    v.extend([1, 1, 0x11, 0]);
    v
}

/// A minimal GIF89a: `w`×`h`, no DPI anywhere in the format.
fn gif(w: u16, h: u16) -> Vec<u8> {
    let mut v = b"GIF89a".to_vec();
    v.extend(w.to_le_bytes());
    v.extend(h.to_le_bytes());
    v.extend([0u8; 3]);
    v
}

/// The last `<p:pic>` block of a slide part.
fn last_pic(xml: &str) -> &str {
    let start = xml.rfind("<p:pic>").expect("a p:pic");
    let end = start + xml[start..].find("</p:pic>").unwrap() + "</p:pic>".len();
    &xml[start..end]
}

fn image_rels(p: &Presentation, slide: &str) -> Vec<(String, String)> {
    let rels = p.package().relationships(slide).unwrap();
    rels.by_type(IMAGE_REL).map(|r| (r.id.clone(), rels.resolve(r).unwrap())).collect()
}

/// Adds a raw entry (binary-safe) to a package.
fn add_entry(b: &[u8], name: &str, data: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let n = e.name().unwrap().into_owned();
        let mut s = Vec::new();
        e.read_to_end(&mut s).unwrap();
        w.start_file(n, opts).unwrap();
        w.write_all(&s).unwrap();
    }
    w.start_file(name, opts).unwrap();
    w.write_all(data).unwrap();
    w.finish().unwrap().into_inner()
}

/// The `r:embed` value of a `<p:pic>` block.
fn embed_of(pic: &str) -> &str {
    let start = pic.find("r:embed=\"").unwrap() + "r:embed=\"".len();
    let end = start + pic[start..].find('"').unwrap();
    &pic[start..end]
}

#[test]
fn add_png_jpeg_gif_to_an_existing_deck() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    // Numbering is per extension: image1.png, image1.jpeg, image1.gif.
    let cases: [(&str, Vec<u8>, &str); 3] =
        [("png", png(2, 3, None), "image/png"), ("jpeg", jpeg(8, 4, None), "image/jpeg"), ("gif", gif(5, 7), "image/gif")];
    let first_id = deck.next_shape_id(0).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    for (i, (_, bytes, _)) in cases.iter().enumerate() {
        let mut shape = slide.add_picture(RECT, bytes).unwrap();
        shape.set_alt_text(Some(&format!("alt {i}"))).unwrap();
    }
    drop(slide);
    let output = deck.to_bytes().unwrap();

    // media parts, rels, content types
    let mut reopened = Presentation::from_bytes(output).unwrap();
    for (ext, bytes, ct) in cases.iter() {
        let media = format!("ppt/media/image1.{ext}");
        assert_eq!(reopened.package().read_part(&media).unwrap(), *bytes);
        assert_eq!(reopened.package().content_type(&media), Some(*ct));
    }
    let rels = image_rels(&reopened, FIRST_SLIDE);
    assert_eq!(rels.len(), 3);
    let types = part(&reopened.to_bytes().unwrap(), TYPES);
    // jpeg already had a Default of the same type: nothing added for it.
    assert_eq!(types.matches("Extension=\"jpeg\"").count(), 1);
    assert!(types.contains("Extension=\"png\" ContentType=\"image/png\""), "{types}");
    assert!(types.contains("Extension=\"gif\" ContentType=\"image/gif\""), "{types}");
    assert!(!types.contains("image1.png"), "{types}");

    // the three p:pic shapes, last in z-order
    let xml = part(&reopened.to_bytes().unwrap(), FIRST_SLIDE);
    assert_eq!(xml.matches("<p:pic>").count(), 3);
    let slide = reopened.slide(0).unwrap();
    let shapes = slide.shapes();
    for (i, shape) in shapes[shapes.len() - 3..].iter().enumerate() {
        let id = first_id + i as u32;
        assert_eq!(*shape.kind(), ShapeKind::Picture);
        assert_eq!(shape.id().unwrap(), id);
        assert_eq!(shape.name().unwrap(), format!("Picture {}", id - 1));
        let pair = format!("name=\"Picture {}\" descr=\"alt {i}\"", id - 1);
        assert!(xml.contains(&pair), "{pair}\n{xml}");
    }
    let pic = last_pic(&xml);
    let rid = rels.iter().find(|(_, t)| t.ends_with("image1.gif")).map(|(id, _)| id).unwrap();
    for expected in [
        format!("name=\"Picture {}\"", first_id + 2 - 1),
        "<p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr>".into(),
        "<p:nvPr/>".into(),
        format!("r:embed=\"{rid}\""),
        "<a:stretch><a:fillRect/></a:stretch>".into(),
        "<a:off x=\"1000\" y=\"2000\"/><a:ext cx=\"300000\" cy=\"400000\"/>".into(),
        "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>".into(),
    ] {
        assert!(pic.contains(&expected), "{expected}\n{pic}");
    }
}

#[test]
fn add_picture_to_a_new_deck() {
    let mut deck = Presentation::new().unwrap();
    let blank = deck.layouts().unwrap()[6].clone();
    assert_eq!(blank.name.as_deref(), Some("Blank"));
    let mut slide = deck.add_slide(&blank, None).unwrap();
    slide.add_picture(RECT, &png(2, 3, None)).unwrap();
    drop(slide);
    let output = deck.to_bytes().unwrap();

    let mut reopened = Presentation::from_bytes(output).unwrap();
    assert_eq!(reopened.slide_count(), 1);
    assert_eq!(reopened.package().read_part("ppt/media/image1.png").unwrap(), png(2, 3, None));
    assert_eq!(reopened.package().content_type("ppt/media/image1.png"), Some("image/png"));
    assert_eq!(image_rels(&reopened, "ppt/slides/slide1.xml").len(), 1);
    let types = part(&reopened.to_bytes().unwrap(), TYPES);
    assert!(types.contains("Extension=\"png\" ContentType=\"image/png\""), "{types}");
    let slide = reopened.slide(0).unwrap();
    let shapes = slide.shapes();
    assert_eq!(shapes.len(), 1);
    assert_eq!(*shapes[0].kind(), ShapeKind::Picture);
    assert_eq!(shapes[0].id().unwrap(), 2);
    assert_eq!(shapes[0].name().unwrap(), "Picture 1");
}

#[test]
fn same_bytes_on_two_slides_share_one_media_part() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_eq!(deck.slide_count(), 2);
    let bytes = png(2, 3, None);
    deck.slide_mut(0).unwrap().add_picture(RECT, &bytes).unwrap();
    deck.slide_mut(1).unwrap().add_picture(RECT, &bytes).unwrap();
    let output = deck.to_bytes().unwrap();

    let reopened = Presentation::from_bytes(output).unwrap();
    let media: Vec<_> =
        reopened.package().part_names().filter(|n| n.starts_with("ppt/media/")).collect();
    assert_eq!(media, ["ppt/media/image1.png"]);
    assert_eq!(reopened.package().read_part(media[0]).unwrap(), bytes);
    // each slide has its own image relationship to the shared part
    assert_eq!(
        image_rels(&reopened, FIRST_SLIDE).iter().map(|(_, t)| t.clone()).collect::<Vec<_>>(),
        ["ppt/media/image1.png"]
    );
    assert_eq!(
        image_rels(&reopened, SECOND_SLIDE).iter().map(|(_, t)| t.clone()).collect::<Vec<_>>(),
        ["ppt/media/image1.png"]
    );
    // adding the same bytes again on the same slide reuses its relationship
    let mut deck = reopened;
    deck.slide_mut(0).unwrap().add_picture(RECT, &bytes).unwrap();
    assert_eq!(image_rels(&deck, FIRST_SLIDE).len(), 1);
    let media: Vec<_> = deck.package().part_names().filter(|n| n.starts_with("ppt/media/")).collect();
    assert_eq!(media, ["ppt/media/image1.png"]);
}

#[test]
fn zero_size_uses_the_header_dpi() {
    // (bytes, expected cx, cy): 96 dpi default, PNG pHYs, JFIF, GIF without DPI
    let cases: [(Vec<u8>, i64, i64); 4] = [
        (png(2, 3, None), 2 * 914_400 / 96, 3 * 914_400 / 96),
        (png(4, 2, Some((5670, 5670))), 4 * 914_400 / 144, 2 * 914_400 / 144),
        (jpeg(8, 4, Some((72, 72))), 8 * 914_400 / 72, 4 * 914_400 / 72),
        (gif(5, 7), 5 * 914_400 / 96, 7 * 914_400 / 96),
    ];
    for (bytes, cx, cy) in &cases {
        let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
        deck.slide_mut(0)
            .unwrap()
            .add_picture(Rect { x: 100, y: 200, cx: 0, cy: 0 }, bytes)
            .unwrap();
        let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
        let pic = last_pic(&xml).to_owned();
        let expected = format!("<a:off x=\"100\" y=\"200\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/>");
        assert!(pic.contains(&expected), "{expected}\n{pic}");
    }
}

#[test]
fn n7_default_with_another_type_yields_override() {
    // A deck whose Default for png names another type (spec: "Default
    // Extension=png が別型"): the new part takes an Override, the Default
    // is untouched.
    let input = patch(&fixture("poi/sample.pptx"), TYPES, |types| {
        assert!(!types.contains("Extension=\"png\""));
        types.replace(
            "Extension=\"jpeg\"",
            "Extension=\"png\" ContentType=\"application/octet-stream\"/><Default Extension=\"jpeg\"",
        )
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().add_picture(RECT, &png(2, 3, None)).unwrap();
    let output = deck.to_bytes().unwrap();
    let types = part(&output, TYPES);
    assert!(types.contains("Extension=\"png\" ContentType=\"application/octet-stream\""), "{types}");
    assert!(
        types.contains(
            "PartName=\"/ppt/media/image1.png\" ContentType=\"image/png\""
        ),
        "{types}"
    );
    let reopened = Presentation::from_bytes(output).unwrap();
    assert_eq!(reopened.package().content_type("ppt/media/image1.png"), Some("image/png"));
}

#[test]
fn n7_would_retype_part_falls_back_to_override() {
    // No Default for jpeg, but `docProps/thumbnail.jpeg` has that extension
    // and no Override: `add_default_content_type` refuses with
    // `WouldRetypePart`, so the new part takes an Override instead of an
    // error.
    let input = patch(&fixture("poi/sample.pptx"), TYPES, |types| {
        assert!(types.contains("<Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>"));
        types.replace("<Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>", "")
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().add_picture(RECT, &jpeg(8, 4, None)).unwrap();
    let output = deck.to_bytes().unwrap();
    let types = part(&output, TYPES);
    assert!(!types.contains("Extension=\"jpeg\""), "{types}");
    assert!(
        types.contains("PartName=\"/ppt/media/image1.jpeg\" ContentType=\"image/jpeg\""),
        "{types}"
    );
    let reopened = Presentation::from_bytes(output).unwrap();
    assert_eq!(reopened.package().content_type("ppt/media/image1.jpeg"), Some("image/jpeg"));
    // the untyped thumbnail is untouched and still untyped
    assert_eq!(reopened.package().content_type("docProps/thumbnail.jpeg"), None);
}

#[test]
fn refusals_leave_the_package_byte_identical() {
    let input = fixture("poi/sample.pptx");
    // unknown format
    for bad in [b"definitely not an image".to_vec(), b"<svg/>".to_vec()] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0).unwrap().add_picture(RECT, &bad).map(|_| ()),
            Err(Error::UnsupportedImage)
        );
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
    // broken headers: PNG magic without IHDR, zero size, JPEG SOI only
    for bad in [b"\x89PNG\r\n\x1a\nnope".to_vec(), vec![0xFF, 0xD8], b"GIF89a\x05\0".to_vec()] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0).unwrap().add_picture(RECT, &bad).map(|_| ()),
            Err(Error::UnsupportedImage)
        );
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
    // a zero width or height refuses for every format, whatever the rect
    for bad in [png(0, 3, None), png(2, 0, None), gif(0, 7)] {
        for rect in [RECT, Rect { cx: 0, cy: 0, ..RECT }] {
            let mut deck = Presentation::from_bytes(input.clone()).unwrap();
            assert_matches!(
                deck.slide_mut(0).unwrap().add_picture(rect, &bad).map(|_| ()),
                Err(Error::UnsupportedImage)
            );
            assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
        }
    }
    // invalid rects (a zero cx alone is valid; both zero means auto size)
    for rect in [
        Rect { cx: -1, ..RECT },
        Rect { cy: -1, ..RECT },
        Rect { x: 27_273_042_329_601, ..RECT },
        Rect { cx: 27_273_042_316_901, ..RECT },
    ] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0).unwrap().add_picture(rect, &png(2, 3, None)).map(|_| ()),
            Err(Error::ValueOutOfRange { .. })
        );
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
}

#[test]
fn added_picture_keeps_other_parts_byte_identical() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().add_picture(RECT, &png(2, 3, None)).unwrap();
    let output = deck.to_bytes().unwrap();

    let mut before = raw_entries(&input);
    let mut after = raw_entries(&output);
    // involved: the edited slide, its rels (new image relationship),
    // [Content_Types].xml (new Default), the new media part
    for name in [FIRST_SLIDE, "ppt/slides/_rels/slide1.xml.rels", TYPES] {
        before.remove(name).unwrap();
        after.remove(name).unwrap();
    }
    after.remove("ppt/media/image1.png").unwrap();
    assert_eq!(before, after);

    // registries only gain entries: every old relationship still resolves
    let before_rels = part(&input, "ppt/slides/_rels/slide1.xml.rels");
    let after_rels = part(&output, "ppt/slides/_rels/slide1.xml.rels");
    for rel in before_rels.match_indices("<Relationship ") {
        let end = before_rels[rel.0..].find("/>").unwrap();
        assert!(after_rels.contains(&before_rels[rel.0..rel.0 + end]), "{after_rels}");
    }
}

#[test]
fn alt_text_sets_and_removes_on_any_shape() {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    let mut pic = slide.add_picture(RECT, &png(2, 3, None)).unwrap();
    pic.set_alt_text(Some("A red circle & <logo>")).unwrap();
    // an existing text shape takes alt text too
    let text_id =
        slide.as_slide().shapes().into_iter().find(|s| s.text_body().is_some()).unwrap().id().unwrap();
    slide.shape_mut_by_id(text_id).unwrap().set_alt_text(Some("title \"quoted\"")).unwrap();
    drop(slide);

    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(xml.contains("descr=\"A red circle &amp; &lt;logo>\""), "{xml}");
    assert!(xml.contains("descr=\"title &quot;quoted&quot;\""), "{xml}");

    // removing, and setting the same value, are quiet
    let mut slide = deck.slide_mut(0).unwrap();
    let pic_id = slide.as_slide().shapes().last().unwrap().id().unwrap();
    slide.shape_mut_by_id(pic_id).unwrap().set_alt_text(None).unwrap();
    slide.shape_mut_by_id(text_id).unwrap().set_alt_text(Some("title \"quoted\"")).unwrap();
    drop(slide);
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(!xml.contains("A red circle"), "{xml}");
    assert!(xml.contains("descr=\"title &quot;quoted&quot;\""), "{xml}");

    // an invalid character refuses without changing anything
    let before = deck.to_bytes().unwrap();
    assert_matches!(
        deck.slide_mut(0).unwrap().shape_mut_by_id(text_id).unwrap().set_alt_text(Some("a\u{1}")),
        Err(Error::InvalidXmlChar { .. })
    );
    assert_eq!(deck.to_bytes().unwrap(), before);
}

#[test]
fn click_link_on_a_picture() {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    let mut pic = slide.add_picture(RECT, &png(2, 3, None)).unwrap();
    let link = LinkSpec::new(LinkTarget::Url("https://example.org/pic".into()));
    pic.set_action(LinkEvent::Click, Some(&link)).unwrap();
    drop(slide);

    let output = deck.to_bytes().unwrap();
    let xml = part(&output, FIRST_SLIDE);
    let pic = last_pic(&xml);
    assert!(pic.contains("<a:hlinkClick"), "{pic}");
    let mut reopened = Presentation::from_bytes(output).unwrap();
    let rels = reopened.package().relationships(FIRST_SLIDE).unwrap();
    let href = rels
        .by_type(LINK_REL)
        .find(|r| r.target == "https://example.org/pic")
        .expect("hyperlink rel");
    assert!(pic.contains(format!("r:id=\"{}\"", href.id).as_str()), "{pic}");

    // clearing through a fresh handle works too
    let mut slide = reopened.slide_mut(0).unwrap();
    let pic_id = slide.as_slide().shapes().last().unwrap().id().unwrap();
    slide.shape_mut_by_id(pic_id).unwrap().set_action(LinkEvent::Click, None).unwrap();
    drop(slide);
    let xml = part(&reopened.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(!last_pic(&xml).contains("hlinkClick"), "{xml}");
}

#[test]
fn trailing_alternate_content_with_a_shape_refuses_and_stays_identical() {
    // The Fallback holds a p:pic and an extLst, so the ranked append would
    // place the new picture before the AC, leaving that shape above it
    // (same patch as the text-box z-order test in structure.rs).
    let input = patch(&fixture("open-xml-sdk/Of16-01.pptx"), FIRST_SLIDE, |xml| {
        xml.replace(
            "</mc:Fallback></mc:AlternateContent></p:spTree>",
            "<p:extLst/></mc:Fallback></mc:AlternateContent></p:spTree>",
        )
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let result = deck.slide_mut(0).unwrap().add_picture(RECT, &png(2, 3, None)).map(|_| ());
    assert_matches!(result, Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_))));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
}

#[test]
fn reuses_fixture_image_parts_wherever_they_live() {
    // (1) a plain ppt/media part of the fixture
    let input = fixture("poi/shapes.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let jpg = deck.package().read_part("ppt/media/image1.jpg").unwrap();
    let before: Vec<String> = deck.package().part_names().map(str::to_owned).collect();
    deck.slide_mut(0).unwrap().add_picture(RECT, &jpg).unwrap();
    let after: Vec<String> = deck.package().part_names().map(str::to_owned).collect();
    assert_eq!(before, after, "no new part for reused bytes");
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    let rels = deck.package().relationships(FIRST_SLIDE).unwrap();
    let target = rels.resolve(rels.by_id(embed_of(last_pic(&xml))).unwrap()).unwrap();
    assert_eq!(target, "ppt/media/image1.jpg");

    // (2) an image-typed part outside ppt/media/ (docProps thumbnail)
    let thumb = deck.package().read_part("docProps/thumbnail.jpeg").unwrap();
    let before: Vec<String> = deck.package().part_names().map(str::to_owned).collect();
    deck.slide_mut(1).unwrap().add_picture(RECT, &thumb).unwrap();
    let after: Vec<String> = deck.package().part_names().map(str::to_owned).collect();
    assert_eq!(before, after, "no new part for reused bytes");
    let xml = part(&deck.to_bytes().unwrap(), SECOND_SLIDE);
    let rels = deck.package().relationships(SECOND_SLIDE).unwrap();
    let target = rels.resolve(rels.by_id(embed_of(last_pic(&xml))).unwrap()).unwrap();
    assert_eq!(target, "docProps/thumbnail.jpeg");

    // (3) an Override-typed part with another extension, outside ppt/media/
    let bytes = png(2, 3, None);
    let input = add_entry(&fixture("poi/sample.pptx"), "docProps/cover.bin", &bytes);
    let input = patch(&input, TYPES, |types| {
        types.replace("</Types>", "<Override PartName=\"/docProps/cover.bin\" ContentType=\"image/png\"/></Types>")
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let before: Vec<String> = deck.package().part_names().map(str::to_owned).collect();
    deck.slide_mut(0).unwrap().add_picture(RECT, &bytes).unwrap();
    let after: Vec<String> = deck.package().part_names().map(str::to_owned).collect();
    assert_eq!(before, after, "no new part for reused bytes");
    let types = part(&deck.to_bytes().unwrap(), TYPES);
    assert!(!types.contains("image1.png"), "{types}");
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    let rels = deck.package().relationships(FIRST_SLIDE).unwrap();
    let target = rels.resolve(rels.by_id(embed_of(last_pic(&xml))).unwrap()).unwrap();
    assert_eq!(target, "docProps/cover.bin");
}

// Review PR #903 M1: `LayoutMut::add_picture_with_options` (svg, crop, ellipse).
#[test]
fn layout_picture_with_options_writes_svg_crop_and_ellipse() {
    use ooxml_pptx::{PictureCrop, PictureGeometry, PictureOptions};
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"3\"/>";
    let mut deck = Presentation::new().unwrap();
    let layout = deck.add_layout(0, "Pic Layout").unwrap();
    let options = PictureOptions {
        crop: Some(PictureCrop { left: 1000, top: 0, right: 2000, bottom: 5 }),
        geometry: PictureGeometry::Ellipse,
        svg: Some(svg),
        alpha: Some(50_000),
    };
    deck.layout_mut(&layout).unwrap().add_picture_with_options(RECT, &png(2, 3, None), options).unwrap();
    let out = deck.to_bytes().unwrap();
    let xml = part(&out, &layout.part);
    // ADR-0037 M1 additional unit C: alphaModFix comes before the blip's extLst (CT_Blip order).
    for token in ["<a:srcRect l=\"1000\" t=\"0\" r=\"2000\" b=\"5\"", "asvg:svgBlip", "prst=\"ellipse\"", "<a:alphaModFix amt=\"50000\"/><a:extLst>"] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    let reopened = Presentation::from_bytes(out).unwrap();
    assert_eq!(image_rels(&reopened, &layout.part).len(), 2);

    // Refusals (a DTD in the svg, an unsniffable fallback, crossing crop edges, alpha out of 0..=100000) leave the bytes identical.
    let base = deck.to_bytes().unwrap();
    let bad_svg: &[u8] = b"<!DOCTYPE svg [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><svg xmlns=\"http://www.w3.org/2000/svg\">&x;</svg>";
    let crossing = PictureCrop { left: 50_000, top: 0, right: 50_000, bottom: 0 };
    for (raster, opts, want_svg) in [
        (png(2, 3, None), PictureOptions { svg: Some(bad_svg), ..Default::default() }, true),
        (b"not an image".to_vec(), PictureOptions { svg: Some(svg), ..Default::default() }, true),
        (png(2, 3, None), PictureOptions { crop: Some(crossing), ..Default::default() }, false),
        (png(2, 3, None), PictureOptions { alpha: Some(100_001), ..Default::default() }, false),
        (png(2, 3, None), PictureOptions { alpha: Some(-1), ..Default::default() }, false),
    ] {
        let mut d = Presentation::from_bytes(base.clone()).unwrap();
        let layout = d.layouts().unwrap().into_iter().find(|l| l.name.as_deref() == Some("Pic Layout")).unwrap();
        let err = d.layout_mut(&layout).unwrap().add_picture_with_options(RECT, &raster, opts).map(|_| ()).unwrap_err();
        if want_svg { assert_matches!(err, Error::UnsupportedImage) } else { assert_matches!(err, Error::ValueOutOfRange { .. }) }
        assert_eq!(d.to_bytes().unwrap(), unchanged(&base));
    }
}

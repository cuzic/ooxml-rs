//! Creating slide layouts (ADR-0036): `add_layout`, `layout_mut` with
//! placeholders, fixed objects and backgrounds, slides from new layouts,
//! idx allocation, layout→master inheritance, refusals byte-identical,
//! and locality.

use std::assert_matches;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use ooxml_pptx::{
    ColorSpec, Error, LinkEvent, LinkSpec, LinkTarget, PlaceholderKind, Presentation, Rect,
    ShapeKind, SlideBackground, TextItem, WriteColor,
};
use ooxml_schema::dml::ShapeTypeValues;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");
const TYPES: &str = "[Content_Types].xml";
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const MASTER_RELS: &str = "ppt/slideMasters/_rels/slideMaster1.xml.rels";

const TITLE_RECT: Rect = Rect { x: 111_000, y: 222_000, cx: 333_000, cy: 444_000 };
const BODY_RECT: Rect = Rect { x: 555_000, y: 666_000, cx: 777_000, cy: 888_000 };
const PIC_RECT: Rect = Rect { x: 999_000, y: 111_000, cx: 222_000, cy: 333_000 };
const BOX_RECT: Rect = Rect { x: 10_000, y: 20_000, cx: 300_000, cy: 400_000 };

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

fn has(b: &[u8], name: &str) -> bool {
    zip::ZipArchive::new(Cursor::new(b)).unwrap().by_name(name).is_ok()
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

/// A minimal PNG: IHDR `w`×`h`, IEND. CRCs are zero: the sniffer only
/// reads the structure.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend(13u32.to_be_bytes());
    v.extend(b"IHDR");
    v.extend(w.to_be_bytes());
    v.extend(h.to_be_bytes());
    v.extend([8u8, 6, 0, 0, 0]);
    v.extend([0u8; 4]);
    v.extend(0u32.to_be_bytes());
    v.extend(b"IEND");
    v.extend([0u8; 4]);
    v
}

fn solid(r: u8, g: u8, b: u8) -> SlideBackground {
    SlideBackground::Solid(ColorSpec::from(WriteColor::Rgb([r, g, b])))
}

/// Builds a layout with placeholders, fixed objects and a background,
/// saves and reloads it, makes a slide from it, and checks the slide's
/// placeholders inherit the layout rects. Used for both a fixture deck
/// and `Presentation::new()`.
fn exercise(p: &mut Presentation) {
    let before_layouts: Vec<String> = p.layouts().unwrap().into_iter().map(|l| l.part).collect();
    let layout = p.add_layout(0, "G8 Layout").unwrap();
    assert_eq!(layout.master_index, 0);
    assert_eq!(layout.name.as_deref(), Some("G8 Layout"));
    assert!(layout.part.starts_with("ppt/slideLayouts/slideLayout"));
    assert!(!before_layouts.contains(&layout.part));
    {
        let mut l = p.layout_mut(&layout).unwrap();
        l.add_placeholder(PlaceholderKind::Title, TITLE_RECT, None, None).unwrap();
        l.add_placeholder(PlaceholderKind::Body, BODY_RECT, Some("Body Name"), Some("Enter text"))
            .unwrap();
        l.add_placeholder(PlaceholderKind::Picture, PIC_RECT, None, None).unwrap();
        l.add_text_box(BOX_RECT, "fixed box").unwrap();
        l.add_shape(BOX_RECT, ShapeTypeValues::Ellipse).unwrap();
        l.add_picture(BOX_RECT, &png(4, 5)).unwrap();
        l.add_table(BOX_RECT, 2, 3).unwrap();
        l.set_background(Some(solid(1, 2, 3))).unwrap();
    }
    // every new shape is reachable by id
    let ids: Vec<u32> = {
        let bytes = p.to_bytes().unwrap();
        let mut q = Presentation::from_bytes(bytes).unwrap();
        let deck = q.deck().unwrap();
        deck.layouts()
            .into_iter()
            .find(|s| s.part().part_name() == layout.part)
            .expect("new layout resolves")
            .shapes()
            .iter()
            .map(|s| s.id().unwrap())
            .collect()
    };
    assert!(ids.len() >= 7, "placeholders + objects: {ids:?}");
    {
        let mut l = p.layout_mut(&layout).unwrap();
        for id in ids {
            l.shape_mut_by_id(id).unwrap();
        }
    }
    let bytes = p.to_bytes().unwrap();
    let layout_xml = part(&bytes, &layout.part);
    assert!(layout_xml.contains("G8 Layout"), "layout name");
    assert!(layout_xml.contains("hasCustomPrompt=\"1\"") && layout_xml.contains("Enter text"), "prompt");
    assert!(layout_xml.contains("fixed box"), "fixed textbox");

    let mut q = Presentation::from_bytes(bytes).unwrap();
    let found: Vec<_> = q.layouts().unwrap().into_iter().filter(|l| l.part == layout.part).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name.as_deref(), Some("G8 Layout"));
    let at = q.slide_count();
    let slide_part = q.add_slide(&found[0], None).unwrap().info().part_name.clone();
    let out = q.to_bytes().unwrap();
    // fixed objects stay on the layout; only placeholders clone to the slide
    assert!(!part(&out, &slide_part).contains("fixed box"), "fixed box leaked to slide");

    let mut r = Presentation::from_bytes(out).unwrap();
    let deck = r.deck().unwrap();
    let slide = deck.slide(at).unwrap();
    let shapes = slide.slide().shapes();
    assert_eq!(shapes.len(), 3, "title + body + pic placeholders");
    for shape in &shapes {
        let ph = shape.placeholder().expect("is a placeholder");
        let want = match ph.kind().as_str() {
            "title" => TITLE_RECT,
            "body" => BODY_RECT,
            "pic" => PIC_RECT,
            other => panic!("unexpected placeholder {other}"),
        };
        assert_eq!(slide.slide_rect(shape).unwrap(), Some(want), "inherited rect");
    }
}

#[test]
fn fixture_layout_placeholders_objects_background_and_slide() {
    let input = fixture("poi/sample.pptx");
    let mut p = Presentation::from_bytes(input).unwrap();
    exercise(&mut p);
}

#[test]
fn new_deck_layout_placeholders_objects_background_and_slide() {
    let mut p = Presentation::new().unwrap();
    exercise(&mut p);
}

/// Every `id="N"` of `p:sldMasterId`/`p:sldLayoutId` in `xml`.
fn listed_ids(xml: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for tag in ["<p:sldMasterId ", "<p:sldLayoutId "] {
        for chunk in xml.split(tag).skip(1) {
            let v = chunk.split("id=\"").nth(1).unwrap().split('"').next().unwrap();
            out.push(v.parse::<u32>().unwrap());
        }
    }
    out
}

#[test]
fn ids_do_not_collide_across_two_masters() {
    let input = fixture("poi/bug68703.pptx");
    let mut p = Presentation::from_bytes(input).unwrap();
    let layouts_before = p.layouts().unwrap().len();
    let mut before = listed_ids(&part(&unchanged(&fixture("poi/bug68703.pptx")), "ppt/presentation.xml"));
    for m in ["ppt/slideMasters/slideMaster1.xml", "ppt/slideMasters/slideMaster2.xml"] {
        before.extend(listed_ids(&part(&unchanged(&fixture("poi/bug68703.pptx")), m)));
    }
    let max_before = before.iter().copied().max().unwrap();
    let layout = p.add_layout(0, "Two Masters").unwrap();
    let out = p.to_bytes().unwrap();
    let mut after = listed_ids(&part(&out, "ppt/presentation.xml"));
    for m in ["ppt/slideMasters/slideMaster1.xml", "ppt/slideMasters/slideMaster2.xml"] {
        after.extend(listed_ids(&part(&out, m)));
    }
    assert_eq!(after.len(), before.len() + 1);
    let mut sorted = after.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), after.len(), "ids collide: {after:?}");
    assert_eq!(sorted.iter().copied().max().unwrap(), max_before + 1);
    // the new layout resolves under master 0
    let mut q = Presentation::from_bytes(out).unwrap();
    assert_eq!(q.layouts().unwrap().len(), layouts_before + 1);
    let found = q.layouts().unwrap().into_iter().find(|l| l.part == layout.part).unwrap();
    assert_eq!(found.master_index, 0);
}

#[test]
fn idx_ten_despite_u32_max_on_master() {
    // PptxGenJS writes idx="4294967295" on slide-number placeholders; the
    // new placeholder still takes 10 (round 1 M2), never max + 1.
    let patched = patch(&fixture("poi/sample.pptx"), MASTER, |xml| {
        assert!(xml.contains("idx=\"4\""));
        xml.replacen("idx=\"4\"", "idx=\"4294967295\"", 1)
    });
    let mut p = Presentation::from_bytes(patched).unwrap();
    let layout = p.add_layout(0, "Max Idx").unwrap();
    p.layout_mut(&layout).unwrap().add_placeholder(PlaceholderKind::Body, BODY_RECT, None, None).unwrap();
    let xml = part(&p.to_bytes().unwrap(), &layout.part);
    assert!(xml.contains("type=\"body\" idx=\"10\""), "{xml}");
}

#[test]
fn idx_skips_leftover_slide_placeholder() {
    // A slide of the layout with a leftover idx 10 (its layout has no
    // body): the new body placeholder takes 11 (round 2 m1).
    let mut p = Presentation::new().unwrap();
    let layout = p.add_layout(0, "Leftover").unwrap();
    p.layout_mut(&layout).unwrap().add_placeholder(PlaceholderKind::Title, TITLE_RECT, None, None).unwrap();
    let from = p.layouts().unwrap().into_iter().find(|l| l.part == layout.part).unwrap();
    let slide_part = p.add_slide(&from, None).unwrap().info().part_name.clone();
    // rewrite the slide's title placeholder as a leftover body idx 10
    let bytes = p.to_bytes().unwrap();
    assert!(part(&bytes, &slide_part).contains("type=\"title\""));
    let patched = patch(&bytes, &slide_part, |xml| {
        xml.replacen("type=\"title\"", "type=\"body\" idx=\"10\"", 1)
    });
    let mut q = Presentation::from_bytes(patched).unwrap();
    let layout = q.layouts().unwrap().into_iter().find(|l| l.name.as_deref() == Some("Leftover")).unwrap();
    q.layout_mut(&layout).unwrap().add_placeholder(PlaceholderKind::Body, BODY_RECT, None, None).unwrap();
    let xml = part(&q.to_bytes().unwrap(), &layout.part);
    assert!(xml.contains("type=\"body\" idx=\"11\""), "{xml}");
}

#[test]
fn refusals_leave_the_package_byte_identical() {
    let input = fixture("poi/sample.pptx");
    // MasterIndexOutOfRange
    {
        let mut p = Presentation::from_bytes(input.clone()).unwrap();
        let before = p.to_bytes().unwrap();
        assert_matches!(p.add_layout(99, "x"), Err(Error::MasterIndexOutOfRange { index: 99 }));
        assert_eq!(p.to_bytes().unwrap(), before);
    }
    // InvalidXmlChar in the layout name
    {
        let mut p = Presentation::from_bytes(input.clone()).unwrap();
        let before = p.to_bytes().unwrap();
        assert_matches!(p.add_layout(0, "bad\x00name"), Err(Error::InvalidXmlChar { .. }));
        assert_eq!(p.to_bytes().unwrap(), before);
    }
    // LayoutNotFound
    {
        let mut p = Presentation::from_bytes(input.clone()).unwrap();
        let before = p.to_bytes().unwrap();
        let fake = p.layouts().unwrap().into_iter().next().unwrap();
        let fake = ooxml_pptx::LayoutRef { part: "ppt/slideLayouts/nope.xml".into(), ..fake };
        assert_matches!(p.layout_mut(&fake), Err(Error::LayoutNotFound(_)));
        assert_eq!(p.to_bytes().unwrap(), before);
    }
    // LayoutIdsExhausted: a master id already at u32::MAX
    {
        let patched = patch(&input, "ppt/presentation.xml", |xml| {
            xml.replacen("id=\"2147483648\"", "id=\"4294967295\"", 1)
        });
        let mut p = Presentation::from_bytes(patched).unwrap();
        let before = p.to_bytes().unwrap();
        assert_matches!(p.add_layout(0, "x"), Err(Error::LayoutIdsExhausted));
        assert_eq!(p.to_bytes().unwrap(), before);
    }
    // UnsupportedContent: a listed layout id is not a number
    {
        let patched = patch(&input, MASTER, |xml| {
            xml.replacen("id=\"2147483649\"", "id=\"abc\"", 1)
        });
        let mut p = Presentation::from_bytes(patched).unwrap();
        let before = p.to_bytes().unwrap();
        assert_matches!(p.add_layout(0, "x"), Err(Error::UnsupportedContent(_)));
        assert_eq!(p.to_bytes().unwrap(), before);
    }
    // UnsupportedContent: the master's list inside mc:AlternateContent
    {
        let patched = patch(&input, MASTER, |xml| {
            assert!(xml.contains("<p:sldLayoutIdLst>"));
            xml.replace(
                "<p:sldLayoutIdLst>",
                "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">\
                 <mc:Choice Requires=\"x\"><p:sldLayoutIdLst>",
            )
            .replace(
                "</p:sldLayoutIdLst>",
                "</p:sldLayoutIdLst></mc:Choice></mc:AlternateContent>",
            )
        });
        let mut p = Presentation::from_bytes(patched).unwrap();
        let before = p.to_bytes().unwrap();
        assert_matches!(p.add_layout(0, "x"), Err(Error::UnsupportedContent(_)));
        assert_eq!(p.to_bytes().unwrap(), before);
    }
    // DuplicatePlaceholder, InvalidXmlChar (name, prompt), UnsupportedAction
    {
        let mut p = Presentation::from_bytes(input.clone()).unwrap();
        let layout = p.add_layout(0, "Refusals").unwrap();
        p.layout_mut(&layout).unwrap().add_placeholder(PlaceholderKind::Title, TITLE_RECT, None, None).unwrap();
        let before = p.to_bytes().unwrap();
        let mut l = p.layout_mut(&layout).unwrap();
        assert_matches!(
            l.add_placeholder(PlaceholderKind::Title, TITLE_RECT, None, None),
            Err(Error::DuplicatePlaceholder)
        );
        assert_matches!(
            l.add_placeholder(PlaceholderKind::Body, BODY_RECT, Some("bad\x00"), None),
            Err(Error::InvalidXmlChar { .. })
        );
        assert_matches!(
            l.add_placeholder(PlaceholderKind::Body, BODY_RECT, None, Some("bad\x00")),
            Err(Error::InvalidXmlChar { .. })
        );
        drop(l);
        assert_eq!(p.to_bytes().unwrap(), before);
        // actions and run links on layout shapes refuse without changes
        {
            let mut l = p.layout_mut(&layout).unwrap();
            let mut ph = l.shape_mut_by_id(2).unwrap();
            ph.text_body_mut().unwrap().paragraph_mut(0).unwrap().add_run("link").unwrap();
        }
        let before_links = p.to_bytes().unwrap();
        let mut l = p.layout_mut(&layout).unwrap();
        let mut ph = l.shape_mut_by_id(2).unwrap();
        assert_matches!(
            ph.set_action(LinkEvent::Click, Some(&LinkSpec::new(LinkTarget::NoAction))),
            Err(Error::UnsupportedAction)
        );
        let mut body = ph.text_body_mut().unwrap();
        let mut para = body.paragraph_mut(0).unwrap();
        let mut run = para.run_mut(0).unwrap();
        assert_matches!(
            run.set_link(LinkEvent::Click, Some(&LinkSpec::new(LinkTarget::NoAction))),
            Err(Error::UnsupportedAction)
        );
        drop(run);
        drop(para);
        drop(body);
        drop(ph);
        drop(l);
        assert_eq!(p.to_bytes().unwrap(), before_links);
    }
}

#[test]
fn add_layout_changes_only_new_parts_master_types_and_rels() {
    let input = fixture("poi/sample.pptx");
    let before = unchanged(&input);
    let mut p = Presentation::from_bytes(input).unwrap();
    let layout = p.add_layout(0, "Local").unwrap();
    let after = p.to_bytes().unwrap();
    let layout_rels = layout.part.replacen("ppt/slideLayouts/", "ppt/slideLayouts/_rels/", 1).replace(".xml", ".xml.rels");
    assert!(has(&after, &layout.part), "new layout part");
    assert!(has(&after, &layout_rels), "new layout rels");
    let a = raw_entries(&before);
    let b = raw_entries(&after);
    for (name, v) in &a {
        if [MASTER, MASTER_RELS, TYPES].contains(&name.as_str()) {
            continue;
        }
        assert_eq!(b.get(name), Some(v), "untouched part {name}");
    }
    // the master gained the new id; the registries gained entries
    assert!(part(&after, MASTER).contains(&layout.part) || part(&after, MASTER_RELS).contains("slideLayout"));
    assert!(part(&after, TYPES).contains(&layout.part));
    // placeholder edits touch only the layout part
    let before2 = after.clone();
    p.layout_mut(&layout).unwrap().add_placeholder(PlaceholderKind::Body, BODY_RECT, None, None).unwrap();
    p.layout_mut(&layout).unwrap().add_text_box(BOX_RECT, "t").unwrap();
    let after2 = p.to_bytes().unwrap();
    let a2 = raw_entries(&before2);
    let b2 = raw_entries(&after2);
    for (name, v) in &a2 {
        if *name == layout.part {
            continue;
        }
        assert_eq!(b2.get(name), Some(v), "untouched part {name}");
    }
}

#[test]
fn animated_layout_paragraphs_refuse_like_slides() {
    // M1: an existing layout with `bldP build="p"` locks paragraph
    // structure edits with AnimatedParagraphs, byte-identical.
    let patched = patch(&fixture("poi/sample.pptx"), "ppt/slideLayouts/slideLayout1.xml", |xml| {
        xml.replacen(
            "</p:sldLayout>",
            "<p:timing><p:bldLst><p:bldP spid=\"25\" grpId=\"0\" build=\"p\"/></p:bldLst></p:timing></p:sldLayout>",
            1,
        )
    });
    let mut p = Presentation::from_bytes(patched).unwrap();
    let before = p.to_bytes().unwrap();
    let layout = p.layouts().unwrap().into_iter().find(|l| l.part == "ppt/slideLayouts/slideLayout1.xml").unwrap();
    let mut l = p.layout_mut(&layout).unwrap();
    let mut shape = l.shape_mut_by_id(25).unwrap();
    let mut body = shape.text_body_mut().unwrap();
    assert_matches!(
        body.set_text("a\nb\nc"),
        Err(Error::AnimatedParagraphs { shape_id: 25 })
    );
    drop(body);
    drop(shape);
    drop(l);
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn centered_title_counts_as_an_existing_title() {
    // m1: a layout with `ctrTitle` refuses a second Title as a duplicate.
    let mut p = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let layout = p
        .layouts()
        .unwrap()
        .into_iter()
        .find(|l| part(&p.to_bytes().unwrap(), &l.part).contains("type=\"ctrTitle\""))
        .expect("a layout with ctrTitle");
    let before = p.to_bytes().unwrap();
    let mut l = p.layout_mut(&layout).unwrap();
    assert_matches!(
        l.add_placeholder(PlaceholderKind::Title, TITLE_RECT, None, None),
        Err(Error::DuplicatePlaceholder)
    );
    drop(l);
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn add_layout_to_second_master() {
    // m2: the new id lands at the end of master 2's list, above every id
    // of both masters, and reloads with master_index == 1.
    let input = fixture("poi/bug68703.pptx");
    let base = unchanged(&input);
    let mut before = listed_ids(&part(&base, "ppt/presentation.xml"));
    for m in ["ppt/slideMasters/slideMaster1.xml", "ppt/slideMasters/slideMaster2.xml"] {
        before.extend(listed_ids(&part(&base, m)));
    }
    let max_before = before.iter().copied().max().unwrap();
    let mut p = Presentation::from_bytes(input).unwrap();
    let layout = p.add_layout(1, "Second Master Layout").unwrap();
    assert_eq!(layout.master_index, 1);
    p.layout_mut(&layout).unwrap().add_placeholder(PlaceholderKind::Title, TITLE_RECT, None, None).unwrap();
    let out = p.to_bytes().unwrap();
    let master2 = part(&out, "ppt/slideMasters/slideMaster2.xml");
    let list = master2.split("<p:sldLayoutIdLst>").nth(1).unwrap().split("</p:sldLayoutIdLst>").next().unwrap();
    let last = list.rsplit("<p:sldLayoutId ").next().unwrap();
    assert!(last.contains(&format!("id=\"{}\"", max_before + 1)), "{list}");
    let mut after = listed_ids(&part(&out, "ppt/presentation.xml"));
    for m in ["ppt/slideMasters/slideMaster1.xml", "ppt/slideMasters/slideMaster2.xml"] {
        after.extend(listed_ids(&part(&out, m)));
    }
    let mut sorted = after.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), after.len(), "ids collide: {after:?}");

    let mut q = Presentation::from_bytes(out).unwrap();
    let found = q.layouts().unwrap().into_iter().find(|l| l.part == layout.part).unwrap();
    assert_eq!(found.master_index, 1);
    assert_eq!(found.master_part, "ppt/slideMasters/slideMaster2.xml");
    let at = q.slide_count();
    q.add_slide(&found, None).unwrap();
    let mut r = Presentation::from_bytes(q.to_bytes().unwrap()).unwrap();
    let deck = r.deck().unwrap();
    let slide = deck.slide(at).unwrap();
    let shapes = slide.slide().shapes();
    assert_eq!(shapes.len(), 1);
    assert_eq!(slide.slide_rect(&shapes[0]).unwrap(), Some(TITLE_RECT));
}

#[test]
fn add_layout_creates_a_missing_list_at_its_schema_position() {
    // m2: without `p:sldLayoutIdLst` the master gains one after `p:clrMap`,
    // before `p:txStyles`.
    let patched = patch(&fixture("poi/sample.pptx"), MASTER, |xml| {
        let i = xml.find("<p:sldLayoutIdLst>").unwrap();
        let j = xml.find("</p:sldLayoutIdLst>").unwrap() + "</p:sldLayoutIdLst>".len();
        xml[..i].to_owned() + &xml[j..]
    });
    let mut p = Presentation::from_bytes(patched).unwrap();
    let layout = p.add_layout(0, "Fresh List").unwrap();
    let master = part(&p.to_bytes().unwrap(), MASTER);
    let clr = master.find("<p:clrMap").unwrap();
    let list = master.find("<p:sldLayoutIdLst>").unwrap();
    let styles = master.find("<p:txStyles").unwrap();
    assert!(clr < list && list < styles, "{master}");
    let mut q = Presentation::from_bytes(p.to_bytes().unwrap()).unwrap();
    assert!(q.layouts().unwrap().iter().any(|l| l.part == layout.part));
}

#[test]
fn layout_field_and_table_cell_links_refuse() {
    // m2: links on a layout's `a:fld` and table-cell runs are
    // UnsupportedAction, byte-identical.
    let mut p = Presentation::new().unwrap();
    let (layout_part, shape_id, para) = {
        let deck = p.deck().unwrap();
        let mut found = None;
        for sheet in deck.layouts() {
            for shape in sheet.shapes() {
                let Some(body) = shape.text_body() else { continue };
                for (k, pr) in body.paragraphs().iter().enumerate() {
                    if pr.items().iter().any(|it| matches!(it, TextItem::Field(_))) {
                        found = Some((sheet.part().part_name().to_owned(), shape.id().unwrap(), k));
                    }
                }
            }
        }
        found.expect("a template layout placeholder with a field")
    };
    let before = p.to_bytes().unwrap();
    let layout = p.layouts().unwrap().into_iter().find(|l| l.part == layout_part).unwrap();
    let mut l = p.layout_mut(&layout).unwrap();
    let mut shape = l.shape_mut_by_id(shape_id).unwrap();
    let mut body = shape.text_body_mut().unwrap();
    let mut pr = body.paragraph_mut(para).unwrap();
    let mut field = pr.field_mut(0).unwrap();
    assert_matches!(
        field.set_link(LinkEvent::Click, Some(&LinkSpec::new(LinkTarget::NoAction))),
        Err(Error::UnsupportedAction)
    );
    drop(field);
    drop(pr);
    drop(body);
    drop(shape);
    drop(l);
    assert_eq!(p.to_bytes().unwrap(), before);

    let layout = p.add_layout(0, "Cell Link").unwrap();
    {
        let mut l = p.layout_mut(&layout).unwrap();
        let mut table = l.add_table(BOX_RECT, 1, 1).unwrap();
        table.table_cell_mut(0, 0).unwrap().paragraph_mut(0).unwrap().add_run("x").unwrap();
    }
    let table_id = {
        let bytes = p.to_bytes().unwrap();
        let mut q = Presentation::from_bytes(bytes).unwrap();
        let deck = q.deck().unwrap();
        deck.layouts()
            .into_iter()
            .find(|s| s.part().part_name() == layout.part)
            .unwrap()
            .shapes()
            .into_iter()
            .find(|s| *s.kind() == ShapeKind::Table)
            .unwrap()
            .id()
            .unwrap()
    };
    let before = p.to_bytes().unwrap();
    let mut l = p.layout_mut(&layout).unwrap();
    let mut table = l.shape_mut_by_id(table_id).unwrap();
    let mut cell = table.table_cell_mut(0, 0).unwrap();
    let mut pr = cell.paragraph_mut(0).unwrap();
    let mut run = pr.run_mut(0).unwrap();
    assert_matches!(
        run.set_link(LinkEvent::Click, Some(&LinkSpec::new(LinkTarget::NoAction))),
        Err(Error::UnsupportedAction)
    );
    drop(run);
    drop(pr);
    drop(cell);
    drop(table);
    drop(l);
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn rotation_on_layout_placeholder_uses_master_rect() {
    // A layout placeholder without its own xfrm materializes the master's
    // rect when rotated (layout → master, not slide → layout → master).
    let mut p = Presentation::new().unwrap();
    let layout = p.add_layout(0, "Rot").unwrap();
    let mut l = p.layout_mut(&layout).unwrap();
    let mut ph = l.add_placeholder(PlaceholderKind::Body, BODY_RECT, None, None).unwrap();
    ph.clear_rect().unwrap();
    ph.set_rotation(5_400_000).unwrap();
    drop(ph);
    drop(l);
    let xml = part(&p.to_bytes().unwrap(), &layout.part);
    // the template master's body rect, not BODY_RECT
    for attr in ["x=\"838200\"", "y=\"1825625\"", "cx=\"10515600\"", "cy=\"4351338\"", "rot=\"5400000\""] {
        assert!(xml.contains(attr), "{attr} in {xml}");
    }
}

#[test]
fn layout_add_slide_number_writes_a_slidenum_field() {
    // M1 (PR #877): the layout's number placeholder holds an a:fld, and the
    // edit touches only the layout part.
    let mut p = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let layout = p.add_layout(0, "Numbered").unwrap();
    let before = p.to_bytes().unwrap();
    p.layout_mut(&layout).unwrap().add_slide_number(BOX_RECT).unwrap();
    let after = p.to_bytes().unwrap();
    let xml = part(&after, &layout.part);
    assert!(xml.contains(r#"type="sldNum""#), "{xml}");
    assert_eq!(xml.matches(r#"<a:fld id="{"#).count(), 1, "{xml}");
    assert!(xml.contains(r#"type="slidenum""#), "{xml}");
    assert!(xml.contains("<a:t>\u{2039}#\u{203a}</a:t>"), "{xml}");
    let (old, new) = (raw_entries(&before), raw_entries(&after));
    for (name, entry) in &old {
        assert_eq!(entry.0 == new[name].0 && entry.2 == new[name].2, *name != layout.part, "{name}");
    }
    assert_eq!(old.len(), new.len());
    // A second one refuses and changes nothing.
    let mut p = Presentation::from_bytes(after.clone()).unwrap();
    let again = p.layouts().unwrap().into_iter().find(|l| l.part == layout.part).unwrap();
    let mut l = p.layout_mut(&again).unwrap();
    assert_matches!(l.add_slide_number(BOX_RECT), Err(Error::SlideNumberExists));
    drop(l);
    assert_eq!(p.to_bytes().unwrap(), after);
}

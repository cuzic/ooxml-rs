//! Slide settings (G6): backgrounds, visibility, and sections.
//!
//! `set_background` (solid, picture, replace, `None`) on a fixture deck and
//! on `Presentation::new()`; media sharing with `add_picture`;
//! `set_hidden` with `app.xml` `HiddenSlides`; `add_section` (creation,
//! `Default Section`, split, trailing empty section), `rename_section`, and
//! `move_slide_to_section` with the concatenate-to-`sldIdLst` invariant;
//! refusals byte-identical; untouched parts byte-identical.

use std::assert_matches;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use ooxml_pptx::{ColorSpec, Error, Presentation, Rect, SchemeColor, SlideBackground, WriteColor};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");
const FIRST_SLIDE: &str = "ppt/slides/slide1.xml";
const SECOND_SLIDE: &str = "ppt/slides/slide2.xml";
const PRES: &str = "ppt/presentation.xml";
const TYPES: &str = "[Content_Types].xml";
const APP: &str = "docProps/app.xml";
const SECTION_URI: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";
const P14_NS: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const IMAGE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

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

/// A minimal GIF89a: `w`×`h`.
fn gif(w: u16, h: u16) -> Vec<u8> {
    let mut v = b"GIF89a".to_vec();
    v.extend(w.to_le_bytes());
    v.extend(h.to_le_bytes());
    v.extend([0u8; 3]);
    v
}

fn image_rels(p: &Presentation, slide: &str) -> Vec<(String, String)> {
    let rels = p.package().relationships(slide).unwrap();
    rels.by_type(IMAGE_REL).map(|r| (r.id.clone(), rels.resolve(r).unwrap())).collect()
}

/// `(name, id, sldIds)` of every `p14:section`, in order.
fn section_metas(b: &[u8]) -> Vec<(String, String, Vec<u32>)> {
    let pres = part(b, PRES);
    let sec = pres.split("<p14:sectionLst").nth(1).unwrap().split("</p14:sectionLst>").next().unwrap();
    sec.split("<p14:section ").skip(1).map(|s| {
        let attr = |n: &str| s.split(&format!("{n}=\"")).nth(1).unwrap().split('"').next().unwrap().to_owned();
        let ids = s
            .split("<p14:sldId ")
            .skip(1)
            .map(|x| x.split("id=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap())
            .collect();
        (attr("name"), attr("id"), ids)
    }).collect()
}

fn sld_ids(b: &[u8]) -> Vec<u32> {
    part(b, PRES)
        .split("<p:sldId ")
        .skip(1)
        .map(|s| s.split("id=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap())
        .collect()
}

fn check_invariant(b: &[u8]) {
    let flat: Vec<u32> = section_metas(b).into_iter().flat_map(|(_, _, ids)| ids).collect();
    assert_eq!(flat, sld_ids(b), "sections do not concatenate to sldIdLst");
}

/// An uppercase braced GUID in the table-style shape (`8...` version and
/// `8/9/A/B` variant nibbles).
fn assert_guid(id: &str) {
    assert!(id.len() == 38 && id.starts_with('{') && id.ends_with('}'), "{id}");
    for c in id[1..37].chars() {
        assert!(c == '-' || (c.is_ascii_hexdigit() && !c.is_ascii_lowercase()), "{id}");
    }
    assert_eq!(&id[15..16], "8", "{id}");
    assert!(matches!(&id[20..21], "8" | "9" | "A" | "B"), "{id}");
}

/// The `<p:sld …>` open tag of a slide part.
fn root_tag(xml: &str) -> &str {
    let i = xml.find("<p:sld").unwrap();
    let j = i + xml[i..].find('>').unwrap();
    &xml[i..=j]
}

fn solid(r: u8, g: u8, b: u8) -> SlideBackground {
    SlideBackground::Solid(ColorSpec::from(WriteColor::Rgb([r, g, b])))
}

#[test]
fn solid_background_replace_and_remove_on_a_fixture_slide() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().set_background(Some(solid(255, 0, 0))).unwrap();
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(
        xml.contains("<p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"),
        "{xml}"
    );
    assert!(xml.find("<p:bg>").unwrap() < xml.find("<p:spTree").unwrap());
    // the other slide is untouched
    assert!(!part(&deck.to_bytes().unwrap(), SECOND_SLIDE).contains("<p:bg"));

    // replace with another solid
    deck.slide_mut(0).unwrap().set_background(Some(solid(0, 0, 255))).unwrap();
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(xml.contains("val=\"0000FF\"") && !xml.contains("FF0000"), "{xml}");
    assert_eq!(xml.matches("<p:bg>").count(), 1);

    // setting the same solid again changes nothing
    let before = deck.to_bytes().unwrap();
    deck.slide_mut(0).unwrap().set_background(Some(solid(0, 0, 255))).unwrap();
    assert_eq!(deck.to_bytes().unwrap(), before);

    // None removes p:bg
    deck.slide_mut(0).unwrap().set_background(None).unwrap();
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(!xml.contains("<p:bg"), "{xml}");
    let before = deck.to_bytes().unwrap();
    deck.slide_mut(0).unwrap().set_background(None).unwrap();
    assert_eq!(deck.to_bytes().unwrap(), before);
}

#[test]
fn picture_background_media_lifecycle() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let a = png(2, 3);
    deck.slide_mut(0).unwrap().set_background(Some(SlideBackground::Picture(a.clone()))).unwrap();
    let mut deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_eq!(deck.package().read_part("ppt/media/image1.png").unwrap(), a);
    let rels = image_rels(&deck, FIRST_SLIDE);
    assert_eq!(rels.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>(), ["ppt/media/image1.png"]);
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(xml.contains(&format!("<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"{}\"", rels[0].0)), "{xml}");
    assert!(xml.contains("\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>"), "{xml}");

    // replace with another picture: the old part and relationship go
    let b = gif(5, 7);
    deck.slide_mut(0).unwrap().set_background(Some(SlideBackground::Picture(b.clone()))).unwrap();
    let deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert!(!deck.package().part_names().any(|n| n == "ppt/media/image1.png"));
    assert_eq!(deck.package().read_part("ppt/media/image1.gif").unwrap(), b);
    assert_eq!(image_rels(&deck, FIRST_SLIDE).len(), 1);

    // replace with a solid: the picture part and relationship go
    let mut deck = deck;
    deck.slide_mut(0).unwrap().set_background(Some(solid(0, 255, 0))).unwrap();
    let deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert!(!deck.package().part_names().any(|n| n.starts_with("ppt/media/")));
    assert!(image_rels(&deck, FIRST_SLIDE).is_empty());
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(xml.contains("val=\"00FF00\""), "{xml}");

    // and back to inherited
    let mut deck = deck;
    deck.slide_mut(0).unwrap().set_background(None).unwrap();
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert!(!xml.contains("<p:bg"), "{xml}");
}

#[test]
fn backgrounds_on_a_new_deck() {
    let mut deck = Presentation::new().unwrap();
    let blank = deck.layouts().unwrap()[6].clone();
    assert_eq!(blank.name.as_deref(), Some("Blank"));
    deck.add_slide(&blank, None).unwrap();
    deck.slide_mut(0).unwrap().set_background(Some(solid(255, 0, 0))).unwrap();
    let xml = part(&deck.to_bytes().unwrap(), "ppt/slides/slide1.xml");
    assert!(xml.contains("<a:srgbClr val=\"FF0000\"/>"), "{xml}");

    let bytes = png(4, 2);
    deck.slide_mut(0).unwrap().set_background(Some(SlideBackground::Picture(bytes.clone()))).unwrap();
    let deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_eq!(deck.package().read_part("ppt/media/image1.png").unwrap(), bytes);
    let xml = part(&deck.to_bytes().unwrap(), "ppt/slides/slide1.xml");
    assert!(xml.contains("<a:blipFill>"), "{xml}");

    let mut deck = deck;
    deck.slide_mut(0).unwrap().set_background(None).unwrap();
    let deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert!(!deck.package().part_names().any(|n| n.starts_with("ppt/media/")));
    let xml = part(&deck.to_bytes().unwrap(), "ppt/slides/slide1.xml");
    assert!(!xml.contains("<p:bg"), "{xml}");
}

#[test]
fn same_bytes_shared_between_background_and_picture() {
    let bytes = png(2, 3);
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    deck.slide_mut(0).unwrap().set_background(Some(SlideBackground::Picture(bytes.clone()))).unwrap();
    deck.slide_mut(0).unwrap().add_picture(RECT, &bytes).unwrap();
    let deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    let media: Vec<_> = deck.package().part_names().filter(|n| n.starts_with("ppt/media/")).collect();
    assert_eq!(media, ["ppt/media/image1.png"]);
    // add_picture reused the background's relationship
    assert_eq!(image_rels(&deck, FIRST_SLIDE).len(), 1);

    // removing the background keeps the still-used part and relationship
    let mut deck = deck;
    deck.slide_mut(0).unwrap().set_background(None).unwrap();
    let deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_eq!(deck.package().read_part("ppt/media/image1.png").unwrap(), bytes);
    assert_eq!(image_rels(&deck, FIRST_SLIDE).len(), 1);
    assert!(part(&deck.to_bytes().unwrap(), FIRST_SLIDE).contains("<p:pic>"));
}

#[test]
fn same_background_bytes_on_two_slides_share_one_part() {
    let bytes = png(2, 3);
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    deck.slide_mut(0).unwrap().set_background(Some(SlideBackground::Picture(bytes.clone()))).unwrap();
    deck.slide_mut(1).unwrap().set_background(Some(SlideBackground::Picture(bytes.clone()))).unwrap();
    let mut deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    let media: Vec<_> = deck.package().part_names().filter(|n| n.starts_with("ppt/media/")).collect();
    assert_eq!(media, ["ppt/media/image1.png"]);
    assert_eq!(image_rels(&deck, FIRST_SLIDE).len(), 1);
    assert_eq!(image_rels(&deck, SECOND_SLIDE).len(), 1);

    // removing one background drops its relationship but keeps the shared part
    deck.slide_mut(0).unwrap().set_background(None).unwrap();
    let mut deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert!(image_rels(&deck, FIRST_SLIDE).is_empty());
    assert_eq!(deck.package().read_part("ppt/media/image1.png").unwrap(), bytes);

    // removing the other drops the orphaned part too
    deck.slide_mut(1).unwrap().set_background(None).unwrap();
    let deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert!(!deck.package().part_names().any(|n| n.starts_with("ppt/media/")));
}

fn hidden_count(b: &[u8]) -> String {
    let app = part(b, APP);
    let i = app.find("<HiddenSlides>").unwrap() + "<HiddenSlides>".len();
    let j = i + app[i..].find("</HiddenSlides>").unwrap();
    app[i..j].to_owned()
}

#[test]
fn hidden_slides_flip_show_and_app_counts() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().set_hidden(true).unwrap();
    let out = deck.to_bytes().unwrap();
    assert!(root_tag(&part(&out, FIRST_SLIDE)).contains("show=\"0\""));
    assert!(!root_tag(&part(&out, SECOND_SLIDE)).contains("show="));
    assert_eq!(hidden_count(&out), "1");

    let mut deck = Presentation::from_bytes(out).unwrap();
    deck.slide_mut(1).unwrap().set_hidden(true).unwrap();
    let out = deck.to_bytes().unwrap();
    assert_eq!(hidden_count(&out), "2");

    // showing removes the attribute and decrements
    let mut deck = Presentation::from_bytes(out).unwrap();
    deck.slide_mut(0).unwrap().set_hidden(false).unwrap();
    let out = deck.to_bytes().unwrap();
    assert!(!root_tag(&part(&out, FIRST_SLIDE)).contains("show="));
    assert_eq!(hidden_count(&out), "1");

    // showing an already visible slide changes nothing
    let mut deck = Presentation::from_bytes(out.clone()).unwrap();
    deck.slide_mut(0).unwrap().set_hidden(false).unwrap();
    assert_eq!(deck.to_bytes().unwrap(), out);
}

#[test]
fn hidden_slides_keep_other_show_spellings_quiet() {
    // a slide hidden as show="false" with a matching count
    let input = patch(&fixture("poi/sample.pptx"), FIRST_SLIDE, |xml| {
        xml.replacen("<p:sld ", "<p:sld show=\"false\" ", 1)
    });
    let input = patch(&input, APP, |app| app.replace("<HiddenSlides>0</HiddenSlides>", "<HiddenSlides>1</HiddenSlides>"));
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    // hiding an already hidden slide changes nothing (no normalization)
    deck.slide_mut(0).unwrap().set_hidden(true).unwrap();
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    assert!(root_tag(&part(&deck.to_bytes().unwrap(), FIRST_SLIDE)).contains("show=\"false\""));
    // showing removes the attribute whatever its spelling
    deck.slide_mut(0).unwrap().set_hidden(false).unwrap();
    let out = deck.to_bytes().unwrap();
    assert!(!root_tag(&part(&out, FIRST_SLIDE)).contains("show="));
    assert_eq!(hidden_count(&out), "0");
}

#[test]
fn hidden_slides_on_a_new_deck() {
    let mut deck = Presentation::new().unwrap();
    let blank = deck.layouts().unwrap()[6].clone();
    deck.add_slide(&blank, None).unwrap();
    assert_eq!(hidden_count(&deck.to_bytes().unwrap()), "0");
    deck.slide_mut(0).unwrap().set_hidden(true).unwrap();
    let out = deck.to_bytes().unwrap();
    assert!(root_tag(&part(&out, "ppt/slides/slide1.xml")).contains("show=\"0\""));
    assert_eq!(hidden_count(&out), "1");
    let mut deck = Presentation::from_bytes(out).unwrap();
    deck.slide_mut(0).unwrap().set_hidden(false).unwrap();
    assert_eq!(hidden_count(&deck.to_bytes().unwrap()), "0");
}

#[test]
fn add_section_without_a_list() {
    // from the first slide: a single section with every slide
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    deck.add_section("Intro", 0).unwrap();
    let out = deck.to_bytes().unwrap();
    let metas = section_metas(&out);
    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].0, "Intro");
    assert_eq!(metas[0].2, [256, 257]);
    assert_guid(&metas[0].1);
    check_invariant(&out);

    // from the middle: the leading slides go into "Default Section"
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    deck.add_section("Mid", 1).unwrap();
    let out = deck.to_bytes().unwrap();
    let metas = section_metas(&out);
    assert_eq!(metas.len(), 2);
    assert_eq!(metas[0].0, "Default Section");
    assert_eq!(metas[0].2, [256]);
    assert_eq!(metas[1].0, "Mid");
    assert_eq!(metas[1].2, [257]);
    assert_guid(&metas[0].1);
    assert_guid(&metas[1].1);
    assert_ne!(metas[0].1, metas[1].1);
    check_invariant(&out);

    // past the last slide: an empty trailing section
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    deck.add_section("Tail", 2).unwrap();
    let out = deck.to_bytes().unwrap();
    let metas = section_metas(&out);
    assert_eq!(metas.len(), 2);
    assert_eq!((metas[0].0.as_str(), metas[0].2.as_slice()), ("Default Section", [256, 257].as_slice()));
    assert_eq!((metas[1].0.as_str(), metas[1].2.as_slice()), ("Tail", [].as_slice()));
    check_invariant(&out);

    // the extension structure PowerPoint expects
    let pres = part(&out, PRES);
    assert!(pres.contains(&format!("uri=\"{SECTION_URI}\"")), "{pres}");
    assert!(pres.contains("<p14:sectionLst"), "{pres}");
    assert!(pres.contains(P14_NS), "{pres}");
}

#[test]
fn add_section_splits_and_appends() {
    let input = fixture("libreoffice/slide-sections.pptx");
    let metas = section_metas(&input);
    assert_eq!(metas.len(), 2);
    assert_eq!((metas[0].0.as_str(), metas[0].2.as_slice()), ("Default Section", [401, 377, 366].as_slice()));
    assert_eq!((metas[1].0.as_str(), metas[1].2.as_slice()), ("section-demo", [402, 403, 404, 309].as_slice()));

    // inside a section: split there (slide 4 is id 403)
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.add_section("New", 4).unwrap();
    let out = deck.to_bytes().unwrap();
    let metas = section_metas(&out);
    assert_eq!(metas.len(), 3);
    assert_eq!((metas[0].0.as_str(), metas[0].2.as_slice()), ("Default Section", [401, 377, 366].as_slice()));
    assert_eq!((metas[1].0.as_str(), metas[1].2.as_slice()), ("section-demo", [402].as_slice()));
    assert_eq!((metas[2].0.as_str(), metas[2].2.as_slice()), ("New", [403, 404, 309].as_slice()));
    assert_guid(&metas[2].1);
    check_invariant(&out);

    // at a boundary: the old section stays empty
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.add_section("B", 3).unwrap();
    let out = deck.to_bytes().unwrap();
    let metas = section_metas(&out);
    assert_eq!(metas.len(), 3);
    assert_eq!((metas[1].0.as_str(), metas[1].2.as_slice()), ("section-demo", [].as_slice()));
    assert_eq!((metas[2].0.as_str(), metas[2].2.as_slice()), ("B", [402, 403, 404, 309].as_slice()));
    check_invariant(&out);

    // past the last slide: an empty trailing section
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.add_section("Tail", 7).unwrap();
    let out = deck.to_bytes().unwrap();
    let metas = section_metas(&out);
    assert_eq!(metas.len(), 3);
    assert_eq!((metas[2].0.as_str(), metas[2].2.as_slice()), ("Tail", [].as_slice()));
    check_invariant(&out);
}

#[test]
fn rename_section() {
    let mut deck = Presentation::from_bytes(fixture("libreoffice/slide-sections.pptx")).unwrap();
    deck.rename_section(1, "Demo!").unwrap();
    let out = deck.to_bytes().unwrap();
    let metas = section_metas(&out);
    assert_eq!(metas[0].0, "Default Section");
    assert_eq!(metas[1].0, "Demo!");
    assert_eq!(metas[1].2, [402, 403, 404, 309]);
    check_invariant(&out);

    // renaming to the current name changes nothing
    let mut deck = Presentation::from_bytes(out.clone()).unwrap();
    deck.rename_section(1, "Demo!").unwrap();
    assert_eq!(deck.to_bytes().unwrap(), out);
}

#[test]
fn move_slide_to_section_keeps_the_invariant() {
    let input = fixture("libreoffice/slide-sections.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    // slide 0 (id 401) to the end of section 1
    deck.move_slide_to_section(0, 1).unwrap();
    let out = deck.to_bytes().unwrap();
    assert_eq!(sld_ids(&out), [377, 366, 402, 403, 404, 309, 401]);
    let metas = section_metas(&out);
    assert_eq!(metas[0].2, [377, 366]);
    assert_eq!(metas[1].2, [402, 403, 404, 309, 401]);
    check_invariant(&out);

    // within its own section, to its end: slide 0 (id 377) stays in
    // section 0 but moves after 366
    let mut deck = Presentation::from_bytes(out).unwrap();
    deck.move_slide_to_section(0, 0).unwrap();
    let out = deck.to_bytes().unwrap();
    assert_eq!(sld_ids(&out), [366, 377, 402, 403, 404, 309, 401]);
    let metas = section_metas(&out);
    assert_eq!(metas[0].2, [366, 377]);
    check_invariant(&out);

    // already last in its section: nothing changes
    let mut deck = Presentation::from_bytes(out.clone()).unwrap();
    deck.move_slide_to_section(6, 1).unwrap();
    assert_eq!(deck.to_bytes().unwrap(), out);

    // emptying a section keeps it
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.move_slide_to_section(0, 1).unwrap();
    deck.move_slide_to_section(0, 1).unwrap();
    deck.move_slide_to_section(0, 1).unwrap();
    let out = deck.to_bytes().unwrap();
    let metas = section_metas(&out);
    assert_eq!(metas.len(), 2);
    assert!(metas[0].2.is_empty(), "{metas:?}");
    assert_eq!(metas[1].2.len(), 7);
    assert_eq!(sld_ids(&out).len(), 7);
    check_invariant(&out);
}

#[test]
fn section_ids_are_unique_and_deterministic() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.add_section("Mid", 1).unwrap();
    let first = section_metas(&deck.to_bytes().unwrap());
    // the same operation on a fresh deck gives the same ids
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.add_section("Mid", 1).unwrap();
    let second = section_metas(&deck.to_bytes().unwrap());
    assert_eq!(first, second);

    // splitting next to existing ids never collides with them
    let mut deck = Presentation::from_bytes(fixture("libreoffice/slide-sections.pptx")).unwrap();
    deck.add_section("New", 4).unwrap();
    let metas = section_metas(&deck.to_bytes().unwrap());
    let mut ids: Vec<&str> = metas.iter().map(|(_, id, _)| id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3);
}

#[test]
fn sections_read_back_through_deck() {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    deck.add_section("Mid", 1).unwrap();
    deck.rename_section(1, "Middle").unwrap();
    let sections = deck.deck().unwrap().sections().unwrap();
    assert_eq!(sections.sections.len(), 2);
    assert_eq!(sections.sections[0].name, "Default Section");
    assert_eq!(sections.sections[1].name, "Middle");
    assert_eq!(sections.sections[1].slide_ids, [257]);
    assert!(sections.unsectioned.is_empty());
    assert!(sections.duplicated.is_empty());
    assert!(sections.unknown.is_empty());
}

#[test]
fn refusals_leave_the_package_byte_identical() {
    let input = fixture("poi/sample.pptx");
    // unknown image bytes
    for bad in [b"definitely not an image".to_vec(), b"<svg/>".to_vec(), b"\x89PNG\r\n\x1a\nnope".to_vec()] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0).unwrap().set_background(Some(SlideBackground::Picture(bad))),
            Err(Error::UnsupportedImage)
        );
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
    // a placeholder colour is invalid for a direct fill
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let ph = SlideBackground::Solid(ColorSpec::from(WriteColor::Scheme(SchemeColor::PhColor)));
    assert_matches!(deck.slide_mut(0).unwrap().set_background(Some(ph)), Err(Error::InvalidSchemeColor));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));

    // out-of-range indices
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(deck.add_section("x", 3), Err(Error::SlideIndexOutOfRange { .. }));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(deck.rename_section(0, "x"), Err(Error::SectionIndexOutOfRange { index: 0, count: 0 }));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    let mut deck = Presentation::from_bytes(fixture("libreoffice/slide-sections.pptx")).unwrap();
    assert_matches!(deck.rename_section(5, "x"), Err(Error::SectionIndexOutOfRange { index: 5, count: 2 }));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&fixture("libreoffice/slide-sections.pptx")));
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(deck.move_slide_to_section(7, 0), Err(Error::SlideIndexOutOfRange { .. }));
    assert_matches!(deck.move_slide_to_section(0, 7), Err(Error::SectionIndexOutOfRange { .. }));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));

    // invalid XML characters in section names
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(deck.add_section("a\0b", 0), Err(Error::InvalidXmlChar { .. }));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    let mut deck = Presentation::from_bytes(fixture("libreoffice/slide-sections.pptx")).unwrap();
    assert_matches!(deck.rename_section(0, "bad\x08name"), Err(Error::InvalidXmlChar { .. }));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&fixture("libreoffice/slide-sections.pptx")));

    // an inconsistent section list refuses every section edit
    let bad = patch(&fixture("libreoffice/slide-sections.pptx"), PRES, |s| {
        let i = s.find("<p14:sldId ").unwrap();
        let j = i + s[i..].find("/>").unwrap() + 2;
        format!("{}{}", &s[..i], &s[j..])
    });
    let mut deck = Presentation::from_bytes(bad.clone()).unwrap();
    assert_matches!(deck.add_section("x", 0), Err(Error::SectionsInconsistent));
    assert_matches!(deck.rename_section(0, "x"), Err(Error::SectionsInconsistent));
    assert_matches!(deck.move_slide_to_section(0, 0), Err(Error::SectionsInconsistent));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&bad));

    // a section list in another place refuses too
    let bad = patch(&fixture("libreoffice/slide-sections.pptx"), PRES, |s| {
        s.replace(SECTION_URI, "{00000000-0000-0000-0000-000000000000}")
    });
    let mut deck = Presentation::from_bytes(bad.clone()).unwrap();
    assert_matches!(deck.add_section("x", 0), Err(Error::UnsupportedSections));
    assert_matches!(deck.rename_section(0, "x"), Err(Error::UnsupportedSections));
    assert_matches!(deck.move_slide_to_section(0, 0), Err(Error::UnsupportedSections));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&bad));
}

/// Every part except `changed` keeps its compressed bytes; `added` parts
/// are new; every `changed` part actually differs.
fn assert_local(before: &[u8], after: &[u8], changed: &[&str], added: &[&str]) {
    let a = raw_entries(before);
    let b = raw_entries(after);
    for (name, v) in &a {
        if changed.contains(&name.as_str()) {
            continue;
        }
        assert_eq!(b.get(name), Some(v), "{name} changed");
    }
    for name in changed {
        assert_ne!(a.get(*name), b.get(*name), "{name} unexpectedly identical");
    }
    for name in added {
        assert!(!a.contains_key(*name) && b.contains_key(*name), "{name} not added");
    }
    assert_eq!(a.len() + added.len(), b.len(), "unexpected parts");
}

#[test]
fn settings_keep_other_parts_byte_identical() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().set_background(Some(solid(255, 0, 0))).unwrap();
    assert_local(&input, &deck.to_bytes().unwrap(), &[FIRST_SLIDE], &[]);

    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().set_background(Some(SlideBackground::Picture(png(2, 3)))).unwrap();
    assert_local(
        &input,
        &deck.to_bytes().unwrap(),
        &[FIRST_SLIDE, "ppt/slides/_rels/slide1.xml.rels", TYPES],
        &["ppt/media/image1.png"],
    );

    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.slide_mut(0).unwrap().set_hidden(true).unwrap();
    assert_local(&input, &deck.to_bytes().unwrap(), &[FIRST_SLIDE, APP], &[]);

    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    deck.add_section("Mid", 1).unwrap();
    assert_local(&input, &deck.to_bytes().unwrap(), &[PRES], &[]);

    let mut deck = Presentation::from_bytes(fixture("libreoffice/slide-sections.pptx")).unwrap();
    deck.rename_section(1, "Demo!").unwrap();
    assert_local(&fixture("libreoffice/slide-sections.pptx"), &deck.to_bytes().unwrap(), &[PRES], &[]);

    let mut deck = Presentation::from_bytes(fixture("libreoffice/slide-sections.pptx")).unwrap();
    deck.move_slide_to_section(0, 1).unwrap();
    assert_local(&fixture("libreoffice/slide-sections.pptx"), &deck.to_bytes().unwrap(), &[PRES], &[]);
}

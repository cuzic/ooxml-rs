//! Phase 2 (ADR-0012 §10): slides as units. L1 locality (untouched parts
//! keep their compressed bytes; registries only gain or lose entries),
//! per-operation results, T4 refusals (byte-identical output), session
//! allocation, sections, `app.xml`, and a sweep over every fixture slide
//! with structural invariants checked on the reopened output.

use std::assert_matches;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use ooxml_pptx::{Error, LayoutRef, LinkEvent, LinkTarget, Presentation};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");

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
    zip::ZipArchive::new(Cursor::new(b))
        .unwrap()
        .by_name(name)
        .is_ok()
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

/// The output of an untouched open → save, the reference for "nothing
/// changed".
fn unchanged(b: &[u8]) -> Vec<u8> {
    Presentation::from_bytes(b.to_vec())
        .unwrap()
        .to_bytes()
        .unwrap()
}

fn assert_slide_check(
    p: &mut Presentation,
    index: usize,
    want: &str,
    check: fn(&mut Presentation, usize) -> ooxml_pptx::Result<Option<Error>>,
    edit: fn(&mut Presentation, usize) -> ooxml_pptx::Result<()>,
) {
    let before = p.to_bytes().unwrap();
    let checked = check(p, index).unwrap().expect("expected a refusal");
    assert_eq!(checked.kind(), want);
    assert_eq!(p.to_bytes().unwrap(), before);
    // Run on a second presentation so the fixture's existing assertions can
    // still check the concrete refusal and its details.
    let mut copy = Presentation::from_bytes(before.clone()).unwrap();
    let refused = edit(&mut copy, index).unwrap_err();
    assert_eq!(checked.kind(), refused.kind());
    assert_eq!(checked.to_string(), refused.to_string());
    assert_eq!(copy.to_bytes().unwrap(), before);
}

fn ids(p: &Presentation) -> Vec<u32> {
    p.slides().map(|s| s.unwrap().slide_id).collect()
}

fn layout(p: &mut Presentation, name: &str) -> LayoutRef {
    p.layouts()
        .unwrap()
        .into_iter()
        .find(|l| l.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("layout {name}"))
}

/// Every part except `changed` keeps its compressed bytes; `changed`
/// registries keep every original line (entries only appended or removed).
fn assert_local(before: &[u8], after: &[u8], changed: &[&str]) {
    let a = raw_entries(before);
    let b = raw_entries(after);
    for (name, v) in &a {
        if changed.contains(&name.as_str()) {
            continue;
        }
        if let Some(w) = b.get(name) {
            assert_eq!(v, w, "{name} changed");
        }
    }
}

/// The text outside `<tag …>…</tag>` is unchanged.
fn same_outside(before: &str, after: &str, tag: &str) {
    let cut = |s: &str| {
        let open = format!("<{tag}");
        let close = format!("</{tag}>");
        let i = s.find(&open).unwrap_or(s.len());
        let j = s.find(&close).map_or(i, |j| j + close.len());
        (s[..i].to_owned(), s[j..].to_owned())
    };
    assert_eq!(cut(before), cut(after), "outside <{tag}> changed");
}

/// Structural invariants of a package (ADR-0012 §10, structural oracle).
fn check_structure(b: &[u8]) {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let names: Vec<String> = (0..z.len())
        .map(|i| z.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    let lower: Vec<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let mut ct = String::new();
    z.by_name("[Content_Types].xml")
        .unwrap()
        .read_to_string(&mut ct)
        .unwrap();
    for n in &names {
        if n.ends_with('/') || n == "[Content_Types].xml" {
            continue;
        }
        let ov = ct
            .to_ascii_lowercase()
            .contains(&format!("partname=\"/{}\"", n.to_ascii_lowercase()));
        let ext = n.rsplit('.').next().unwrap().to_ascii_lowercase();
        let def = ct
            .to_ascii_lowercase()
            .contains(&format!("extension=\"{ext}\""));
        assert!(ov || def, "{n} has no content type");
    }
    // every internal relationship target of a new-style rels part exists
    for (i, n) in names.iter().enumerate() {
        if !lower[i].ends_with(".rels") {
            continue;
        }
        let mut s = String::new();
        z.by_name(n).unwrap().read_to_string(&mut s).unwrap();
        let dir = n
            .rsplit_once("_rels/")
            .map(|(d, _)| d.to_owned())
            .unwrap_or_default();
        for rel in s.split("<Relationship ").skip(1) {
            if rel.contains("TargetMode=\"External\"") {
                continue;
            }
            let t = rel
                .split("Target=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap();
            if t.contains('#') || t.contains(':') {
                continue;
            }
            let full = if let Some(abs) = t.strip_prefix('/') {
                abs.to_owned()
            } else {
                normalize(&format!("{dir}{t}"))
            };
            assert!(
                lower.contains(&full.to_ascii_lowercase()) || full.ends_with('/'),
                "{n}: dangling target {t} ({full})"
            );
        }
    }
    // sldIds unique, in range; sections concatenate to the list
    let p = Presentation::from_bytes(b.to_vec()).unwrap();
    let v = ids(&p);
    let mut u = v.clone();
    u.sort_unstable();
    u.dedup();
    assert_eq!(u.len(), v.len(), "duplicate sldId");
    assert!(v.iter().all(|&i| (256..=2_147_483_647).contains(&i)));
    let pres = part(b, "ppt/presentation.xml");
    if let Some(sec) = pres.split("<p14:sectionLst").nth(1) {
        let sec = sec.split("</p14:sectionLst>").next().unwrap();
        let sids: Vec<u32> = sec
            .split("<p14:sldId ")
            .skip(1)
            .map(|s| {
                s.split("id=\"")
                    .nth(1)
                    .unwrap()
                    .split('"')
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap()
            })
            .collect();
        assert_eq!(sids, v, "sections do not concatenate to sldIdLst");
    }
}

fn normalize(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            ".." => {
                out.pop();
            }
            "." | "" => {}
            s => out.push(s),
        }
    }
    out.join("/")
}

// ------------------------------------------------------------------ add

#[test]
fn add_slide_from_layout() {
    let src = fixture("poi/sample.pptx");
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let before_ids = ids(&p);
    let l = layout(&mut p, "Title and Content");
    {
        let s = p.add_slide(&l, Some(1)).unwrap();
        assert_eq!(s.as_slide().info().index, 1);
    }
    let after_ids = ids(&p);
    let new = *before_ids.iter().max().unwrap() + 1;
    assert_eq!(after_ids, [before_ids[0], new, before_ids[1]]);
    let out = p.to_bytes().unwrap();
    let base = unchanged(&src);
    assert_local(
        &base,
        &out,
        &[
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "[Content_Types].xml",
            "docProps/app.xml",
        ],
    );
    same_outside(
        &part(&base, "ppt/presentation.xml"),
        &part(&out, "ppt/presentation.xml"),
        "p:sldIdLst",
    );
    // the new part: one more than the largest slide number, an Override,
    // one layout relationship, python-pptx's placeholder shape
    assert!(has(&out, "ppt/slides/slide3.xml"));
    assert!(part(&out, "[Content_Types].xml").contains("/ppt/slides/slide3.xml"));
    let rels = part(&out, "ppt/slides/_rels/slide3.xml.rels");
    assert_eq!(rels.matches("<Relationship ").count(), 1);
    assert!(
        rels.contains("relationships/slideLayout")
            && rels.contains(l.part.rsplit('/').next().unwrap())
    );
    let xml = part(&out, "ppt/slides/slide3.xml");
    assert!(xml.contains("<p:ph type=\"title\"/>"), "{xml}");
    assert!(xml.contains("name=\"Title 1\""));
    assert!(
        xml.contains("<p:ph idx=\"1\"/>") && xml.contains("name=\"Content Placeholder 2\""),
        "{xml}"
    );
    assert!(
        !xml.contains("type=\"dt\"")
            && !xml.contains("type=\"sldNum\"")
            && !xml.contains("type=\"ftr\"")
    );
    assert!(!xml.contains("<a:t>"), "no prompt text");
    // registries: the original lines are all still there, in order
    let ct0 = part(&base, "[Content_Types].xml");
    let ct1 = part(&out, "[Content_Types].xml");
    assert!(
        ct1.starts_with(ct0.trim_end_matches("</Types>")),
        "content types reordered"
    );
    let r0 = part(&base, "ppt/_rels/presentation.xml.rels");
    let r1 = part(&out, "ppt/_rels/presentation.xml.rels");
    assert!(r1.starts_with(r0.trim_end_matches("</Relationships>")));
    check_structure(&out);
    // the placeholder is editable through the Phase 0 API
    let mut p = Presentation::from_bytes(out).unwrap();
    let mut s = p.slide_mut(1).unwrap();
    let path = s.as_slide().placeholders()[0].path().clone();
    s.shape_mut(&path)
        .unwrap()
        .text_body_mut()
        .unwrap()
        .set_text("Hello")
        .unwrap();
    let out = p.to_bytes().unwrap();
    assert!(part(&out, "ppt/slides/slide3.xml").contains("<a:t>Hello</a:t>"));
}

#[test]
fn add_to_an_empty_list_and_at_the_end() {
    // a deck whose only slide was deleted has no p:sldId left; add creates one
    let src = fixture("python-pptx/sld-notes.pptx");
    let mut p = Presentation::from_bytes(src).unwrap();
    p.delete_slide(1).unwrap();
    p.delete_slide(0).unwrap();
    assert_eq!(p.slide_count(), 0);
    let l = p.layouts().unwrap()[0].clone();
    p.add_slide(&l, None).unwrap();
    p.add_slide(&l, None).unwrap();
    assert_eq!(p.slide_count(), 2);
    let out = p.to_bytes().unwrap();
    check_structure(&out);
}

#[test]
fn slide_ids_use_a_session_high_water_mark() {
    let src = fixture("poi/sample.pptx");
    let mut p = Presentation::from_bytes(src).unwrap();
    let max = *ids(&p).iter().max().unwrap();
    let l = p.layouts().unwrap()[0].clone();
    p.add_slide(&l, None).unwrap();
    assert_eq!(*ids(&p).last().unwrap(), max + 1);
    p.delete_slide(2).unwrap();
    p.add_slide(&l, None).unwrap();
    assert_eq!(
        *ids(&p).last().unwrap(),
        max + 2,
        "an id removed in this session is not reused"
    );
    // part numbers and rIds are never reused either (core rule)
    let out = p.to_bytes().unwrap();
    assert!(!has(&out, "ppt/slides/slide3.xml") && has(&out, "ppt/slides/slide4.xml"));
}

#[test]
fn slide_ids_exhausted() {
    let src = patch(&fixture("poi/sample.pptx"), "ppt/presentation.xml", |s| {
        let (a, b) = s.split_once("<p:sldId id=\"").unwrap();
        let (_, rest) = b.split_once('"').unwrap();
        format!("{a}<p:sldId id=\"2147483647\"{rest}")
    });
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let l = p.layouts().unwrap()[0].clone();
    assert_matches!(p.add_slide(&l, None), Err(Error::SlideIdsExhausted));
    assert_slide_check(&mut p, 0, "SlideIdsExhausted", Presentation::check_duplicate, |p, index| p.duplicate_slide(index, None).map(drop));
    assert_matches!(p.duplicate_slide(0, None), Err(Error::SlideIdsExhausted));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
}

#[test]
fn layout_not_found_and_bad_positions() {
    let src = fixture("poi/sample.pptx");
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let mut l = p.layouts().unwrap()[0].clone();
    assert_matches!(
        p.add_slide(&l, Some(3)),
        Err(Error::SlideIndexOutOfRange { index: 3, count: 2 })
    );
    l.part = "ppt/slideLayouts/nope.xml".into();
    assert_matches!(p.add_slide(&l, None), Err(Error::LayoutNotFound(_)));
    assert_matches!(p.move_slide(0, 2), Err(Error::SlideIndexOutOfRange { .. }));
    assert_slide_check(&mut p, 2, "SlideIndexOutOfRange", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(2), Err(Error::SlideIndexOutOfRange { .. }));
    assert_matches!(
        p.duplicate_slide(0, Some(3)),
        Err(Error::SlideIndexOutOfRange { .. })
    );
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
}

// ------------------------------------------------------------------ move

#[test]
fn move_changes_only_the_list() {
    let src = fixture("poi/layouts.pptx");
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let mut v = ids(&p);
    p.move_slide(0, 4).unwrap();
    let x = v.remove(0);
    v.insert(4, x);
    assert_eq!(ids(&p), v);
    p.move_slide(4, 4).unwrap();
    let out = p.to_bytes().unwrap();
    let base = unchanged(&src);
    assert_local(&base, &out, &["ppt/presentation.xml"]);
    same_outside(
        &part(&base, "ppt/presentation.xml"),
        &part(&out, "ppt/presentation.xml"),
        "p:sldIdLst",
    );
    check_structure(&out);
}

// ------------------------------------------------------------------ sections

fn section_lists(b: &[u8]) -> Vec<Vec<u32>> {
    let pres = part(b, "ppt/presentation.xml");
    let sec = pres
        .split("<p14:sectionLst")
        .nth(1)
        .unwrap()
        .split("</p14:sectionLst>")
        .next()
        .unwrap();
    sec.split("<p14:section ")
        .skip(1)
        .map(|s| {
            s.split("<p14:sldId ")
                .skip(1)
                .map(|x| {
                    x.split("id=\"")
                        .nth(1)
                        .unwrap()
                        .split('"')
                        .next()
                        .unwrap()
                        .parse()
                        .unwrap()
                })
                .collect()
        })
        .collect()
}

#[test]
fn sections_follow_add_move_delete_duplicate() {
    let src = fixture("libreoffice/slide-sections.pptx");
    let s0 = section_lists(&src);
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let v = ids(&p);
    let l = p.layouts().unwrap()[0].clone();
    // add after the first slide: joins its section, right after it
    p.add_slide(&l, Some(1)).unwrap();
    let new = *ids(&p).iter().max().unwrap();
    let s1 = section_lists(&p.to_bytes().unwrap());
    let k = s0.iter().position(|s| s.contains(&v[0])).unwrap();
    let at = s0[k].iter().position(|&x| x == v[0]).unwrap() + 1;
    let mut expect = s0.clone();
    expect[k].insert(at, new);
    assert_eq!(s1, expect);
    // add at position 0: the section of the slide now first
    p.add_slide(&l, Some(0)).unwrap();
    let new0 = *ids(&p).iter().max().unwrap();
    let s2 = section_lists(&p.to_bytes().unwrap());
    let k0 = expect
        .iter()
        .position(|s| s.first() == Some(&v[0]) || s.contains(&v[0]))
        .unwrap();
    expect[k0].insert(0, new0);
    assert_eq!(s2, expect);
    // moving the last slide first, deleting, duplicating keep the invariant
    let n = p.slide_count();
    p.move_slide(n - 1, 0).unwrap();
    p.delete_slide(2).unwrap();
    p.duplicate_slide(1, None).unwrap();
    let out = p.to_bytes().unwrap();
    check_structure(&out);
    // a section emptied by deletes stays
    let mut p = Presentation::from_bytes(out).unwrap();
    while p.slide_count() > 1 {
        p.delete_slide(0).unwrap();
    }
    let out = p.to_bytes().unwrap();
    assert_eq!(section_lists(&out).len(), s0.len());
    check_structure(&out);
}

#[test]
fn inconsistent_or_unsupported_sections_refuse() {
    let src = patch(
        &fixture("libreoffice/slide-sections.pptx"),
        "ppt/presentation.xml",
        |s| {
            // drop one p14:sldId: the sections no longer cover the list
            let i = s.find("<p14:sldId ").unwrap();
            let j = i + s[i..].find("/>").unwrap() + 2;
            format!("{}{}", &s[..i], &s[j..])
        },
    );
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_matches!(p.move_slide(0, 1), Err(Error::SectionsInconsistent));
    assert_slide_check(&mut p, 0, "SectionsInconsistent", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(0), Err(Error::SectionsInconsistent));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
    let src = patch(
        &fixture("libreoffice/slide-sections.pptx"),
        "ppt/presentation.xml",
        |s| {
            s.replace(
                "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}",
                "{00000000-0000-0000-0000-000000000000}",
            )
        },
    );
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_matches!(p.move_slide(0, 1), Err(Error::UnsupportedSections));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
}

// ------------------------------------------------------------------ delete

#[test]
fn delete_cascades_notes_and_unshared_media() {
    let src = fixture("python-pptx/sld-notes.pptx");
    let base = unchanged(&src);
    let rels0 = part(&src, "ppt/slides/_rels/slide1.xml.rels");
    assert!(rels0.contains("notesSlide"));
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let id1 = ids(&p)[1];
    p.delete_slide(0).unwrap();
    assert_eq!(ids(&p), [id1]);
    let out = p.to_bytes().unwrap();
    assert!(!has(&out, "ppt/slides/slide1.xml") && !has(&out, "ppt/slides/_rels/slide1.xml.rels"));
    let notes = rels0
        .split("notesSlides/")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert!(
        !has(&out, &format!("ppt/notesSlides/{notes}")),
        "notes slide removed with its slide"
    );
    assert!(
        has(&out, "ppt/notesMasters/notesMaster1.xml"),
        "notes master kept"
    );
    assert!(!part(&out, "[Content_Types].xml").contains("/ppt/slides/slide1.xml"));
    assert_local(
        &base,
        &out,
        &[
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "[Content_Types].xml",
            "docProps/app.xml",
            "ppt/viewProps.xml",
        ],
    );
    check_structure(&out);
}

#[test]
fn delete_keeps_shared_media() {
    // layouts.pptx: media/image1.jpg is used by one slide only
    let src = fixture("poi/layouts.pptx");
    let p0 = Presentation::from_bytes(src.clone()).unwrap();
    let parts: Vec<String> = p0.slides().map(|s| s.unwrap().part_name).collect();
    let i = parts
        .iter()
        .position(|n| {
            let (d, f) = n.rsplit_once('/').unwrap();
            has(&src, &format!("{d}/_rels/{f}.rels"))
                && part(&src, &format!("{d}/_rels/{f}.rels")).contains("media/image1.jpg")
        })
        .unwrap();
    let media = "ppt/media/image1.jpg";
    let mut p = Presentation::from_bytes(src).unwrap();
    // the copy shares the image, so deleting the original keeps it
    p.duplicate_slide(i, None).unwrap();
    p.delete_slide(i).unwrap();
    let out = p.to_bytes().unwrap();
    assert!(has(&out, media), "media shared with the copy was removed");
    check_structure(&out);
    // deleting its last user cascades it
    p.delete_slide(i).unwrap();
    let out = p.to_bytes().unwrap();
    assert!(!has(&out, media), "media of the last user cascades");
    check_structure(&out);
}

#[test]
fn app_xml_counts() {
    let count = |b: &[u8], tag: &str| -> i64 {
        let a = part(b, "docProps/app.xml");
        a.split(&format!("<{tag}>"))
            .nth(1)
            .unwrap()
            .split('<')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let src = fixture("python-pptx/sld-notes.pptx");
    let (s0, n0) = (count(&src, "Slides"), count(&src, "Notes"));
    let mut p = Presentation::from_bytes(src).unwrap();
    p.duplicate_slide(0, None).unwrap();
    let out = p.to_bytes().unwrap();
    assert_eq!(
        (count(&out, "Slides"), count(&out, "Notes")),
        (s0 + 1, n0 + 1)
    );
    p.delete_slide(0).unwrap();
    p.delete_slide(0).unwrap();
    let out = p.to_bytes().unwrap();
    assert_eq!(
        (count(&out, "Slides"), count(&out, "Notes")),
        (s0 - 1, n0 - 1)
    );
    let l = p.layouts().unwrap()[0].clone();
    p.add_slide(&l, None).unwrap();
    let out = p.to_bytes().unwrap();
    assert_eq!((count(&out, "Slides"), count(&out, "Notes")), (s0, n0 - 1));
    // titles lists are left as they are
    let a = part(&out, "docProps/app.xml");
    assert_eq!(
        a.split("<TitlesOfParts>").nth(1),
        part(&fixture("python-pptx/sld-notes.pptx"), "docProps/app.xml")
            .split("<TitlesOfParts>")
            .nth(1)
    );
}

#[test]
fn delete_refusals_leave_the_package_unchanged() {
    // a jump link from another slide
    let src = fixture("poi/sample.pptx");
    let src = patch(&src, "ppt/slides/_rels/slide2.xml.rels", |s| {
        s.replace("</Relationships>", "<Relationship Id=\"rId99\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slide1.xml\"/></Relationships>")
    });
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "SlideIsReferenced", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(0), Err(Error::SlideIsReferenced { ref from_part, ref rel_type }) if from_part == "ppt/slides/slide2.xml" && rel_type.ends_with("/slide"));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
    // a Slide Zoom naming the slide's id
    let src0 = fixture("poi/sample.pptx");
    let id = ids(&Presentation::from_bytes(src0.clone()).unwrap())[0];
    let src = patch(&src0, "ppt/slides/slide2.xml", |s| {
        s.replace("</p:sld>", &format!("<p:extLst><p:ext uri=\"{{x}}\"><pslz:sldZmObj xmlns:pslz=\"http://schemas.microsoft.com/office/powerpoint/2016/slidezoom\" sldId=\"{id}\"/></p:ext></p:extLst></p:sld>"))
    });
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "SlideIsReferenced", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(0), Err(Error::SlideIsReferenced { ref rel_type, .. }) if rel_type == "sldId");
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
    // a custom show
    let src = patch(&src0, "ppt/presentation.xml", |s| {
        let rid = s
            .split("<p:sldId ")
            .nth(1)
            .unwrap()
            .split("r:id=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_owned();
        s.replace("<p:sldSz", &format!("<p:custShowLst><p:custShow name=\"x\" id=\"0\"><p:sldLst><p:sld r:id=\"{rid}\"/></p:sldLst></p:custShow></p:custShowLst><p:sldSz"))
    });
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "SlideInCustomShow", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(0), Err(Error::SlideInCustomShow));
    p.delete_slide(1).unwrap(); // the other slide is not in the show
    // a positional show range refuses every position change
    let src = patch(&src0, "ppt/presProps.xml", |_| {
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<p:presentationPr xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:showPr><p:sldRg st=\"1\" end=\"2\"/></p:showPr></p:presentationPr>".into()
    });
    let alias = patch(&src, "ppt/_rels/presentation.xml.rels", |s| {
        s.replace("presProps.xml", "PRESPROPS.xml")
    });
    for src in [src, alias] {
        let before = unchanged(&src);
        let mut p = Presentation::from_bytes(src.clone()).unwrap();
        let l = p.layouts().unwrap()[0].clone();
        assert_slide_check(&mut p, 0, "ShowRangeByPosition", Presentation::check_delete, Presentation::delete_slide);
        assert_matches!(p.delete_slide(0), Err(Error::ShowRangeByPosition));
        assert_eq!(p.to_bytes().unwrap(), before);
        assert_matches!(p.move_slide(0, 1), Err(Error::ShowRangeByPosition));
        assert_eq!(p.to_bytes().unwrap(), before);
        assert_slide_check(&mut p, 0, "ShowRangeByPosition", Presentation::check_duplicate, |p, index| p.duplicate_slide(index, None).map(drop));
        assert_matches!(p.duplicate_slide(0, None), Err(Error::ShowRangeByPosition));
        assert_eq!(p.to_bytes().unwrap(), before);
        assert_matches!(p.add_slide(&l, None), Err(Error::ShowRangeByPosition));
        assert_eq!(p.to_bytes().unwrap(), before);
    }
    // an unreadable relationships part anywhere fails closed
    let src = patch(
        &src0,
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        |_| "<not-rels".into(),
    );
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "SlideIsReferenced", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(0), Err(Error::SlideIsReferenced { ref rel_type, .. }) if rel_type == "?");
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
    // an unsupported cascade type
    let src = fixture("open-xml-sdk/Of16-01.pptx");
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "UnsupportedSlidePart", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(0), Err(Error::UnsupportedSlidePart(t)) if t.ends_with("chartEx"));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
}

#[test]
fn delete_removes_viewprops_outline_entries() {
    let src0 = fixture("poi/sample.pptx");
    // give viewProps an outline entry for slide 1 (relationship + p:sld)
    let src = patch(&src0, "ppt/_rels/viewProps.xml.rels", |_| {
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide1.xml\"/></Relationships>".into()
    });
    let src = patch(&src, "ppt/viewProps.xml", |s| {
        let i = s.find("</p:viewPr>").unwrap();
        if s.contains("<p:outlineViewPr") {
            s.clone()
        } else {
            let anchor = s
                .find("<p:notesTextViewPr")
                .or_else(|| s.find("<p:gridSpacing"))
                .unwrap_or(i);
            format!(
                "{}<p:outlineViewPr><p:cViewPr><p:scale><a:sx n=\"33\" d=\"100\"/><a:sy n=\"33\" d=\"100\"/></p:scale><p:origin x=\"0\" y=\"0\"/></p:cViewPr><p:sldLst><p:sld r:id=\"rId1\" collapse=\"1\"/></p:sldLst></p:outlineViewPr>{}",
                &s[..anchor],
                &s[anchor..]
            )
        }
    });
    let alias = patch(&src, "ppt/_rels/presentation.xml.rels", |s| {
        s.replace("viewProps.xml", "VIEWPROPS.xml")
    });
    let alias = patch(&alias, "ppt/_rels/viewProps.xml.rels", |s| {
        s.replace("slides/slide1.xml", "slides/SLIDE1.xml")
    });
    for src in [src, alias] {
        let mut p = Presentation::from_bytes(src).unwrap();
        p.delete_slide(0).unwrap();
        let out = p.to_bytes().unwrap();
        let vp = part(&out, "ppt/viewProps.xml");
        assert!(vp.contains("<p:sldLst></p:sldLst>"), "outline entry removed: {vp}");
        assert!(!part(&out, "ppt/_rels/viewProps.xml.rels").contains("Target="));
        check_structure(&out);
    }
}

// ------------------------------------------------------------------ duplicate

#[test]
fn duplicate_copies_notes_and_keeps_ids() {
    let src = fixture("python-pptx/sld-notes.pptx");
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let v = ids(&p);
    p.duplicate_slide(0, None).unwrap();
    let w = ids(&p);
    assert_eq!(w.len(), 3);
    assert_eq!((w[0], w[2]), (v[0], v[1]));
    let out = p.to_bytes().unwrap();
    let new_slide = "ppt/slides/slide3.xml";
    let strip = |s: String| s.split("<p14:creationId").next().unwrap().to_owned();
    assert_eq!(
        strip(part(&out, new_slide)),
        strip(part(&src, "ppt/slides/slide1.xml")),
        "the copy's XML is the original's up to its creationId"
    );
    let r0 = part(&src, "ppt/slides/_rels/slide1.xml.rels");
    let r1 = part(&out, "ppt/slides/_rels/slide3.xml.rels");
    let rid_set = |s: &str| -> Vec<String> {
        s.split("Id=\"")
            .skip(1)
            .map(|x| x.split('"').next().unwrap().to_owned())
            .collect()
    };
    assert_eq!(rid_set(&r0), rid_set(&r1), "same relationship Ids");
    let notes_copy = r1
        .split("notesSlides/")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert!(
        r0.split("notesSlides/")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            != notes_copy
    );
    let nr = part(&out, &format!("ppt/notesSlides/_rels/{notes_copy}.rels"));
    assert!(
        nr.contains("slides/slide3.xml"),
        "notes back-relationship maps to the copy: {nr}"
    );
    assert!(nr.contains("notesMaster"), "notes master shared");
    check_structure(&out);
}

#[test]
fn duplicate_keeps_self_jump_on_original() {
    const SLIDE: &str = "ppt/slides/slide1.xml";
    const SLIDE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
    const NOTES_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";
    const ACTION: &str = "ppaction://hlinksldjump";

    // Synthetic self-jump on a real slide and notes pair.
    let src = patch(&fixture("poi/sample.pptx"), SLIDE, |xml| {
        let original = r#"<p:cNvPr id="2049" name="Rectangle 2"/>"#;
        assert!(xml.contains(original));
        xml.replacen(
            original,
            r#"<p:cNvPr id="2049" name="Rectangle 2"><a:hlinkClick r:id="rId3" action="ppaction://hlinksldjump"/></p:cNvPr>"#,
            1,
        )
    });
    let src = patch(&src, "ppt/slides/_rels/slide1.xml.rels", |xml| {
        assert!(xml.contains("</Relationships>"));
        xml.replacen(
            "</Relationships>",
            &format!(r#"<Relationship Id="rId3" Type="{SLIDE_REL}" Target="slide1.xml"/></Relationships>"#),
            1,
        )
    });

    let mut p = Presentation::from_bytes(src).unwrap();
    let original_id = ids(&p)[0];
    let copy = p.duplicate_slide(0, None).unwrap().as_slide().info().clone();
    assert_ne!(copy.slide_id, original_id);
    let saved = p.to_bytes().unwrap();
    check_structure(&saved);

    let mut reopened = Presentation::from_bytes(saved).unwrap();
    let deck = reopened.deck().unwrap();
    assert_eq!(deck.slide(1).unwrap().info().slide_id, copy.slide_id);
    for index in [0, 1] {
        let slide = deck.slide(index).unwrap();
        let shape = slide.slide().shapes().into_iter().find(|shape| shape.id().ok() == Some(2049)).unwrap();
        let link = slide.shape_action(&shape, LinkEvent::Click).unwrap();
        assert_eq!(link.rel_id, Some("rId3"));
        assert_eq!(link.action, Some(ACTION));
        assert_eq!(link.target, LinkTarget::Slide { slide_id: original_id, index: 0 }, "jump on slide {index}");
    }

    let pkg = reopened.package();
    let copy_rels = pkg.relationships(&copy.part_name).unwrap();
    let jump = copy_rels.by_id("rId3").unwrap();
    assert_eq!(jump.rel_type, SLIDE_REL);
    assert_eq!(copy_rels.resolve(jump).as_deref(), Some(SLIDE));

    let notes = copy_rels.resolve(copy_rels.by_type(NOTES_REL).next().unwrap()).unwrap();
    let notes_rels = pkg.relationships(&notes).unwrap();
    let backlink = notes_rels.by_type(SLIDE_REL).next().unwrap();
    assert_eq!(notes_rels.resolve(backlink).as_deref(), Some(copy.part_name.as_str()));
}

#[test]
fn duplicate_renews_creation_id() {
    // sld-notes.pptx: slides and notes slides carry p:cSld/p:extLst/…/p14:creationId
    let src = fixture("python-pptx/sld-notes.pptx");
    let cid = |s: &str| {
        s.split("<p14:creationId").nth(1).map(|x| {
            x.split("val=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse::<u64>()
                .unwrap()
        })
    };
    let names: Vec<String> = raw_entries(&src)
        .into_keys()
        .filter(|n| n.ends_with(".xml") && (n.contains("/slides/") || n.contains("/notesSlides/")))
        .collect();
    let max = names
        .iter()
        .filter_map(|n| cid(&part(&src, n)))
        .max()
        .unwrap();
    let orig = cid(&part(&src, "ppt/slides/slide1.xml")).unwrap();
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let new_part = p
        .duplicate_slide(0, None)
        .unwrap()
        .as_slide()
        .info()
        .part_name
        .clone();
    let out = p.to_bytes().unwrap();
    let c = cid(&part(&out, &new_part)).unwrap();
    assert_eq!(c, max + 1);
    assert_ne!(c, orig);
    // the rest of the copy is the original's bytes
    assert_eq!(
        part(&out, &new_part).replace(&format!("val=\"{c}\""), &format!("val=\"{orig}\"")),
        part(&src, "ppt/slides/slide1.xml")
    );
    // the notes copy gets the next value
    let r = part(&out, "ppt/slides/_rels/slide3.xml.rels");
    let notes = r
        .split("notesSlides/")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert_eq!(
        cid(&part(&out, &format!("ppt/notesSlides/{notes}"))),
        Some(max + 2)
    );
    check_structure(&out);
}

#[test]
fn duplicate_paragraph_preserves_format_order_and_locality() {
    const SLIDE: &str = "ppt/slides/slide1.xml";
    const FORMATTED: &str = concat!(
        r#"<a:p><a:pPr lvl="1"/><a:r><a:rPr b="1"/><a:t>one</a:t></a:r>"#,
        r#"<a:br/><a:r><a:t>two</a:t></a:r><a:endParaRPr lang="ja-JP"/></a:p>"#,
    );
    const PLAIN: &str = "<a:p><a:r><a:t>last</a:t></a:r></a:p>";
    let source = patch(&fixture("poi/sample.pptx"), SLIDE, |xml| {
        let start = xml.find("<a:p>").unwrap();
        let end = start + xml[start..].find("</p:txBody>").unwrap();
        format!("{}{FORMATTED}{PLAIN}{}", &xml[..start], &xml[end..])
    });
    let mut untouched = raw_entries(&source);
    untouched.remove(SLIDE);
    for (index, at) in [(1, 0), (0, 1), (0, 2)] {
        let mut p = Presentation::from_bytes(source.clone()).unwrap();
        let original = p.to_bytes().unwrap();
        {
            let mut slide = p.slide_mut(0).unwrap();
            let mut shape = slide.shape_mut_by_id(2049).unwrap();
            let body = shape.text_body_mut().unwrap();
            assert_matches!(body.check_duplicate_paragraph(index), Ok(None));
        }
        assert_eq!(p.to_bytes().unwrap(), original);
        let mut xml = vec![FORMATTED, PLAIN];
        xml.insert(at, xml[index]);
        let mut texts = vec!["one\u{b}two", "last"];
        texts.insert(at, texts[index]);
        {
            let mut slide = p.slide_mut(0).unwrap();
            let mut shape = slide.shape_mut_by_id(2049).unwrap();
            let mut body = shape.text_body_mut().unwrap();
            let copy = body.duplicate_paragraph(index, at).unwrap();
            assert_eq!(copy.as_ref().unwrap().text(), texts[at]);
        }
        let saved = p.to_bytes().unwrap();
        let mut entries = raw_entries(&saved);
        entries.remove(SLIDE);
        assert_eq!(entries, untouched);
        assert_eq!(
            part(&saved, SLIDE),
            part(&source, SLIDE).replacen(&format!("{FORMATTED}{PLAIN}"), &xml.concat(), 1),
        );
        let mut reopened = Presentation::from_bytes(saved).unwrap();
        let slide = reopened.slide(0).unwrap();
        let shape = slide.shape_by_id(2049).unwrap().unwrap();
        assert_eq!(shape.text_body().unwrap().text(), texts.join("\n"));
    }
}

#[test]
fn slide_checks_accept_editable_deck_and_preserve_bytes() {
    let mut p = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let before = p.to_bytes().unwrap();
    assert_matches!(p.check_duplicate(0), Ok(None));
    assert_matches!(p.check_delete(0), Ok(None));
    assert_matches!(p.check_duplicate(2), Ok(Some(Error::SlideIndexOutOfRange { .. })));
    assert_matches!(p.check_delete(2), Ok(Some(Error::SlideIndexOutOfRange { .. })));
    assert_eq!(p.to_bytes().unwrap(), before);
    p.duplicate_slide(0, None).unwrap();
    p.delete_slide(1).unwrap();
}

#[test]
fn slide_checks_propagate_xml_read_failures() {
    let src = patch(&fixture("poi/sample.pptx"), "ppt/slides/slide1.xml", |_| "<broken".into());
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_matches!(p.check_duplicate(0), Err(Error::Core(_)));
    assert_matches!(p.check_delete(0), Err(Error::Core(_)));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
}

#[test]
fn duplicate_refusals() {
    for (f, want) in [
        ("poi/bar-chart.pptx", "relationships/chart"),
        ("poi/SmartArt.pptx", "relationships/diagram"),
    ] {
        let src = fixture(f);
        let mut p = Presentation::from_bytes(src.clone()).unwrap();
        assert_slide_check(&mut p, 0, "UnsupportedSlidePart", Presentation::check_duplicate, |p, i| p.duplicate_slide(i, None).map(drop));
        let r = p.duplicate_slide(0, None).map(|_| ());
        assert_matches!(r, Err(Error::UnsupportedSlidePart(ref t)) if t.contains(want), "{f}");
        assert_eq!(p.to_bytes().unwrap(), unchanged(&src), "{f}");
    }
    // a core refusal after the pptx edits are staged: another slide's
    // relationship spells the deleted slide's file name but resolves to no
    // part (core `UnresolvedMention`, inside remove_parts)
    let src = patch(&fixture("poi/sample.pptx"), "ppt/slides/_rels/slide2.xml.rels", |s| {
        s.replace("</Relationships>", "<Relationship Id=\"rId97\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"../slide1.xml\"/></Relationships>")
    });
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "RegistryRefused", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(0), Err(Error::Core(_)));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
    // a tags part with its own relationships
    let src = patch(
        &fixture("poi/sample.pptx"),
        "ppt/slides/_rels/slide1.xml.rels",
        |s| {
            s.replace("</Relationships>", "<Relationship Id=\"rId98\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/tags\" Target=\"../tags/tag1.xml\"/></Relationships>")
        },
    );
    let src = patch(&src, "ppt/tags/tag1.xml", |_| {
        "<p:tagLst xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"/>".into()
    });
    let src = patch(&src, "[Content_Types].xml", |s| {
        s.replace("</Types>", "<Override PartName=\"/ppt/tags/tag1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.tags+xml\"/></Types>")
    });
    // without own relationships the tags part is copied
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    p.duplicate_slide(0, None).unwrap();
    let out = p.to_bytes().unwrap();
    assert!(has(&out, "ppt/tags/tag2.xml"), "tags copied");
    assert!(part(&out, "ppt/slides/_rels/slide3.xml.rels").contains("../tags/tag2.xml"));
    check_structure(&out);
    let src = patch(&src, "ppt/tags/_rels/tag1.xml.rels", |_| {
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"http://x/\" TargetMode=\"External\"/></Relationships>".into()
    });
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "UnsupportedSlidePart", Presentation::check_duplicate, |p, index| p.duplicate_slide(index, None).map(drop));
    assert_matches!(p.duplicate_slide(0, None), Err(Error::UnsupportedSlidePart(ref t)) if t == "tags");
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
}

// ------------------------------------------------------------------ shape ids

#[test]
fn shape_ids_cover_spid_and_comment_monikers() {
    let src = patch(&fixture("poi/sample.pptx"), "ppt/slides/slide1.xml", |s| {
        s.replace("</p:sld>", "<p:timing><p:tnLst><p:par><p:cTn id=\"1\"><p:childTnLst><p:set><p:cBhvr><p:tgtEl><p:spTgt spid=\"_x0000_s4097\"/></p:tgtEl></p:cBhvr></p:set></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing></p:sld>")
    });
    let mut p = Presentation::from_bytes(src).unwrap();
    assert_eq!(p.next_shape_id(0).unwrap(), 4098);
    let src = fixture("libreoffice/modern-comments.pptx");
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let slide_max = {
        let s = part(&src, &p.slides().next().unwrap().unwrap().part_name);
        s.split(" id=\"")
            .skip(1)
            .filter_map(|x| x.split('"').next().unwrap().parse::<u32>().ok())
            .max()
            .unwrap()
    };
    assert!(p.next_shape_id(0).unwrap() > slide_max);
}

// ------------------------------------------------------------------ sweep

/// Every slide of every fixture: delete it, and duplicate it, then reopen
/// and check the structure; a refusal leaves the package unchanged.
#[test]
fn sweep_every_fixture_slide() {
    let mut files = Vec::new();
    for d in ["libreoffice", "open-xml-sdk", "poi", "project", "python-pptx"] {
        for e in std::fs::read_dir(format!("{FIX}/{d}")).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "pptx") {
                files.push(p);
            }
        }
    }
    files.sort();
    let (mut ok, mut refused) = (0, 0);
    for f in &files {
        let src = std::fs::read(f).unwrap();
        let base = unchanged(&src);
        let n = Presentation::from_bytes(src.clone()).unwrap().slide_count();
        for i in 0..n {
            for op in ["delete", "duplicate"] {
                let mut p = Presentation::from_bytes(src.clone()).unwrap();
                let r = match op {
                    "delete" => p.delete_slide(i),
                    _ => p.duplicate_slide(i, None).map(|_| ()),
                };
                let out = p.to_bytes().unwrap();
                match r {
                    Ok(()) => {
                        ok += 1;
                        check_structure(&out);
                        let q = Presentation::from_bytes(out).unwrap();
                        assert_eq!(q.slide_count(), if op == "delete" { n - 1 } else { n + 1 });
                    }
                    Err(e) => {
                        refused += 1;
                        assert_eq!(
                            out,
                            base,
                            "{} {op} {i}: refusal {e} changed the package",
                            f.display()
                        );
                    }
                }
            }
        }
    }
    assert!(ok > 80, "ok {ok}, refused {refused}");
}

#[test]
fn delete_cascades_through_a_chart_to_its_embedding() {
    let src = fixture("poi/bar-chart.pptx");
    let mut p = Presentation::from_bytes(src).unwrap();
    p.delete_slide(0).unwrap();
    let out = p.to_bytes().unwrap();
    for gone in ["ppt/charts/chart1.xml", "ppt/charts/_rels/chart1.xml.rels", "ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx"] {
        assert!(!has(&out, gone), "{gone} left behind");
    }
    check_structure(&out);
}

#[test]
fn picture_placeholders_get_no_text_body() {
    let src = fixture("poi/layouts.pptx");
    let mut p = Presentation::from_bytes(src).unwrap();
    let l = p.layouts().unwrap().into_iter().find(|l| l.part == "ppt/slideLayouts/slideLayout9.xml").unwrap();
    let part_name = p.add_slide(&l, None).unwrap().as_slide().info().part_name.clone();
    let out = p.to_bytes().unwrap();
    let xml = part(&out, &part_name);
    let pic = xml.split("<p:sp>").find(|sp| sp.contains("type=\"pic\"")).expect("a picture placeholder");
    assert!(!pic.contains("<p:txBody>"), "{pic}");
    assert!(pic.contains("name=\"Picture Placeholder"));
    let title = xml.split("<p:sp>").find(|sp| sp.contains("type=\"title\"")).unwrap();
    assert!(title.contains("<p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody>"));
}

#[test]
fn shape_ids_stay_above_comment_monikers() {
    let src = patch(&fixture("libreoffice/modern-comments.pptx"), "ppt/comments/modernComment_100_68C49C6.xml", |s| {
        s.replacen("<ac:spMk id=\"2\"", "<ac:spMk id=\"5000\"", 1)
    });
    let mut p = Presentation::from_bytes(src).unwrap();
    assert_eq!(p.next_shape_id(0).unwrap(), 5001);
}

#[test]
fn hidden_slides_are_counted() {
    let count = |b: &[u8]| -> i64 {
        part(b, "docProps/app.xml").split("<HiddenSlides>").nth(1).unwrap().split('<').next().unwrap().parse().unwrap()
    };
    let src = patch(&fixture("poi/bar-chart.pptx"), "ppt/slides/slide1.xml", |s| s.replacen("<p:sld ", "<p:sld show=\"0\" ", 1));
    let src = patch(&src, "docProps/app.xml", |s| s.replace("<HiddenSlides>0</HiddenSlides>", "<HiddenSlides>1</HiddenSlides>"));
    let mut p = Presentation::from_bytes(src).unwrap();
    p.delete_slide(0).unwrap();
    assert_eq!(count(&p.to_bytes().unwrap()), 0);
    let src = patch(&fixture("poi/sample.pptx"), "ppt/slides/slide1.xml", |s| s.replacen("<p:sld ", "<p:sld show=\"0\" ", 1));
    let before = count(&src);
    let mut p = Presentation::from_bytes(src).unwrap();
    p.duplicate_slide(0, None).unwrap();
    assert_eq!(count(&p.to_bytes().unwrap()), before + 1);
}

#[test]
fn duplicate_skips_comments() {
    let src = fixture("libreoffice/modern-comments.pptx");
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    let new_part = p.duplicate_slide(0, None).unwrap().as_slide().info().part_name.clone();
    let out = p.to_bytes().unwrap();
    let (d, f) = new_part.rsplit_once('/').unwrap();
    let rels = part(&out, &format!("{d}/_rels/{f}.rels"));
    assert!(!rels.contains("relationships/comments"), "comments relationship copied: {rels}");
    let xml = part(&out, &new_part);
    assert!(!xml.contains("commentRel"), "commentRel kept in the copy");
    assert!(part(&out, "ppt/slides/slide1.xml").contains("commentRel"), "the original keeps its comments");
    check_structure(&out);
}

#[test]
fn duplicate_keeps_fragment_links() {
    // `#_ftn1` hyperlinks name no part: copied verbatim (same folder)
    let src = fixture("poi/with_japanese.pptx");
    let mut p = Presentation::from_bytes(src).unwrap();
    let new_part = p.duplicate_slide(0, None).unwrap().as_slide().info().part_name.clone();
    let out = p.to_bytes().unwrap();
    let (d, f) = new_part.rsplit_once('/').unwrap();
    let rels = part(&out, &format!("{d}/_rels/{f}.rels"));
    assert_eq!(rels.matches("Target=\"#_ftn1\"").count(), 2, "{rels}");
    check_structure(&out);
}

// ------------------------------------------------------------------ review round 1

#[test]
fn sections_with_no_slides_take_the_next_slide_in_the_first_section() {
    // review M1: delete every slide, then add: the slide must join the
    // first section, and later operations must keep working
    let src = fixture("libreoffice/slide-sections.pptx");
    let mut p = Presentation::from_bytes(src).unwrap();
    while p.slide_count() > 0 {
        p.delete_slide(0).unwrap();
    }
    let l = p.layouts().unwrap()[0].clone();
    p.add_slide(&l, None).unwrap();
    let first = ids(&p)[0];
    let s = section_lists(&p.to_bytes().unwrap());
    assert_eq!(s[0], [first]);
    assert!(s[1..].iter().all(Vec::is_empty));
    p.add_slide(&l, None).unwrap();
    p.move_slide(0, 1).unwrap();
    let out = p.to_bytes().unwrap();
    check_structure(&out);
    let mut q = Presentation::from_bytes(out).unwrap();
    q.delete_slide(0).unwrap();
    check_structure(&q.to_bytes().unwrap());
}

#[test]
fn add_at_zero_skips_an_empty_first_section() {
    // review R17 / ADR §5 m11: an empty first section is never filled
    // implicitly; position 0 joins the section of the slide now first
    let src = fixture("libreoffice/slide-sections.pptx");
    let mut p = Presentation::from_bytes(src).unwrap();
    for _ in 0..3 {
        p.delete_slide(0).unwrap(); // empties "Default Section"
    }
    let l = p.layouts().unwrap()[0].clone();
    p.add_slide(&l, Some(0)).unwrap();
    let new = ids(&p)[0];
    let s = section_lists(&p.to_bytes().unwrap());
    assert!(s[0].is_empty(), "{s:?}");
    assert_eq!(s[1][0], new);
}

#[test]
fn show_false_counts_as_hidden() {
    let count = |b: &[u8]| -> i64 {
        part(b, "docProps/app.xml").split("<HiddenSlides>").nth(1).unwrap().split('<').next().unwrap().parse().unwrap()
    };
    let src = patch(&fixture("poi/sample.pptx"), "ppt/slides/slide1.xml", |s| s.replacen("<p:sld ", "<p:sld show=\"false\" ", 1));
    let before = count(&src);
    let mut p = Presentation::from_bytes(src).unwrap();
    p.duplicate_slide(0, None).unwrap();
    assert_eq!(count(&p.to_bytes().unwrap()), before + 1);
}

#[test]
fn new_creation_ids_stay_above_notes_slides() {
    // review R10: notes slides' creationIds count too
    let src = patch(&fixture("python-pptx/sld-notes.pptx"), "ppt/notesSlides/notesSlide1.xml", |s| s.replace("val=\"1469883734\"", "val=\"4000000000\""));
    let mut p = Presentation::from_bytes(src).unwrap();
    let new_part = p.duplicate_slide(1, None).unwrap().as_slide().info().part_name.clone();
    let out = p.to_bytes().unwrap();
    assert!(part(&out, &new_part).contains("val=\"4000000001\""), "{}", part(&out, &new_part));
}

#[test]
fn one_tags_copy_per_distinct_target() {
    // review R14: two r:ids naming one tags part give one copy
    let src = patch(&fixture("poi/sample.pptx"), "ppt/slides/_rels/slide1.xml.rels", |s| {
        s.replace("</Relationships>", "<Relationship Id=\"rId98\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/tags\" Target=\"../tags/tag1.xml\"/><Relationship Id=\"rId99\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/tags\" Target=\"../tags/tag1.xml\"/></Relationships>")
    });
    let src = patch(&src, "ppt/tags/tag1.xml", |_| "<p:tagLst xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"/>".into());
    let src = patch(&src, "[Content_Types].xml", |s| {
        s.replace("</Types>", "<Override PartName=\"/ppt/tags/tag1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.tags+xml\"/></Types>")
    });
    let mut p = Presentation::from_bytes(src).unwrap();
    p.duplicate_slide(0, None).unwrap();
    let out = p.to_bytes().unwrap();
    assert!(has(&out, "ppt/tags/tag2.xml") && !has(&out, "ppt/tags/tag3.xml"));
    let rels = part(&out, "ppt/slides/_rels/slide3.xml.rels");
    assert_eq!(rels.matches("../tags/tag2.xml").count(), 2, "{rels}");
    check_structure(&out);
}

#[test]
fn a_comment_id_used_outside_comment_rel_refuses_duplicate() {
    // review R23: the skipped comment relationship's Id must not be named elsewhere
    let src = patch(&fixture("libreoffice/modern-comments.pptx"), "ppt/slides/slide1.xml", |s| {
        s.replacen("<p:cSld>", "<p:cSld xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId2\">", 1)
    });
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "UnsupportedContent", Presentation::check_duplicate, |p, index| p.duplicate_slide(index, None).map(drop));
    assert_matches!(p.duplicate_slide(0, None), Err(Error::UnsupportedContent(_)));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
}

#[test]
fn a_package_relationship_to_the_slide_refuses_delete() {
    // review R21: a reference whose source is the package itself
    let src = patch(&fixture("poi/sample.pptx"), "_rels/.rels", |s| {
        s.replace("</Relationships>", "<Relationship Id=\"rId99\" Type=\"http://example.com/x\" Target=\"ppt/slides/slide1.xml\"/></Relationships>")
    });
    let mut p = Presentation::from_bytes(src.clone()).unwrap();
    assert_slide_check(&mut p, 0, "SlideIsReferenced", Presentation::check_delete, Presentation::delete_slide);
    assert_matches!(p.delete_slide(0), Err(Error::SlideIsReferenced { .. }));
    assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
}

#[test]
fn a_chart_shared_with_a_layout_keeps_its_whole_tree() {
    // review R01: candidates referenced from outside drop out until stable;
    // the chart stays (a layout uses it), so its embedding stays too
    let src = patch(&fixture("poi/bar-chart.pptx"), "ppt/slideLayouts/_rels/slideLayout1.xml.rels", |s| {
        s.replace("</Relationships>", "<Relationship Id=\"rId98\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"../charts/chart1.xml\"/></Relationships>")
    });
    let mut p = Presentation::from_bytes(src).unwrap();
    p.delete_slide(0).unwrap();
    let out = p.to_bytes().unwrap();
    assert!(has(&out, "ppt/charts/chart1.xml") && has(&out, "ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx"));
    check_structure(&out);
}

#[test]
fn custom_shows_naming_the_slide_by_another_rid_refuse() {
    // review n3: a custom show may name the slide through another relationship
    let src0 = fixture("poi/sample.pptx");
    let src = patch(&src0, "ppt/_rels/presentation.xml.rels", |s| {
        s.replace("</Relationships>", "<Relationship Id=\"rId98\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide1.xml\"/></Relationships>")
    });
    let src = patch(&src, "ppt/presentation.xml", |s| {
        s.replace("<p:sldSz", "<p:custShowLst><p:custShow name=\"x\" id=\"0\"><p:sldLst><p:sld r:id=\"rId98\"/></p:sldLst></p:custShow></p:custShowLst><p:sldSz")
    });
    let show_alias = patch(&src, "ppt/_rels/presentation.xml.rels", |s| {
        let (original, show) = s.split_once("Id=\"rId98\"").unwrap();
        format!("{original}Id=\"rId98\"{}", show.replace("slides/slide1.xml", "slides/SLIDE1.xml"))
    });
    let both_aliases = patch(&show_alias, "ppt/_rels/presentation.xml.rels", |s| {
        s.replace("slides/slide1.xml", "slides/SLIDE1.xml")
    });
    for src in [src, show_alias, both_aliases] {
        let mut p = Presentation::from_bytes(src.clone()).unwrap();
        assert_slide_check(&mut p, 0, "SlideInCustomShow", Presentation::check_delete, Presentation::delete_slide);
        assert_matches!(p.delete_slide(0), Err(Error::SlideInCustomShow));
        assert_eq!(p.to_bytes().unwrap(), unchanged(&src));
    }
}

#[test]
fn positioned_slide_add_and_move_refuse_same_slot_alternate_content() {
    const PART: &str = "ppt/presentation.xml";
    let ac = format!(r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="p"><p:sldId id="999"/></mc:Choice></mc:AlternateContent>"#,
                     ooxml_core::name::MC_NS);
    let src = patch(&fixture("poi/sample.pptx"), PART, |xml| xml.replacen("</p:sldIdLst>", &format!("{ac}</p:sldIdLst>"), 1));
    let before = unchanged(&src);
    let mut p = Presentation::from_bytes(src).unwrap();
    let layout = layout(&mut p, "Title and Content");
    assert_matches!(p.add_slide(&layout, Some(1)), Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_))));
    assert_eq!(p.to_bytes().unwrap(), before);
    assert_matches!(p.move_slide(0, 1), Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_))));
    assert_eq!(p.to_bytes().unwrap(), before);
}

#[test]
fn slide_sections_refuse_wrapped_slide_id_without_changes() {
    const PART: &str = "ppt/presentation.xml";
    let ac = format!(
        r#"<mc:AlternateContent xmlns:mc="{}"><mc:Choice Requires="p14"><p14:sldId id="999"/></mc:Choice></mc:AlternateContent>"#,
        ooxml_core::name::MC_NS
    );
    let src = patch(&fixture("libreoffice/slide-sections.pptx"), PART, |xml| {
        assert!(xml.contains("</p14:sldIdLst>"));
        xml.replacen("</p14:sldIdLst>", &format!("{ac}</p14:sldIdLst>"), 1)
    });
    let before = unchanged(&src);
    let mut p = Presentation::from_bytes(src).unwrap();
    let layout = p.layouts().unwrap().remove(0);
    assert_matches!(p.add_slide(&layout, Some(1)), Err(Error::SectionsInconsistent));
    assert_eq!(p.to_bytes().unwrap(), before);
}

const TEXT_BOX_RECT: ooxml_pptx::Rect = ooxml_pptx::Rect {
    x: 1_000,
    y: 2_000,
    cx: 300_000,
    cy: 400_000,
};
const FIRST_SLIDE: &str = "ppt/slides/slide1.xml";

#[test]
fn text_box_appends_after_ranked_alternate_content_and_preserves_the_slide() {
    let input = patch(&fixture("open-xml-sdk/Of16-01.pptx"), FIRST_SLIDE, |xml| {
        xml.replace("</p:spTree>", "\n<p:extLst/>\n</p:spTree>")
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let first_id = deck.next_shape_id(0).unwrap();
    assert!(first_id > 7, "the branches reserve id 7");
    let mut slide = deck.slide_mut(0).unwrap();
    slide.add_text_box(TEXT_BOX_RECT, " <first> & \r\nsecond\u{b}third ").unwrap();
    slide.add_text_box(TEXT_BOX_RECT, "")
        .unwrap().text_body_mut().unwrap().set_text("from returned handle").unwrap();
    drop(slide);

    let output = deck.to_bytes().unwrap();
    let mut before = raw_entries(&input);
    let mut after = raw_entries(&output);
    before.remove(FIRST_SLIDE).unwrap();
    after.remove(FIRST_SLIDE).unwrap();
    assert_eq!(before, after);
    let input_xml = part(&input, FIRST_SLIDE);
    let output_xml = part(&output, FIRST_SLIDE);
    let at = input_xml.find("<p:extLst/>").unwrap();
    let suffix = &input_xml[at..];
    let inserted = output_xml.strip_prefix(&input_xml[..at]).unwrap().strip_suffix(suffix).unwrap();
    assert!(inserted.starts_with("<p:sp>"));
    assert_eq!(inserted.matches("<p:cNvSpPr txBox=\"1\"").count(), 2);

    let mut reopened = Presentation::from_bytes(output).unwrap();
    let slide = reopened.slide(0).unwrap();
    let shapes = slide.shapes();
    let [first, second] = &shapes[shapes.len() - 2..] else { unreachable!() };
    assert_eq!(first.id().unwrap(), first_id);
    assert_eq!(second.id().unwrap(), first_id + 1);
    assert_eq!(first.name().unwrap(), format!("TextBox {}", first_id - 1));
    assert!(first.is_text_box());
    assert_eq!(first.text_body().unwrap().text(), " <first> & \nsecond\u{b}third ");
    assert_eq!(second.text_body().unwrap().text(), "from returned handle");
}

#[test]
fn text_box_id_reserves_modern_comment_monikers() {
    let comment = "ppt/comments/modernComment_100_BDA71F5F.xml";
    let input = patch(&fixture("project/powerpoint-shape-comment.pptx"), comment, |xml| {
        assert!(xml.contains("<ac:spMk id=\"2\""));
        xml.replace("<ac:spMk id=\"2\"", "<ac:spMk id=\"5000\"")
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_eq!(deck.next_shape_id(0).unwrap(), 5001);
    let mut slide = deck.slide_mut(0).unwrap();
    slide.add_text_box(TEXT_BOX_RECT, "").unwrap();
    let read = slide.as_slide();
    let shape = read.shape_by_id(5001).unwrap().unwrap();
    assert_eq!(shape.text_body().unwrap().text(), "");
    assert_eq!(part(&deck.to_bytes().unwrap(), comment), part(&input, comment));
}

#[test]
fn text_box_refusals_leave_the_package_unchanged() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(
        deck.slide_mut(0).unwrap().add_text_box(
            ooxml_pptx::Rect { cx: -1, ..TEXT_BOX_RECT }, "text",
        ),
        Err(Error::ValueOutOfRange { .. })
    );
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    assert_matches!(
        deck.slide_mut(0).unwrap().add_text_box(TEXT_BOX_RECT, "a\u{1}"),
        Err(Error::InvalidXmlChar { .. })
    );
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));

    for id in [i32::MAX as u64, u64::MAX] {
        let input = patch(&input, FIRST_SLIDE, |xml| {
            xml.replacen("<p:cNvPr id=\"1\"", &format!("<p:cNvPr id=\"{id}\""), 1)
        });
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0).unwrap().add_text_box(TEXT_BOX_RECT, "text"),
            Err(Error::ShapeIdsExhausted)
        );
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
}

#[test]
fn text_box_refuses_unreadable_modern_comments_and_straddling_alternate_content() {
    let input = patch(
        &fixture("project/powerpoint-shape-comment.pptx"),
        "ppt/comments/modernComment_100_BDA71F5F.xml",
        |_| "<".to_owned(),
    );
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert!(deck.slide_mut(0).unwrap().add_text_box(TEXT_BOX_RECT, "text").is_err());
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));

    let input = patch(&fixture("open-xml-sdk/Of16-01.pptx"), FIRST_SLIDE, |xml| {
        xml.replace("</mc:Fallback></mc:AlternateContent></p:spTree>",
                    "<p:extLst/></mc:Fallback></mc:AlternateContent></p:spTree>")
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let result = deck.slide_mut(0).unwrap().add_text_box(TEXT_BOX_RECT, "text").map(|_| ());
    assert_matches!(result, Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_))));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
}

#[test]
fn text_box_declares_drawing_namespace_and_handles_extension_only_wrappers() {
    const PREFIX: &str = concat!(
        r#"<sld xmlns="http://schemas.openxmlformats.org/presentationml/2006/main""#,
        r#" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#,
        r#" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">"#,
        r#"<cSld><spTree><nvGrpSpPr><cNvPr id="1" name=""/><cNvGrpSpPr/><nvPr/></nvGrpSpPr><grpSpPr/>"#,
    );
    const EXTENSION: &str = concat!(
        r#"<mc:AlternateContent><mc:Choice Requires="p"><extLst/>"#,
        r#"</mc:Choice><mc:Fallback><extLst/></mc:Fallback></mc:AlternateContent>"#,
    );
    let input = patch(&fixture("poi/sample.pptx"), FIRST_SLIDE, |_| {
        format!("{PREFIX}{EXTENSION}</spTree></cSld></sld>")
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    slide
        .add_text_box(ooxml_pptx::Rect { x: -1, cx: 0, ..TEXT_BOX_RECT }, "a\rb")
        .unwrap();
    let slide = slide.as_slide();
    let shape = slide.shape_by_id(2).unwrap().unwrap();
    assert!(shape.is_text_box());
    assert_eq!(shape.text_body().unwrap().text(), "a\nb");

    let output_xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    let insertion = output_xml.strip_prefix(PREFIX).unwrap()
        .strip_suffix(&format!("{EXTENSION}</spTree></cSld></sld>")).unwrap();
    assert!(insertion.contains(r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#));
}

#[test]
fn text_box_refuses_wrapped_or_ambiguous_shape_tree_parents() {
    const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
    let original = fixture("poi/sample.pptx");
    for wrap_tree in [true, false] {
        let input = patch(&original, FIRST_SLIDE, |xml| {
            if wrap_tree {
                xml.replace("<p:spTree>", &format!(
                    "<mc:AlternateContent xmlns:mc=\"{MC}\"><mc:Choice Requires=\"p\"><p:spTree>"
                ))
                .replace("</p:spTree>", "</p:spTree></mc:Choice></mc:AlternateContent>")
            } else {
                xml.replace("</p:spTree>", "</p:spTree><p:spTree/>")
            }
        });
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        let mut slide = deck.slide_mut(0).unwrap();
        let result = slide.add_text_box(TEXT_BOX_RECT, "text").map(|_| ());
        if wrap_tree {
            assert_matches!(result, Err(Error::InsideAlternateContent));
        } else {
            assert_matches!(result, Err(Error::UnsupportedContent(_)));
        }
        drop(slide);
        assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
    }
}

#[test]
fn text_box_initial_text_succeeds_when_later_text_edits_are_locked() {
    let comment = "ppt/comments/modernComment_100_BDA71F5F.xml";
    let input = patch(&fixture("project/powerpoint-shape-comment.pptx"), comment, |xml| {
        let start = xml.find("<ac:deMkLst ").unwrap();
        let end = xml.find("</ac:deMkLst>").unwrap() + "</ac:deMkLst>".len();
        format!("{}<p188:unknownAnchor/>{}", &xml[..start], &xml[end..])
    });
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let id = deck.next_shape_id(0).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    let mut shape = slide.add_text_box(TEXT_BOX_RECT, "initial text").unwrap();
    assert_matches!(
        shape.text_body_mut().unwrap().set_text("later text"),
        Err(Error::CommentAnchoredText { shape_id }) if shape_id == id
    );
    let slide = slide.as_slide();
    let shape = slide.shape_by_id(id).unwrap().unwrap();
    assert_eq!(shape.text_body().unwrap().text(), "initial text");
    assert_eq!(part(&deck.to_bytes().unwrap(), comment), part(&input, comment));
}

#[test]
fn equivalent_slide_targets_are_read_and_edited_at_the_stored_name() {
    let original = fixture("poi/sample.pptx");
    let rels = "ppt/_rels/presentation.xml.rels";
    for target in ["slides/SLIDE1.xml", "slides/%73lide1.xml"] {
        let input = patch(&original, rels, |s| s.replace("slides/slide1.xml", target));
        let saved = unchanged(&input);
        let mut p = Presentation::from_bytes(input.clone()).unwrap();
        assert_eq!(p.slide_count(), 2);
        assert_eq!(p.slides().next().unwrap().unwrap().part_name, FIRST_SLIDE);
        assert_eq!(p.slide(0).unwrap().info().part_name, FIRST_SLIDE);
        assert_eq!(p.deck().unwrap().slide(0).unwrap().info().part_name, FIRST_SLIDE);
        assert_eq!(p.to_bytes().unwrap(), saved);
        p.slide_mut(0).unwrap().add_text_box(TEXT_BOX_RECT, "Aliased slide").unwrap();
        let edited = p.to_bytes().unwrap();
        let mut before = raw_entries(&input);
        let mut after = raw_entries(&edited);
        assert_ne!(before.remove(FIRST_SLIDE).unwrap(), after.remove(FIRST_SLIDE).unwrap());
        assert_eq!(before, after);

        p.move_slide(0, 1).unwrap();
        assert_eq!(p.slide(1).unwrap().info().part_name, FIRST_SLIDE);
        assert_eq!(part(&p.to_bytes().unwrap(), rels), part(&input, rels));
        let copy = p.duplicate_slide(1, None).unwrap().as_slide().info().part_name.clone();
        assert_ne!(copy, FIRST_SLIDE);
        let output = p.to_bytes().unwrap();
        assert!(part(&output, rels).contains(&format!("Target=\"{target}\"")));
        let mut reopened = Presentation::from_bytes(output).unwrap();
        assert_eq!(reopened.slide(1).unwrap().info().part_name, FIRST_SLIDE);
        assert_eq!(reopened.slide(2).unwrap().info().part_name, copy);
        reopened.delete_slide(1).unwrap();
        let output = reopened.to_bytes().unwrap();
        assert!(!has(&output, FIRST_SLIDE));
        assert!(has(&output, &copy));
        check_structure(&output);
    }
}

#[test]
fn an_alias_does_not_add_an_editable_entry_when_a_slide_has_multiple_claims() {
    let original = fixture("poi/sample.pptx");
    for (first, second, first_readable) in [
        ("slides/slide1.xml", "slides/SLIDE1.xml", true),
        ("slides/%73lide1.xml", "slides/SLIDE1.xml", false),
    ] {
        let input = patch(&original, "ppt/_rels/presentation.xml.rels", |s| {
            s.replace("slides/slide1.xml", first).replace("slides/slide2.xml", second)
        });
        let saved = unchanged(&input);
        let mut p = Presentation::from_bytes(input).unwrap();
        assert_eq!(p.slide(0).is_ok(), first_readable);
        assert_matches!(p.slide(1), Err(Error::DanglingSlide { .. }));
        if first_readable {
            use ooxml_core::{RegistryRefusal, RemoveRefusal};
            assert_slide_check(&mut p, 0, "RegistryRefused", Presentation::check_delete, Presentation::delete_slide);
            assert_matches!(p.delete_slide(0), Err(Error::Core(ooxml_core::Error::RegistryRefused {
                reason: RegistryRefusal::Remove(RemoveRefusal::StillReferenced { ref id, .. }),
                ..
            })) if id == "rId3");
        } else {
            assert_slide_check(&mut p, 0, "DanglingSlide", Presentation::check_delete, Presentation::delete_slide);
            assert_matches!(p.delete_slide(0), Err(Error::DanglingSlide { .. }));
        }
        assert_slide_check(&mut p, 1, "DanglingSlide", Presentation::check_delete, Presentation::delete_slide);
        assert_matches!(p.delete_slide(1), Err(Error::DanglingSlide { .. }));
        assert_eq!(p.to_bytes().unwrap(), saved);
    }
}

#[test]
fn slide_scan_uses_the_first_relationship_with_a_repeated_id() {
    let original = fixture("poi/sample.pptx");
    let input = patch(&original, "ppt/_rels/presentation.xml.rels", |s| {
        s.replace(
            "</Relationships>",
            r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/></Relationships>"#,
        )
    });
    let p = Presentation::from_bytes(input).unwrap();
    let names: Vec<_> = p.slides().map(|slide| slide.unwrap().part_name).collect();
    assert_eq!(names, [FIRST_SLIDE, "ppt/slides/slide2.xml"]);
}

#[test]
fn missing_and_external_slide_targets_stay_dangling() {
    let original = fixture("poi/sample.pptx");
    for value in ["slides/missing.xml\"", "slides/slide1.xml\" TargetMode=\"External\""] {
        let input = patch(&original, "ppt/_rels/presentation.xml.rels", |s| {
            s.replace("slides/slide1.xml\"", value)
        });
        let saved = unchanged(&input);
        let mut p = Presentation::from_bytes(input).unwrap();
        assert_matches!(p.slide(0), Err(Error::DanglingSlide { .. }));
        assert_slide_check(&mut p, 0, "DanglingSlide", Presentation::check_delete, Presentation::delete_slide);
        assert_matches!(p.delete_slide(0), Err(Error::DanglingSlide { .. }));
        assert_eq!(p.to_bytes().unwrap(), saved);
    }
}

#[test]
fn app_hidden_counts_use_the_xml_boolean_value_and_keep_original_lexemes() {
    const SLIDE: &str = "ppt/slides/slide1.xml";
    const APP: &str = "docProps/app.xml";
    for (show, hidden) in [
        (Some("0"), true),
        (Some("false"), true),
        (Some("  false  "), true),
        (Some("&#x9;0&#xA;"), true),
        (Some("\tfalse\n"), true),
        (None, false),
        (Some("true"), false),
        (Some("1"), false),
        (Some("  1  "), false),
        (Some("yes"), false),
        (Some("FALSE"), false),
        (Some(""), false),
        (Some("fa lse"), false),
        (Some("\u{00a0}false"), false),
    ] {
        let marker = show.map_or_else(|| "<p:sld ".to_owned(), |value| format!("<p:sld show='{value}' "));
        let input = |name| {
            let bytes = patch(&fixture(name), SLIDE, |slide| slide.replacen("<p:sld ", &marker, 1));
            patch(&bytes, APP, |app| {
                let app = app.replace("Slide Titles", "幻灯片标题");
                if hidden {
                    app.replace("<HiddenSlides>0</HiddenSlides>", "<HiddenSlides>1</HiddenSlides>")
                } else {
                    app
                }
            })
        };
        let bytes = input("poi/sample.pptx");
        let original_xml = part(&bytes, SLIDE);
        let original_app = part(&bytes, APP);
        assert!(original_app.contains("幻灯片标题"));
        let mut deck = Presentation::from_bytes(bytes).unwrap();
        let duplicate = deck.duplicate_slide(0, None).unwrap().as_slide().info().part_name.clone();
        let out = deck.to_bytes().unwrap();
        assert_eq!(part(&out, SLIDE), original_xml, "{show:?}");
        assert!(part(&out, &duplicate).contains(&marker), "{show:?}");
        let mut expected = original_app.replace("<Slides>2</Slides>", "<Slides>3</Slides>")
            .replace("<Notes>2</Notes>", "<Notes>3</Notes>");
        if hidden {
            expected = expected.replace("<HiddenSlides>1</HiddenSlides>", "<HiddenSlides>2</HiddenSlides>");
        }
        assert_eq!(part(&out, APP), expected, "after duplicate: {show:?}");

        let bytes = input("poi/bar-chart.pptx");
        let mut expected = part(&bytes, APP).replace("<Slides>1</Slides>", "<Slides>0</Slides>");
        if hidden {
            expected = expected.replace("<HiddenSlides>1</HiddenSlides>", "<HiddenSlides>0</HiddenSlides>");
        }
        let mut deck = Presentation::from_bytes(bytes).unwrap();
        deck.delete_slide(0).unwrap();
        assert_eq!(part(&deck.to_bytes().unwrap(), APP), expected, "after delete: {show:?}");
    }
}

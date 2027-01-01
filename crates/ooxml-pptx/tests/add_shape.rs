//! Preset-geometry shapes on slides (G3, issue #678): `add_shape`, names,
//! and shadows. Round-trips through an existing deck and
//! `Presentation::new()`; dash lines work on the new shapes; refusals are
//! byte-identical; untouched parts keep their bytes.

use std::assert_matches;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use ooxml_core::Package;
use ooxml_pptx::{
    ColorTransform, Error, LineSpec, Presentation, Rect, RunFill, SchemeColor, ShadowKind,
    ShadowSpec, ShapeFill, ShapeKind, WriteColor,
};
use ooxml_schema::dml::{PresetLineDashValues, ShapeTypeValues};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");
const FIRST_SLIDE: &str = "ppt/slides/slide1.xml";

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

/// The output of an untouched open → save, the reference for "nothing changed".
fn unchanged(b: &[u8]) -> Vec<u8> {
    Presentation::from_bytes(b.to_vec()).unwrap().to_bytes().unwrap()
}

/// A deck with `children` appended to the first slide's shape tree.
fn synthetic(children: &str) -> Presentation {
    let mut pkg = Package::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let xml = String::from_utf8(pkg.read_part(FIRST_SLIDE).unwrap()).unwrap();
    assert!(xml.contains("</p:spTree>"));
    pkg.set_part(
        FIRST_SLIDE,
        xml.replace("</p:spTree>", &format!("{children}</p:spTree>")).into_bytes(),
    )
    .unwrap();
    Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap()
}

fn member_with_effects(id: u32, effects: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="M{id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></a:xfrm><a:prstGeom prst="rect"/>{effects}</p:spPr></p:sp>"#
    )
}

fn group_shape(id: u32) -> String {
    format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{id}" name="G{id}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/><a:chOff x="0" y="0"/><a:chExt cx="100" cy="100"/></a:xfrm></p:grpSpPr></p:grpSp>"#
    )
}

fn graphic_frame(id: u32) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="F{id}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"/></a:graphic></p:graphicFrame>"#
    )
}

/// A minimal PNG: IHDR `w`×`h`, IEND. CRCs are zero: the sniffer only reads
/// the structure.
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

/// The last `<p:sp>` block of a slide part: the shape `add_shape` appended.
fn last_sp(xml: &str) -> &str {
    let start = xml.rfind("<p:sp>").expect("a p:sp");
    let end = start + xml[start..].find("</p:sp>").unwrap() + "</p:sp>".len();
    &xml[start..end]
}

fn outer_shadow() -> ShadowSpec {
    ShadowSpec {
        kind: ShadowKind::Outer,
        blur: 40_000,
        distance: 20_000,
        direction: 5_400_000,
        color: WriteColor::Rgb([128, 128, 128]).into(),
        alpha: Some(50_000),
    }
}

fn dashed_line() -> LineSpec {
    LineSpec {
        width: Some(25_400),
        fill: Some(RunFill::Solid(WriteColor::Rgb([1, 2, 3]).into())),
        dash: Some(PresetLineDashValues::Dash),
        ..LineSpec::default()
    }
}

#[test]
fn add_shape_and_format_on_an_existing_deck() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let first_id = deck.next_shape_id(0).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    let mut shape = slide.add_shape(RECT, ShapeTypeValues::Ellipse).unwrap();
    shape.set_name("My Shape").unwrap();
    shape.set_fill(ShapeFill::Solid(WriteColor::Rgb([255, 0, 0]).into())).unwrap();
    shape.set_line(Some(&dashed_line())).unwrap();
    shape.set_shadow(Some(&outer_shadow())).unwrap();
    drop(slide);
    let output = deck.to_bytes().unwrap();

    let mut reopened = Presentation::from_bytes(output).unwrap();
    let slide = reopened.slide(0).unwrap();
    let shapes = slide.shapes();
    let shape = shapes.last().unwrap();
    assert_eq!(*shape.kind(), ShapeKind::Shape);
    assert_eq!(shape.id().unwrap(), first_id);
    assert_eq!(shape.name().unwrap(), "My Shape");
    assert!(!shape.is_text_box());
    assert_eq!(shape.text_body().unwrap().text(), "");

    let xml = part(&reopened.to_bytes().unwrap(), FIRST_SLIDE);
    let sp = last_sp(&xml);
    for expected in [
        format!(r#"<p:cNvPr id="{first_id}" name="My Shape"/>"#),
        "<p:cNvSpPr/>".into(),
        r#"<a:off x="1000" y="2000"/><a:ext cx="300000" cy="400000"/>"#.into(),
        r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#.into(),
        "<a:bodyPr/><a:lstStyle/><a:p/>".into(),
        r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#.into(),
        r#"<a:ln w="25400">"#.into(),
        r#"<a:prstDash val="dash"/>"#.into(),
        r#"<a:effectLst><a:outerShdw blurRad="40000" dist="20000" dir="5400000" algn="bl" rotWithShape="0"><a:srgbClr val="808080"><a:alpha val="50000"/></a:srgbClr></a:outerShdw></a:effectLst>"#.into(),
    ] {
        assert!(sp.contains(&expected), "{expected}\n{sp}");
    }
    assert!(!sp.contains("txBox"), "not a text box:\n{sp}");
    assert!(!sp.contains("<p:style"), "no p:style:\n{sp}");
}

#[test]
fn add_shape_to_a_new_deck() {
    let mut deck = Presentation::new().unwrap();
    let layouts = deck.layouts().unwrap();
    let blank = layouts.iter().find(|l| l.layout_type.as_deref() == Some("blank")).unwrap();
    let mut slide = deck.add_slide(blank, None).unwrap();
    let mut shape = slide.add_shape(RECT, ShapeTypeValues::RoundRectangle).unwrap();
    shape.set_fill(ShapeFill::Solid(WriteColor::Rgb([0, 0, 255]).into())).unwrap();
    shape.set_line(Some(&dashed_line())).unwrap();
    shape.set_shadow(Some(&ShadowSpec {
        kind: ShadowKind::Inner,
        blur: 10_000,
        distance: 5_000,
        direction: 2_700_000,
        color: WriteColor::Rgb([0, 0, 0]).into(),
        alpha: None,
    }))
    .unwrap();
    drop(slide);
    let output = deck.to_bytes().unwrap();

    let mut reopened = Presentation::from_bytes(output).unwrap();
    assert_eq!(reopened.slide_count(), 1);
    let slide = reopened.slide(0).unwrap();
    let shapes = slide.shapes();
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0].id().unwrap(), 2);
    assert_eq!(shapes[0].name().unwrap(), "Shape 1");
    assert!(!shapes[0].is_text_box());

    let xml = part(&reopened.to_bytes().unwrap(), "ppt/slides/slide1.xml");
    let sp = last_sp(&xml);
    for expected in [
        r#"<p:cNvPr id="2" name="Shape 1"/>"#,
        r#"<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>"#,
        r#"<a:prstDash val="dash"/>"#,
        r#"<a:innerShdw blurRad="10000" dist="5000" dir="2700000"><a:srgbClr val="000000"/></a:innerShdw>"#,
    ] {
        assert!(sp.contains(expected), "{expected}\n{sp}");
    }
    assert!(!sp.contains("algn"), "inner shadows carry no alignment:\n{sp}");
    assert!(!sp.contains("rotWithShape"), "inner shadows carry no rotation flag:\n{sp}");
}

#[test]
fn shadow_none_removes_the_effect_list() {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let id = deck.next_shape_id(0).unwrap();
    deck.slide_mut(0).unwrap().add_shape(RECT, ShapeTypeValues::Ellipse).unwrap();
    let shadow = outer_shadow();
    deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(Some(&shadow)).unwrap();
    let with_shadow = deck.to_bytes().unwrap();
    assert!(last_sp(&part(&with_shadow, FIRST_SLIDE)).contains("<a:effectLst>"));

    // Reapplying the same shadow changes no byte; replacing it rewrites the list.
    deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(Some(&shadow)).unwrap();
    assert_eq!(deck.to_bytes().unwrap(), with_shadow);
    let mut inner = shadow.clone();
    inner.kind = ShadowKind::Inner;
    deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(Some(&inner)).unwrap();
    let sp = last_sp(&part(&deck.to_bytes().unwrap(), FIRST_SLIDE)).to_owned();
    assert!(sp.contains("<a:innerShdw"), "{sp}");
    assert!(!sp.contains("outerShdw"), "{sp}");

    deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(None).unwrap();
    let without = deck.to_bytes().unwrap();
    let sp = last_sp(&part(&without, FIRST_SLIDE)).to_owned();
    assert!(!sp.contains("effectLst"), "{sp}");

    // Removing again is a no-op.
    deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(None).unwrap();
    assert_eq!(deck.to_bytes().unwrap(), without);
}

#[test]
fn shape_refusals_leave_the_package_unchanged() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(
        deck.slide_mut(0).unwrap().add_shape(Rect { cx: -1, ..RECT }, ShapeTypeValues::Ellipse),
        Err(Error::ValueOutOfRange { .. })
    );
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));

    let id = deck.next_shape_id(0).unwrap();
    deck.slide_mut(0).unwrap().add_shape(RECT, ShapeTypeValues::Ellipse).unwrap();
    let before = deck.to_bytes().unwrap();
    let cases = [
        ShadowSpec { blur: -1, ..outer_shadow() },
        ShadowSpec { blur: 27_273_042_316_901, ..outer_shadow() },
        ShadowSpec { distance: -1, ..outer_shadow() },
        ShadowSpec { distance: 27_273_042_316_901, ..outer_shadow() },
        ShadowSpec { direction: -1, ..outer_shadow() },
        ShadowSpec { direction: 21_600_000, ..outer_shadow() },
        ShadowSpec { alpha: Some(-1), ..outer_shadow() },
        ShadowSpec { alpha: Some(100_001), ..outer_shadow() },
    ];
    for (i, shadow) in cases.iter().enumerate() {
        let result =
            deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(Some(shadow));
        assert_matches!(result, Err(Error::ValueOutOfRange { .. }), "case {i}");
        assert_eq!(deck.to_bytes().unwrap(), before, "case {i}");
    }
    let placeholder = ShadowSpec {
        color: WriteColor::Scheme(SchemeColor::PhColor).into(),
        ..outer_shadow()
    };
    assert_matches!(
        deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(Some(&placeholder)),
        Err(Error::InvalidSchemeColor)
    );
    assert_eq!(deck.to_bytes().unwrap(), before);
    assert_matches!(
        deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_name("a\u{1}"),
        Err(Error::InvalidXmlChar { .. })
    );
    assert_eq!(deck.to_bytes().unwrap(), before);
    // Transparency in both places is refused; in exactly one place it is
    // written once.
    let mut both = outer_shadow();
    both.color.transforms = vec![ColorTransform::Alpha(10)];
    assert_matches!(
        deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(Some(&both)),
        Err(Error::ValueOutOfRange { .. })
    );
    assert_eq!(deck.to_bytes().unwrap(), before);
    let mut single = both.clone();
    single.alpha = None;
    deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(Some(&single)).unwrap();
    let sp = last_sp(&part(&deck.to_bytes().unwrap(), FIRST_SLIDE)).to_owned();
    assert_eq!(sp.matches("<a:alpha").count(), 1, "{sp}");
}

#[test]
fn shadow_refuses_effect_trees_and_foreign_effects() {
    for (effects, what) in [
        ("<a:effectDag/>", "effectDag"),
        (r#"<a:effectLst><a:glow rad="0"/></a:effectLst>"#, "glow"),
    ] {
        let mut p = synthetic(&member_with_effects(90, effects));
        let before = p.to_bytes().unwrap();
        let shadow = outer_shadow();
        assert_matches!(
            p.slide_mut(0).unwrap().shape_mut_by_id(90).unwrap().set_shadow(Some(&shadow)),
            Err(Error::UnsupportedContent(_)),
            "{what}"
        );
        assert_eq!(p.to_bytes().unwrap(), before, "{what}");
        assert_matches!(
            p.slide_mut(0).unwrap().shape_mut_by_id(90).unwrap().set_shadow(None),
            Err(Error::UnsupportedContent(_)),
            "{what}"
        );
        assert_eq!(p.to_bytes().unwrap(), before, "{what}");
    }
}

#[test]
fn groups_and_frames_refuse_shadows_but_accept_names() {
    let mut p = synthetic(&format!("{}{}", group_shape(91), graphic_frame(92)));
    let before = p.to_bytes().unwrap();
    let shadow = outer_shadow();
    for id in [91, 92] {
        assert_matches!(
            p.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(Some(&shadow)),
            Err(Error::UnsupportedContent(_)),
            "shadow on {id}"
        );
        assert_eq!(p.to_bytes().unwrap(), before, "shadow on {id}");
        assert_matches!(
            p.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_shadow(None),
            Err(Error::UnsupportedContent(_)),
            "clear shadow on {id}"
        );
        assert_eq!(p.to_bytes().unwrap(), before, "clear shadow on {id}");
    }
    for id in [91, 92] {
        p.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_name("Renamed").unwrap();
    }
    let xml = part(&p.to_bytes().unwrap(), FIRST_SLIDE);
    for id in [91, 92] {
        let expected = format!(r#"<p:cNvPr id="{id}" name="Renamed"/>"#);
        assert!(xml.contains(&expected), "{expected}\n{xml}");
    }
    let slide = p.slide(0).unwrap();
    assert_eq!(slide.shape_by_id(91).unwrap().unwrap().name().unwrap(), "Renamed");
    assert_eq!(slide.shape_by_id(92).unwrap().unwrap().name().unwrap(), "Renamed");
}

#[test]
fn set_name_renames_a_picture() {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    let id = deck.next_shape_id(0).unwrap();
    deck.slide_mut(0).unwrap().add_picture(RECT, &png(2, 3)).unwrap();
    deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().set_name("Hero").unwrap();
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    let expected = format!(r#"<p:cNvPr id="{id}" name="Hero"/>"#);
    assert!(xml.contains(&expected), "{expected}\n{xml}");
    let slide = deck.slide(0).unwrap();
    assert_eq!(slide.shape_by_id(id).unwrap().unwrap().name().unwrap(), "Hero");
}

#[test]
fn shape_edits_are_local_to_the_slide() {
    let input = fixture("poi/sample.pptx");
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let mut slide = deck.slide_mut(0).unwrap();
    let mut shape = slide.add_shape(RECT, ShapeTypeValues::Ellipse).unwrap();
    shape.set_name("Local").unwrap();
    shape.set_fill(ShapeFill::Solid(WriteColor::Rgb([9, 9, 9]).into())).unwrap();
    shape.set_line(Some(&dashed_line())).unwrap();
    shape.set_shadow(Some(&outer_shadow())).unwrap();
    drop(slide);
    let output = deck.to_bytes().unwrap();

    let mut before = raw_entries(&input);
    let mut after = raw_entries(&output);
    before.remove(FIRST_SLIDE).unwrap();
    after.remove(FIRST_SLIDE).unwrap();
    assert_eq!(before, after);
}

fn ids(deck: &mut Presentation) -> Vec<u32> {
    deck.slide(0).unwrap().shapes().iter().map(|s| s.id().unwrap()).collect()
}

/// The `<p:sp>` element whose `cNvPr@id` is `id`.
fn sp_of(xml: &str, id: u32) -> &str {
    let at = xml.find(&format!(r#"<p:cNvPr id="{id}""#)).unwrap();
    let start = xml[..at].rfind("<p:sp>").unwrap();
    &xml[start..at + xml[at..].find("</p:sp>").unwrap() + "</p:sp>".len()]
}

#[test]
fn bring_to_front_moves_the_shape_bytes_after_every_other_shape() {
    let mut deck = Presentation::from_bytes(fixture("poi/sample.pptx")).unwrap();
    for preset in [ShapeTypeValues::Rectangle, ShapeTypeValues::Ellipse] {
        deck.slide_mut(0).unwrap().add_shape(RECT, preset).unwrap();
    }
    let before_ids = ids(&mut deck);
    let first = before_ids[0];
    let xml = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    let moved = sp_of(&xml, first).to_owned();

    deck.slide_mut(0).unwrap().shape_mut_by_id(first).unwrap().bring_to_front().unwrap();
    let mut expected = before_ids[1..].to_vec();
    expected.push(first);
    assert_eq!(ids(&mut deck), expected);
    // The shape's bytes move verbatim; nothing else in the slide changes.
    let after = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    assert_eq!(after.replacen(&moved, "", 1), xml.replacen(&moved, "", 1));
    let last = *before_ids.last().unwrap();
    assert!(after.find(&moved).unwrap() > after.find(sp_of(&after, last)).unwrap());

    // Already in front: nothing changes.
    let bytes = deck.to_bytes().unwrap();
    deck.slide_mut(0).unwrap().shape_mut_by_id(first).unwrap().bring_to_front().unwrap();
    assert_eq!(deck.to_bytes().unwrap(), bytes);

    // The handle follows the shape to its new position.
    let second = expected[0];
    let mut slide = deck.slide_mut(0).unwrap();
    let mut shape = slide.shape_mut_by_id(second).unwrap();
    shape.bring_to_front().unwrap();
    shape.set_name("Front").unwrap();
    drop(slide);
    let slide = deck.slide(0).unwrap();
    let shapes = slide.shapes();
    let front = shapes.last().unwrap();
    assert_eq!((front.id().unwrap(), front.name().unwrap()), (second, "Front"));
}

#[test]
fn bring_to_front_refusals_leave_the_package_unchanged() {
    // A group member.
    let group = r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="91" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
    let mut p = synthetic(&format!("{group}{}</p:grpSp>{}", member_with_effects(92, ""), member_with_effects(93, "")));
    let before = p.to_bytes().unwrap();
    assert_matches!(
        p.slide_mut(0).unwrap().shape_mut_by_id(92).unwrap().bring_to_front(),
        Err(Error::UnsupportedContent(_))
    );
    assert_eq!(p.to_bytes().unwrap(), before);

    // A trailing AlternateContent whose Fallback holds a shape and an
    // extLst: the ranked append would leave that shape above the moved one.
    let mut pkg = Package::from_bytes(fixture("open-xml-sdk/Of16-01.pptx")).unwrap();
    let xml = String::from_utf8(pkg.read_part(FIRST_SLIDE).unwrap()).unwrap();
    let patched = xml
        .replace(
            "</mc:Fallback></mc:AlternateContent></p:spTree>",
            "<p:extLst/></mc:Fallback></mc:AlternateContent></p:spTree>",
        )
        .replacen("</p:grpSpPr>", &format!("</p:grpSpPr>{}", member_with_effects(95, "")), 1);
    assert_ne!(patched, xml);
    pkg.set_part(FIRST_SLIDE, patched.into_bytes()).unwrap();
    let input = pkg.to_bytes().unwrap();
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    let result = deck.slide_mut(0).unwrap().shape_mut_by_id(95).unwrap().bring_to_front();
    assert_matches!(result, Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_))));
    assert_eq!(deck.to_bytes().unwrap(), unchanged(&input));
}

#[test]
fn bring_to_front_moves_pictures_frames_and_groups_with_their_children() {
    let group = r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="91" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
    let mut deck = synthetic(&format!("{group}{}</p:grpSp>", member_with_effects(92, "")));
    let pic = deck.next_shape_id(0).unwrap();
    deck.slide_mut(0).unwrap().add_picture(RECT, &png(2, 3)).unwrap();
    let frame = deck.next_shape_id(0).unwrap();
    deck.slide_mut(0).unwrap().add_table(RECT, 2, 3).unwrap();
    deck.slide_mut(0).unwrap().add_shape(RECT, ShapeTypeValues::Ellipse).unwrap();
    let before = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    for id in [91, pic, frame] {
        deck.slide_mut(0).unwrap().shape_mut_by_id(id).unwrap().bring_to_front().unwrap();
        let slide = deck.slide(0).unwrap();
        let top: Vec<_> = slide.shapes().into_iter().filter(|s| s.path().as_slice().len() == 3).collect();
        assert_eq!(top.last().unwrap().id().unwrap(), id);
    }
    let slide = deck.slide(0).unwrap();
    let shapes: Vec<_> = slide.shapes().into_iter().filter(|s| s.path().as_slice().len() == 3).collect();
    let kinds: Vec<_> = shapes[shapes.len() - 3..].iter().map(|s| s.kind().clone()).collect();
    assert_eq!(kinds, [ShapeKind::Group, ShapeKind::Picture, ShapeKind::Table]);
    // Each element moved whole: the same elements, children and ids, in another order.
    let after = part(&deck.to_bytes().unwrap(), FIRST_SLIDE);
    let mut a: Vec<char> = after.chars().collect();
    let mut b: Vec<char> = before.chars().collect();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
    assert!(after.contains(&format!("{group}{}</p:grpSp>", member_with_effects(92, ""))), "{after}");
    assert_eq!(deck.slide(0).unwrap().shape_by_id(92).unwrap().unwrap().name().unwrap(), "M92");
    let slide = deck.slide(0).unwrap();
    let rows = slide.shapes().last().unwrap().table().unwrap().rows();
    assert_eq!((rows.len(), rows[0].len()), (2, 3));
}

#[test]
fn text_body_mut_or_insert_adds_an_empty_body_only_where_a_shape_has_none() {
    // A p:sp without p:txBody (as add_slide clones a pic, chart, tbl or media placeholder) and
    // one with an extLst: the body goes before it, in schema order.
    let bare = member_with_effects(95, "");
    let ext = member_with_effects(96, "").replace("</p:spPr>", "</p:spPr><p:extLst/>");
    let mut p = synthetic(&format!("{bare}{ext}{}", graphic_frame(97)));
    let before = part(&p.to_bytes().unwrap(), FIRST_SLIDE);

    for id in [95, 96] {
        let mut slide = p.slide_mut(0).unwrap();
        let mut shape = slide.shape_mut_by_id(id).unwrap();
        shape.text_body_mut_or_insert().unwrap().set_text("x").unwrap();
        // A second call finds the body and inserts none.
        shape.text_body_mut_or_insert().unwrap().set_text("y").unwrap();
    }
    let after = part(&p.to_bytes().unwrap(), FIRST_SLIDE);
    let body = "<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>y</a:t></a:r></a:p></p:txBody>";
    assert!(sp_of(&after, 95).ends_with(&format!("</p:spPr>{body}</p:sp>")), "{}", sp_of(&after, 95));
    assert!(sp_of(&after, 96).ends_with(&format!("</p:spPr>{body}<p:extLst/></p:sp>")), "{}", sp_of(&after, 96));
    // Locality: nothing outside the two shapes changes.
    let outside = |xml: &str| xml.replacen(sp_of(xml, 95), "", 1).replacen(sp_of(xml, 96), "", 1);
    assert_eq!(outside(&after), outside(&before));

    // Not a p:sp: NoTextBody, and the package keeps its bytes.
    let bytes = p.to_bytes().unwrap();
    assert_matches!(
        p.slide_mut(0).unwrap().shape_mut_by_id(97).unwrap().text_body_mut_or_insert().map(|_| ()),
        Err(Error::NoTextBody)
    );
    assert_eq!(p.to_bytes().unwrap(), bytes);
}

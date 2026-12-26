//! G4 text-body properties (issue #679): `a:bodyPr` attributes and the
//! autofit choice on `p:sp` text bodies — round-trips on fixture and new
//! bodies, autofit transitions, sibling preservation, atomic refusals,
//! and part locality.

#[path = "oracle/cases.rs"]
mod cases;

use std::assert_matches;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use ooxml_core::Package;
use ooxml_pptx::{AutofitSpec, Error, Insets, Presentation, Rect, TextBodyMut};
use ooxml_schema::dml::{TextAnchoringTypeValues, TextVerticalValues};

const AUTOSHAPES: &str = "poi/sample.pptx";
const PLACEHOLDERS: &str = "poi/layouts.pptx";
const RICH: &str = "poi/placeholder-layout-color.pptx";
const TABLE: &str = "poi/table_test2.pptx";
const SLIDE: &str = "ppt/slides/slide1.xml";

fn open(fixture: &str) -> Presentation {
    Presentation::from_bytes(cases::read_fixture(fixture)).unwrap()
}

fn patch(fixture: &str, old: &str, new: &str) -> Presentation {
    let mut pkg = Package::from_bytes(cases::read_fixture(fixture)).unwrap();
    let xml = String::from_utf8(pkg.read_part(SLIDE).unwrap()).unwrap();
    assert!(xml.contains(old), "patch anchor missing in {fixture}");
    pkg.set_part(SLIDE, xml.replacen(old, new, 1).into_bytes()).unwrap();
    Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap()
}

fn slide_xml(pres: &mut Presentation) -> String {
    part_xml(pres, SLIDE)
}

fn part_xml(pres: &mut Presentation, part: &str) -> String {
    String::from_utf8(pres.package().read_part(part).unwrap()).unwrap()
}

fn reopened_xml(pres: &mut Presentation) -> String {
    reopened_part_xml(pres, SLIDE)
}

fn reopened_part_xml(pres: &mut Presentation, part: &str) -> String {
    let mut next = Presentation::from_bytes(pres.to_bytes().unwrap()).unwrap();
    part_xml(&mut next, part)
}

fn text_body_ids(pres: &mut Presentation, slide: usize) -> Vec<u32> {
    pres.slide(slide)
        .unwrap()
        .shapes()
        .into_iter()
        .filter(|shape| shape.text_body().is_some())
        .map(|shape| shape.id().unwrap())
        .collect()
}

fn edit_body(
    pres: &mut Presentation,
    slide: usize,
    id: u32,
    apply: impl FnOnce(&mut TextBodyMut<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut s = pres.slide_mut(slide)?;
    apply(&mut s.shape_mut_by_id(id)?.text_body_mut()?)
}

fn refused_on(
    pres: &mut Presentation,
    slide: usize,
    id: u32,
    apply: impl FnOnce(&mut TextBodyMut<'_>) -> Result<(), Error>,
) -> Error {
    let before = pres.to_bytes().unwrap();
    let error = edit_body(pres, slide, id, apply).unwrap_err();
    assert_eq!(before, pres.to_bytes().unwrap(), "{error}");
    error
}

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (entry.name().unwrap().to_string(), data)
        })
        .collect()
}

/// Sets every body property, checks the reloaded XML, then clears every
/// property and checks the attributes are gone.
fn exercise_round_trip(pres: &mut Presentation, slide: usize, id: u32) {
    let part = pres.slide(slide).unwrap().info().part_name.clone();
    edit_body(pres, slide, id, |body| {
        body.set_vertical(Some(TextVerticalValues::Vertical))?;
        body.set_wrap(Some(true))?;
        body.set_insets(Some(Insets {
            left: Some(1000),
            top: Some(2000),
            right: Some(3000),
            bottom: Some(4000),
        }))?;
        body.set_anchor(Some(TextAnchoringTypeValues::Bottom))?;
        body.set_anchor_center(Some(true))?;
        body.set_rotation(Some(-5_400_000))?;
        body.set_autofit(Some(AutofitSpec::Normal {
            font_scale: Some(87_500),
            line_space_reduction: Some(10_000),
        }))
    })
    .unwrap();
    let xml = reopened_part_xml(pres, &part);
    assert_eq!(xml.matches("vert=\"vert\"").count(), 1, "{xml}");
    assert_eq!(xml.matches("wrap=\"square\"").count(), 1, "{xml}");
    assert!(xml.contains("lIns=\"1000\""), "{xml}");
    assert!(xml.contains("tIns=\"2000\""), "{xml}");
    assert!(xml.contains("rIns=\"3000\""), "{xml}");
    assert!(xml.contains("bIns=\"4000\""), "{xml}");
    assert_eq!(xml.matches("anchor=\"b\"").count(), 1, "{xml}");
    assert_eq!(xml.matches("anchorCtr=\"1\"").count(), 1, "{xml}");
    assert_eq!(xml.matches("rot=\"-5400000\"").count(), 1, "{xml}");
    assert_eq!(
        xml.matches("<a:normAutofit fontScale=\"87500\" lnSpcReduction=\"10000\"/>").count(),
        1,
        "{xml}"
    );

    edit_body(pres, slide, id, |body| {
        body.set_vertical(None)?;
        body.set_wrap(None)?;
        body.set_insets(None)?;
        body.set_anchor(None)?;
        body.set_anchor_center(None)?;
        body.set_rotation(None)?;
        body.set_autofit(None)
    })
    .unwrap();
    let xml = reopened_part_xml(pres, &part);
    assert!(!xml.contains("vert=\"vert\""), "{xml}");
    assert!(!xml.contains("wrap=\"square\""), "{xml}");
    assert!(!xml.contains("lIns=\"1000\""), "{xml}");
    assert!(!xml.contains("tIns=\"2000\""), "{xml}");
    assert!(!xml.contains("rIns=\"3000\""), "{xml}");
    assert!(!xml.contains("bIns=\"4000\""), "{xml}");
    assert!(!xml.contains("anchor=\"b\""), "{xml}");
    assert!(!xml.contains("anchorCtr=\"1\""), "{xml}");
    assert!(!xml.contains("rot=\"-5400000\""), "{xml}");
    assert!(!xml.contains("<a:normAutofit"), "{xml}");
}

#[test]
fn fixture_autoshapes_round_trip() {
    let mut pres = open(AUTOSHAPES);
    let ids = text_body_ids(&mut pres, 0);
    assert_eq!(ids.len(), 2);
    for id in ids {
        exercise_round_trip(&mut pres, 0, id);
    }
}

#[test]
fn fixture_placeholders_round_trip() {
    let mut pres = open(PLACEHOLDERS);
    let slides: Vec<usize> = (0..pres.slide_count()).collect();
    let mut covered = 0;
    for slide in slides {
        for id in text_body_ids(&mut pres, slide) {
            exercise_round_trip(&mut pres, slide, id);
            covered += 1;
        }
    }
    assert!(covered >= 2, "expected placeholder bodies");
}

#[test]
fn preexisting_attributes_overwrite_clear_and_preserve_others() {
    let mut pres = open(RICH);
    let ids = text_body_ids(&mut pres, 0);
    assert_eq!(ids.len(), 1);
    let id = ids[0];
    // The fixture body already carries wrap, insets, anchor and an
    // unrelated attribute (spcFirstLastPara).
    assert!(slide_xml(&mut pres).contains("spcFirstLastPara=\"1\""));
    edit_body(&mut pres, 0, id, |body| {
        body.set_wrap(Some(false))?;
        body.set_insets(Some(Insets { left: Some(0), top: None, right: Some(1), bottom: None }))?;
        body.set_anchor(None)?;
        body.set_anchor_center(Some(false))?;
        body.set_vertical(Some(TextVerticalValues::EastAsianVetical))
    })
    .unwrap();
    let xml = reopened_xml(&mut pres);
    assert_eq!(xml.matches("wrap=\"none\"").count(), 1, "{xml}");
    assert!(xml.contains("lIns=\"0\""), "{xml}");
    assert!(!xml.contains("tIns="), "{xml}");
    assert!(xml.contains("rIns=\"1\""), "{xml}");
    assert!(!xml.contains("bIns="), "{xml}");
    assert!(!xml.contains("anchor="), "{xml}");
    assert!(xml.contains("anchorCtr=\"0\""), "{xml}");
    assert!(xml.contains("vert=\"eaVert\""), "{xml}");
    assert!(xml.contains("spcFirstLastPara=\"1\""), "{xml}");
    edit_body(&mut pres, 0, id, |body| body.set_anchor_center(None)).unwrap();
    assert!(!reopened_xml(&mut pres).contains("anchorCtr="));
}

#[test]
fn new_text_box_round_trip() {
    let mut pres = Presentation::new().unwrap();
    let layouts = pres.layouts().unwrap();
    let blank = layouts.iter().find(|l| l.layout_type.as_deref() == Some("blank")).unwrap();
    pres.add_slide(blank, None).unwrap();
    {
        let mut slide = pres.slide_mut(0).unwrap();
        let mut shape = slide
            .add_text_box(Rect { x: 1_000, y: 2_000, cx: 300_000, cy: 400_000 }, "hello")
            .unwrap();
        let mut body = shape.text_body_mut().unwrap();
        body.set_vertical(Some(TextVerticalValues::Vertical270)).unwrap();
        body.set_wrap(Some(true)).unwrap();
        body.set_insets(Some(Insets {
            left: Some(0),
            top: Some(0),
            right: Some(0),
            bottom: Some(0),
        }))
        .unwrap();
        body.set_anchor(Some(TextAnchoringTypeValues::Top)).unwrap();
        body.set_anchor_center(Some(true)).unwrap();
        body.set_rotation(Some(5_400_000)).unwrap();
        body.set_autofit(Some(AutofitSpec::Shape)).unwrap();
    }
    let xml = reopened_xml(&mut pres);
    assert!(xml.contains("vert=\"vert270\""), "{xml}");
    assert!(xml.contains("wrap=\"square\""), "{xml}");
    assert!(xml.contains("lIns=\"0\""), "{xml}");
    assert!(xml.contains("anchor=\"t\""), "{xml}");
    assert!(xml.contains("anchorCtr=\"1\""), "{xml}");
    assert!(xml.contains("rot=\"5400000\""), "{xml}");
    assert!(xml.contains("<a:spAutoFit/>"), "{xml}");
    assert!(xml.contains("<a:t>hello</a:t>"), "{xml}");
}

#[test]
fn new_deck_placeholder_round_trip() {
    let mut pres = Presentation::new().unwrap();
    let layouts = pres.layouts().unwrap();
    pres.add_slide(&layouts[0], None).unwrap();
    let placeholder_ids: Vec<u32> = pres
        .slide_mut(0)
        .unwrap()
        .as_slide()
        .placeholders()
        .into_iter()
        .map(|shape| shape.id().unwrap())
        .collect();
    assert_eq!(placeholder_ids.len(), 2);
    edit_body(&mut pres, 0, placeholder_ids[0], |body| {
        body.set_anchor(Some(TextAnchoringTypeValues::Center))?;
        body.set_autofit(Some(AutofitSpec::None))
    })
    .unwrap();
    let xml = reopened_xml(&mut pres);
    assert!(xml.contains("anchor=\"ctr\""), "{xml}");
    assert!(xml.contains("<a:noAutofit/>"), "{xml}");
}

/// The `a:bodyPr` child slice of the edited (first) body.
fn first_body_pr(xml: &str) -> &str {
    let start = xml.find("<a:bodyPr").unwrap();
    let rest = &xml[start..];
    let end = rest
        .find("</a:bodyPr>")
        .map(|i| i + "</a:bodyPr>".len())
        .unwrap_or_else(|| rest.find("/>").unwrap() + 2);
    &rest[..end]
}

const WARP: &str = "<a:prstTxWarp prst=\"textNoShape\"><a:avLst/></a:prstTxWarp>";
const SCENE: &str = concat!(
    "<a:scene3d><a:camera prst=\"orthographicFront\"/>",
    "<a:lightRig rig=\"threePt\" dir=\"t\"/></a:scene3d>",
);
const EXT: &str = concat!(
    "<a:extLst><a:ext uri=\"{96E3B0F5-4A9D-4B2C-9D5F-96E3B0F596E3B}\">",
    "<x xmlns=\"http://example.com/x\"/></a:ext></a:extLst>",
);

fn autofit_count(body_pr: &str) -> usize {
    ["<a:noAutofit", "<a:normAutofit", "<a:spAutoFit"]
        .iter()
        .map(|tag| body_pr.matches(tag).count())
        .sum()
}

#[test]
fn autofit_transitions_keep_one_choice_in_schema_order() {
    const OPEN: &str = "<a:bodyPr>";
    let mut pres = patch(
        AUTOSHAPES,
        "<a:bodyPr/>",
        &format!("<a:bodyPr>{WARP}{SCENE}{EXT}</a:bodyPr>"),
    );
    let id = text_body_ids(&mut pres, 0)[0];
    assert!(first_body_pr(&slide_xml(&mut pres)).starts_with(OPEN));

    edit_body(&mut pres, 0, id, |body| {
        body.set_autofit(Some(AutofitSpec::Normal {
            font_scale: Some(50_000),
            line_space_reduction: None,
        }))
    })
    .unwrap();
    let pr = first_body_pr(&slide_xml(&mut pres)).to_owned();
    assert_eq!(autofit_count(&pr), 1, "{pr}");
    assert!(pr.contains("<a:normAutofit fontScale=\"50000\"/>"), "{pr}");
    let warp = pr.find("<a:prstTxWarp").unwrap();
    let fit = pr.find("<a:normAutofit").unwrap();
    let scene = pr.find("<a:scene3d").unwrap();
    let ext = pr.find("<a:extLst").unwrap();
    assert!(warp < fit && fit < scene && scene < ext, "{pr}");

    edit_body(&mut pres, 0, id, |body| body.set_autofit(Some(AutofitSpec::Shape))).unwrap();
    let pr = first_body_pr(&reopened_xml(&mut pres)).to_owned();
    assert_eq!(autofit_count(&pr), 1, "{pr}");
    assert!(pr.contains("<a:spAutoFit/>"), "{pr}");
    assert!(pr.find("<a:prstTxWarp").unwrap() < pr.find("<a:spAutoFit").unwrap(), "{pr}");
    assert!(pr.find("<a:spAutoFit").unwrap() < pr.find("<a:scene3d").unwrap(), "{pr}");

    edit_body(&mut pres, 0, id, |body| body.set_autofit(Some(AutofitSpec::None))).unwrap();
    let pr = first_body_pr(&slide_xml(&mut pres)).to_owned();
    assert_eq!(autofit_count(&pr), 1, "{pr}");
    assert!(pr.contains("<a:noAutofit/>"), "{pr}");

    edit_body(&mut pres, 0, id, |body| body.set_autofit(None)).unwrap();
    let pr = first_body_pr(&reopened_xml(&mut pres)).to_owned();
    assert_eq!(autofit_count(&pr), 0, "{pr}");
    assert!(pr.contains("<a:prstTxWarp"), "{pr}");
    assert!(pr.contains("<a:scene3d"), "{pr}");
    assert!(pr.contains("<a:extLst"), "{pr}");
}

#[test]
fn existing_siblings_survive_every_setter() {
    let mut pres = patch(
        AUTOSHAPES,
        "<a:bodyPr/>",
        &format!("<a:bodyPr>{WARP}{SCENE}{EXT}</a:bodyPr>"),
    );
    let id = text_body_ids(&mut pres, 0)[0];
    edit_body(&mut pres, 0, id, |body| {
        body.set_vertical(Some(TextVerticalValues::WordArtVertical))?;
        body.set_wrap(Some(false))?;
        body.set_insets(Some(Insets {
            left: Some(7),
            top: Some(7),
            right: Some(7),
            bottom: Some(7),
        }))?;
        body.set_anchor(Some(TextAnchoringTypeValues::Top))?;
        body.set_anchor_center(Some(false))?;
        body.set_rotation(Some(0))?;
        body.set_autofit(Some(AutofitSpec::Normal {
            font_scale: None,
            line_space_reduction: Some(0),
        }))
    })
    .unwrap();
    let pr = first_body_pr(&reopened_xml(&mut pres)).to_owned();
    assert!(pr.contains(WARP), "{pr}");
    assert!(pr.contains(SCENE), "{pr}");
    assert!(pr.contains(EXT), "{pr}");
    assert_eq!(autofit_count(&pr), 1, "{pr}");
    assert!(pr.contains("<a:normAutofit lnSpcReduction=\"0\"/>"), "{pr}");
}

#[test]
fn missing_body_pr_is_created_first() {
    let mut pres = patch(AUTOSHAPES, "<a:bodyPr/><a:lstStyle/><a:p>", "<a:lstStyle/><a:p>");
    assert_eq!(slide_xml(&mut pres).matches("<a:bodyPr").count(), 1);
    let id = text_body_ids(&mut pres, 0)[0];
    edit_body(&mut pres, 0, id, |body| {
        body.set_vertical(Some(TextVerticalValues::Horizontal))
    })
    .unwrap();
    let xml = reopened_xml(&mut pres);
    let body = &xml[xml.find("<p:txBody>").unwrap()..];
    let end = body.find("</p:txBody>").unwrap();
    let body = &body[..end];
    assert!(body.starts_with("<p:txBody><a:bodyPr vert=\"horz\"/>"), "{body}");
}

#[test]
fn noop_set_changes_no_bytes() {
    let mut pres = open(RICH);
    let id = text_body_ids(&mut pres, 0)[0];
    // Every value below equals the fixture's current direct value.
    let before = pres.to_bytes().unwrap();
    edit_body(&mut pres, 0, id, |body| {
        body.set_vertical(None)?;
        body.set_wrap(Some(true))?;
        body.set_insets(Some(Insets {
            left: Some(91_425),
            top: Some(91_425),
            right: Some(91_425),
            bottom: Some(91_425),
        }))?;
        body.set_anchor(Some(TextAnchoringTypeValues::Center))?;
        body.set_anchor_center(Some(false))?;
        body.set_rotation(None)?;
        body.set_autofit(Some(AutofitSpec::None))
    })
    .unwrap();
    assert_eq!(pres.to_bytes().unwrap(), before);
    // anchorCtr="0" is explicitly present, so clearing it is a change.
    edit_body(&mut pres, 0, id, |body| body.set_anchor_center(None)).unwrap();
    assert_ne!(pres.to_bytes().unwrap(), before);
}

#[test]
fn negative_insets_are_refused_byte_identical() {
    let mut pres = open(AUTOSHAPES);
    let id = text_body_ids(&mut pres, 0)[0];
    for (insets, what) in [
        (Insets { left: Some(-1), ..Insets::default() }, "lIns"),
        (Insets { top: Some(-1), ..Insets::default() }, "tIns"),
        (Insets { right: Some(i32::MIN), ..Insets::default() }, "rIns"),
        (Insets { bottom: Some(-1), ..Insets::default() }, "bIns"),
    ] {
        assert_matches!(
            refused_on(&mut pres, 0, id, |body| body.set_insets(Some(insets))),
            Error::ValueOutOfRange { what: w } if w == what
        );
    }
    assert_matches!(
        refused_on(&mut pres, 0, id, |body| body.set_insets(Some(Insets {
            left: Some(1),
            top: Some(-2),
            right: None,
            bottom: None
        }))),
        Error::ValueOutOfRange { what: "tIns" }
    );
}

#[test]
fn autofit_scales_out_of_range_are_refused_byte_identical() {
    let mut pres = open(AUTOSHAPES);
    let id = text_body_ids(&mut pres, 0)[0];
    for (spec, what) in [
        (AutofitSpec::Normal { font_scale: Some(999), line_space_reduction: None }, "fontScale"),
        (
            AutofitSpec::Normal { font_scale: Some(100_001), line_space_reduction: None },
            "fontScale",
        ),
        (
            AutofitSpec::Normal { font_scale: None, line_space_reduction: Some(-1) },
            "lnSpcReduction",
        ),
        (
            AutofitSpec::Normal { font_scale: None, line_space_reduction: Some(13_200_001) },
            "lnSpcReduction",
        ),
    ] {
        assert_matches!(
            refused_on(&mut pres, 0, id, |body| body.set_autofit(Some(spec))),
            Error::ValueOutOfRange { what: w } if w == what
        );
    }
    // The range edges are accepted.
    edit_body(&mut pres, 0, id, |body| {
        body.set_autofit(Some(AutofitSpec::Normal {
            font_scale: Some(1_000),
            line_space_reduction: Some(13_200_000),
        }))
    })
    .unwrap();
    assert!(reopened_xml(&mut pres).contains("fontScale=\"1000\" lnSpcReduction=\"13200000\""));
}

#[test]
fn rotation_accepts_the_full_st_angle_range() {
    // ST_Angle is an unrestricted xsd:int in the Transitional schema
    // (dml-main.xsd), like shape rotation and hue offsets, so every i32
    // is in range and no rotation is refused.
    let mut pres = open(AUTOSHAPES);
    let id = text_body_ids(&mut pres, 0)[0];
    for rotation in [i32::MIN, -5_400_001, 5_400_001, 21_600_000, i32::MAX] {
        edit_body(&mut pres, 0, id, |body| body.set_rotation(Some(rotation))).unwrap();
        assert!(reopened_xml(&mut pres).contains(&format!("rot=\"{rotation}\"")));
    }
    edit_body(&mut pres, 0, id, |body| body.set_rotation(None)).unwrap();
    assert!(!reopened_xml(&mut pres).contains("rot="));
}

#[test]
fn table_cell_bodies_are_refused_byte_identical() {
    let mut pres = open(TABLE);
    let before = pres.to_bytes().unwrap();
    let mut slide = pres.slide_mut(0).unwrap();
    let mut frame = slide.shape_mut_by_id(4).unwrap();
    let mut cell = frame.table_cell_mut(0, 0).unwrap();
    assert_matches!(
        cell.set_vertical(Some(TextVerticalValues::Vertical)),
        Err(Error::UnsupportedContent(_))
    );
    assert_matches!(cell.set_wrap(Some(true)), Err(Error::UnsupportedContent(_)));
    assert_matches!(
        cell.set_insets(Some(Insets { left: Some(1), top: None, right: None, bottom: None })),
        Err(Error::UnsupportedContent(_))
    );
    assert_matches!(
        cell.set_anchor(Some(TextAnchoringTypeValues::Top)),
        Err(Error::UnsupportedContent(_))
    );
    assert_matches!(cell.set_anchor_center(Some(true)), Err(Error::UnsupportedContent(_)));
    assert_matches!(cell.set_rotation(Some(0)), Err(Error::UnsupportedContent(_)));
    assert_matches!(
        cell.set_autofit(Some(AutofitSpec::Shape)),
        Err(Error::UnsupportedContent(_))
    );
    assert_matches!(cell.set_autofit(None), Err(Error::UnsupportedContent(_)));
    drop(cell);
    drop(frame);
    drop(slide);
    assert_eq!(pres.to_bytes().unwrap(), before);
}

#[test]
fn other_parts_are_byte_identical() {
    let mut pres = open(AUTOSHAPES);
    let before = parts(&pres.to_bytes().unwrap());
    assert!(before.len() > 5);
    let id = text_body_ids(&mut pres, 0)[0];
    edit_body(&mut pres, 0, id, |body| {
        body.set_vertical(Some(TextVerticalValues::MongolianVertical))?;
        body.set_wrap(Some(true))?;
        body.set_insets(Some(Insets {
            left: Some(1),
            top: Some(2),
            right: Some(3),
            bottom: Some(4),
        }))?;
        body.set_anchor(Some(TextAnchoringTypeValues::Bottom))?;
        body.set_anchor_center(Some(true))?;
        body.set_rotation(Some(123))?;
        body.set_autofit(Some(AutofitSpec::Normal {
            font_scale: Some(99_999),
            line_space_reduction: Some(1),
        }))
    })
    .unwrap();
    let after = parts(&pres.to_bytes().unwrap());
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
    for (name, bytes) in &before {
        if name == SLIDE {
            assert_ne!(bytes, &after[name], "{name} should change");
        } else {
            assert_eq!(bytes, &after[name], "{name} changed");
        }
    }
}

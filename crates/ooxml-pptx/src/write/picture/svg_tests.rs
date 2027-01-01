use crate::{Error, Presentation, Rect};
use std::assert_matches;

const FIRST_SLIDE: &str = "ppt/slides/slide1.xml";
const RECT: Rect = Rect {
    x: 1000,
    y: 2000,
    cx: 300000,
    cy: 400000,
};
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03\x08\x06\0\0\0\0\0\0\0";

#[test]
fn svg_fallback_crop_and_geometry() {
    use crate::{PictureCrop, PictureGeometry, PictureOptions};
    let mut deck = Presentation::new().unwrap();
    let blank = deck.layouts().unwrap()[6].clone();
    let mut slide = deck.add_slide(&blank, None).unwrap();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><style>.a{fill:red}</style><image href="data:image/png;base64,AAAA"/></svg>"#;
    let fallback = PNG;
    slide.add_svg_picture(RECT, svg, fallback).unwrap();
    for geometry in [PictureGeometry::RoundRect, PictureGeometry::Ellipse] {
        slide
            .add_picture_with_options(
                RECT,
                fallback,
                PictureOptions {
                    svg: Some(svg),
                    geometry,
                    crop: Some(PictureCrop {
                        left: 1,
                        top: 2,
                        right: 99998,
                        bottom: 4,
                    }),
                    alpha: None,
                },
            )
            .unwrap();
    }
    drop(slide);
    let output = deck.to_bytes().unwrap();

    let deck = Presentation::from_bytes(output).unwrap();
    let xml = String::from_utf8(deck.package().read_part(FIRST_SLIDE).unwrap().to_vec()).unwrap();
    let relationships = deck.package().relationships(FIRST_SLIDE).unwrap();
    let rels: Vec<_> = relationships
        .by_type(crate::names::REL_IMAGE)
        .map(|r| (r.id.clone(), relationships.resolve(r).unwrap()))
        .collect();
    assert_eq!(rels.len(), 2);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    for (tag, mime, data) in [
        ("blip", "image/png", fallback),
        ("svgBlip", "image/svg+xml", svg.as_slice()),
    ] {
        let nodes: Vec<_> = doc
            .descendants()
            .filter(|n| n.tag_name().name() == tag)
            .collect();
        assert_eq!(nodes.len(), 3);
        for node in nodes {
            let rid = node
                .attribute((
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
                    "embed",
                ))
                .unwrap();
            let target = &rels.iter().find(|(id, _)| id == rid).unwrap().1;
            assert_eq!(deck.package().content_type(target), Some(mime));
            assert_eq!(deck.package().read_part(target).unwrap(), data);
            if tag == "svgBlip" {
                assert_eq!(
                    node.tag_name().namespace(),
                    Some("http://schemas.microsoft.com/office/drawing/2016/SVG/main")
                );
                assert_eq!(
                    node.parent().unwrap().attribute("uri"),
                    Some("{96DAC541-7B7A-43D3-8B79-37D633B846F1}")
                );
            }
        }
    }
    assert_eq!(
        xml.matches(r#"<a:srcRect l="1" t="2" r="99998" b="4""#)
            .count(),
        2
    );
    for preset in ["rect", "roundRect", "ellipse"] {
        assert!(xml.contains(&format!(r#"<a:prstGeom prst="{preset}""#)));
    }
}

#[test]
fn svg_and_fallback_skip_identical_bytes_of_the_wrong_type() {
    let svg = b"<svg/>".as_slice();
    let mut deck = Presentation::new().unwrap();
    let blank = deck.layouts().unwrap()[6].clone();
    deck.add_slide(&blank, None).unwrap().add_svg_picture(RECT, svg, PNG).unwrap();

    // Swap the payloads while retaining the original content types.
    let mut package = ooxml_core::Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
    let png_part = "ppt/media/image1.png";
    let svg_part = "ppt/media/image1.svg";
    package.set_part(png_part, svg).unwrap();
    package.set_part(svg_part, PNG).unwrap();
    let mut deck = Presentation::from_bytes(package.to_bytes().unwrap()).unwrap();
    deck.slide_mut(0).unwrap().add_svg_picture(RECT, svg, PNG).unwrap();

    let deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    let package = deck.package();
    let xml = String::from_utf8(package.read_part(FIRST_SLIDE).unwrap()).unwrap();
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let rels = package.relationships(FIRST_SLIDE).unwrap();
    for (tag, mime, data) in [("svgBlip", "image/svg+xml", svg), ("blip", "image/png", PNG)] {
        let node = doc.descendants().rfind(|n| n.tag_name().name() == tag).unwrap();
        let rid = node.attribute((
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            "embed",
        )).unwrap();
        let rel = rels.by_type(crate::names::REL_IMAGE).find(|r| r.id == rid).unwrap();
        let target = rels.resolve(rel).unwrap();
        assert!(![png_part, svg_part].contains(&target.as_str()));
        assert_eq!(package.content_type(&target), Some(mime));
        assert_eq!(package.read_part(&target).unwrap(), data);
    }
}

#[test]
fn svg_quoted_comment_delimiters_without_url_are_accepted() {
    // The P1 tokenizer strips comments only outside CSS strings: quoted
    // delimiters with no url(...)/@import elsewhere stay accepted.
    let mut deck = Presentation::new().unwrap();
    let blank = deck.layouts().unwrap()[6].clone();
    let mut slide = deck.add_slide(&blank, None).unwrap();
    for svg in [
        r#"<svg><image src="DATA:image/png;base64,AAAA"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" style="font-family:'/*'"/>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><style>.a{content:"/*"}</style></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><style>/* real comment */.a{fill:red}</style></svg>"#,
    ] {
        slide.add_svg_picture(RECT, svg.as_bytes(), PNG).unwrap();
    }
}

#[test]
fn svg_and_crop_refusals_are_atomic() {
    use crate::{PictureCrop, PictureOptions};
    let mut deck = Presentation::new().unwrap();
    let blank = deck.layouts().unwrap()[6].clone();
    deck.add_slide(&blank, None).unwrap();
    let input = deck.to_bytes().unwrap();
    let fallback = PNG;
    for svg in [
        "<svg>",
        "<other/>",
        "<!DOCTYPE svg><svg/>",
        "<!DOCTYPE svg SYSTEM \"https://example.org/x.dtd\"><svg/>",
        "<!DOCTYPE svg [ <!ENTITY x \"y\"> ]><svg>&x;</svg>",
        "<svg><foreignObject><img xmlns='http://www.w3.org/1999/xhtml' src='https://example.org/t.png'/></foreignObject></svg>",
        "<svg xmlns:x='urn:test'><x:foreignObject/></svg>",
        "<svg xmlns:x='urn:test'><x:script/></svg>",
        "<svg><image src='relative.png'/></svg>",
        "<svg><image href='https://example.org'/></svg>",
        "<svg xmlns:x='http://www.w3.org/1999/xlink'><use x:href='file:test'/></svg>",
        "<svg><style>path{fill:URL (x)}</style></svg>",
        "<svg><style><![CDATA[@IMPORT 'x']]></style></svg>",
        "<svg><style>u<!-- -->rl(x)</style></svg>",
        "<svg><style><style>.a{fill:red}</style></style></svg>",
        "<svg><style><g/></style></svg>",
        "<svg style='fill:u&#114;l(x)'/>",
        "<svg style='fill:u/**/rl(x)'/>",
        r"<svg style='fill:u\72l(x)'/>",
        "<svg fill='url(x)'/>",
        // Review P1: the /* */ delimiters are string contents, so the
        // fill:url(...) between them stays active and must be refused.
        // Style-attribute form (single- and double-quoted strings).
        r#"<svg style="font-family:'/*';fill:url(https://example.org/a.svg#p);font-family:'*/'"/>"#,
        r#"<svg style='font-family:"/*";fill:url(https://example.org/a.svg#p);font-family:"*/"'/>"#,
        // <style>-element form (single- and double-quoted strings).
        r"<svg><style>.a{font-family:'/*';fill:url(https://example.org/a.svg#p);font-family:'*/'}</style></svg>",
        r#"<svg><style>.a{font-family:"/*";fill:url(https://example.org/a.svg#p);font-family:"*/"}</style></svg>"#,
        // Review P1: a newline inside a CSS string ends it as bad-string,
        // so the fill:url(...) after the fake comment stays active.
        r#"<svg style="x:'&#10;'/*';fill:url(https://example.org/a.svg#p);font-family:'*/'&#10;'"/>"#,
        r#"<svg style="x:'&#13;'/*';fill:url(https://example.org/a.svg#p);font-family:'*/'&#13;'"/>"#,
        // Review P1: a leading NBSP is not stripped by URL parsers, so
        // this is a relative reference, not a data: URL.
        "<svg><image href='&#xA0;data:image/png;base64,AAAA'/></svg>",
        "<?xml-stylesheet href='x'?><svg/>",
        "<svg/>",
    ] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        let png = if svg == "<svg/>" {
            b"GIF89a\x01\0\x01\0".as_slice()
        } else {
            fallback
        };
        assert_matches!(
            deck.slide_mut(0)
                .unwrap()
                .add_svg_picture(RECT, svg.as_bytes(), png)
                .map(|_| ()),
            Err(Error::UnsupportedImage)
        );
        assert_eq!(deck.to_bytes().unwrap(), input, "{svg}");
    }
    for svg in [b"<svg>\xff</svg>".as_slice(), b"\xff<svg/>".as_slice()] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.slide_mut(0)
                .unwrap()
                .add_svg_picture(RECT, svg, fallback)
                .map(|_| ()),
            Err(Error::UnsupportedImage)
        );
        assert_eq!(deck.to_bytes().unwrap(), input);
    }
    for (left, top, right, bottom) in [
        (1, 0, 99999, 0),
        (0, 50000, 0, 50000),
        (i32::MAX, 0, 1, 0),
        (100001, 0, -1, 0),
        (0, 0, 0, 100001),
    ] {
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        let opts = PictureOptions {
            crop: Some(PictureCrop {
                left,
                top,
                right,
                bottom,
            }),
            ..Default::default()
        };
        assert_matches!(
            deck.slide_mut(0)
                .unwrap()
                .add_picture_with_options(RECT, fallback, opts)
                .map(|_| ()),
            Err(Error::ValueOutOfRange { .. })
        );
        assert_eq!(deck.to_bytes().unwrap(), input);
    }
}

// Pictures and image backgrounds in plan v1 (ADR-0037 M1 unit 10).
use std::sync::LazyLock;
use ooxml_pptx::Presentation;
use ooxml_pptx_wasm::{build, build_with_media, inspect};
use serde_json::{Value, json};

const CREATED: &str = "2024-02-29T23:59:59Z";

fn empty() -> Value {
    json!({"version":1,"base":null,"created":CREATED,"presentation":{"props":{}},"slides":[]})
}

static BASE: LazyLock<Vec<u8>> = LazyLock::new(|| build(None, &empty().to_string(), None).unwrap());
static INFO: LazyLock<Value> = LazyLock::new(|| json!(inspect(&BASE).unwrap()));

// Minimal structures the sniffer reads; see ooxml-pptx/tests/pictures.rs.
fn png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend(13u32.to_be_bytes());
    v.extend(b"IHDR");
    v.extend(2u32.to_be_bytes());
    v.extend(3u32.to_be_bytes());
    v.extend([8u8, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    v.extend(b"IEND\0\0\0\0");
    v
}

fn jpeg() -> Vec<u8> {
    vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 3, 0, 2, 1, 1, 0x11, 0]
}

fn gif() -> Vec<u8> {
    let mut v = b"GIF89a".to_vec();
    v.extend([2, 0, 3, 0, 0, 0, 0]);
    v
}

fn plan(media: &[(&str, &[u8])], slide: Value) -> (Value, Vec<u8>) {
    let mut p = empty();
    p["media"] = Value::Array(media.iter().map(|(k, b)| json!({"kind":k,"len":b.len()})).collect());
    let l = &INFO["masters"][0]["layouts"][6];
    let mut slide = slide;
    slide["layout"] = json!({"existing":{"master":0,"layout":6,"name":l["name"],"part":l["part"]}});
    slide["hidden"] = json!(false);
    p["slides"] = json!([slide]);
    (p, media.iter().flat_map(|(_, b)| b.iter().copied()).collect())
}

fn picture() -> Value {
    json!({"kind":"picture","name":"Image 0","media":0,"altText":"A <chart>",
        "rect":{"x":914400,"y":457200,"cx":1828800,"cy":914400},"rot":1800000,"flipH":true,
        "shadow":{"outer":{"blur":101600,"distance":50800,"direction":16200000,"color":{"rgb":"000000"},"alpha":75000}}})
}

fn xml(bytes: Vec<u8>, name: &str) -> String {
    let pres = Presentation::from_bytes(bytes).unwrap();
    String::from_utf8(pres.package().read_part(name).unwrap()).unwrap()
}

#[test]
fn pictures_and_background_round_trip() {
    let (png, jpeg, gif) = (png(), jpeg(), gif());
    let media: [(&str, &[u8]); 3] = [("png", &png), ("jpeg", &jpeg), ("gif", &gif)];
    let mut second = picture();
    second["media"] = json!(2);
    let (p, blob) = plan(&media, json!({"background":{"image":{"media":1}},"objects":[picture(), second]}));
    let out = build_with_media(None, &p.to_string(), None, &blob).unwrap();
    let slide = xml(out.clone(), "ppt/slides/slide1.xml");
    for token in ["<p:pic>", "name=\"Image 0\"", "descr=\"A &lt;chart>\"", "rot=\"1800000\"", "flipH=\"1\"",
                  "<a:off x=\"914400\" y=\"457200\"/>", "<a:ext cx=\"1828800\" cy=\"914400\"/>",
                  "<a:outerShdw", "blurRad=\"101600\"", "<p:bg>", "<a:blipFill"] {
        assert!(slide.contains(token), "{token}: {slide}");
    }
    assert_eq!(slide.matches("<p:pic>").count(), 2, "{slide}");
    let pres = Presentation::from_bytes(out).unwrap();
    let names: Vec<_> = pres.package().part_names().filter(|n| n.contains("media/")).collect();
    assert_eq!(names.len(), 3, "{names:?}");
}

fn refuse(mut p: Value, blob: &[u8], code: &str, path: &str) {
    let err = build_with_media(None, &p.to_string(), None, blob).expect_err("unexpected success");
    assert_eq!((err.code, err.path.as_str()), (code, path), "{err:?}");
    // A refusal produces no output; the loaded base is never touched.
    let base = BASE.clone();
    p["base"] = json!({"sha256": INFO["sha256"]});
    let err = build_with_media(Some(&base), &p.to_string(), None, blob).expect_err("unexpected success");
    assert_eq!((err.code, err.path.as_str()), (code, path), "{err:?}");
    assert_eq!(base, *BASE);
}

#[test]
fn media_refusals() {
    let png = png();
    // Declared kind and bytes disagree (every pair).
    for kind in ["jpeg", "gif"] {
        let (p, blob) = plan(&[(kind, &png)], json!({"objects":[picture()]}));
        refuse(p, &blob, "MediaKindMismatch", "/media/0/kind");
    }
    let (p, blob) = plan(&[("png", &jpeg())], json!({"objects":[]}));
    refuse(p, &blob, "MediaKindMismatch", "/media/0/kind");
    let (p, blob) = plan(&[("png", &gif())], json!({"objects":[]}));
    refuse(p, &blob, "MediaKindMismatch", "/media/0/kind");
    // The magic number is right but the image is not decodable by the writer.
    let (p, blob) = plan(&[("png", b"\x89PNG\r\n\x1a\n")], json!({"objects":[picture()]}));
    refuse(p, &blob, "UnsupportedImage", "/slides/0/objects/0/media");
    // Unknown kind, over-limit length, length that does not match the buffer.
    let (mut p, blob) = plan(&[("png", &png)], json!({"objects":[]}));
    p["media"][0]["kind"] = json!("webp");
    refuse(p, &blob, "InvalidPlan", "/media/0/kind");
    let (mut p, blob) = plan(&[("png", &png)], json!({"objects":[]}));
    p["media"][0]["len"] = json!(16 * 1024 * 1024 + 1);
    refuse(p, &blob, "ValueOutOfRange", "/media/0/len");
    let (p, _) = plan(&[("png", &png)], json!({"objects":[]}));
    refuse(p, &[], "InvalidPlan", "/media");
    // Dangling references and picture-only fields on a shape.
    let mut dangling = picture();
    dangling["media"] = json!(1);
    let (p, blob) = plan(&[("png", &png)], json!({"objects":[dangling]}));
    refuse(p, &blob, "InvalidPlan", "/slides/0/objects/0/media");
    let (p, blob) = plan(&[("png", &png)], json!({"background":{"image":{"media":1}},"objects":[]}));
    refuse(p, &blob, "InvalidPlan", "/slides/0/background/image/media");
    let mut bad = picture();
    bad["fill"] = json!({"none":true});
    let (p, blob) = plan(&[("png", &png)], json!({"objects":[bad]}));
    refuse(p, &blob, "InvalidPlan", "/slides/0/objects/0/fill");
    let mut bad = picture();
    bad["shadow"]["outer"]["color"]["rgb"] = json!("zz");
    let (p, blob) = plan(&[("png", &png)], json!({"objects":[bad]}));
    refuse(p, &blob, "InvalidPlan", "/slides/0/objects/0/shadow/outer/color/rgb");
    let mut bad = picture();
    bad["altText"] = json!("a\u{1}b");
    let (p, blob) = plan(&[("png", &png)], json!({"objects":[bad]}));
    refuse(p, &blob, "InvalidXmlChar", "/slides/0/objects/0/altText");
    let mut shape = json!({"kind":"shape","media":0,"paragraphs":[]});
    shape["rect"] = json!({"x":0,"y":0,"cx":1,"cy":1});
    let (p, blob) = plan(&[("png", &png)], json!({"objects":[shape]}));
    refuse(p, &blob, "InvalidPlan", "/slides/0/objects/0/media");
}

// M1/M2 (round 1): a picture's click link goes through the shape link path;
// fields a picture cannot carry are refused instead of dropped.
#[test]
fn picture_links_and_unsupported_fields() {
    let png = png();
    let slides = |objects: Vec<Value>| plan(&[("png", &png)], json!({"objects": objects}));
    let mut url = picture();
    url["link"] = json!({"url":"https://example.com/a?b=1&c=2","tooltip":"Go"});
    let (p, blob) = slides(vec![url]);
    let slide = xml(build_with_media(None, &p.to_string(), None, &blob).unwrap(), "ppt/slides/slide1.xml");
    assert!(slide.contains("<a:hlinkClick") && slide.contains("tooltip=\"Go\""), "{slide}");
    assert!(slide.find("<a:hlinkClick").unwrap() < slide.find("</p:cNvPr>").unwrap_or(usize::MAX), "{slide}");

    // A slide link resolves against the final deck.
    let mut jump = picture();
    jump["link"] = json!({"slide":1});
    let (p, blob) = slides(vec![jump.clone()]);
    let slide = xml(build_with_media(None, &p.to_string(), None, &blob).unwrap(), "ppt/slides/slide1.xml");
    assert!(slide.contains("ppaction://hlinksldjump"), "{slide}");
    jump["link"] = json!({"slide":2});
    let (p, blob) = slides(vec![jump]);
    refuse(p, &blob, "LinkSlideNotFound", "/slides/0/objects/0/link/slide");

    for (link, code) in [(json!({"url":"javascript:alert(1)"}), "UnsafeLinkScheme"), (json!({}), "InvalidPlan")] {
        let mut bad = picture();
        bad["link"] = link;
        let (p, blob) = slides(vec![bad]);
        let err = build_with_media(None, &p.to_string(), None, &blob).expect_err("accepted");
        assert_eq!(err.code, code, "{err:?}");
        refuse(p, &blob, code, &err.path);
    }
    let mut bad = picture();
    bad["body"] = json!({"anchor":"ctr"});
    let (p, blob) = slides(vec![bad]);
    refuse(p, &blob, "InvalidPlan", "/slides/0/objects/0/body");
}

// m4: pictures added to a loaded deck reuse its identical media part and leave
// every existing slide and media part byte-identical.
#[test]
fn media_added_to_a_loaded_deck() {
    let png = png();
    let (p, blob) = plan(&[("png", &png)], json!({"objects":[picture()]}));
    let base = build_with_media(None, &p.to_string(), None, &blob).unwrap();
    let before = Presentation::from_bytes(base.clone()).unwrap();
    let info = json!(inspect(&base).unwrap());
    // Same image again: a new picture and a background, both on one media item.
    let (mut p2, blob2) = plan(&[("png", &png)], json!({"background":{"image":{"media":0}},"objects":[picture()]}));
    p2["base"] = json!({"sha256": info["sha256"]});
    let out = build_with_media(Some(&base), &p2.to_string(), None, &blob2).unwrap();
    let after = Presentation::from_bytes(out).unwrap();
    let media = |pres: &Presentation| pres.package().part_names().filter(|n| n.contains("media/")).map(String::from).collect::<Vec<_>>();
    assert_eq!(media(&before).len(), 1, "{:?}", media(&before));
    assert_eq!(media(&before), media(&after));
    assert!(after.package().part_names().any(|n| n == "ppt/slides/slide2.xml"));
    for name in before.package().part_names().filter(|n| n.contains("media/") || *n == "ppt/slides/slide1.xml") {
        assert_eq!(before.package().read_part(name).unwrap(), after.package().read_part(name).unwrap(), "{name}");
    }
}

const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"3\"/>";

fn svg_picture(svg: usize, media: usize) -> Value {
    let mut p = picture();
    p["media"] = json!(media);
    p["svg"] = json!(svg);
    p
}

// ADR-0037 M1 unit 12: svg + PNG fallback, srcRect and an elliptical clip.
#[test]
fn svg_crop_and_rounding_are_written() {
    let png = png();
    let mut pic = svg_picture(0, 1);
    pic["crop"] = json!({"l":25000,"t":0,"r":25000,"b":10});
    pic["rounding"] = json!(true);
    let (p, blob) = plan(&[("svg", SVG), ("png", &png)], json!({"objects":[pic]}));
    let out = build_with_media(None, &p.to_string(), None, &blob).unwrap();
    let slide = xml(out.clone(), "ppt/slides/slide1.xml");
    for token in ["<a:srcRect l=\"25000\" t=\"0\" r=\"25000\" b=\"10\"", "<asvg:svgBlip", "prst=\"ellipse\""] {
        assert!(slide.contains(token), "{token}: {slide}");
    }
    let pres = Presentation::from_bytes(out).unwrap();
    let mut names: Vec<_> = pres.package().part_names().filter(|n| n.contains("media/")).map(|n| n.rsplit('.').next().unwrap().to_owned()).collect();
    names.sort();
    assert_eq!(names, ["png", "svg"]);
    // Without rounding the clip stays a rectangle.
    let mut plain = svg_picture(0, 1);
    plain["rounding"] = json!(false);
    let (p, blob) = plan(&[("svg", SVG), ("png", &png)], json!({"objects":[plain]}));
    let slide = xml(build_with_media(None, &p.to_string(), None, &blob).unwrap(), "ppt/slides/slide1.xml");
    assert!(slide.contains("prst=\"rect\"") && !slide.contains("srcRect"), "{slide}");
}

// ADR-0037 M1 additional unit C: PptxGenJS `transparency` as a:alphaModFix (src/gen-xml.ts:581,590),
// before the svg extension list on an svg picture.
#[test]
fn picture_alpha_is_written() {
    for (pic, media, want) in [
        (picture(), vec![("png", png())], r#"<a:alphaModFix amt="50000"/></a:blip>"#),
        (svg_picture(0, 1), vec![("svg", SVG.to_vec()), ("png", png())], r#"<a:alphaModFix amt="50000"/><a:extLst>"#),
    ] {
        let mut pic = pic;
        pic["alpha"] = json!(50_000);
        let media: Vec<(&str, &[u8])> = media.iter().map(|(k, b)| (*k, b.as_slice())).collect();
        let (p, blob) = plan(&media, json!({"objects":[pic]}));
        let slide = xml(build_with_media(None, &p.to_string(), None, &blob).unwrap(), "ppt/slides/slide1.xml");
        assert!(slide.contains(want), "{slide}");
    }
    let (p, blob) = plan(&[("png", &png())], json!({"objects":[picture()]}));
    assert!(!xml(build_with_media(None, &p.to_string(), None, &blob).unwrap(), "ppt/slides/slide1.xml").contains("alphaModFix"));
}

#[test]
fn signed_crop_extremes_are_written() {
    let mut pic = picture();
    pic["crop"] = json!({"l":i32::MIN,"t":i32::MIN,"r":i32::MAX,"b":-1});
    let (p, blob) = plan(&[("png", &png())], json!({"objects":[pic]}));
    let slide = xml(build_with_media(None, &p.to_string(), None, &blob).unwrap(), "ppt/slides/slide1.xml");
    assert!(slide.contains(r#"<a:srcRect l="-2147483648" t="-2147483648" r="2147483647" b="-1""#), "{slide}");
}

#[test]
fn svg_and_crop_refusals_produce_no_output() {
    let png = png();
    let ok = |objects: Vec<Value>| plan(&[("svg", SVG), ("png", &png)], json!({"objects": objects}));
    // The SVG checks of ooxml-pptx run before any media is written: DTD, external href, script.
    for bad in [
        &b"<!DOCTYPE svg [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><svg xmlns=\"http://www.w3.org/2000/svg\">&x;</svg>"[..],
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:l=\"http://www.w3.org/1999/xlink\"><image href=\"http://example.test/a.png\"/></svg>",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>1</script></svg>",
        // ADR-0037 §2: embedded data: references are refused (ooxml-pptx alone would accept them);
        // a same-document #fragment href and url(#id) are refused too (stricter than §2, see the ADR note).
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><image href=\"data:image/png;base64,AAAA\"/></svg>",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><image href=\"DATA:image/svg+xml,%3Csvg/%3E\"/></svg>",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><defs><g id=\"a\"/></defs><use href=\"#a\"/></svg>",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect style=\"fill:url(#a)\"/></svg>",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><style>@import url(http://example.test/a.css);</style></svg>",
    ] {
        let (p, blob) = plan(&[("svg", bad), ("png", &png)], json!({"objects":[svg_picture(0, 1)]}));
        refuse(p, &blob, "UnsupportedImage", "/slides/0/objects/0/svg");
    }
    // svg must name an svg item, the fallback must be a png.
    let (p, blob) = ok(vec![svg_picture(1, 1)]);
    refuse(p, &blob, "InvalidPlan", "/slides/0/objects/0/svg");
    let (p, blob) = ok(vec![svg_picture(5, 1)]);
    refuse(p, &blob, "InvalidPlan", "/slides/0/objects/0/svg");
    let (p, blob) = ok(vec![svg_picture(0, 0)]);
    refuse(p, &blob, "InvalidPlan", "/slides/0/objects/0/media");
    // An svg item used as a plain picture is not an image the writer can sniff.
    let mut plain = picture();
    plain["media"] = json!(0);
    let (p, blob) = ok(vec![plain]);
    refuse(p, &blob, "UnsupportedImage", "/slides/0/objects/0/media");
    // Bytes that are not UTF-8 are not an svg.
    let (p, blob) = plan(&[("svg", &[0xFF, 0xFE, 0x00][..]), ("png", &png)], json!({"objects":[svg_picture(0, 1)]}));
    refuse(p, &blob, "MediaKindMismatch", "/media/0/kind");
    // Crop: out of range per edge, and opposite edges must total less than 100000.
    for (crop, code, path) in [
        (json!({"l":-2147483649_i64,"t":0,"r":0,"b":0}), "ValueOutOfRange", "/slides/0/objects/0/crop/l"),
        (json!({"l":2147483648_i64,"t":0,"r":-2147483648_i64,"b":0}), "ValueOutOfRange", "/slides/0/objects/0/crop/l"),
        (json!({"l":100000,"t":0,"r":0,"b":0}), "ValueOutOfRange", "/slides/0/objects/0/crop"),
        (json!({"l":0,"t":-1,"r":0,"b":100001}), "ValueOutOfRange", "/slides/0/objects/0/crop"),
        (json!({"l":50000,"t":0,"r":50000,"b":0}), "ValueOutOfRange", "/slides/0/objects/0/crop"),
        (json!({"l":0,"t":60000,"r":0,"b":40000}), "ValueOutOfRange", "/slides/0/objects/0/crop"),
        (json!({"l":0,"t":0,"r":0}), "InvalidPlan", "/slides/0/objects/0/crop"),
    ] {
        let mut pic = picture();
        pic["crop"] = crop;
        let (p, blob) = plan(&[("png", &png)], json!({"objects":[pic]}));
        refuse(p, &blob, code, path);
    }
    // Alpha (ADR-0037 M1 additional unit C): 0..=100000 only.
    for (alpha, code) in [(json!(100_001), "ValueOutOfRange"), (json!(-1), "ValueOutOfRange"), (json!("50"), "InvalidPlan")] {
        let mut pic = picture();
        pic["alpha"] = alpha;
        let (p, blob) = plan(&[("png", &png)], json!({"objects":[pic]}));
        refuse(p, &blob, code, "/slides/0/objects/0/alpha");
    }
    // svg, crop, rounding and alpha belong to pictures.
    for (field, value) in [("svg", json!(0)), ("crop", json!({"l":0,"t":0,"r":0,"b":0})), ("rounding", json!(true)), ("alpha", json!(50_000))] {
        let mut shape = json!({"kind":"shape","paragraphs":[],"rect":{"x":0,"y":0,"cx":1,"cy":1}});
        shape[field] = value;
        let (p, blob) = plan(&[("svg", SVG)], json!({"objects":[shape]}));
        refuse(p, &blob, "InvalidPlan", &format!("/slides/0/objects/0/{field}"));
    }
}

#[test]
fn svg_role_requires_each_index_to_be_used() {
    for bytes in [b"not xml".as_slice(), b"<!DOCTYPE svg><svg/>", SVG] {
        let (mut p, blob) = plan(&[("svg", bytes)], json!({"objects":[]}));
        p["slides"] = json!([]);
        refuse(p, &blob, "InvalidPlan", "/media/0");
    }
    let (p, blob) = plan(&[("svg", SVG), ("png", &png()), ("svg", SVG)],
        json!({"objects":[svg_picture(0, 1)]}));
    refuse(p, &blob, "InvalidPlan", "/media/2");
}

// A GIF can pass the preliminary UTF-8 check and the raster writer's sniffer.
#[test]
fn svg_role_excludes_plain_pictures() {
    let (p, blob) = plan(&[("svg", &gif())], json!({"objects":[picture()]}));
    refuse(p, &blob, "UnsupportedImage", "/slides/0/objects/0/media");
}

#[test]
fn svg_role_excludes_backgrounds() {
    for bytes in [gif().as_slice(), SVG] {
        let (p, blob) = plan(&[("svg", bytes)], json!({"objects":[], "background":{"image":{"media":0}}}));
        refuse(p, &blob, "UnsupportedImage", "/slides/0/background/image/media");
    }
}

// PR #903 M1: pictures and backgrounds on a defined layout take the same SVG paths.
fn layout_plan(media: &[(&str, &[u8])], layout: Value) -> (Value, Vec<u8>) {
    let (mut p, blob) = plan(media, json!({"objects":[]}));
    p["layouts"] = json!([layout]);
    p["slides"][0]["layout"] = json!({"defined":0});
    (p, blob)
}

#[test]
fn layout_svg_picture_is_written_and_refused() {
    let png = png();
    let mut pic = svg_picture(0, 1);
    pic["crop"] = json!({"l":1000,"t":0,"r":0,"b":0});
    pic["rounding"] = json!(true);
    let layout = json!({"name":"L","placeholders":[],"objects":[pic]});
    let (p, blob) = layout_plan(&[("svg", SVG), ("png", &png)], layout.clone());
    let out = build_with_media(None, &p.to_string(), None, &blob).unwrap();
    let part = json!(inspect(&out).unwrap())["masters"][0]["layouts"][11]["part"].as_str().unwrap().to_owned();
    let xml = xml(out, part.trim_start_matches('/'));
    for token in ["<a:srcRect l=\"1000\"", "<asvg:svgBlip", "prst=\"ellipse\""] {
        assert!(xml.contains(token), "{token}: {xml}");
    }
    let bad: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>1</script></svg>";
    let (p, blob) = layout_plan(&[("svg", bad), ("png", &png)], layout);
    refuse(p, &blob, "UnsupportedImage", "/layouts/0/objects/0/svg");
}

#[test]
fn layout_svg_background_is_refused() {
    let (p, blob) = layout_plan(&[("svg", SVG)], json!({"name":"L","placeholders":[],"objects":[],"background":{"image":{"media":0}}}));
    refuse(p, &blob, "UnsupportedImage", "/layouts/0/background/image/media");
}

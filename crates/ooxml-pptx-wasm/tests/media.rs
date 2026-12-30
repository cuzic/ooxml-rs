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

fn refuse(p: Value, blob: &[u8], code: &str, path: &str) {
    let err = build_with_media(None, &p.to_string(), None, blob).expect_err("unexpected success");
    assert_eq!((err.code, err.path.as_str()), (code, path), "{err:?}");
    // A refusal produces no output; the loaded base is never touched.
    let base = BASE.clone();
    let err = build_with_media(Some(&base), &p.to_string(), None, blob);
    assert!(err.is_err());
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
    p["media"][0]["kind"] = json!("svg");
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

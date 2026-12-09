//! ADR-0028 rendering case for independent read-back with python-pptx.

use std::path::Path;

use ooxml_core::Package;
use ooxml_pptx::template::{Data, SlideData, Template, Value};
use ooxml_pptx::{Presentation, Rect};

pub(super) fn write(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut source = Presentation::new()?;
    let layouts = source.layouts()?;
    let blank = layouts
        .iter()
        .find(|l| l.layout_type.as_deref() == Some("blank"))
        .unwrap();
    let title = layouts
        .iter()
        .find(|l| l.layout_type.as_deref() == Some("title"))
        .unwrap();
    source.add_slide(blank, None)?.add_text_box(
        Rect {
            x: 0,
            y: 0,
            cx: 2_000_000,
            cy: 2_000_000,
        },
        "{{title}}\n{{#points}}\n{{head}}\n{{#details}}\n{{.}}\n{{/details}}\n{{/points}}",
    )?;
    source.add_slide(title, None)?.add_text_box(
        Rect {
            x: 0,
            y: 0,
            cx: 2_000_000,
            cy: 2_000_000,
        },
        "Closing",
    )?;

    let mut package = Package::from_bytes(source.to_bytes()?)?;
    let part = "ppt/slides/slide1.xml";
    let xml = String::from_utf8(package.read_part(part)?)?;
    let indented = xml.replace(
        "<a:p><a:r><a:t>{{.}}",
        r#"<a:p><a:pPr lvl="1"/><a:r><a:t>{{.}}"#,
    );
    assert_ne!(xml, indented);
    package.set_part(part, indented.into_bytes())?;
    let bytes = package.to_bytes()?;
    let slides = vec![
        SlideData {
            layout: "slide1".into(),
            values: vec![
                ("title".into(), Value::Text("Start\r\nHere".into())),
                (
                    "points".into(),
                    Value::List(vec![Value::Object(vec![
                        ("head".into(), Value::Text("Head".into())),
                        (
                            "details".into(),
                            Value::List(vec![Value::Text("Detail".into())]),
                        ),
                    ])]),
                ),
            ],
        },
        SlideData {
            layout: "slide2".into(),
            values: Vec::new(),
        },
        SlideData {
            layout: "slide1".into(),
            values: vec![
                ("title".into(), Value::Text("Empty list".into())),
                ("points".into(), Value::List(Vec::new())),
            ],
        },
    ];
    let template = Template::analyze(&bytes)?;
    assert!(template.problems().is_empty(), "{:?}", template.problems());
    std::fs::write(
        out.join("template-render.pptx"),
        template.render(&bytes, &Data { slides })?,
    )?;
    Ok(())
}

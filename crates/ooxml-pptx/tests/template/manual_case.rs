//! Manual-check template and the read-back test for the generated deck.

use ooxml_core::Package;
use ooxml_pptx::Presentation;

type R<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub const PROBE: &[u8] =
    include_bytes!("../../../../reference/fixtures/pptx/template/powerpoint-probe.pptx");

pub fn template_decks() -> R<(Vec<u8>, Vec<u8>)> {
    use ooxml_pptx::template::{Data, SlideData, Template, Value};

    let mut deck = Presentation::from_bytes(PROBE.to_vec())?;
    deck.notes_mut(1)?.body_mut()?.add_paragraph("{{note}}")?;
    let mut package = Package::from_bytes(deck.to_bytes()?)?;
    let part = "ppt/slides/slide2.xml";
    let xml = String::from_utf8(package.read_part(part)?)?;
    if xml.matches("</p:spTree>").count() != 1 {
        return Err("Expected one shape tree on slide 2 of the PowerPoint probe".into());
    }
    let xml = {
        // A separate body lets the PowerPoint-authored tags and placeholders
        // stay intact while we add formatted nested bullets and a table.
        xml.replace("</p:spTree>", r#"
          <p:sp>
            <p:nvSpPr><p:cNvPr id="4" name="Section examples"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
            <p:spPr>
              <a:xfrm><a:off x="6350000" y="1905000"/><a:ext cx="5207000" cy="3505200"/></a:xfrm>
              <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
            </p:spPr>
            <p:txBody><a:bodyPr/><a:lstStyle/>
              <a:p><a:r><a:t>{{#topics}}</a:t></a:r></a:p>
              <a:p><a:pPr marL="342900" indent="-228600"><a:buChar char="•"/></a:pPr>
                <a:r><a:rPr b="1"/><a:t>{{head}}</a:t></a:r></a:p>
              <a:p><a:r><a:t>{{#details}}</a:t></a:r></a:p>
              <a:p><a:pPr lvl="1" marL="685800" indent="-228600"><a:buChar char="◦"/></a:pPr>
                <a:r><a:t>{{.}}</a:t></a:r></a:p>
              <a:p><a:r><a:t>{{/details}}</a:t></a:r></a:p>
              <a:p><a:r><a:t>{{/topics}}</a:t></a:r></a:p>
              <a:p><a:r><a:t>{{#urgent}}優先{{/urgent}}{{^urgent}}通常{{/urgent}}</a:t></a:r></a:p>
              <a:p><a:r><a:t>担当：{{#owners}}{{.}}　{{/owners}}{{^owners}}未定{{/owners}}</a:t></a:r></a:p>
            </p:txBody>
          </p:sp>
          <p:graphicFrame>
            <p:nvGraphicFramePr><p:cNvPr id="5" name="Status table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
            <p:xfrm><a:off x="6350000" y="5562600"/><a:ext cx="4876800" cy="457200"/></p:xfrm>
            <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl>
              <a:tblPr/><a:tblGrid><a:gridCol w="4876800"/></a:tblGrid>
              <a:tr h="457200"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/>
                <a:p><a:r><a:rPr i="1"/><a:t>{{status}}</a:t></a:r></a:p>
              </a:txBody><a:tcPr/></a:tc></a:tr>
            </a:tbl></a:graphicData></a:graphic>
          </p:graphicFrame></p:spTree>"#)
    };
    package.set_part(part, xml.into_bytes())?;
    let template_bytes = package.to_bytes()?;
    let template = Template::analyze(&template_bytes)?;
    if !template.problems().is_empty() {
        return Err(format!("Template analysis problems: {:?}", template.problems()).into());
    }

    let slide = |layout: &str, values: Vec<(&str, Value)>| SlideData {
        layout: layout.into(),
        values: values
            .into_iter()
            .map(|(key, value)| (key.into(), value))
            .collect(),
    };
    let text = |value: &str| Value::Text(value.into());
    let list = |values: &[&str]| Value::List(values.iter().map(|value| text(value)).collect());
    let point = |title, bullets: &[&str], owners: &[&str], urgent, note, status| {
        slide(
            "points",
            vec![
                ("タイトル", text(title)),
                ("bullets", list(bullets)),
                (
                    "topics",
                    Value::List(vec![
                        Value::Object(vec![
                            ("head".into(), text("開発")),
                            ("details".into(), list(&["実装", "検証"])),
                        ]),
                        Value::Object(vec![
                            ("head".into(), text("公開")),
                            ("details".into(), list(&[])),
                        ]),
                    ]),
                ),
                ("urgent", Value::Bool(urgent)),
                ("owners", list(owners)),
                ("note", text(note)),
                ("status", text(status)),
            ],
        )
    };
    let data = Data {
        slides: vec![
            slide(
                "cover",
                vec![("title", text("製品計画")), ("subtitle", text("12月"))],
            ),
            point(
                "次の一手",
                &["調査", "試作", "評価"],
                &["佐藤", "鈴木"],
                true,
                "試作結果を共有",
                "進行中",
            ),
            point("振り返り", &[], &[], false, "次回の日程を確認", "完了"),
        ],
    };
    let filled = template.render(&template_bytes, &data)?;
    Ok((template_bytes, filled))
}

#[test]
fn template_manual_check_reads_back_both_flag_states() -> R {
    use ooxml_core::QName;

    let (before, after) = template_decks()?;
    assert_eq!(Presentation::from_bytes(before)?.slide_count(), 2);
    let mut filled = Presentation::from_bytes(after)?;
    assert_eq!(filled.slide_count(), 3);
    let cover = filled.slide(0)?.shapes();
    assert_eq!(cover[0].text_body().unwrap().text(), "製品計画");
    assert_eq!(cover[1].text_body().unwrap().text(), "12月");

    for (index, title, bullets, flag, owners, status, notes) in [
        (
            1,
            "提案：次の一手",
            "調査\n試作\n評価\n固定の行",
            "優先",
            "担当：佐藤　鈴木　",
            "進行中",
            "試作結果を共有",
        ),
        (
            2,
            "提案：振り返り",
            "固定の行",
            "通常",
            "担当：未定",
            "完了",
            "次回の日程を確認",
        ),
    ] {
        let shapes = filled.slide(index)?.shapes();
        assert_eq!(shapes[0].text_body().unwrap().text(), title);
        assert_eq!(shapes[1].text_body().unwrap().text(), bullets);
        let sections = shapes[2].text_body().unwrap();
        let paragraphs = sections.paragraphs();
        assert_eq!(
            paragraphs.iter().map(|p| p.text()).collect::<Vec<_>>(),
            ["開発", "実装", "検証", "公開", flag, owners],
        );
        for (paragraph, level) in paragraphs.iter().zip([None, Some("1"), Some("1"), None]) {
            let props = paragraph
                .raw()
                .elements()
                .find(|node| node.name().local() == "pPr")
                .unwrap();
            assert_eq!(props.attr(QName::new("", "lvl")), level);
            assert!(props.elements().any(|node| node.name().local() == "buChar"));
        }
        for index in [0, 3] {
            let props = paragraphs[index].runs()[0].raw().elements().next().unwrap();
            assert_eq!(props.attr(QName::new("", "b")), Some("1"));
        }
        let cell = shapes[3]
            .table()
            .unwrap()
            .cell(0, 0)
            .unwrap()
            .text_body()
            .unwrap();
        assert_eq!(cell.text(), status);
        let props = cell.paragraphs()[0].runs()[0]
            .raw()
            .elements()
            .next()
            .unwrap();
        assert_eq!(props.attr(QName::new("", "i")), Some("1"));
        assert_eq!(filled.notes(index)?.unwrap().text(), notes);
    }
    Ok(())
}

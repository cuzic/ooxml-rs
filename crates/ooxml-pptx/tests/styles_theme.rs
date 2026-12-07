//! Locality and atomic refusals for ADR-0016 §§9–10.

use std::assert_matches;
use std::path::Path;

use ooxml_core::package::RegistryRefusal;
use ooxml_core::{Package, PartNameRequest, QName, XmlDocument};
use ooxml_pptx::{
    Error, Presentation, RunFill, SystemColor, TableStyleDef, ThemeColor, ThemeColorSlot,
    ThemeFonts, ThemeOptions,
};

#[expect(dead_code, reason = "output names are used by the two example targets")]
#[path = "oracle/styles_theme_case.rs"]
mod styles_theme_case;

const MAIN: &str = "ppt/presentation.xml";
const MAIN_RELS: &str = "ppt/_rels/presentation.xml.rels";
const STYLES: &str = "ppt/tableStyles.xml";
const THEME: &str = "ppt/theme/theme1.xml";
const STYLES_CT: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml";
const STYLES_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

fn fixture(name: &str) -> Package {
    Package::open(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../reference/fixtures/pptx")
            .join(name),
    )
    .unwrap()
}

fn xml(pkg: &Package, part: &str) -> String {
    String::from_utf8(pkg.read_part(part).unwrap()).unwrap()
}

fn replace(pkg: &mut Package, part: &str, old: &str, new: &str) {
    let source = xml(pkg, part);
    assert!(source.contains(old), "{part}: {old}");
    pkg.set_part(part, source.replacen(old, new, 1).into_bytes())
        .unwrap();
}

fn assert_other_parts(before: &Package, after: &Package, changed: &[&str]) {
    let untouched = |pkg: &Package| -> Vec<String> {
        pkg.part_names()
            .filter(|part| !changed.contains(part))
            .map(str::to_owned)
            .collect()
    };
    let names = untouched(before);
    assert_eq!(names, untouched(after));
    for part in names {
        assert_eq!(
            before.read_part(&part).unwrap(),
            after.read_part(&part).unwrap(),
            "{part}"
        );
    }
}

fn style_target(pkg: &Package) -> String {
    let rels = pkg.relationships(MAIN).unwrap();
    let mut edges = rels.by_type(STYLES_REL);
    let target = rels.resolve(edges.next().unwrap()).unwrap();
    assert!(edges.next().is_none());
    target
}

#[test]
fn appends_to_related_part_and_preserves_existing_style_bytes() {
    let mut pkg = fixture(styles_theme_case::TABLE_FIXTURE);
    let renamed = "ppt/customStyles.xml";
    let mut original = xml(&pkg, STYLES);
    let last = r#"<a:tblStyle styleId="{01234567-89AB-8CDE-8F00-0123456789AB}" styleName="Keep"><a:tblBg/><a:seCell/></a:tblStyle>"#;
    if original.ends_with("/>") {
        original.truncate(original.len() - 2);
        original.push_str(&format!(">{last}<!-- keep --></a:tblStyleLst>"));
    } else {
        original = original.replace(
            "</a:tblStyleLst>",
            &format!("{last}<!-- keep --></a:tblStyleLst>"),
        );
    }
    pkg.remove_part(STYLES, &[STYLES_REL]).unwrap();
    pkg.add_part(
        PartNameRequest::Exact(renamed.into()),
        STYLES_CT,
        original.as_bytes(),
    )
    .unwrap();
    pkg.add_relationship(
        Some(MAIN),
        STYLES_REL,
        ooxml_core::Target::Part(renamed.into()),
    )
    .unwrap();
    let mut deck = Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    let id = deck
        .add_table_style(styles_theme_case::definition())
        .unwrap();
    let after = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_eq!(style_target(&after), renamed);
    assert_other_parts(&pkg, &after, &[renamed]);

    let output = xml(&after, renamed);
    let doc = XmlDocument::parse(output.as_bytes()).unwrap();
    let entry = doc.root().elements().last().unwrap();
    assert!(entry.is(QName::new(A, "tblStyle")));
    assert_eq!(entry.attr(QName::new("", "styleId")), Some(id.as_str()));
    let span = entry.span().unwrap();
    assert_eq!(
        format!("{}{}", &output[..span.start], &output[span.end()..]),
        original
    );
    let regions = entry
        .elements()
        .map(|node| node.name().local())
        .collect::<Vec<_>>();
    assert_eq!(regions, ["wholeTbl", "firstRow"]);
    assert!(output.contains("<a:insideH><a:ln w=\"12700\""));
    deck.slide_mut(0)
        .unwrap()
        .shape_mut_by_id(4)
        .unwrap()
        .table_mut()
        .unwrap()
        .set_style(Some(&id))
        .unwrap();

    // Exercise the exact input/output pair used by the external oracles.
    let mut sample = Presentation::from_bytes(
        fixture(styles_theme_case::TABLE_FIXTURE)
            .to_bytes()
            .unwrap(),
    )
    .unwrap();
    styles_theme_case::edit_table(&mut sample).unwrap();
}

#[test]
fn missing_style_part_registers_exact_name_and_keeps_default() {
    let mut pkg = fixture(styles_theme_case::TABLE_FIXTURE);
    pkg.remove_part(STYLES, &[STYLES_REL]).unwrap();
    let mut deck = Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    let id = deck
        .add_table_style(styles_theme_case::definition())
        .unwrap();
    let saved = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_eq!(style_target(&saved), STYLES);
    assert_eq!(saved.content_type(STYLES), Some(STYLES_CT));
    let style_xml = xml(&saved, STYLES);
    assert!(
        style_xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n")
    );
    let doc = XmlDocument::parse(style_xml.as_bytes()).unwrap();
    assert_eq!(
        doc.root().attr(QName::new("", "def")),
        Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}")
    );
    assert_eq!(
        doc.root()
            .elements()
            .next()
            .unwrap()
            .attr(QName::new("", "styleId")),
        Some(id.as_str())
    );
    assert_other_parts(&pkg, &saved, &[STYLES, MAIN_RELS, "[Content_Types].xml"]);
    for (part, attr, suffix) in [
        (MAIN_RELS, "Type", STYLES_REL),
        ("[Content_Types].xml", "PartName", "/ppt/tableStyles.xml"),
    ] {
        let before = xml(&pkg, part);
        let after = xml(&saved, part);
        let doc = XmlDocument::parse(after.as_bytes()).unwrap();
        let added = doc.root().elements().last().unwrap();
        assert_eq!(added.attr(QName::new("", attr)), Some(suffix));
        let span = added.span().unwrap();
        assert_eq!(
            format!("{}{}", &after[..span.start], &after[span.end()..]),
            before
        );
    }
}

#[test]
fn style_refusals_preserve_package_bytes() {
    let mut pkg = fixture(styles_theme_case::TABLE_FIXTURE);
    let original = pkg.to_bytes().unwrap();
    let mut deck = Presentation::from_bytes(original.clone()).unwrap();
    assert_matches!(
        deck.slide_mut(0)
            .unwrap()
            .shape_mut_by_id(4)
            .unwrap()
            .table_mut()
            .unwrap()
            .set_style(Some("{11111111-1111-1111-1111-111111111111}")),
        Err(Error::TableStyleNotDefined(_))
    );
    assert_eq!(deck.to_bytes().unwrap(), original);

    for keep_rel in [true, false] {
        // Leave either the original relationship or its content type entry
        // referring to a now absent part.
        let mut dangling = Package::from_bytes(original.clone()).unwrap();
        dangling.remove_part(STYLES, &[STYLES_REL]).unwrap();
        let registry = if keep_rel {
            MAIN_RELS
        } else {
            "[Content_Types].xml"
        };
        dangling
            .set_part(registry, pkg.read_part(registry).unwrap())
            .unwrap();
        let before = dangling.to_bytes().unwrap();
        let mut deck = Presentation::from_bytes(before.clone()).unwrap();
        assert_matches!(
            deck.add_table_style(TableStyleDef::default()),
            Err(Error::Core(ooxml_core::Error::RegistryRefused {
                reason: RegistryRefusal::NameInUse { .. },
                ..
            }))
        );
        assert_eq!(deck.to_bytes().unwrap(), before);
    }

    // A valid region was already built on the clone when validation fails.
    let mut def = styles_theme_case::definition();
    def.parts
        .first_row
        .as_mut()
        .unwrap()
        .cell
        .as_mut()
        .unwrap()
        .fill = Some(RunFill::Solid(
        ooxml_pptx::WriteColor::Scheme(ooxml_pptx::SchemeColor::PhColor).into(),
    ));
    assert_matches!(deck.add_table_style(def), Err(Error::InvalidSchemeColor));
    assert_eq!(deck.to_bytes().unwrap(), original);

    // Leave the existing theme part alone while constructing an incomplete one.
    replace(&mut pkg, THEME, "<a:ea typeface=\"\"/>", "");
    let before = pkg.to_bytes().unwrap();
    let mut deck = Presentation::from_bytes(before.clone()).unwrap();
    assert_matches!(
        deck.master_theme_mut(0)
            .unwrap()
            .set_major_font(ThemeFonts {
                latin: Some("Changed"),
                east_asian: Some("Yu Gothic"),
                ..ThemeFonts::default()
            }),
        Err(Error::UnsupportedContent(_))
    );
    assert_eq!(deck.to_bytes().unwrap(), before);
}

#[test]
fn theme_changes_only_requested_colour_and_font_attributes() {
    let pkg = fixture(styles_theme_case::THEME_FIXTURE);
    let original = xml(&pkg, THEME);
    let mut deck = Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    styles_theme_case::edit_theme(&mut deck).unwrap();
    let after = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_other_parts(&pkg, &after, &[THEME]);
    let output = xml(&after, THEME);
    let read = |xml: &str| XmlDocument::parse(xml.as_bytes()).unwrap();
    let orig_doc = read(&original);
    let output_doc = read(&output);
    fn spans(doc: &XmlDocument, keys: &[&str]) -> Vec<std::ops::Range<usize>> {
        let mut node = doc.root();
        for key in keys {
            node = node
                .elements()
                .find(|node| node.name().local() == *key)
                .unwrap();
        }
        node.elements()
            .take(if keys.ends_with(&["majorFont"]) { 3 } else { 1 })
            .map(|node| {
                let span = node.span().unwrap();
                span.start..span.end()
            })
            .collect()
    }
    let mask = |doc: &XmlDocument| {
        let mut ranges = spans(doc, &["themeElements", "clrScheme", "accent1"]);
        ranges.extend(spans(doc, &["themeElements", "fontScheme", "majorFont"]));
        let mut xml = doc.source().to_owned();
        for range in ranges.into_iter().rev() {
            xml.replace_range(range, "");
        }
        xml
    };
    assert!(original.contains("<a:font script="));
    assert_eq!(mask(&orig_doc), mask(&output_doc));
    assert!(output.contains("val=\"1C8494\""));
    assert!(output.contains("typeface=\"Georgia\""));

    let mut theme = deck.master_theme_mut(0).unwrap();
    theme
        .set_minor_font(ThemeFonts {
            latin: Some("Verdana"),
            east_asian: Some("Yu Gothic"),
            complex_script: Some("Arial"),
        })
        .unwrap();
    theme
        .set_color(
            ThemeColorSlot::Dk1,
            ThemeColor::System(SystemColor::WindowText, Some([2, 3, 4])),
        )
        .unwrap();
    let output = xml(deck.package(), THEME);
    assert!(output.contains("lastClr=\"020304\""));
    for name in ["Verdana", "Yu Gothic", "Arial"] {
        assert!(output.contains(&format!("typeface=\"{name}\"")));
    }
}

#[test]
fn theme_font_update_preserves_omitted_typefaces_and_can_clear_one() {
    let mut pkg = fixture(styles_theme_case::THEME_FIXTURE);
    let original_fonts = r#"<a:ea typeface="游ゴシック Light"/><a:cs typeface="Arial"/>"#;
    replace(
        &mut pkg,
        THEME,
        r#"<a:ea typeface=""/><a:cs typeface=""/>"#,
        original_fonts,
    );
    let original = xml(&pkg, THEME);
    let before = pkg.to_bytes().unwrap();
    let mut deck = Presentation::from_bytes(before.clone()).unwrap();

    deck.master_theme_mut(0)
        .unwrap()
        .set_major_font(ThemeFonts::default())
        .unwrap();
    assert_eq!(deck.to_bytes().unwrap(), before);

    deck.master_theme_mut(0)
        .unwrap()
        .set_major_font(ThemeFonts {
            latin: Some("Meiryo"),
            ..ThemeFonts::default()
        })
        .unwrap();
    let expected = original.replacen(
        r#"<a:latin typeface="Calibri"/>"#,
        r#"<a:latin typeface="Meiryo"/>"#,
        1,
    );
    assert_ne!(expected, original);
    let after = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_other_parts(&pkg, &after, &[THEME]);
    assert_eq!(xml(&after, THEME), expected);

    deck.master_theme_mut(0)
        .unwrap()
        .set_major_font(ThemeFonts {
            east_asian: Some(""),
            ..ThemeFonts::default()
        })
        .unwrap();
    assert_eq!(
        xml(deck.package(), THEME),
        expected.replacen("游ゴシック Light", "", 1)
    );
}

#[test]
fn theme_shared_with_notes_master_requires_opt_in() {
    assert_shared_theme(
        "python-pptx/sld-notes.pptx",
        "ppt/notesMasters/_rels/notesMaster1.xml.rels",
        "../theme/theme2.xml",
    );
}

#[test]
fn theme_shared_with_handout_master_requires_opt_in() {
    assert_shared_theme(
        "poi/45545_Comment.pptx",
        "ppt/handoutMasters/_rels/handoutMaster1.xml.rels",
        "../theme/theme3.xml",
    );
}

#[test]
fn theme_shared_with_another_slide_master_requires_opt_in() {
    assert_shared_theme(
        "poi/bug68703.pptx",
        "ppt/slideMasters/_rels/slideMaster2.xml.rels",
        "../theme/theme2.xml",
    );
}

fn assert_shared_theme(fixture_name: &str, rels: &str, old_target: &str) {
    let mut pkg = fixture(fixture_name);
    replace(&mut pkg, rels, old_target, "../theme/theme1.xml");
    let before = pkg.to_bytes().unwrap();
    let mut deck = Presentation::from_bytes(before.clone()).unwrap();
    assert_matches!(deck.master_theme_mut(0), Err(Error::SharedTheme));
    assert_eq!(deck.to_bytes().unwrap(), before);

    deck.master_theme_mut_with(0, ThemeOptions { allow_shared: true })
        .unwrap()
        .set_color(ThemeColorSlot::Accent1, ThemeColor::Rgb([1, 2, 3]))
        .unwrap();
    let after = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_other_parts(&pkg, &after, &[THEME]);
    assert!(xml(&after, THEME).contains("val=\"010203\""));
}

fn alternate_content(contents: &str) -> String {
    format!(
        r#"<compat:AlternateContent xmlns:compat="{}"><compat:Choice Requires="a">{contents}</compat:Choice><compat:Fallback>{contents}</compat:Fallback></compat:AlternateContent>"#,
        ooxml_core::name::MC_NS
    )
}

#[test]
fn table_style_append_reserves_ids_in_all_branches_and_preserves_wrapper() {
    let mut pkg = fixture(styles_theme_case::TABLE_FIXTURE);
    let source = xml(&pkg, STYLES);
    let definition = styles_theme_case::definition();
    let mut baseline = Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    let first_id = baseline.add_table_style(definition.clone()).unwrap();
    let entry = format!(
        r#"<a:tblStyle styleId="{}" styleName="Reserved"/>"#,
        first_id.to_ascii_lowercase()
    );
    let wrap = |choice: &str, fallback: &str| {
        format!(
            r#"<compat:AlternateContent xmlns:compat="{}"><compat:Choice Requires="a">{choice}</compat:Choice><compat:Fallback>{fallback}</compat:Fallback></compat:AlternateContent>"#,
            ooxml_core::name::MC_NS
        )
    };
    let close = "</a:tblStyleLst>";
    assert!(source.contains(close));
    for wrapper in [wrap(&entry, ""), wrap("", &entry), wrap(&wrap("", &entry), "")] {
        let original = source.replacen(close, &format!("{wrapper}{close}"), 1);
        pkg.set_part(STYLES, original.as_bytes().to_vec()).unwrap();
        let mut deck = Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap();
        let id = deck.add_table_style(definition.clone()).unwrap();
        assert!(!id.eq_ignore_ascii_case(&first_id));
        let saved = deck.to_bytes().unwrap();
        let after = Package::from_bytes(saved.clone()).unwrap();
        assert_other_parts(&pkg, &after, &[STYLES]);
        let edited = xml(&after, STYLES);
        let doc = XmlDocument::parse(edited.as_bytes()).unwrap();
        let span = doc.root().elements().last().unwrap().span().unwrap();
        assert_eq!([&edited[..span.start], &edited[span.end()..]].concat(), original);
        assert_eq!(Presentation::from_bytes(saved.clone()).unwrap().to_bytes().unwrap(), saved);
    }
}

#[test]
fn table_style_append_refuses_malformed_alternate_content_without_changes() {
    let mut pkg = fixture(styles_theme_case::TABLE_FIXTURE);
    replace(
        &mut pkg,
        STYLES,
        "</a:tblStyleLst>",
        &format!(
            r#"<mc:AlternateContent xmlns:mc="{}"/></a:tblStyleLst>"#,
            ooxml_core::name::MC_NS
        ),
    );
    let before = pkg.to_bytes().unwrap();
    let mut deck = Presentation::from_bytes(before.clone()).unwrap();
    assert_matches!(
        deck.add_table_style(styles_theme_case::definition()),
        Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))
    );
    assert_eq!(deck.to_bytes().unwrap(), before);
}

#[test]
fn alternate_theme_color_is_refused_without_changes() {
    let color = r#"<a:srgbClr val="C0504D"/>"#;
    let slot = format!("<a:accent2>{color}</a:accent2>");
    for replacement in [
        alternate_content(&slot),
        format!("<a:accent2>{}</a:accent2>", alternate_content(color)),
    ] {
        let mut pkg = fixture(styles_theme_case::THEME_FIXTURE);
        replace(&mut pkg, THEME, &slot, &replacement);
        let before = pkg.to_bytes().unwrap();
        let mut deck = Presentation::from_bytes(before.clone()).unwrap();
        assert_matches!(
            deck.master_theme_mut(0)
                .unwrap()
                .set_color(ThemeColorSlot::Accent2, ThemeColor::Rgb([1, 2, 3])),
            Err(Error::UnsupportedContent(message))
                if message.contains("mc:AlternateContent")
        );
        assert_eq!(deck.to_bytes().unwrap(), before);
    }
}

#[test]
fn alternate_theme_color_transform_is_refused_without_changes() {
    let old = r#"<a:accent2><a:srgbClr val="C0504D"/></a:accent2>"#;
    let transform = r#"<compat:AlternateContent xmlns:compat="http://schemas.openxmlformats.org/markup-compatibility/2006"><compat:Choice Requires="a"><a:tint val="50000"/></compat:Choice><compat:Fallback><a:shade val="50000"/></compat:Fallback></compat:AlternateContent>"#;
    let mut pkg = fixture(styles_theme_case::THEME_FIXTURE);
    replace(
        &mut pkg,
        THEME,
        old,
        &format!(r#"<a:accent2><a:srgbClr val="C0504D">{transform}</a:srgbClr></a:accent2>"#),
    );
    let before = pkg.to_bytes().unwrap();
    for rgb in [[1, 2, 3], [0xC0, 0x50, 0x4D]] {
        let mut deck = Presentation::from_bytes(before.clone()).unwrap();
        assert_matches!(
            deck.master_theme_mut(0)
                .unwrap()
                .set_color(ThemeColorSlot::Accent2, ThemeColor::Rgb(rgb)),
            Err(Error::UnsupportedContent(message)) if message.contains("mc:AlternateContent")
        );
        assert_eq!(deck.to_bytes().unwrap(), before);
    }
}

#[test]
fn ordinary_theme_color_transforms_are_replaced_with_the_color() {
    let old = r#"<a:accent2><a:srgbClr val="C0504D"/></a:accent2>"#;
    let transformed = r#"<a:accent2><a:srgbClr val="C0504D"><a:tint val="50000"/></a:srgbClr></a:accent2>"#;
    let mut pkg = fixture(styles_theme_case::THEME_FIXTURE);
    replace(&mut pkg, THEME, old, transformed);
    let before = pkg.to_bytes().unwrap();
    let mut deck = Presentation::from_bytes(before).unwrap();
    deck.master_theme_mut(0)
        .unwrap()
        .set_color(ThemeColorSlot::Accent2, ThemeColor::Rgb([1, 2, 3]))
        .unwrap();
    let after = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
    assert_eq!(
        xml(&after, THEME),
        xml(&pkg, THEME).replacen(
            transformed,
            r#"<a:accent2><a:srgbClr val="010203"/></a:accent2>"#,
            1
        )
    );
    assert_other_parts(&pkg, &after, &[THEME]);
}

#[test]
fn wrapped_theme_scheme_and_typeface_are_refused_without_changes() {
    let pkg = fixture(styles_theme_case::THEME_FIXTURE);
    let source = xml(&pkg, THEME);
    let doc = XmlDocument::parse(source.as_bytes()).unwrap();

    for name in ["clrScheme", "latin"] {
        let mut pkg = fixture(styles_theme_case::THEME_FIXTURE);
        let mut node = doc.root();
        let path: &[&str] = if name == "clrScheme" {
            &["themeElements", "clrScheme"]
        } else {
            &["themeElements", "fontScheme", "majorFont", "latin"]
        };
        for local in path {
            node = node
                .elements()
                .find(|node| node.is(QName::new(A, local)))
                .unwrap();
        }
        let span = node.span().unwrap();
        let element = &source[span.start..span.end()];
        replace(&mut pkg, THEME, element, &alternate_content(element));
        let before = pkg.to_bytes().unwrap();
        let mut deck = Presentation::from_bytes(before.clone()).unwrap();
        let mut theme = deck.master_theme_mut(0).unwrap();
        let result = if name == "clrScheme" {
            theme.set_color(ThemeColorSlot::Accent1, ThemeColor::Rgb([1, 2, 3]))
        } else {
            theme.set_major_font(ThemeFonts {
                latin: Some("Meiryo"),
                ..ThemeFonts::default()
            })
        };
        assert_matches!(
            result,
            Err(Error::UnsupportedContent(message))
                if message.contains(name) && message.contains("mc:AlternateContent")
        );
        assert_eq!(deck.to_bytes().unwrap(), before);
    }
}

#[test]
fn theme_typeface_references_are_refused_without_changes() {
    let before = fixture(styles_theme_case::THEME_FIXTURE)
        .to_bytes()
        .unwrap();
    let mut deck = Presentation::from_bytes(before.clone()).unwrap();
    assert_matches!(
        deck.master_theme_mut(0)
            .unwrap()
            .set_major_font(ThemeFonts {
                latin: Some("Georgia"),
                east_asian: Some("+mj-ea"),
                complex_script: Some("Arial"),
            }),
        Err(Error::ValueOutOfRange { what: "typeface" })
    );
    assert_eq!(deck.to_bytes().unwrap(), before);
    for reference in ["+mn-lt", "+MJ-LT", " +mj-lt", "\t+Mn-Cs \n"] {
        assert_matches!(
            deck.master_theme_mut(0)
                .unwrap()
                .set_minor_font(ThemeFonts {
                    latin: Some(reference),
                    ..ThemeFonts::default()
                }),
            Err(Error::ValueOutOfRange { what: "typeface" })
        );
        assert_eq!(deck.to_bytes().unwrap(), before);
    }
}

#[test]
fn table_styles_use_existing_parts_through_equivalent_targets() {
    let original = fixture(styles_theme_case::TABLE_FIXTURE);
    let mut deck = Presentation::from_bytes(original.to_bytes().unwrap()).unwrap();
    let existing_id = deck.add_table_style(styles_theme_case::definition()).unwrap();
    let original = deck.to_bytes().unwrap();
    let slide = "ppt/slides/slide1.xml";

    for spelling in ["tableStyles.xml", "TABLESTYLES.xml", "%74ableStyles.xml"] {
        let mut pkg = Package::from_bytes(original.as_slice()).unwrap();
        replace(&mut pkg, MAIN_RELS, r#"Target="tableStyles.xml""#, &format!(r#"Target="{spelling}""#));
        let input = pkg.to_bytes().unwrap();
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert!(deck.to_bytes().unwrap() == input);
        deck.slide_mut(0).unwrap().shape_mut_by_id(4).unwrap().table_mut().unwrap().set_style(Some(&existing_id)).unwrap();
        let new_id = deck.add_table_style(styles_theme_case::definition()).unwrap();
        assert_ne!(new_id, existing_id);

        let mut deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
        let after = deck.package();
        assert_eq!(style_target(after), format!("ppt/{spelling}"));
        assert_other_parts(&pkg, after, &[STYLES, slide]);
        assert!(xml(after, slide).contains(&format!(">{existing_id}</a:tableStyleId>")));
        let output = xml(after, STYLES);
        let doc = XmlDocument::parse(output.as_bytes()).unwrap();
        let appended = doc.root().elements().last().unwrap();
        assert!(appended.is(QName::new(A, "tblStyle")));
        assert_eq!(appended.attr(QName::new("", "styleId")), Some(new_id.as_str()));
        let span = appended.span().unwrap();
        assert_eq!(format!("{}{}", &output[..span.start], &output[span.end()..]), xml(&pkg, STYLES));

        deck.slide_mut(0).unwrap().shape_mut_by_id(4).unwrap().table_mut().unwrap().set_style(Some(&new_id)).unwrap();
        let reopened = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
        assert!(xml(reopened.package(), slide).contains(&format!(">{new_id}</a:tableStyleId>")));
    }
}

#[test]
fn external_table_styles_edge_does_not_match_a_stored_part() {
    let pkg = fixture(styles_theme_case::TABLE_FIXTURE);
    let mut deck = Presentation::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    let style = deck.add_table_style(styles_theme_case::definition()).unwrap();
    let mut pkg = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
    replace(
        &mut pkg,
        MAIN_RELS,
        r#"Target="tableStyles.xml""#,
        r#"Target="TABLESTYLES.xml" TargetMode="External""#,
    );
    let input = pkg.to_bytes().unwrap();
    let mut deck = Presentation::from_bytes(input.clone()).unwrap();
    assert_matches!(deck.add_table_style(styles_theme_case::definition()), Err(Error::UnsupportedContent(_)));
    assert_matches!(
        deck.slide_mut(0).unwrap().shape_mut_by_id(4).unwrap().table_mut().unwrap().set_style(Some(&style)),
        Err(Error::TableStyleNotDefined(id)) if id == style
    );
    assert!(deck.to_bytes().unwrap() == input);
}

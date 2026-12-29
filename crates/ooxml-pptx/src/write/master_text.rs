//! Default text sizes of a slide master (ADR-0037 M1 unit 17).
//!
//! [`Presentation::set_master_text_size`] writes one
//! `a:lvlNpPr/a:defRPr/@sz` in the master's `p:txStyles`, creating the
//! level element or the run properties in schema position when absent.

use ooxml_core::{ChildOf, ElementSpec, LensMut, RegistryPlan, value::parse_i32};
use ooxml_schema::{dml, pml};

use crate::{Error, Presentation, Result, TextStyleKind};

impl Presentation {
    /// Sets the default run size of one level of one `p:txStyles` member of
    /// the zero-based slide master in `p:sldMasterIdLst`.
    ///
    /// `level` is 1-based (`a:lvl1pPr` … `a:lvl9pPr`) and `size` is
    /// hundredths of a point (`ST_TextFontSize`, 100–400,000). A missing
    /// level element or `a:defRPr` is created in schema position; only the
    /// `@sz` attribute of an existing `a:defRPr` changes. Setting the size
    /// it already has plans nothing (byte-identical).
    ///
    /// `TextStyleKind::Notes` lives on the notes master and is refused, as
    /// are an out-of-range `level` or `size`, a master index past the end
    /// of the list, and a master without `p:txStyles` or without the
    /// requested member. Every refusal leaves the package byte-identical.
    pub fn set_master_text_size(
        &mut self,
        master: usize,
        style: TextStyleKind,
        level: u8,
        size: i32,
    ) -> Result<()> {
        if !(1..=9).contains(&level) {
            return Err(Error::ValueOutOfRange { what: "level" });
        }
        if !(100..=400_000).contains(&size) {
            return Err(Error::ValueOutOfRange { what: "sz" });
        }
        if matches!(style, TextStyleKind::Notes) {
            return Err(Error::ValueOutOfRange { what: "style" });
        }
        let part = self.master_part(master)?;
        let mut doc = self.pkg.xml_part(&part)?.clone();
        {
            let mut root = doc.lens_mut::<pml::SlideMaster>()?;
            let mut styles = root
                .child_mut::<pml::TextStyles>()
                .ok_or_else(|| missing("p:txStyles"))?;
            macro_rules! kinds {
                ($($kind:ident: $spec:ident, $local:literal),* $(,)?) => {
                    match style {
                        $(TextStyleKind::$kind => {
                            let mut node = styles
                                .child_mut::<pml::$spec>()
                                .ok_or_else(|| missing(concat!("p:txStyles/p:", $local)))?;
                            set_level_size(&mut node, level, size)
                        })*
                        _ => Err(Error::ValueOutOfRange { what: "style" }),
                    }
                };
            }
            kinds! {
                Title: TitleStyle, "titleStyle",
                Body: BodyStyle, "bodyStyle",
                Other: OtherStyle, "otherStyle",
            }?;
        }
        if doc.is_dirty() {
            let mut plan = RegistryPlan::new(&self.pkg);
            plan.stage_part(&self.pkg, &part, doc)?;
            self.pkg.apply(plan)?;
        }
        Ok(())
    }
}

fn missing(what: &str) -> Error {
    Error::UnsupportedContent(format!("master is missing {what}"))
}

fn set_level_size<P: ElementSpec>(
    style: &mut LensMut<'_, P>,
    level: u8,
    size: i32,
) -> Result<()>
where
    dml::Level1ParagraphProperties: ChildOf<P>,
    dml::Level2ParagraphProperties: ChildOf<P>,
    dml::Level3ParagraphProperties: ChildOf<P>,
    dml::Level4ParagraphProperties: ChildOf<P>,
    dml::Level5ParagraphProperties: ChildOf<P>,
    dml::Level6ParagraphProperties: ChildOf<P>,
    dml::Level7ParagraphProperties: ChildOf<P>,
    dml::Level8ParagraphProperties: ChildOf<P>,
    dml::Level9ParagraphProperties: ChildOf<P>,
{
    macro_rules! levels {
        ($($n:literal: $spec:ident),* $(,)?) => {
            match level {
                $($n => set_default_size::<_, dml::$spec>(style, size),)*
                _ => Err(Error::ValueOutOfRange { what: "level" }),
            }
        };
    }
    levels! {
        1: Level1ParagraphProperties,
        2: Level2ParagraphProperties,
        3: Level3ParagraphProperties,
        4: Level4ParagraphProperties,
        5: Level5ParagraphProperties,
        6: Level6ParagraphProperties,
        7: Level7ParagraphProperties,
        8: Level8ParagraphProperties,
        9: Level9ParagraphProperties,
    }
}

fn set_default_size<P: ElementSpec, L>(
    style: &mut LensMut<'_, P>,
    size: i32,
) -> Result<()>
where
    L: ChildOf<P>,
    dml::DefaultRunProperties: ChildOf<L>,
{
    let mut lvl = style.get_or_insert::<L>()?;
    let mut def = lvl.get_or_insert::<dml::DefaultRunProperties>()?;
    if def
        .node()
        .attr(dml::DefaultRunProperties::ATTR_SZ)
        .and_then(parse_i32)
        == Some(size)
    {
        return Ok(());
    }
    def.preserve_attribute_spelling();
    dml::DefaultRunPropertiesViewMut(def).set_font_size(size)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::assert_matches;
    use std::time::{Duration, UNIX_EPOCH};

    use ooxml_core::{Package, XmlDocument};

    use super::*;
    use crate::NewOptions;

    const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";

    fn xml(pkg: &Package, part: &str) -> String {
        String::from_utf8(pkg.read_part(part).unwrap()).unwrap()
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

    fn template() -> Vec<u8> {
        Presentation::new_with(NewOptions {
            created: UNIX_EPOCH + Duration::from_secs(1_794_822_645),
            slide_size: None,
        })
        .unwrap()
        .to_bytes()
        .unwrap()
    }

    /// `source` with the span of one `p:txStyles` descendant removed.
    fn without_element(source: &str, path: &[&str]) -> String {
        let doc = XmlDocument::parse(source.as_bytes()).unwrap();
        let mut node = doc.root();
        for local in path {
            node = node
                .elements()
                .find(|node| node.name().local() == *local)
                .unwrap();
        }
        let span = node.span().unwrap();
        format!("{}{}", &source[..span.start], &source[span.end()..])
    }

    fn remove_element(source: &str, open: &str, close: &str) -> String {
        let start = source.find(open).unwrap();
        let end = source.find(close).unwrap() + close.len();
        format!("{}{}", &source[..start], &source[end..])
    }

    #[test]
    fn updates_existing_defrpr_only() {
        let before = template();
        let pkg = Package::from_bytes(before.as_slice()).unwrap();
        let original = xml(&pkg, MASTER);
        assert!(original.contains(r#"<a:defRPr sz="2800" kern="1200">"#));
        let mut deck = Presentation::from_bytes(before).unwrap();
        deck.set_master_text_size(0, TextStyleKind::Body, 1, 3200)
            .unwrap();
        let after = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
        assert_other_parts(&pkg, &after, &[MASTER]);
        let output = xml(&after, MASTER);
        assert!(output.contains(r#"<a:defRPr sz="3200" kern="1200">"#));
        assert_eq!(
            without_element(&original, &["txStyles", "bodyStyle", "lvl1pPr", "defRPr"]),
            without_element(&output, &["txStyles", "bodyStyle", "lvl1pPr", "defRPr"])
        );
    }

    #[test]
    fn creates_missing_levels_in_schema_order() {
        let before = template();
        let pkg = Package::from_bytes(before.as_slice()).unwrap();
        let original = xml(&pkg, MASTER);
        assert!(!original.contains("<a:lvl2pPr"));
        let mut deck = Presentation::from_bytes(before).unwrap();
        deck.set_master_text_size(0, TextStyleKind::Body, 3, 2400)
            .unwrap();
        let output = xml(deck.package(), MASTER);
        let body = &output[output.find("<p:bodyStyle>").unwrap()..output.find("</p:bodyStyle>").unwrap()];
        let lvl1 = body.find("<a:lvl1pPr").unwrap();
        let lvl3 = body.find("<a:lvl3pPr").unwrap();
        assert!(lvl1 < lvl3);
        assert!(body.contains(r#"<a:lvl3pPr><a:defRPr sz="2400"/></a:lvl3pPr>"#));
        assert_eq!(
            original,
            without_element(&output, &["txStyles", "bodyStyle", "lvl3pPr"])
        );
        deck.set_master_text_size(0, TextStyleKind::Body, 2, 2800)
            .unwrap();
        let output = xml(deck.package(), MASTER);
        let body = &output[output.find("<p:bodyStyle>").unwrap()..output.find("</p:bodyStyle>").unwrap()];
        let lvl1 = body.find("<a:lvl1pPr").unwrap();
        let lvl2 = body.find("<a:lvl2pPr").unwrap();
        let lvl3 = body.find("<a:lvl3pPr").unwrap();
        assert!(lvl1 < lvl2 && lvl2 < lvl3);
        assert!(output.contains(r#"<a:lvl2pPr><a:defRPr sz="2800"/></a:lvl2pPr>"#));
    }

    #[test]
    fn creates_missing_defrpr_after_siblings() {
        let mut pkg = Package::from_bytes(template()).unwrap();
        let source = xml(&pkg, MASTER);
        let body_start = source.find("<p:bodyStyle>").unwrap();
        let body_end = source.find("</p:bodyStyle>").unwrap();
        let body = &source[body_start..body_end];
        let def_start = body.find("<a:defRPr").unwrap();
        let def_end = body.find("</a:defRPr>").unwrap() + "</a:defRPr>".len();
        let edited = format!("{}{}", &source[..body_start + def_start], &source[body_start + def_end..]);
        pkg.set_part(MASTER, edited.as_bytes().to_vec()).unwrap();
        let input = pkg.to_bytes().unwrap();
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        deck.set_master_text_size(0, TextStyleKind::Body, 1, 3200)
            .unwrap();
        let output = xml(deck.package(), MASTER);
        let body = &output[output.find("<p:bodyStyle>").unwrap()..output.find("</p:bodyStyle>").unwrap()];
        let lvl1 = &body[body.find("<a:lvl1pPr").unwrap()..body.find("</a:lvl1pPr>").unwrap()];
        assert!(lvl1.find("<a:buNone/>").unwrap() < lvl1.find("<a:defRPr sz=\"3200\"/>").unwrap());
        assert_eq!(
            edited,
            without_element(&output, &["txStyles", "bodyStyle", "lvl1pPr", "defRPr"])
        );
    }

    #[test]
    fn covers_title_and_other_styles() {
        let before = template();
        let pkg = Package::from_bytes(before.as_slice()).unwrap();
        let mut deck = Presentation::from_bytes(before).unwrap();
        deck.set_master_text_size(0, TextStyleKind::Title, 2, 3600)
            .unwrap();
        deck.set_master_text_size(0, TextStyleKind::Other, 1, 2000)
            .unwrap();
        let after = Package::from_bytes(deck.to_bytes().unwrap()).unwrap();
        assert_other_parts(&pkg, &after, &[MASTER]);
        let output = xml(&after, MASTER);
        assert!(output.contains(r#"<a:lvl2pPr><a:defRPr sz="3600"/></a:lvl2pPr>"#));
        let title = &output[output.find("<p:titleStyle>").unwrap()..output.find("</p:titleStyle>").unwrap()];
        assert!(title.contains("<a:lvl2pPr>"));
        let other = &output[output.find("<p:otherStyle>").unwrap()..output.find("</p:otherStyle>").unwrap()];
        assert!(other.contains(r#"<a:defRPr sz="2000" kern="1200">"#));
        assert!(!other.contains(r#"sz="1800""#));
    }

    #[test]
    fn same_value_plans_nothing() {
        let before = template();
        let mut deck = Presentation::from_bytes(before.clone()).unwrap();
        deck.set_master_text_size(0, TextStyleKind::Body, 1, 2800)
            .unwrap();
        deck.set_master_text_size(0, TextStyleKind::Title, 1, 4400)
            .unwrap();
        deck.set_master_text_size(0, TextStyleKind::Other, 1, 1800)
            .unwrap();
        assert_eq!(deck.to_bytes().unwrap(), before);
    }

    #[test]
    fn range_boundaries() {
        for (level, size) in [(1, 100), (9, 400_000)] {
            let mut deck = Presentation::from_bytes(template()).unwrap();
            deck.set_master_text_size(0, TextStyleKind::Body, level, size)
                .unwrap();
            assert!(xml(deck.package(), MASTER).contains(&format!(r#"sz="{size}""#)));
        }
        let before = template();
        for (level, size, what) in [
            (0, 3200, "level"),
            (10, 3200, "level"),
            (1, 99, "sz"),
            (1, 400_001, "sz"),
        ] {
            let mut deck = Presentation::from_bytes(before.clone()).unwrap();
            assert_matches!(
                deck.set_master_text_size(0, TextStyleKind::Body, level, size),
                Err(Error::ValueOutOfRange { what: w }) if w == what
            );
            assert_eq!(deck.to_bytes().unwrap(), before);
        }
    }

    #[test]
    fn refusals_leave_package_byte_identical() {
        let before = template();
        let mut deck = Presentation::from_bytes(before.clone()).unwrap();
        assert_matches!(
            deck.set_master_text_size(0, TextStyleKind::Notes, 1, 3200),
            Err(Error::ValueOutOfRange { what: "style" })
        );
        assert_matches!(
            deck.set_master_text_size(1, TextStyleKind::Body, 1, 3200),
            Err(Error::MasterIndexOutOfRange { index: 1 })
        );
        assert_eq!(deck.to_bytes().unwrap(), before);

        let mut pkg = Package::from_bytes(before.as_slice()).unwrap();
        let source = xml(&pkg, MASTER);
        pkg.set_part(
            MASTER,
            remove_element(&source, "<p:bodyStyle>", "</p:bodyStyle>").as_bytes().to_vec(),
        )
        .unwrap();
        let input = pkg.to_bytes().unwrap();
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.set_master_text_size(0, TextStyleKind::Body, 1, 3200),
            Err(Error::UnsupportedContent(message)) if message.contains("p:bodyStyle")
        );
        assert_eq!(deck.to_bytes().unwrap(), input);
        deck.set_master_text_size(0, TextStyleKind::Title, 1, 4300)
            .unwrap();
        assert!(xml(deck.package(), MASTER).contains(r#"sz="4300""#));

        let mut pkg = Package::from_bytes(before.as_slice()).unwrap();
        let source = xml(&pkg, MASTER);
        pkg.set_part(
            MASTER,
            remove_element(&source, "<p:txStyles>", "</p:txStyles>").as_bytes().to_vec(),
        )
        .unwrap();
        let input = pkg.to_bytes().unwrap();
        let mut deck = Presentation::from_bytes(input.clone()).unwrap();
        assert_matches!(
            deck.set_master_text_size(0, TextStyleKind::Body, 1, 3200),
            Err(Error::UnsupportedContent(message)) if message.contains("p:txStyles")
        );
        assert_eq!(deck.to_bytes().unwrap(), input);
    }
}

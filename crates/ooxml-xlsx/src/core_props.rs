//! `docProps/core.xml` for workbooks created from the template (ADR-0001
//! R2-m2 / R3-m1: regenerated wholesale and installed with `set_part`).
//!
//! The core/app text properties themselves live in `ooxml_core::doc_props`
//! (shared with pptx); this module keeps the xlsx error mapping, the
//! editability check, the `apply_registry_edit` apply path (so the
//! fault-injection hooks fire as before the move), and the xlsx-only
//! encodings (custom properties, `application_properties_xml`).

use std::time::{SystemTime, UNIX_EPOCH};

/// W3CDTF UTC timestamp, e.g. `2026-11-16T09:30:00Z`.
pub(crate) fn w3cdtf(t: SystemTime) -> String {
    let secs = match t.duration_since(UNIX_EPOCH) {
        Ok(duration) => i128::from(duration.as_secs()),
        Err(error) => {
            let duration = error.duration();
            -i128::from(duration.as_secs()) - i128::from(duration.subsec_nanos() != 0)
        }
    };
    w3cdtf_seconds(secs)
}

pub(crate) fn w3cdtf_seconds(secs: i128) -> String {
    let (days, rem) = (secs.div_euclid(86_400) as i64, secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

/// A fresh `core.xml`: created and modified set to `t`, no creator.
pub(crate) fn generate(t: SystemTime) -> Vec<u8> {
    let now = w3cdtf(t);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" \
         xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
         <dcterms:created xsi:type=\"dcterms:W3CDTF\">{now}</dcterms:created>\
         <dcterms:modified xsi:type=\"dcterms:W3CDTF\">{now}</dcterms:modified>\
         </cp:coreProperties>"
    )
    .into_bytes()
}

// Namespace and relationship URIs shared with `ooxml_core::doc_props` (which
// owns the core/app text properties); kept here for the property listing
// below, which matches elements by QName.
const CORE_NS: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const APP_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
const CORE_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
const APP_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";

use ooxml_core::{PartNameRequest, QName, RegistryPlan, Target, doc_props::CorePropertyUpdate};
use crate::{Error, Result, Workbook};

const CUSTOM_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties";
const CUSTOM_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties";
const CUSTOM_TYPE: &str = "application/vnd.openxmlformats-officedocument.custom-properties+xml";
const CUSTOM_PART: &str = "docProps/custom.xml";
const VARIANT_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";

impl Workbook {
    /// Reads a supported text property from the OPC core metadata.
    pub fn core_text_property(&mut self, key: &str) -> Result<Option<String>> {
        let Some(tag) = ooxml_core::doc_props::core_property_tag(key) else {
            return Err(unsupported_property(key));
        };
        Ok(ooxml_core::doc_props::core_text_property(&self.pkg, tag)?)
    }

    /// Updates a supported text property without rewriting the other metadata.
    pub fn set_core_text_property(&mut self, key: &str, value: &str) -> Result<()> {
        self.check_editable()?;
        if let Some((offset, ch)) = ooxml_core::value::first_invalid_xml_char(value) {
            return Err(ooxml_core::Error::InvalidXmlChar { ch, offset }.into());
        }
        let Some(tag) = ooxml_core::doc_props::core_property_tag(key) else {
            return Err(unsupported_property(key));
        };
        match ooxml_core::doc_props::plan_set_core_text_property(&self.pkg, tag, value)? {
            CorePropertyUpdate::SetPart { part, bytes } => self.pkg.set_part(&part, bytes)?,
            CorePropertyUpdate::CreatePart(plan) => self.apply_registry_edit(*plan, |_| Ok(()))?,
        }
        Ok(())
    }
}

impl Workbook {
    /// Reads a company or manager field from the application properties part.
    pub fn app_text_property(&self, key: &str) -> Result<Option<String>> {
        let Some(tag) = ooxml_core::doc_props::app_property_tag(key) else {
            return Err(unsupported_property(key));
        };
        Ok(ooxml_core::doc_props::app_text_property(&self.pkg, tag)?)
    }

    /// Updates an application property and preserves the other elements.
    pub fn set_app_text_property(&mut self, key: &str, value: &str) -> Result<()> {
        self.check_editable()?;
        if let Some((offset, ch)) = ooxml_core::value::first_invalid_xml_char(value) {
            return Err(ooxml_core::Error::InvalidXmlChar { ch, offset }.into());
        }
        let Some(tag) = ooxml_core::doc_props::app_property_tag(key) else {
            return Err(unsupported_property(key));
        };
        let plan = ooxml_core::doc_props::plan_set_app_text_property(&self.pkg, tag, value)?;
        self.apply_registry_edit(plan, |_| Ok(()))
    }
}

fn application_properties_xml(sheet_names: &[String]) -> Result<ooxml_core::XmlDocument> {
    use std::fmt::Write;

    let count = sheet_names.len();
    let mut xml = format!(concat!(
        r#"<Properties xmlns="{}" xmlns:vt="{}">"#,
        "<Application>ooxml-rs</Application>",
        r#"<HeadingPairs><vt:vector size="2" baseType="variant">"#,
        "<vt:variant><vt:lpstr>Worksheets</vt:lpstr></vt:variant>",
        "<vt:variant><vt:i4>{}</vt:i4></vt:variant></vt:vector></HeadingPairs>",
        r#"<TitlesOfParts><vt:vector size="{}" baseType="lpstr">"#,
    ), APP_NS, VARIANT_NS, count, count);
    for name in sheet_names {
        if let Some((offset, ch)) = ooxml_core::value::first_invalid_xml_char(name) {
            return Err(ooxml_core::Error::InvalidXmlChar { ch, offset }.into());
        }
        let name = quick_xml::escape::escape(name).replace('\r', "&#13;");
        write!(xml, "<vt:lpstr>{name}</vt:lpstr>").expect("string write");
    }
    xml.push_str("</vt:vector></TitlesOfParts></Properties>");
    Ok(ooxml_core::XmlDocument::parse(xml.as_bytes())?)
}

/// Encodes core, application and custom metadata for an OOXML package.
pub fn encode_document_properties(
    standard: &[(String, String)],
    custom: &[(String, String, String)],
    sheet_names: &[String],
) -> Result<[Option<String>; 3]> {
    let mut core = ooxml_core::doc_props::empty_core_document()?;
    let mut app = application_properties_xml(sheet_names)?;
    for (key, value) in standard {
        if let Some((offset, ch)) = ooxml_core::value::first_invalid_xml_char(value) {
            return Err(ooxml_core::Error::InvalidXmlChar { ch, offset }.into());
        }
        if let Some(tag) = ooxml_core::doc_props::app_property_tag(key) {
            ooxml_core::doc_props::set_app_field(&mut app, tag, value)?;
        } else if let Some(tag) = ooxml_core::doc_props::core_property_tag(key) {
            ooxml_core::doc_props::set_core_field(&mut core, tag, value)?;
        } else {
            return Err(unsupported_property(key));
        }
    }
    let custom = if custom.is_empty() {
        None
    } else {
        Some(custom_properties_xml(custom)?.serialize())
    };
    Ok([
        Some(core.serialize()),
        Some(app.serialize()),
        custom,
    ])
}

fn unsupported_property(key: &str) -> Error {
    Error::InvalidSetting { what: "core property".into(), reason: format!("unsupported property {key}") }
}

impl Workbook {
    fn add_metadata_part(&mut self, doc: ooxml_core::XmlDocument, preferred: &str, alternative: &str, content_type: &str, relationship: &str) -> Result<()> {
        let mut plan = RegistryPlan::new(&self.pkg);
        let name = if self.pkg.contains(preferred) {
            PartNameRequest::Numbered(alternative.into())
        } else {
            PartNameRequest::Exact(preferred.into())
        };
        let part = plan.add_part(&self.pkg, name, content_type, doc)?;
        plan.add_relationship(&self.pkg, None, relationship, Target::Part(part))?;
        self.apply_registry_edit(plan, |_| Ok(()))
    }

    /// Creates a custom property part with string, number, boolean and date values.
    /// Each entry contains a name, its VT type and the value. Filetime values
    /// use signed Unix seconds. Existing custom property parts are protected.
    pub fn add_custom_properties(&mut self, entries: &[(String, String, String)]) -> Result<()> {
        self.check_editable()?;
        if entries.is_empty() {
            return Ok(());
        }
        if self.pkg.package_relationships().by_type(CUSTOM_REL).next().is_some() {
            return Err(Error::invalid_argument(None, "custom properties already exist".into()));
        }
        let doc = custom_properties_xml(entries)?;
        self.add_metadata_part(doc, CUSTOM_PART, "docProps/custom{}.xml", CUSTOM_TYPE, CUSTOM_REL)
    }

    /// Reads scalar document properties with their XML value types.
    pub fn document_properties(&mut self) -> Vec<(String, String, String, String)> {
        package_document_properties(&mut self.pkg)
    }
}

fn custom_properties_xml(entries: &[(String, String, String)]) -> Result<ooxml_core::XmlDocument> {
    use std::fmt::Write;

    let mut xml = format!(r#"<Properties xmlns="{CUSTOM_NS}" xmlns:vt="{VARIANT_NS}">"#);
    let mut names = std::collections::HashSet::new();
    for (index, (name, kind, value)) in entries.iter().enumerate() {
        let bad = || Error::invalid_argument(None, format!("invalid custom property {name:?}"));
        if name.is_empty() || !names.insert(name) {
            return Err(bad());
        }
        let text = match kind.as_str() {
            "lpwstr" => crate::escape::encode(value).into_owned(),
            "i4" if value.parse::<i32>().is_ok() => value.clone(),
            "r8" if value.parse::<f64>().is_ok_and(f64::is_finite) => value.clone(),
            "bool" if matches!(value.as_str(), "true" | "false") => value.clone(),
            "filetime" => {
                let seconds = value.parse::<i64>().map_err(|_| bad())?;
                w3cdtf_seconds(i128::from(seconds))
            }
            _ => return Err(bad()),
        };
        let name = crate::escape::encode(name);
        let name = quick_xml::escape::escape(name)
            .replace('\t', "&#9;").replace('\n', "&#10;").replace('\r', "&#13;");
        let text = quick_xml::escape::escape(text).replace('\r', "&#13;");
        let pid = u32::try_from(index + 2).map_err(|_| Error::Malformed("too many custom properties".into()))?;
        write!(xml,
            r#"<property fmtid="{{D5CDD505-2E9C-101B-9397-08002B2CF9AE}}" pid="{pid}" name="{name}"><vt:{kind}>{text}</vt:{kind}></property>"#
        ).expect("string write");
    }
    xml.push_str("</Properties>");
    Ok(ooxml_core::XmlDocument::parse(xml.as_bytes())?)
}

pub(crate) fn heading_property_keys(label: &str) -> Option<(&'static str, &'static str)> {
    match label {
        "Worksheets" | "工作表" | "Листы" | "أوراق العمل" | "ワークシート" |
        "גליונות עבודה" | "Arbeitsblätter" | "Çalışma Sayfaları" | "Feuilles de calcul" |
        "Fogli di lavoro" | "Folhas de cálculo" | "Planilhas" | "Regneark" |
        "Hojas de cálculo" | "Werkbladen" => Some(("Worksheets", "SheetNames")),
        "Named Ranges" | "Rangos con nombre" | "名前付き一覧" |
        "Benannte Bereiche" | "Navngivne områder" => Some(("NamedRanges", "DefinedNames")),
        "Charts" | "Diagramme" => Some(("Chartsheets", "ChartNames")),
        _ => None,
    }
}

/// Reads OOXML package document properties independently of the workbook encoding.
pub fn package_document_properties(package: &mut ooxml_core::Package) -> Vec<(String, String, String, String)> {
    const FIELDS: &[(&str, &str, &str, &str)] = &[
        (CORE_NS, "category", "Category", "string"),
        (CORE_NS, "contentStatus", "ContentStatus", "string"),
        (CORE_NS, "keywords", "Keywords", "string"),
        (CORE_NS, "lastModifiedBy", "LastAuthor", "string"),
        (CORE_NS, "lastPrinted", "LastPrinted", "string"),
        (CORE_NS, "revision", "RevNumber", "string"),
        (CORE_NS, "version", "Version", "string"),
        (DC_NS, "creator", "Author", "string"),
        (DC_NS, "description", "Comments", "string"),
        (DC_NS, "identifier", "Identifier", "string"),
        (DC_NS, "language", "Language", "string"),
        (DC_NS, "subject", "Subject", "string"),
        (DC_NS, "title", "Title", "string"),
        ("http://purl.org/dc/terms/", "created", "CreatedDate", "date"),
        ("http://purl.org/dc/terms/", "modified", "ModifiedDate", "date"),
        (APP_NS, "Application", "Application", "string"),
        (APP_NS, "AppVersion", "AppVersion", "string"),
        (APP_NS, "Company", "Company", "string"),
        (APP_NS, "DocSecurity", "DocSecurity", "string"),
        (APP_NS, "Manager", "Manager", "string"),
    ];

    fn variant_vector(root: &ooxml_core::RawNode, name: &'static str) -> Vec<String> {
        root.elements().find(|node| node.is(QName::new(APP_NS, name)))
            .and_then(|node| node.elements().find(|n| n.is(QName::new(VARIANT_NS, "vector"))))
            .into_iter().flat_map(ooxml_core::RawNode::elements)
            .filter_map(|node| {
                if node.is(QName::new(VARIANT_NS, "variant")) {
                    Some(node.elements().next()?.text().into_owned())
                } else {
                    Some(node.text().into_owned())
                }
            }).collect()
    }

    let mut values = Vec::new();
    for (relationship, custom) in [(CORE_REL, false), (APP_REL, false), (CUSTOM_REL, true)] {
        let Some(part) = package.package_relationships().by_type(relationship).next()
            .and_then(|rel| package.package_relationships().resolve(rel)) else { continue };
        let Ok(doc) = package.xml_part(&part) else { continue };
        if relationship == APP_REL {
            for key in ["HyperlinksChanged", "SharedDoc", "LinksUpToDate", "ScaleCrop"] {
                let enabled = doc.root().elements().find(|node| node.is(QName::new(APP_NS, key)))
                    .is_some_and(|node| node.text() == "true");
                values.push(("standard".into(), key.into(), "bool".into(), enabled.to_string()));
            }
            let headings = variant_vector(doc.root(), "HeadingPairs");
            let titles = variant_vector(doc.root(), "TitlesOfParts");
            let mut offset = 0_usize;
            for pair in headings.as_chunks::<2>().0 {
                let Ok(count) = pair[1].parse::<usize>() else { break };
                let end = offset.saturating_add(count);
                let fields = heading_property_keys(&pair[0]);
                if let Some((count_key, list_key)) = fields && !titles.is_empty() {
                    values.push(("standard".into(), count_key.into(), "int".into(), count.to_string()));
                    values.push(("standard".into(), list_key.into(), "array".into(), String::new()));
                    for title in &titles[offset.min(titles.len())..end.min(titles.len())] {
                        values.push(("standard".into(), list_key.into(), "item".into(), title.clone()));
                    }
                }
                offset = end;
            }
        }
        for node in doc.root().elements() {
            if custom {
                let Some(name) = node.attr(QName::new("", "name")) else { continue };
                if !node.is(QName::new(CUSTOM_NS, "property")) { continue; }
                let Some(value) = node.elements().find(|n| n.name().ns() == VARIANT_NS) else { continue };
                let text = value.text();
                values.push(("custom".into(), crate::escape::decode(name).into_owned(),
                    value.name().local().into(), crate::escape::decode(&text).into_owned()));
            } else if let Some((_, _, key, kind)) = FIELDS.iter().find(|(ns, name, ..)| node.is(QName::new(ns, name))) {
                values.push(("standard".into(), (*key).into(), (*kind).into(), node.text().into_owned()));
            }
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn new_custom_properties_are_atomic() {
        let mut book = Workbook::new_at(UNIX_EPOCH).unwrap();
        let original = book.to_bytes().unwrap();
        let invalid = [("Bad".into(), "i4".into(), "not an integer".into())];
        let e = book.add_custom_properties(&invalid).unwrap_err();
        assert!(matches!(e, Error::InvalidArgument { .. }), "{e:?}");
        assert_eq!(e.cell(), None);
        assert_eq!(book.to_bytes().unwrap(), original);
        for bad in [
            vec![("".into(), "lpwstr".into(), "x".into())],
            vec![("A".into(), "lpwstr".into(), "x".into()), ("A".into(), "lpwstr".into(), "y".into())],
            vec![("A".into(), "nope".into(), "x".into())],
        ] {
            let e = book.add_custom_properties(&bad).unwrap_err();
            assert!(matches!(e, Error::InvalidArgument { .. }), "{e:?}");
            assert_eq!(book.to_bytes().unwrap(), original);
        }
        let input = [("A & B".into(), "lpwstr".into(), "a_x0041_ & b".into())];
        book.add_custom_properties(&input).unwrap();
        let saved = book.to_bytes().unwrap();
        let e = book.add_custom_properties(&input).unwrap_err();
        assert!(matches!(e, Error::InvalidArgument { .. }), "{e:?}");
        assert_eq!(e.cell(), None);
        assert_eq!(book.to_bytes().unwrap(), saved);
        let mut reopened = Workbook::from_bytes(saved).unwrap();
        assert!(reopened.document_properties().contains(&(
            "custom".into(), "A & B".into(), "lpwstr".into(), "a_x0041_ & b".into(),
        )));
    }

    #[test]
    fn dates() {
        assert_eq!(w3cdtf(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(w3cdtf(UNIX_EPOCH + Duration::from_secs(951_782_400)), "2000-02-29T00:00:00Z");
        assert_eq!(w3cdtf(UNIX_EPOCH + Duration::from_secs(1_794_822_645)), "2026-11-16T09:50:45Z");
        let x = generate(UNIX_EPOCH);
        ooxml_core::XmlDocument::parse(&x).unwrap();
    }

    /// The app write and both creation paths go through `apply_registry_edit`
    /// (as before the move to `ooxml_core::doc_props`), so the
    /// fault-injection hooks fire: `Registry` poisons, `StaleRegistryPlan`
    /// is an ordinary error without any change. The existing-core-part path
    /// keeps its direct `set_part` and consults no hook.
    #[cfg(feature = "fault-injection")]
    #[test]
    fn registry_hooks_fire_on_app_and_created_parts() {
        use crate::workbook::ApplyStep;

        // Existing app.xml: Registry poisons.
        let mut wb = Workbook::new_at(UNIX_EPOCH).unwrap();
        wb.inject_apply_failure(ApplyStep::Registry);
        std::assert_matches!(
            wb.set_app_text_property("company", "x"),
            Err(Error::Poisoned(_))
        );
        std::assert_matches!(wb.to_bytes(), Err(Error::Poisoned(_)));

        // Existing app.xml: a stale plan is an ordinary error; retry works.
        let mut wb = Workbook::new_at(UNIX_EPOCH).unwrap();
        let before = wb.to_bytes().unwrap();
        wb.inject_apply_failure(ApplyStep::StaleRegistryPlan);
        std::assert_matches!(
            wb.set_app_text_property("company", "x"),
            Err(Error::Core(ooxml_core::Error::RegistryRefused {
                reason: ooxml_core::RegistryRefusal::StalePlan,
                ..
            }))
        );
        assert!(wb.poisoned.is_none());
        assert_eq!(wb.to_bytes().unwrap(), before);
        wb.set_app_text_property("company", "retry").unwrap();
        assert_eq!(
            wb.app_text_property("company").unwrap().as_deref(),
            Some("retry")
        );

        // Missing app.xml / core.xml: creation goes through the same path.
        for (part, rel, key, set) in [
            (
                "docProps/app.xml",
                APP_REL,
                "company",
                Workbook::set_app_text_property as fn(&mut Workbook, &str, &str) -> Result<()>,
            ),
            (
                "docProps/core.xml",
                CORE_REL,
                "title",
                Workbook::set_core_text_property as fn(&mut Workbook, &str, &str) -> Result<()>,
            ),
        ] {
            let mut wb = Workbook::new_at(UNIX_EPOCH).unwrap();
            wb.pkg.remove_part(part, &[rel]).unwrap();
            let before = wb.to_bytes().unwrap();
            wb.inject_apply_failure(ApplyStep::StaleRegistryPlan);
            let Err(error) = set(&mut wb, key, "x") else {
                panic!("{part}: a stale plan must be refused");
            };
            std::assert_matches!(
                error,
                Error::Core(ooxml_core::Error::RegistryRefused {
                    reason: ooxml_core::RegistryRefusal::StalePlan,
                    ..
                })
            );
            assert!(wb.poisoned.is_none());
            assert_eq!(wb.to_bytes().unwrap(), before);
            set(&mut wb, key, "created").unwrap();
            let read = if part.ends_with("app.xml") {
                wb.app_text_property(key).unwrap()
            } else {
                wb.core_text_property(key).unwrap()
            };
            assert_eq!(read.as_deref(), Some("created"), "{part}");
        }

        // Existing core.xml keeps its direct set_part: no hook fires.
        let mut wb = Workbook::new_at(UNIX_EPOCH).unwrap();
        wb.inject_apply_failure(ApplyStep::StaleRegistryPlan);
        wb.set_core_text_property("title", "direct").unwrap();
        assert_eq!(
            wb.core_text_property("title").unwrap().as_deref(),
            Some("direct")
        );
        assert!(wb.fault.is_some(), "the hook was not consulted");
    }
}

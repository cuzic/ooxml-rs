//! Document properties and their Word field dependencies.

use std::collections::BTreeSet;

use ooxml_core::doc_props::{self, AppProperty, CoreProperty, CorePropertyUpdate};

use crate::fields::{FieldScan, MALFORMED, REVISED_INSTRUCTION};
use crate::{Document, Error, Result};

fn unknown(key: &str) -> Error {
    Error::InvalidValue { what: "document property", value: key.into() }
}

impl Document {
    /// Reads a core property, or None if absent. See [doc_props] for keys.
    pub fn core_text_property(&self, key: &str) -> Result<Option<String>> {
        let tag = CoreProperty::from_key(key).ok_or_else(|| unknown(key))?;
        Ok(doc_props::core_text_property(&self.pkg, tag)?)
    }

    /// Sets one core property, creating the part if absent. Dates are supplied
    /// verbatim. Fields displaying the property require [Self::enable_update_fields_on_open].
    pub fn set_core_text_property(&mut self, key: &str, value: &str) -> Result<()> {
        let tag = CoreProperty::from_key(key).ok_or_else(|| unknown(key))?;
        self.check_property(key, value)?;
        match doc_props::plan_set_core_text_property(&self.pkg, tag, value)? {
            CorePropertyUpdate::SetPart { part, bytes } => self.pkg.set_part(&part, bytes)?,
            CorePropertyUpdate::CreatePart(plan) => self.pkg.apply(*plan)?,
        }
        Ok(())
    }

    /// Reads company or manager, or None if absent.
    pub fn app_text_property(&self, key: &str) -> Result<Option<String>> {
        let tag = AppProperty::from_key(key).ok_or_else(|| unknown(key))?;
        Ok(doc_props::app_text_property(&self.pkg, tag)?)
    }

    /// Sets company or manager without updating statistics. Creates the part
    /// if absent. The same field gate applies as for [Self::set_core_text_property].
    pub fn set_app_text_property(&mut self, key: &str, value: &str) -> Result<()> {
        let tag = AppProperty::from_key(key).ok_or_else(|| unknown(key))?;
        self.check_property(key, value)?;
        let plan = doc_props::plan_set_app_text_property(&self.pkg, tag, value)?;
        Ok(self.pkg.apply(plan)?)
    }

    fn check_property(&self, key: &str, value: &str) -> Result<()> {
        if let Some((_, ch)) = ooxml_core::value::first_invalid_xml_char(value) {
            return Err(Error::InvalidXmlChar { ch });
        }
        if self.fields_opt_in {
            return Ok(());
        }
        // Word's built-in property names and INFO abbreviations differ
        // from the XML local names. FieldScan normalizes case and quoting.
        let aliases: &[&str] = match key {
            "creator" => &["AUTHOR"],
            "description" => &["COMMENTS"],
            "lastModifiedBy" => &["LASTSAVEDBY"],
            "revision" => &["REVNUM", "REVISIONNUMBER"],
            "created" => &["CREATEDATE", "CREATETIME"],
            "modified" => &["SAVEDATE", "LASTSAVEDTIME"],
            "lastPrinted" => &["PRINTDATE"],
            _ => &[],
        };
        let codes: BTreeSet<_> = self.stories()
            .flat_map(|story| FieldScan::scan(story.root))
            .filter(|code| {
                if matches!(code.as_str(), "INFO" | "DOCPROPERTY" | MALFORMED | REVISED_INSTRUCTION) {
                    return true;
                }
                let name = code.strip_prefix("INFO ")
                    .or_else(|| code.strip_prefix("DOCPROPERTY "))
                    .unwrap_or(code);
                let name = name.replace(' ', "");
                name.eq_ignore_ascii_case(key) || aliases.contains(&name.as_str())
            })
            .collect();
        if !codes.is_empty() {
            return Err(Error::StaleFieldRisk { codes: codes.into_iter().collect() });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_package::docx;
    use std::io::{Cursor, Read};

    #[test]
    fn creates_parts_and_preserves_siblings() -> Result<()> {
        let mut doc = Document::from_bytes(docx("<w:p/>", None))?;
        assert_eq!(doc.core_text_property("title")?, None);
        assert_eq!(doc.app_text_property("company")?, None);
        doc.set_core_text_property("created", "literal")?;
        doc.set_core_text_property("modified", "also literal")?;
        doc.set_core_text_property("title", "before")?;
        doc.set_app_text_property("company", "A & B")?;
        let before = String::from_utf8(doc.pkg.read_part("docProps/core.xml")?).unwrap();
        assert!(before.contains("before"));
        doc.set_core_text_property("title", "after")?;
        let bytes = doc.to_bytes()?;
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let mut read = |name: &str| {
            let mut xml = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
            xml
        };
        assert_eq!(read("docProps/core.xml"), before.replace("before", "after"));
        assert!(read("docProps/app.xml").contains("Company"));
        let rels = read("_rels/.rels");
        let types = read("[Content_Types].xml");
        for (part, kind) in [("core", "core-properties"), ("app", "extended-properties")] {
            let path = format!("docProps/{part}.xml");
            assert!(rels.contains(&path) && rels.contains(kind));
            assert!(types.contains(&path) && types.contains(&format!("{kind}+xml")));
        }
        let doc = Document::from_bytes(bytes)?;
        assert_eq!(doc.core_text_property("title")?.as_deref(), Some("after"));
        assert_eq!(doc.core_text_property("created")?.as_deref(), Some("literal"));
        assert_eq!(doc.core_text_property("modified")?.as_deref(), Some("also literal"));
        assert_eq!(doc.app_text_property("company")?.as_deref(), Some("A & B"));
        Ok(())
    }

    #[test]
    fn preserves_app_statistics() -> Result<()> {
        let mut doc = Document::from_bytes(docx("<w:p/>", None))?;
        doc.set_app_text_property("manager", "old")?;
        let part = "docProps/app.xml";
        let xml = String::from_utf8(doc.pkg.read_part(part)?).unwrap()
            .replace("</Properties>", "<Pages>42</Pages><Words>314</Words></Properties>");
        assert!(xml.contains("<Pages>"));
        doc.pkg.set_part(part, xml.as_bytes().to_vec())?;
        doc.set_app_text_property("manager", "new")?;
        assert_eq!(doc.pkg.read_part(part)?, xml.replace("old", "new").as_bytes());
        Ok(())
    }

    #[test]
    fn refusals() -> Result<()> {
        let input = docx("<w:p/>", None);
        let mut doc = Document::from_bytes(input.clone())?;
        for result in [
            doc.core_text_property("bad").map(drop),
            doc.app_text_property("bad").map(drop),
            doc.set_core_text_property("bad", "x"),
            doc.set_app_text_property("bad", "x"),
        ] {
            std::assert_matches!(result, Err(Error::InvalidValue { what: "document property", value }) if value == "bad");
            assert_eq!(doc.to_bytes()?, input);
        }
        for result in [
            doc.set_core_text_property("title", "x\0"),
            doc.set_app_text_property("manager", "x\0"),
        ] {
            std::assert_matches!(result, Err(Error::InvalidXmlChar { ch: '\0' }));
            assert_eq!(doc.to_bytes()?, input);
        }
        Ok(())
    }

    #[test]
    fn property_fields() -> Result<()> {
        for (key, field) in [
            ("title", "TITLE"), ("creator", "AUTHOR"), ("subject", "SUBJECT"),
            ("keywords", "KEYWORDS"), ("description", "COMMENTS"),
            ("lastModifiedBy", "LASTSAVEDBY"), ("revision", "REVNUM"),
            ("creator", "DOCPROPERTY Author"), ("description", "INFO Comments"),
            ("company", "DOCPROPERTY &quot;Company&quot;"), ("manager", "INFO Manager"),
        ] {
            let header = format!("<w:p><w:fldSimple w:instr='{field}'/></w:p>");
            let input = docx("<w:p/>", Some(&header));
            let mut doc = Document::from_bytes(input.clone())?;
            let set = if matches!(key, "company" | "manager") {
                Document::set_app_text_property
            } else {
                Document::set_core_text_property
            };
            let expected = crate::fields::field_key(&field.replace("&quot;", "\""));
            std::assert_matches!(
                set(&mut doc, key, "new"),
                Err(Error::StaleFieldRisk { codes }) if codes == [expected]
            );
            assert_eq!(doc.to_bytes()?, input);
            doc.set_core_text_property("category", "unrelated")?;
            doc.enable_update_fields_on_open()?;
            set(&mut doc, key, "new")?;
        }
        Ok(())
    }
}

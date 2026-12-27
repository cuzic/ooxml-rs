//! Document properties (`docProps/core.xml`, `docProps/app.xml`).
//!
//! The same text properties xlsx offers, with the same keys, on the shared
//! `ooxml_core::doc_props` implementation (ADR-0012 post-acceptance note
//! "document properties"): the foundation for `title` / `subject` / `author`
//! / `company` / `revision`. Only the written element changes, so the
//! `app.xml` counts of ADR-0012 §7 (`Slides`, `Notes`, `HiddenSlides`) are
//! preserved; a missing part is created with its relationship and content
//! type. Every refusal happens before the package changes.

use crate::Presentation;
use crate::error::{Error, Result};
use ooxml_core::doc_props::CorePropertyUpdate;

impl Presentation {
    /// Reads a core text property (`docProps/core.xml`).
    ///
    /// Keys: `creator`, `title`, `subject`, `description`, `identifier`,
    /// `language`, `keywords`, `category`, `lastModifiedBy`, `revision`,
    /// `version`, `contentStatus`, `contentType`, `created`, `modified`,
    /// `lastPrinted`. Returns `None` when the part or the element is absent.
    /// An unknown key is [`Error::UnsupportedContent`].
    pub fn core_text_property(&self, key: &str) -> Result<Option<String>> {
        let Some(tag) = ooxml_core::doc_props::CoreProperty::from_key(key) else {
            return Err(unsupported_property(key));
        };
        Ok(ooxml_core::doc_props::core_text_property(&self.pkg, tag)?)
    }

    /// Sets a core text property (same keys as
    /// [`Self::core_text_property`]), creating `docProps/core.xml` with its
    /// relationship and content type when the package has none. Only the
    /// property's own element changes.
    ///
    /// An unknown key is [`Error::UnsupportedContent`]; a value with a
    /// character XML 1.0 cannot hold is [`Error::Core`] with
    /// [`ooxml_core::Error::InvalidXmlChar`]. Either refusal leaves the
    /// package byte-identical.
    pub fn set_core_text_property(&mut self, key: &str, value: &str) -> Result<()> {
        let Some(tag) = ooxml_core::doc_props::CoreProperty::from_key(key) else {
            return Err(unsupported_property(key));
        };
        match ooxml_core::doc_props::plan_set_core_text_property(&self.pkg, tag, value)? {
            CorePropertyUpdate::SetPart { part, bytes } => self.pkg.set_part(&part, bytes)?,
            CorePropertyUpdate::CreatePart(plan) => self.pkg.apply(*plan)?,
        }
        Ok(())
    }

    /// Reads an app text property (`docProps/app.xml`): `company`,
    /// `manager`. Returns `None` when the part or the element is absent. An
    /// unknown key is [`Error::UnsupportedContent`].
    pub fn app_text_property(&self, key: &str) -> Result<Option<String>> {
        let Some(tag) = ooxml_core::doc_props::AppProperty::from_key(key) else {
            return Err(unsupported_property(key));
        };
        Ok(ooxml_core::doc_props::app_text_property(&self.pkg, tag)?)
    }

    /// Sets an app text property (same keys as [`Self::app_text_property`]),
    /// creating `docProps/app.xml` with its relationship and content type
    /// when the package has none. Only the property's own element changes;
    /// the `Slides`/`Notes`/`HiddenSlides` counts stay as they are.
    ///
    /// An unknown key is [`Error::UnsupportedContent`]; a value with a
    /// character XML 1.0 cannot hold is [`Error::Core`] with
    /// [`ooxml_core::Error::InvalidXmlChar`]. Either refusal leaves the
    /// package byte-identical.
    pub fn set_app_text_property(&mut self, key: &str, value: &str) -> Result<()> {
        let Some(tag) = ooxml_core::doc_props::AppProperty::from_key(key) else {
            return Err(unsupported_property(key));
        };
        let plan = ooxml_core::doc_props::plan_set_app_text_property(&self.pkg, tag, value)?;
        Ok(self.pkg.apply(plan)?)
    }
}

fn unsupported_property(key: &str) -> Error {
    Error::UnsupportedContent(format!("document property {key:?}"))
}

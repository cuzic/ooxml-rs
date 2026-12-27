//! OPC document properties shared by every format (`docProps/core.xml`,
//! `docProps/app.xml`; ADR-0001 note "shared document properties").
//!
//! Moved from `ooxml-xlsx` (`core_props.rs`) so that pptx (ADR-0012 note)
//! offers the same text properties with the same keys:
//!
//! - core (`dc:`/`cp:`/`dcterms:`): `creator`, `title`, `subject`,
//!   `description`, `identifier`, `language`, `keywords`, `category`,
//!   `lastModifiedBy`, `revision`, `version`, `contentStatus`, `contentType`,
//!   `created`, `modified`, `lastPrinted`;
//! - app: `company`, `manager`.
//!
//! Keys are resolved with [`CoreProperty::from_key`] / [`AppProperty::from_key`]
//! (the single key tables; `None` means unsupported) and the resolved tag
//! drives the reads and writes, so each format maps an unknown key to its
//! own error while the element handling stays shared. Writes are planned,
//! not applied: [`plan_set_core_text_property`] returns replacement bytes
//! or a creation plan, [`plan_set_app_text_property`] a plan, and the
//! caller installs it through its own path (xlsx's `apply_registry_edit`,
//! so its hooks fire). A write touches only its own element: the other
//! elements of the part (pptx `Slides`/`Notes`/`HiddenSlides` included)
//! keep their spans. Every refusal happens before the package changes, so
//! `Err` leaves the package byte-identical.

use crate::{
    ChildOf, Content, ElementSpec, Error, NsDecl, Package, PartNameRequest, QName, RegistryPlan,
    Result, SimpleType, Target, XmlDocument,
};

const CORE_NS: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";
const TERMS_NS: &str = "http://purl.org/dc/terms/";
const CORE_PART: &str = "docProps/core.xml";
const CORE_TYPE: &str = "application/vnd.openxmlformats-package.core-properties+xml";
const CORE_REL: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
const EMPTY_CORE: &[u8] = b"<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\"/>";

const APP_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
const APP_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";
const APP_TYPE: &str = "application/vnd.openxmlformats-officedocument.extended-properties+xml";
const APP_PART: &str = "docProps/app.xml";
const EMPTY_APP: &[u8] = br#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"/>"#;

enum CoreProperties {}
enum ExtendedProperties {}

macro_rules! text_properties {
    ($($field:ident: $ns:ident, $prefix:literal, $name:literal;)+) => {
        impl ElementSpec for CoreProperties {
            const QNAME: QName = QName::new(CORE_NS, "coreProperties");
            const SDK_NAME: &'static str = "CoreProperties";
            const ATTRS: &'static [crate::AttrSpec] = &[];
            const CONTENT: Content = Content::Slots(&[crate::Slot {
                names: &[$($field::QNAME,)+],
                wildcard: None,
                max_each: Some(1),
                max_total: None,
            }]);
        }

        $(
            enum $field {}
            impl ElementSpec for $field {
                const QNAME: QName = QName::new($ns, $name);
                const SDK_NAME: &'static str = $name;
                const ATTRS: &'static [crate::AttrSpec] = &[];
                const CONTENT: Content = Content::Text(SimpleType::String);
            }
            impl ChildOf<CoreProperties> for $field {}
        )+

        /// A supported core text property.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum CoreProperty {
            $($field,)+
        }

        impl CoreProperty {
            /// Resolves a case-sensitive key from the module's core list.
            pub fn from_key(key: &str) -> Option<Self> {
                match key {
                    $($name => Some(Self::$field),)+
                    _ => None,
                }
            }

            fn qname(self) -> QName {
                match self {
                    $(Self::$field => $field::QNAME,)+
                }
            }
        }

        fn set_core_field(doc: &mut XmlDocument, tag: CoreProperty, value: &str) -> Result<()> {
            if let Some((offset, ch)) = crate::value::first_invalid_xml_char(value) {
                core::hint::cold_path();
                return Err(Error::InvalidXmlChar { ch, offset });
            }
            let mut root = doc.lens_mut::<CoreProperties>()?;
            match tag {
                $(
                    CoreProperty::$field => {
                        let mut field = if root.node().elements().any(|node| node.is($field::QNAME)) {
                            root.child_mut::<$field>().expect("property found")
                        } else {
                            root.insert_by_with_ns::<$field>(|_, _| false, &[NsDecl::new($prefix, $ns)])?
                        };
                        if $ns == TERMS_NS {
                            let terms = field.ensure_namespace_prefix(NsDecl::new("dcterms", TERMS_NS))?;
                            field.ensure_namespace_prefix(NsDecl::new("xsi", XSI_NS))?;
                            field.set_attr(QName::new(XSI_NS, "type"), &format!("{terms}:W3CDTF"))?;
                        }
                        field.set_text(value)?;
                    }
                )+
            }
            Ok(())
        }
    };
}

text_properties! {
    Creator: DC_NS, "dc", "creator";
    Title: DC_NS, "dc", "title";
    Subject: DC_NS, "dc", "subject";
    Description: DC_NS, "dc", "description";
    Identifier: DC_NS, "dc", "identifier";
    Language: DC_NS, "dc", "language";
    Keywords: CORE_NS, "cp", "keywords";
    Category: CORE_NS, "cp", "category";
    LastModifiedBy: CORE_NS, "cp", "lastModifiedBy";
    Revision: CORE_NS, "cp", "revision";
    Version: CORE_NS, "cp", "version";
    ContentStatus: CORE_NS, "cp", "contentStatus";
    ContentType: CORE_NS, "cp", "contentType";
    Created: TERMS_NS, "dcterms", "created";
    Modified: TERMS_NS, "dcterms", "modified";
    LastPrinted: CORE_NS, "cp", "lastPrinted";
}

impl ElementSpec for ExtendedProperties {
    const QNAME: QName = QName::new(APP_NS, "Properties");
    const SDK_NAME: &'static str = "ExtendedProperties";
    const ATTRS: &'static [crate::AttrSpec] = &[];
    const CONTENT: Content = Content::Slots(&[crate::Slot {
        names: &[Company::QNAME, Manager::QNAME],
        wildcard: Some(crate::Wildcard::Any),
        max_each: Some(1),
        max_total: None,
    }]);
}

macro_rules! app_property {
    ($name:ident, $tag:literal) => {
        enum $name {}
        impl ElementSpec for $name {
            const QNAME: QName = QName::new(APP_NS, $tag);
            const SDK_NAME: &'static str = $tag;
            const ATTRS: &'static [crate::AttrSpec] = &[];
            const CONTENT: Content = Content::Text(SimpleType::String);
        }
        impl ChildOf<ExtendedProperties> for $name {}
    };
}

app_property!(Company, "Company");
app_property!(Manager, "Manager");

/// A supported extended text property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppProperty {
    Company,
    Manager,
}

impl AppProperty {
    /// Resolves the case-sensitive keys `company` and `manager`.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "company" => Some(Self::Company),
            "manager" => Some(Self::Manager),
            _ => None,
        }
    }

    fn qname(self) -> QName {
        match self {
            Self::Company => Company::QNAME,
            Self::Manager => Manager::QNAME,
        }
    }
}

fn set_app_field(doc: &mut XmlDocument, tag: AppProperty, value: &str) -> Result<()> {
    if let Some((offset, ch)) = crate::value::first_invalid_xml_char(value) {
        core::hint::cold_path();
        return Err(Error::InvalidXmlChar { ch, offset });
    }
    let mut root = doc.lens_mut::<ExtendedProperties>()?;
    match tag {
        AppProperty::Company => root.get_or_insert::<Company>()?.set_text(value)?,
        AppProperty::Manager => root.get_or_insert::<Manager>()?.set_text(value)?,
    }
    Ok(())
}

/// Builds fresh core and app XML in input order, retaining the format's
/// initial app metadata and mapping unsupported keys to its own error.
pub fn encode_standard_properties<E: From<Error>>(
    standard: &[(String, String)],
    mut app: XmlDocument,
    unsupported: impl Fn(&str) -> E,
) -> std::result::Result<[String; 2], E> {
    let mut core = XmlDocument::parse(EMPTY_CORE)?;
    for (key, value) in standard {
        if let Some(tag) = AppProperty::from_key(key) {
            set_app_field(&mut app, tag, value)?;
        } else if let Some(tag) = CoreProperty::from_key(key) {
            set_core_field(&mut core, tag, value)?;
        } else {
            // Invalid values take precedence even for unsupported keys.
            if let Some((offset, ch)) = crate::value::first_invalid_xml_char(value) {
                return Err(Error::InvalidXmlChar { ch, offset }.into());
            }
            return Err(unsupported(key));
        }
    }
    Ok([core.serialize(), app.serialize()])
}

/// The `core.xml` part named by the package relationships, if any.
fn core_properties_part(pkg: &Package) -> Option<String> {
    property_part(pkg, CORE_REL)
}

/// The `app.xml` part named by the package relationships, if any.
fn app_properties_part(pkg: &Package) -> Option<String> {
    property_part(pkg, APP_REL)
}

fn property_part(pkg: &Package, relationship: &str) -> Option<String> {
    let rels = pkg.package_relationships();
    rels.resolve(rels.by_type(relationship).next()?)
}

/// Reads one core text property (`None` when the part or the element is
/// absent).
pub fn core_text_property(pkg: &Package, tag: CoreProperty) -> Result<Option<String>> {
    let Some(part) = core_properties_part(pkg) else {
        return Ok(None);
    };
    let doc = XmlDocument::parse(&pkg.read_part(&part)?)?;
    let root = doc.lens::<CoreProperties>()?;
    Ok(root
        .raw()
        .elements()
        .find(|node| node.is(tag.qname()))
        .map(|node| node.text().into_owned()))
}

/// Reads one app text property (`None` when the part or the element is
/// absent).
pub fn app_text_property(pkg: &Package, tag: AppProperty) -> Result<Option<String>> {
    let Some(part) = app_properties_part(pkg) else {
        return Ok(None);
    };
    let doc = XmlDocument::parse(&pkg.read_part(&part)?)?;
    let root = doc.lens::<ExtendedProperties>()?;
    Ok(root
        .raw()
        .elements()
        .find(|node| node.is(tag.qname()))
        .map(|node| node.text().into_owned()))
}

/// A prepared core-property write: replacement bytes for an existing
/// part, or a creation plan for a missing one. The caller installs it —
/// [`Package::set_part`] for [`CorePropertyUpdate::SetPart`],
/// [`Package::apply`] for [`CorePropertyUpdate::CreatePart`] (through the
/// format's own registry-edit path when it has one, so its hooks fire).
pub enum CorePropertyUpdate {
    /// The part exists: its new bytes.
    SetPart {
        /// The part to replace.
        part: String,
        /// The serialized tree.
        bytes: Vec<u8>,
    },
    /// The part is missing: adds it with its relationship and content type.
    CreatePart(Box<RegistryPlan>),
}

/// Prepares the write of one core text property without changing the
/// package. Only the property's own element changes.
pub fn plan_set_core_text_property(
    pkg: &Package,
    tag: CoreProperty,
    value: &str,
) -> Result<CorePropertyUpdate> {
    let part = core_properties_part(pkg);
    let source = part
        .as_deref()
        .map(|part| pkg.read_part(part))
        .transpose()?;
    let mut doc = XmlDocument::parse(source.as_deref().unwrap_or(EMPTY_CORE))?;
    set_core_field(&mut doc, tag, value)?;
    if let Some(part) = part {
        Ok(CorePropertyUpdate::SetPart {
            part,
            bytes: doc.serialize().into_bytes(),
        })
    } else {
        let mut plan = RegistryPlan::new(pkg);
        plan_add_metadata_part(
            &mut plan,
            pkg,
            doc,
            CORE_PART,
            "docProps/core{}.xml",
            CORE_TYPE,
            CORE_REL,
        )?;
        Ok(CorePropertyUpdate::CreatePart(Box::new(plan)))
    }
}

/// Plans the write of one app text property without changing the package:
/// a staged edit for an existing part, an added part with its relationship
/// and content type for a missing one. Only the property's own element
/// changes.
pub fn plan_set_app_text_property(
    pkg: &Package,
    tag: AppProperty,
    value: &str,
) -> Result<RegistryPlan> {
    let part = app_properties_part(pkg);
    let source = part
        .as_deref()
        .map(|part| pkg.read_part(part))
        .transpose()?;
    let mut doc = XmlDocument::parse(source.as_deref().unwrap_or(EMPTY_APP))?;
    set_app_field(&mut doc, tag, value)?;
    let mut plan = RegistryPlan::new(pkg);
    if let Some(part) = part {
        plan.stage_part(pkg, &part, doc)?;
    } else {
        plan_add_metadata_part(&mut plan, pkg, doc, APP_PART, "docProps/app{}.xml", APP_TYPE, APP_REL)?;
    }
    Ok(plan)
}

fn plan_add_metadata_part(
    plan: &mut RegistryPlan,
    pkg: &Package,
    doc: XmlDocument,
    preferred: &str,
    alternative: &str,
    content_type: &str,
    relationship: &str,
) -> Result<()> {
    let name = if pkg.contains(preferred) {
        PartNameRequest::Numbered(alternative.into())
    } else {
        PartNameRequest::Exact(preferred.into())
    };
    let part = plan.add_part(pkg, name, content_type, doc)?;
    plan.add_relationship(pkg, None, relationship, Target::Part(part))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_tables_accept_the_documented_keys_only() {
        for key in [
            "creator",
            "title",
            "subject",
            "description",
            "identifier",
            "language",
            "keywords",
            "category",
            "lastModifiedBy",
            "revision",
            "version",
            "contentStatus",
            "contentType",
            "created",
            "modified",
            "lastPrinted",
        ] {
            assert!(CoreProperty::from_key(key).is_some(), "{key}");
        }
        for key in ["company", "manager"] {
            assert!(AppProperty::from_key(key).is_some(), "{key}");
        }
        for key in [
            "",
            "Title",
            "TITLE",
            "author",
            "Company",
            "COMPANY",
            "slides",
            "author\r\n",
        ] {
            assert!(CoreProperty::from_key(key).is_none(), "{key}");
            assert!(AppProperty::from_key(key).is_none(), "{key}");
        }
        assert!(CoreProperty::from_key("company").is_none());
        assert!(AppProperty::from_key("title").is_none());
    }

    #[test]
    fn setting_a_core_field_twice_keeps_one_element() {
        let mut doc = XmlDocument::parse(EMPTY_CORE).unwrap();
        let tag = CoreProperty::from_key("title").unwrap();
        set_core_field(&mut doc, tag, "one").unwrap();
        set_core_field(&mut doc, tag, "two").unwrap();
        let reopened = XmlDocument::parse(doc.serialize().as_bytes()).unwrap();
        let mut values = reopened
            .root()
            .elements()
            .filter(|node| node.is(tag.qname()))
            .map(|node| node.text());
        assert_eq!(values.next().as_deref(), Some("two"));
        assert!(
            values.next().is_none(),
            "a second title element was inserted"
        );
    }

    #[test]
    fn setting_an_app_field_twice_keeps_one_element() {
        let mut doc = XmlDocument::parse(EMPTY_APP).unwrap();
        let tag = AppProperty::from_key("company").unwrap();
        set_app_field(&mut doc, tag, "one").unwrap();
        set_app_field(&mut doc, tag, "two").unwrap();
        let reopened = XmlDocument::parse(doc.serialize().as_bytes()).unwrap();
        let mut values = reopened
            .root()
            .elements()
            .filter(|node| node.is(tag.qname()))
            .map(|node| node.text());
        assert_eq!(values.next().as_deref(), Some("two"));
        assert!(
            values.next().is_none(),
            "a second Company element was inserted"
        );
    }

    #[test]
    fn encoded_properties_use_their_own_part_and_namespace() {
        let [core, app] = encode_standard_properties(
            &[("created".into(), "date".into()), ("manager".into(), "Ada".into())],
            XmlDocument::parse(EMPTY_APP).unwrap(),
            |_| -> Error { panic!("supported key") },
        )
        .unwrap();
        for (xml, name, value) in [
            (core, Created::QNAME, "date"),
            (app, Manager::QNAME, "Ada"),
        ] {
            let doc = XmlDocument::parse(xml.as_bytes()).unwrap();
            let node = doc.root().elements().find(|node| node.is(name)).unwrap();
            assert_eq!(node.text(), value);
        }
    }
}

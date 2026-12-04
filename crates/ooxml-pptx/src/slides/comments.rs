//! Modern PowerPoint comment edits (ADR-0019).

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use ooxml_core::value::is_xml_char;
use ooxml_core::{ElementSpec, NsDecl};

use super::*;
use crate::read::{self, ShapeKind};

const AUTHORS_REL: &str = "http://schemas.microsoft.com/office/2018/10/relationships/authors";
const AUTHORS_CT: &str = "application/vnd.ms-powerpoint.authors+xml";
pub(super) const COMMENTS_CT: &str = "application/vnd.ms-powerpoint.comments+xml";
const COMMENT_EXT: &str = "{6950BFC3-D8DA-4A85-94F7-54DA5524770B}";
const CREATION_EXT: &str = "{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}";
const SHAPE_CREATION_EXT: &str = "{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}";
const A16_NS: &str = "http://schemas.microsoft.com/office/drawing/2014/main";
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// Where a modern comment is attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentAnchor {
    Slide,
    Shape(u32),
}

/// The identity used to find a stored comment author.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthorIdentity {
    Local,
    Account {
        user_id: String,
        provider_id: String,
    },
}

/// Author information used when creating a comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentAuthor {
    pub name: String,
    pub identity: AuthorIdentity,
    pub initials: Option<String>,
}

/// A new thread's author, text, optional creation time and language.
#[derive(Clone, Debug)]
pub struct NewComment {
    pub author: CommentAuthor,
    pub text: String,
    pub created: Option<SystemTime>,
    pub lang: Option<String>,
}

/// A braced, uppercase PowerPoint comment GUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CommentId(String);

impl CommentId {
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.strip_circumfix('{', '}').unwrap_or(value);
        (value.len() == 36
            && value.bytes().enumerate().all(|(index, byte)| {
                if matches!(index, 8 | 13 | 18 | 23) {
                    byte == b'-'
                } else {
                    byte.is_ascii_hexdigit()
                }
            }))
        .then(|| Self(format!("{{{}}}", value.to_ascii_uppercase())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for CommentId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommentPart {
    Authors,
    Threads,
}

impl CommentPart {
    fn from_content_type(content_type: Option<&str>) -> Option<Self> {
        match content_type {
            Some(AUTHORS_CT) => Some(Self::Authors),
            Some(COMMENTS_CT) => Some(Self::Threads),
            _ => None,
        }
    }

    fn error(self, part: &str, reason: impl Into<String>) -> Error {
        let part = part.to_owned();
        let reason = reason.into();
        match self {
            Self::Authors => Error::AuthorsPartNotEditable { part, reason },
            Self::Threads => Error::CommentPartNotEditable { part, reason },
        }
    }

    fn list(self) -> &'static str {
        match self {
            Self::Authors => "authorLst",
            Self::Threads => "cmLst",
        }
    }

    fn child(self) -> &'static str {
        match self {
            Self::Authors => "author",
            Self::Threads => "cm",
        }
    }

    fn read(self, pkg: &mut ooxml_core::Package, part: &str) -> Result<XmlDocument> {
        pkg.xml_part(part)
            .cloned()
            .map_err(|e| self.error(part, e.to_string()))
    }

    fn editable(
        self,
        pkg: &mut ooxml_core::Package,
        part: &str,
        source: &str,
    ) -> Result<XmlDocument> {
        if Self::from_content_type(pkg.content_type(part)) != Some(self) {
            return Err(self.error(part, "unexpected content type"));
        }
        let incoming = pkg.incoming_relationships(part)?;
        if !matches!(&incoming[..], [edge] if edge.source.as_deref() == Some(source)) {
            return Err(self.error(part, "ambiguous part ownership"));
        }
        let doc = self.read(pkg, part)?;
        let root = doc.root();
        if !root.is(q(P188_NS, self.list()))
            || root
                .elements()
                .any(|node| !node.is(q(P188_NS, self.child())))
        {
            return Err(self.error(part, "unexpected list root or child"));
        }
        let mut alternate_content = false;
        walk(root, &mut |node| {
            alternate_content |= node.is(q(MC_NS, "AlternateContent"))
        });
        if alternate_content {
            return Err(self.error(part, "AlternateContent in list"));
        }
        Ok(doc)
    }
}

fn child(node: &RawNode, name: QName) -> Option<&RawNode> {
    node.elements().find(|element| element.is(name))
}

fn attr<'a>(node: &'a RawNode, name: &'static str) -> Option<&'a str> {
    node.attr(q("", name))
}

fn extension<'a>(
    node: &'a RawNode,
    ns: &'static str,
    uri: &'a str,
) -> impl Iterator<Item = &'a RawNode> {
    node.elements()
        .filter(move |element| element.is(q(ns, "extLst")))
        .flat_map(RawNode::elements)
        .filter(move |element| element.is(q(ns, "ext")) && attr(element, "uri") == Some(uri))
}

fn slide_creation_id(root: &RawNode) -> Result<Option<u32>> {
    let unsupported = || Error::UnsupportedContent("invalid slide p14:creationId extension".into());
    let candidates: Vec<_> = root
        .elements()
        .filter(|n| n.is(q(P_NS, "cSld")))
        .flat_map(|data| extension(data, P_NS, CREATION_EXT))
        .collect();
    let mut count = 0;
    walk(root, &mut |node| {
        count += usize::from(node.is(pml::CreationId::QNAME))
    });
    match (candidates.as_slice(), count) {
        ([], 0) => Ok(None),
        ([ext], 1) => child(ext, pml::CreationId::QNAME)
            .and_then(|node| attr(node, "val"))
            .filter(|value| value.trim().bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|value| value.trim().parse().ok())
            .map(Some)
            .ok_or_else(unsupported),
        _ => Err(unsupported()),
    }
}

fn insert_creation_id(doc: &mut XmlDocument, id: u32) -> Result<()> {
    let mut slide = doc.lens_mut::<pml::Slide>()?;
    let mut data = slide
        .child_mut::<pml::CommonSlideData>()
        .ok_or_else(|| Error::UnsupportedContent("missing p:cSld".into()))?;
    let mut list = data.get_or_insert::<pml::CommonSlideDataExtensionList>()?;
    let mut ext = list.insert::<pml::CommonSlideDataExtension>()?;
    ext.set_attr(q("", "uri"), CREATION_EXT)?;
    let mut creation = ext.insert_with_ns::<pml::CreationId>(&[NsDecl::new("p14", P14_NS)])?;
    ooxml_core::value::with_u32(id, |value| {
        creation.set_attr(pml::CreationId::ATTR_VAL, value)
    })?;
    Ok(())
}

fn anchor_xml(
    doc: &XmlDocument,
    anchor: CommentAnchor,
    slide_id: u32,
    creation_id: u32,
) -> Result<String> {
    let CommentAnchor::Shape(id) = anchor else {
        return Ok(format!(
            "<pc:sldMkLst xmlns:pc=\"{PC_NS}\"><pc:docMk/><pc:sldMk cId=\"{creation_id}\" sldId=\"{slide_id}\"/></pc:sldMkLst>"
        ));
    };
    let slide = format!(
        "<pc:docMk xmlns:pc=\"{PC_NS}\"/><pc:sldMk xmlns:pc=\"{PC_NS}\" cId=\"{creation_id}\" sldId=\"{slide_id}\"/>"
    );
    let shape = read::find_by_id(read::shapes_of(doc), id)?.ok_or(Error::ShapeNotFound)?;
    let kind = match shape.kind {
        ShapeKind::Shape => "spMk",
        ShapeKind::Group => "grpSpMk",
        ShapeKind::Table | ShapeKind::GraphicFrame { .. } => "graphicFrameMk",
        ShapeKind::Picture => "picMk",
        ShapeKind::Connector => "cxnSpMk",
        ShapeKind::AlternateContent => return Err(Error::InsideAlternateContent),
        _ => {
            return Err(Error::UnsupportedCommentAnchor(
                shape.node.name().local().into(),
            ));
        }
    };
    let path = shape.path();
    for depth in 3..=path.0.len() {
        let node =
            crate::write::node_at(doc.root(), &path.0[..depth]).ok_or(Error::InvalidShapeId)?;
        read::raw_shape_id(node).ok_or(Error::InvalidShapeId)?;
    }
    let creation = read::c_nv_pr(shape.node)
        .into_iter()
        .flat_map(|properties| extension(properties, A_NS, SHAPE_CREATION_EXT))
        .find_map(|node| child(node, q(A16_NS, "creationId")))
        .and_then(|node| attr(node, "id"))
        .map_or_default(|value| format!(" creationId=\"{}\"", escape_attr(value)));
    Ok(format!(
        "<ac:deMkLst xmlns:ac=\"{AC_NS}\">{slide}<ac:{kind} id=\"{id}\"{creation}/></ac:deMkLst>"
    ))
}

fn escape_attr(value: &str) -> String {
    xml_escape(value)
        .replace('\t', "&#9;")
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
}

fn root_declarations(
    kind: CommentPart,
    part: &str,
    root: &RawNode,
    prefixes: &[(&'static str, &str)],
) -> Result<String> {
    let mut result = String::new();
    for &(prefix, uri) in prefixes {
        match root.attr(q(XMLNS, prefix)) {
            Some(bound) if bound == uri => {}
            Some(_) => {
                return Err(kind.error(part, format!("conflicting namespace prefix {prefix}")));
            }
            None => write!(result, " xmlns:{prefix}=\"{uri}\"").unwrap(),
        }
    }
    Ok(result)
}

/// Inserts a fixed-form element at the end of a validated list, preserving
/// its original spelling, including any aliases on the existing root.
fn append_xml(
    doc: &XmlDocument,
    fragment: &str,
    options: &ooxml_core::ParseOptions,
) -> Result<XmlDocument> {
    let xml = doc.serialize();
    let parsed = XmlDocument::parse_with(xml.as_bytes(), options)?;
    let root = parsed.root();
    let span = root.span().expect("parsed root has a span");
    let mut output = xml;
    if let Some((close, _)) = span.close {
        output.insert_str(close, fragment);
    } else {
        let name = root.name();
        let close = name.prefix().map_or_else(
            || name.local().to_owned(),
            |p| format!("{p}:{}", name.local()),
        );
        output.replace_range(
            span.open_end - 2..span.open_end,
            &format!(">{fragment}</{close}>"),
        );
    }
    Ok(XmlDocument::parse_with(output.as_bytes(), options)?)
}

fn new_list(
    kind: CommentPart,
    fragment: &str,
    options: &ooxml_core::ParseOptions,
) -> Result<XmlDocument> {
    let list = kind.list();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<p188:{list} xmlns:a=\"{A_NS}\" xmlns:r=\"{R_NS}\" xmlns:p188=\"{P188_NS}\">{fragment}</p188:{list}>"
    );
    Ok(XmlDocument::parse_with(xml.as_bytes(), options)?)
}

fn target(
    pkg: &ooxml_core::Package,
    source: &str,
    rel_type: &str,
    kind: CommentPart,
) -> Result<Option<String>> {
    let rels = pkg.relationships(source)?;
    let mut matches = rels.by_type(rel_type);
    let Some(rel) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(kind.error(source, "multiple relationships"));
    }
    rels.resolve(rel)
        .map(Some)
        .ok_or_else(|| kind.error(source, "invalid relationship target"))
}

fn normalized_id(value: &str) -> String {
    CommentId::parse(value).map_or_else(|| value.to_ascii_uppercase(), |id| id.0)
}

fn scan_ids(pkg: &mut ooxml_core::Package, skip_unreadable: bool) -> Result<HashSet<String>> {
    let parts: Vec<_> = pkg
        .part_names()
        .filter_map(|part| {
            Some((
                part.to_owned(),
                CommentPart::from_content_type(pkg.content_type(part))?,
            ))
        })
        .collect();
    let mut ids = HashSet::new();
    for (part, kind) in parts {
        let doc = match pkg.xml_part(&part) {
            Ok(doc) => doc,
            Err(_) if skip_unreadable => continue,
            Err(_) => return Err(kind.error(&part, format!("id scan: {part} does not parse"))),
        };
        walk(doc.root(), &mut |node| {
            if ["cm", "reply", "author"]
                .iter()
                .any(|name| node.is(q(P188_NS, name)))
                && let Some(id) = attr(node, "id")
            {
                ids.insert(normalized_id(id));
            }
        });
    }
    Ok(ids)
}

pub(super) fn reserve_ids_before_delete(pkg: &mut ooxml_core::Package) -> HashSet<String> {
    scan_ids(pkg, true).expect("unreadable parts are skipped")
}

fn allocate_id(
    ids: &mut HashSet<String>,
    random: &mut impl FnMut(&mut [u8; 16]) -> Result<()>,
) -> Result<CommentId> {
    for _ in 0..32 {
        let mut bytes = [0; 16];
        random(&mut bytes)?;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let mut id = String::from("{");
        for (index, byte) in bytes.iter().enumerate() {
            if matches!(index, 4 | 6 | 8 | 10) {
                id.push('-');
            }
            write!(id, "{byte:02X}").unwrap();
        }
        id.push('}');
        if ids.insert(id.clone()) {
            return Ok(CommentId(id));
        }
    }
    Err(Error::Random("32 colliding draws".into()))
}

fn timestamp(time: SystemTime) -> Result<String> {
    let duration = time
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::InvalidCommentTime)?;
    if duration.as_secs() >= 253_402_300_800 {
        return Err(Error::InvalidCommentTime);
    }
    let utc = crate::new_deck::w3cdtf(time);
    Ok(format!(
        "{}.{:03}",
        &utc[..utc.len() - 1],
        duration.subsec_millis()
    ))
}

fn body(text: &str, lang: &str) -> Result<String> {
    if text.is_empty() {
        return Err(Error::EmptyCommentText);
    }
    let mut subtags = lang.split('-');
    let primary = subtags.next().expect("split always has a first item");
    if !(2..=8).contains(&primary.len())
        || !primary.bytes().all(|b| b.is_ascii_alphabetic())
        || subtags.any(|tag| {
            !(1..=8).contains(&tag.len()) || !tag.bytes().all(|b| b.is_ascii_alphanumeric())
        })
    {
        return Err(Error::InvalidCommentLang);
    }
    let mut xml = String::from("<p188:txBody><a:bodyPr/><a:lstStyle/>");
    for lines in crate::text::body_lines(text)? {
        xml.push_str("<a:p>");
        if lines.len() == 1 && lines[0].is_empty() {
            write!(xml, "<a:endParaRPr lang=\"{lang}\"/>").unwrap();
        } else {
            for (index, line) in lines.iter().enumerate() {
                if index != 0 {
                    xml.push_str("<a:br/>");
                }
                if !line.is_empty() {
                    write!(
                        xml,
                        "<a:r><a:rPr lang=\"{lang}\"/><a:t>{}</a:t></a:r>",
                        xml_escape(line).replace('>', "&gt;")
                    )
                    .unwrap();
                }
            }
        }
        xml.push_str("</a:p>");
    }
    xml.push_str("</p188:txBody>");
    Ok(xml)
}

impl CommentAuthor {
    fn identity_fields(&self) -> Result<(&str, &str)> {
        let (user, provider) = match &self.identity {
            AuthorIdentity::Local => (self.name.as_str(), "None"),
            AuthorIdentity::Account { provider_id, .. } if provider_id == "None" => {
                return Err(Error::InvalidCommentAuthor {
                    reason: "account provider is None".into(),
                });
            }
            AuthorIdentity::Account {
                user_id,
                provider_id,
            } => (user_id.as_str(), provider_id.as_str()),
        };
        for (field, value) in [
            ("name", self.name.as_str()),
            ("userId", user),
            ("providerId", provider),
        ] {
            if value.is_empty() || !value.chars().all(is_xml_char) {
                return Err(Error::InvalidCommentAuthor {
                    reason: format!("invalid {field}"),
                });
            }
        }
        if self.initials.as_ref().is_some_and(|initials| {
            initials.is_empty()
                || initials
                    .chars()
                    .any(|ch| !is_xml_char(ch) || ch.is_whitespace())
        }) {
            return Err(Error::InvalidCommentAuthor {
                reason: "invalid initials".into(),
            });
        }
        Ok((user, provider))
    }

    fn default_initials(&self) -> String {
        let mut words = self.name.split_whitespace();
        let first = words.next().and_then(|word| word.chars().next());
        let last = words.last().and_then(|word| word.chars().next());
        first
            .into_iter()
            .chain(last)
            .flat_map(char::to_uppercase)
            .collect()
    }
}

fn stage_author(
    pkg: &mut ooxml_core::Package,
    plan: &mut RegistryPlan,
    main: &str,
    author: &CommentAuthor,
    mut next_id: impl FnMut() -> Result<CommentId>,
) -> Result<String> {
    let (user, provider) = author.identity_fields()?;
    let kind = CommentPart::Authors;
    let part = target(pkg, main, AUTHORS_REL, kind)?;
    let doc = part
        .as_deref()
        .map(|part| kind.editable(pkg, part, main))
        .transpose()?;
    let mut declarations = String::new();
    if let Some((part, doc)) = part.as_deref().zip(doc.as_ref()) {
        declarations = root_declarations(kind, part, doc.root(), &[("p188", P188_NS)])?;
        let mut ids = HashSet::new();
        let mut matched = None;
        for entry in doc.root().elements() {
            let id = attr(entry, "id");
            if id.is_some_and(|id| !ids.insert(normalized_id(id))) {
                return Err(kind.error(part, "duplicate author id"));
            }
            let same_identity = attr(entry, "providerId") == Some(provider)
                && if provider == "None" {
                    attr(entry, "name") == Some(&author.name)
                } else {
                    attr(entry, "userId") == Some(user)
                };
            if same_identity && matched.is_none() {
                matched = Some(
                    id.filter(|id| CommentId::parse(id).is_some())
                        .ok_or_else(|| kind.error(part, "matching author has invalid id")),
                );
            }
        }
        if let Some(id) = matched {
            return id.map(str::to_owned);
        }
    }
    let id = next_id()?;
    let initials = author
        .initials
        .clone()
        .unwrap_or_else(|| author.default_initials());
    let initials = if initials.is_empty() {
        String::new()
    } else {
        format!(" initials=\"{}\"", escape_attr(&initials))
    };
    let fragment = format!(
        "<p188:author{declarations} id=\"{id}\" name=\"{}\"{initials} userId=\"{}\" providerId=\"{}\"/>",
        escape_attr(&author.name),
        escape_attr(user),
        escape_attr(provider)
    );
    if let Some((part, doc)) = part.zip(doc) {
        plan.stage_part(
            pkg,
            &part,
            append_xml(&doc, &fragment, &pkg.parse_options())?,
        )?;
    } else {
        let part = plan.add_part(
            pkg,
            PartNameRequest::Exact("ppt/authors.xml".into()),
            AUTHORS_CT,
            new_list(kind, &fragment, &pkg.parse_options())?,
        )?;
        plan.add_relationship(pkg, Some(main), AUTHORS_REL, Target::Part(part))?;
    }
    Ok(id.0)
}

impl crate::Presentation {
    fn check_comment_write(&self) -> Result<()> {
        let mut slides: BTreeSet<_> = self
            .slides
            .iter()
            .filter_map(|slide| slide.part.as_deref())
            .collect();
        slides.extend(
            self.pkg
                .part_names()
                .filter(|part| self.pkg.content_type(part) == Some(CT_SLIDE)),
        );
        let mut unreadable = None;
        for part in slides {
            match self.pkg.relationships(part) {
                Ok(rels) if rels.by_type(REL_COMMENTS).next().is_some() => {
                    return Err(Error::LegacyCommentsInDeck);
                }
                Err(error) if unreadable.is_none() => unreadable = Some(error),
                _ => {}
            }
        }
        if let Some(error) = unreadable {
            return Err(error.into());
        }
        Ok(())
    }

    /// Adds a modern comment to a slide (zero-based index) or a drawing element.
    ///
    /// The comment, author registration and slide changes are committed in one
    /// transaction. A deck containing a legacy comments relationship is refused.
    pub fn add_comment(
        &mut self,
        slide: usize,
        anchor: CommentAnchor,
        comment: NewComment,
    ) -> Result<CommentId> {
        self.add_comment_with_random(slide, anchor, comment, |bytes| {
            getrandom::fill(bytes).map_err(|error| Error::Random(error.to_string()))
        })
    }

    fn add_comment_with_random(
        &mut self,
        index: usize,
        anchor: CommentAnchor,
        comment: NewComment,
        mut random: impl FnMut(&mut [u8; 16]) -> Result<()>,
    ) -> Result<CommentId> {
        self.check_comment_write()?;
        let source = self.slide_part(index)?;
        let slide_id = self.slides[index].slide_id;
        let body = body(&comment.text, comment.lang.as_deref().unwrap_or("en-US"))?;
        let created = timestamp(comment.created.unwrap_or_else(SystemTime::now))?;
        let mut slide = self.tree(&source)?.clone();
        let kind = CommentPart::Threads;
        let part = target(&self.pkg, &source, MODERN_COMMENTS_REL, kind)?;
        let existing = part
            .as_deref()
            .map(|part| kind.editable(&mut self.pkg, part, &source))
            .transpose()?;
        let (c_id, insert_id) = match slide_creation_id(slide.root())? {
            Some(id) => (id, false),
            None if existing.is_some() => {
                return Err(Error::UnsupportedContent(
                    "missing slide p14:creationId for existing comments part".into(),
                ));
            }
            None => (
                self.max_creation_id()?
                    .checked_add(1)
                    .ok_or(Error::CreationIdsExhausted)?,
                true,
            ),
        };
        let anchor = anchor_xml(&slide, anchor, slide_id, c_id)?;
        let mut ids = scan_ids(&mut self.pkg, false)?;
        ids.extend(self.comment_ids.iter().cloned());
        let mut plan = RegistryPlan::new(&self.pkg);
        let author_id = stage_author(
            &mut self.pkg,
            &mut plan,
            &self.main,
            &comment.author,
            || allocate_id(&mut ids, &mut random),
        )?;
        let id = allocate_id(&mut ids, &mut random)?;
        let declarations = if let Some((part, doc)) = part.as_deref().zip(existing.as_ref()) {
            root_declarations(
                kind,
                part,
                doc.root(),
                &[("p188", P188_NS), ("a", A_NS), ("ac", AC_NS), ("pc", PC_NS)],
            )?
        } else {
            String::new()
        };
        let fragment = format!(
            "<p188:cm{declarations} id=\"{id}\" authorId=\"{author_id}\" created=\"{created}\">{anchor}{body}</p188:cm>"
        );
        if let Some((part, existing)) = part.zip(existing) {
            plan.stage_part(
                &self.pkg,
                &part,
                append_xml(&existing, &fragment, &self.pkg.parse_options())?,
            )?;
        } else {
            if extension(slide.root(), P_NS, COMMENT_EXT).next().is_some() {
                return Err(kind.error(&source, "comment extension without a relationship"));
            }
            if insert_id {
                insert_creation_id(&mut slide, c_id)?;
            }
            let part = plan.add_part(
                &self.pkg,
                PartNameRequest::Exact(format!(
                    "ppt/comments/modernComment_{slide_id:X}_{c_id:X}.xml"
                )),
                COMMENTS_CT,
                new_list(kind, &fragment, &self.pkg.parse_options())?,
            )?;
            let rid = plan.add_relationship(
                &self.pkg,
                Some(&source),
                MODERN_COMMENTS_REL,
                Target::Part(part),
            )?;
            let r_binding = child(slide.root(), pml::SlideExtensionList::QNAME)
                .and_then(|list| list.attr(q(XMLNS, "r")))
                .or_else(|| slide.root().attr(q(XMLNS, "r")));
            let mut declarations = vec![NsDecl::new("p188", P188_NS)];
            if r_binding != Some(R_NS) {
                declarations.push(NsDecl::new("r", R_NS));
            }
            let mut root = slide.lens_mut::<pml::Slide>()?;
            let mut list = root.get_or_insert::<pml::SlideExtensionList>()?;
            let mut ext = list.insert::<pml::SlideExtension>()?;
            ext.set_attr(q("", "uri"), COMMENT_EXT)?;
            let mut rel = ext.insert_with_ns::<pml::CommentRelationship>(&declarations)?;
            rel.set_attr(q(R_NS, "id"), &rid)?;
            plan.stage_part(&self.pkg, &source, slide)?;
        }
        self.finish(plan)?;
        self.comment_ids = ids;
        Ok(id)
    }
}

/// One editable thread or reply, located by raw child indices.
struct LocatedComment {
    source: String,
    part: String,
    rid: String,
    doc: XmlDocument,
    thread: usize,
    reply: Option<(usize, usize)>,
}

fn at(node: &RawNode, index: usize) -> &RawNode {
    match &node.children()[index] {
        ooxml_core::RawItem::Element(child) => child,
        _ => unreachable!("index came from indexed_elements"),
    }
}

impl LocatedComment {
    fn thread(&self) -> &RawNode {
        at(self.doc.root(), self.thread)
    }

    fn target(&self) -> &RawNode {
        self.reply.map_or_else(
            || self.thread(),
            |(list, reply)| at(at(self.thread(), list), reply),
        )
    }

    fn check_order(&self) -> Result<()> {
        // The SDK lowers the choice of anchors as Unsupported. Check the
        // cardinality and order explicitly, including the anchorless LO form.
        let valid_thread = in_order(self.thread(), |node| {
            Some(match (node.name().ns(), node.name().local()) {
                (
                    AC_NS,
                    "deMkLst" | "gridColMkLst" | "tcMkLst" | "trMkLst" | "txBodyMkLst" | "txMkLst",
                )
                | (PC_NS, "sldLayoutMkLst" | "sldMasterMkLst" | "sldMkLst")
                | (P188_NS, "unknownAnchor") => 0,
                (P188_NS, "pos") => 1,
                (P188_NS, "replyLst") => 2,
                (P188_NS, "txBody") => 3,
                (P188_NS, "extLst") => 4,
                _ => return None,
            })
        });
        let valid_reply = self.reply.is_none()
            || in_order(self.target(), |node| {
                match (node.name().ns(), node.name().local()) {
                    (P188_NS, "txBody") => Some(0),
                    (P188_NS, "extLst") => Some(1),
                    _ => None,
                }
            });
        let valid_list = child(self.thread(), q(P188_NS, "replyLst"))
            .is_none_or(|list| list.elements().all(|node| node.is(q(P188_NS, "reply"))));
        if !valid_thread || !valid_reply || !valid_list {
            return Err(CommentPart::Threads.error(&self.part, "unexpected comment child or order"));
        }
        Ok(())
    }

    fn check_open(&self, id: &CommentId) -> Result<()> {
        if attr(self.thread(), "status") == Some("closed") {
            let thread_id = attr(self.thread(), "id").unwrap_or(id.as_str());
            return Err(Error::CommentClosed {
                id: normalized_id(thread_id),
            });
        }
        self.check_order()
    }
}

fn in_order(node: &RawNode, mut rank: impl FnMut(&RawNode) -> Option<u8>) -> bool {
    let mut next = 0;
    node.elements().all(|child| match rank(child) {
        Some(i) if i >= next => {
            next = i + 1;
            true
        }
        _ => false,
    })
}

fn missing_comment(id: &CommentId) -> Error {
    Error::CommentNotFound { id: id.0.clone() }
}

fn match_comment_id(node: &RawNode, id: &CommentId) -> bool {
    attr(node, "id").is_some_and(|value| normalized_id(value) == id.as_str())
}

/// A comment body without fields, mentions, links, or other embedded content.
fn is_plain_body(body: &RawNode) -> bool {
    let mut has_link = false;
    walk(body, &mut |node| {
        has_link |= node.name().ns() == A_NS
            && matches!(node.name().local(), "hlinkClick" | "hlinkMouseOver");
    });
    !has_link
        && in_order_prefix_of_body(body)
        && body
            .elements()
            .all(|node| match (node.name().ns(), node.name().local()) {
                (A_NS, "bodyPr" | "lstStyle") => true,
                (A_NS, "p") => {
                    node.elements()
                        .all(|item| match (item.name().ns(), item.name().local()) {
                            (A_NS, "pPr" | "br" | "endParaRPr") => true,
                            (A_NS, "r") => {
                                in_order(item, |child| {
                                    match (child.name().ns(), child.name().local()) {
                                        (A_NS, "rPr") if child.elements().next().is_none() => {
                                            Some(0)
                                        }
                                        (A_NS, "t") if child.elements().next().is_none() => Some(1),
                                        _ => None,
                                    }
                                }) && child(item, q(A_NS, "t")).is_some()
                            }
                            _ => false,
                        })
                }
                _ => false,
            })
}

fn in_order_prefix_of_body(body: &RawNode) -> bool {
    let mut next = 0;
    body.elements().all(|node| {
        let rank = match (node.name().ns(), node.name().local()) {
            (A_NS, "bodyPr") => 0,
            (A_NS, "lstStyle") => 1,
            _ => 2,
        };
        if rank < next {
            return false;
        }
        next = (rank + 1).min(2);
        true
    })
}

fn span_range(node: &RawNode) -> std::ops::Range<usize> {
    let span = node.span().expect("freshly parsed element has a span");
    span.start..span.end()
}

/// Inserts XML as the last child of an element in a fresh parse.
fn append_child_xml(xml: &mut String, node: &RawNode, fragment: &str) {
    let span = node.span().expect("freshly parsed element has a span");
    if let Some((close, _)) = span.close {
        xml.insert_str(close, fragment);
    } else {
        xml.replace_range(
            span.open_end - 2..span.open_end,
            &format!(">{fragment}</{}>", node.name().display()),
        );
    }
}

fn namespace_declarations(xml: &mut String, node: &RawNode) {
    for attr in node
        .attrs()
        .iter()
        .filter(|attr| attr.name().ns() == XMLNS && attr.name().prefix().is_some())
    {
        write!(
            xml,
            " {}=\"{}\"",
            attr.name().display(),
            escape_attr(attr.value())
        )
        .unwrap();
    }
}

// The rPr can use a namespace declared by its old paragraph or run. Carry
// these two local scopes over, and write inserted DrawingML using a binding
// on the inserted paragraph/run themselves.
fn replacement_paragraphs(
    doc: &XmlDocument,
    body: Option<&RawNode>,
    lines: Vec<Vec<String>>,
) -> String {
    let first = body
        .into_iter()
        .flat_map(|body| body.elements().filter(|node| node.is(q(A_NS, "p"))))
        .find_map(|para| child(para, q(A_NS, "r")).map(|run| (para, run)));
    let mut xml = String::new();
    for line in lines {
        write!(xml, "<p xmlns=\"{A_NS}\"").unwrap();
        if let Some((para, _)) = first {
            namespace_declarations(&mut xml, para);
        }
        xml.push('>');
        for (index, segment) in line.into_iter().enumerate() {
            if index != 0 {
                xml.push_str("<br/>");
            }
            if !segment.is_empty() {
                xml.push_str("<r");
                if let Some((_, run)) = first {
                    namespace_declarations(&mut xml, run);
                }
                xml.push('>');
                if let Some((_, run)) = first
                    && let Some(format) = child(run, q(A_NS, "rPr"))
                {
                    // An unprefixed rPr already had DrawingML as its default
                    // namespace, whether defined here or inherited.
                    xml.push_str(&doc.source()[span_range(format)]);
                }
                write!(
                    xml,
                    "<t xmlns=\"{A_NS}\">{}</t></r>",
                    xml_escape(&segment).replace('>', "&gt;")
                )
                .unwrap();
            }
        }
        xml.push_str("</p>");
    }
    xml
}

fn is_ordinary_whitespace(item: &ooxml_core::RawItem) -> bool {
    matches!(item, ooxml_core::RawItem::Text(t) if t.is_whitespace() && !t.is_cdata())
}

fn drop_comment_rel_for(doc: &mut XmlDocument, part: &str, rid: &str) -> Result<bool> {
    let mut root = doc.lens_mut::<pml::Slide>()?;
    let Some(list_index) = root
        .node()
        .indexed_elements()
        .find(|(_, node)| node.is(pml::SlideExtensionList::QNAME))
        .map(|(index, _)| index)
    else {
        return Ok(false);
    };
    let mut list = root
        .child_mut::<pml::SlideExtensionList>()
        .expect("located extension list");
    let mut indexes = Vec::new();
    for (index, ext) in list.node().indexed_elements().filter(|(_, node)| {
        node.is(pml::SlideExtension::QNAME)
            && attr(node, "uri").is_some_and(|uri| uri.eq_ignore_ascii_case(COMMENT_EXT))
    }) {
        if ext.elements().any(|rel| {
            rel.is(pml::CommentRelationship::QNAME) && rel.attr(q(R_NS, "id")) == Some(rid)
        }) {
            let content = ext.children().iter().filter(|item| !is_ordinary_whitespace(item));
            if content.count() != 1 {
                return Err(
                    CommentPart::Threads.error(part, "comment extension contains other children")
                );
            }
            indexes.push(index);
        }
    }
    if indexes.is_empty() {
        return Ok(false);
    }
    for index in indexes.into_iter().rev() {
        list.remove_at(index);
    }
    if list.node().children().iter().all(is_ordinary_whitespace) {
        root.remove_at(list_index);
    }
    Ok(true)
}

impl crate::Presentation {
    fn locate_comment(
        &mut self,
        slide: usize,
        id: &CommentId,
        thread_only: bool,
    ) -> Result<LocatedComment> {
        self.check_comment_write()?;
        let source = self.slide_part(slide)?;
        let rels = self.pkg.relationships(&source)?;
        let kind = CommentPart::Threads;
        let edges: Vec<_> = rels
            .by_type(MODERN_COMMENTS_REL)
            .map(|edge| {
                let part = rels
                    .resolve(edge)
                    .ok_or_else(|| kind.error(&source, "invalid relationship target"))?;
                Ok((edge.id.clone(), part))
            })
            .collect::<Result<_>>()?;
        let mut found = None;
        for (rid, part) in edges {
            let doc = kind.editable(&mut self.pkg, &part, &source)?;
            // Byte splices below use spans for the current part, including
            // any earlier write in this presentation session.
            let doc = if doc.is_dirty() {
                XmlDocument::parse_with(doc.serialize().as_bytes(), &self.pkg.parse_options())?
            } else {
                doc
            };
            let mut location = None;
            for (thread_index, thread) in doc.root().indexed_elements() {
                let mut remember = |reply| -> Result<()> {
                    if found.is_some() || location.replace((thread_index, reply)).is_some() {
                        return Err(kind.error(&part, "ambiguous comment id"));
                    }
                    Ok(())
                };
                if match_comment_id(thread, id) {
                    remember(None)?;
                }
                for (list_index, list) in thread
                    .indexed_elements()
                    .filter(|(_, node)| node.is(q(P188_NS, "replyLst")))
                {
                    for (reply_index, _) in list.indexed_elements().filter(|(_, node)| {
                        node.is(q(P188_NS, "reply")) && match_comment_id(node, id)
                    }) {
                        remember(Some((list_index, reply_index)))?;
                    }
                }
            }
            if let Some((thread, reply)) = location {
                found = Some(LocatedComment {
                    source: source.clone(),
                    part,
                    rid,
                    doc,
                    thread,
                    reply,
                });
            }
        }
        let found = found
            .filter(|found| !thread_only || found.reply.is_none())
            .ok_or_else(|| missing_comment(id))?;
        found.check_open(id)?;
        Ok(found)
    }

    /// Appends a reply to the identified modern thread on a zero-based slide.
    pub fn reply_to_comment(
        &mut self,
        slide: usize,
        thread: &CommentId,
        comment: NewComment,
    ) -> Result<CommentId> {
        self.reply_to_comment_with_random(slide, thread, comment, |bytes| {
            getrandom::fill(bytes).map_err(|error| Error::Random(error.to_string()))
        })
    }

    fn reply_to_comment_with_random(
        &mut self,
        slide: usize,
        thread: &CommentId,
        comment: NewComment,
        mut random: impl FnMut(&mut [u8; 16]) -> Result<()>,
    ) -> Result<CommentId> {
        let target = self.locate_comment(slide, thread, true)?;
        let body = body(&comment.text, comment.lang.as_deref().unwrap_or("en-US"))?;
        let created = timestamp(comment.created.unwrap_or_else(SystemTime::now))?;
        let kind = CommentPart::Threads;
        let prefixes = &[("p188", P188_NS), ("a", A_NS)];
        root_declarations(kind, &target.part, target.doc.root(), prefixes)?;
        let thread = target.thread();
        root_declarations(kind, &target.part, thread, prefixes)?;
        let list = child(thread, q(P188_NS, "replyLst"));
        if let Some(list) = list {
            root_declarations(kind, &target.part, list, prefixes)?;
        }

        let mut ids = scan_ids(&mut self.pkg, false)?;
        ids.extend(self.comment_ids.iter().cloned());
        let mut plan = RegistryPlan::new(&self.pkg);
        let author = stage_author(
            &mut self.pkg,
            &mut plan,
            &self.main,
            &comment.author,
            || allocate_id(&mut ids, &mut random),
        )?;
        let id = allocate_id(&mut ids, &mut random)?;
        let reply = format!(
            "<p188:reply xmlns:p188=\"{P188_NS}\" xmlns:a=\"{A_NS}\" id=\"{id}\" authorId=\"{author}\" created=\"{created}\">{body}</p188:reply>"
        );
        let mut xml = target.doc.source().to_owned();
        if let Some(list) = list {
            append_child_xml(&mut xml, list, &reply);
        } else {
            let fragment =
                format!("<p188:replyLst xmlns:p188=\"{P188_NS}\">{reply}</p188:replyLst>");
            if let Some(next) = thread.elements().find(|node| {
                node.name().ns() == P188_NS && matches!(node.name().local(), "txBody" | "extLst")
            }) {
                xml.insert_str(span_range(next).start, &fragment);
            } else {
                append_child_xml(&mut xml, thread, &fragment);
            }
        }
        let doc = XmlDocument::parse_with(xml.as_bytes(), &self.pkg.parse_options())?;
        plan.stage_part(&self.pkg, &target.part, doc)?;
        self.finish(plan)?;
        self.comment_ids = ids;
        Ok(id)
    }

    /// Replaces the plain text of a modern thread or reply.
    pub fn set_comment_text(&mut self, slide: usize, id: &CommentId, text: &str) -> Result<()> {
        let target = self.locate_comment(slide, id, false)?;
        let node = target.target();
        let body = child(node, q(P188_NS, "txBody"));
        let extensions = q(P188_NS, "extLst");
        if child(target.thread(), extensions).is_some()
            || child(node, extensions).is_some()
            || body.is_some_and(|body| !is_plain_body(body))
        {
            return Err(Error::CommentBodyNotPlain { id: id.0.clone() });
        }
        if text.is_empty() {
            return Err(Error::EmptyCommentText);
        }
        let lines = crate::text::body_lines(text)?;
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        if body.is_some_and(|body| (crate::TextBodyRef { node: body }).text() == normalized) {
            return Ok(());
        }
        let mut xml = target.doc.source().to_owned();
        let paragraphs = replacement_paragraphs(&target.doc, body, lines);
        if let Some(body) = body {
            let old = body
                .elements()
                .filter(|node| node.is(q(A_NS, "p")))
                .map(span_range)
                .collect::<Vec<_>>();
            if let Some((first, rest)) = old.split_first() {
                for subsequent in rest.iter().rev().cloned() {
                    xml.replace_range(subsequent, "");
                }
                xml.replace_range(first.clone(), &paragraphs);
            } else {
                append_child_xml(&mut xml, body, &paragraphs);
            }
        } else {
            let fragment = format!(
                "<p188:txBody xmlns:p188=\"{P188_NS}\" xmlns:a=\"{A_NS}\"><a:bodyPr/><a:lstStyle/>{paragraphs}</p188:txBody>"
            );
            append_child_xml(&mut xml, node, &fragment);
        }
        let doc = XmlDocument::parse_with(xml.as_bytes(), &self.pkg.parse_options())?;
        let mut plan = RegistryPlan::new(&self.pkg);
        plan.stage_part(&self.pkg, &target.part, doc)?;
        self.finish(plan)
    }

    /// Resolves or reopens an existing modern comment thread.
    pub fn set_comment_resolved(
        &mut self,
        slide: usize,
        thread: &CommentId,
        resolved: bool,
    ) -> Result<()> {
        let mut target = self.locate_comment(slide, thread, true)?;
        if !resolved && matches!(attr(target.thread(), "status"), None | Some("active")) {
            return Ok(());
        }
        let mut lens = target
            .doc
            .lens_mut_at::<pml::P188Comment>(&[target.thread])?;
        lens.preserve_attribute_spelling();
        if resolved {
            lens.set_attr(q("", "status"), "resolved")?;
            lens.set_attr(q("", "complete"), "100000")?;
        } else {
            lens.remove_attr(q("", "status"))?;
            lens.remove_attr(q("", "complete"))?;
        }
        if !target.doc.is_dirty() {
            return Ok(());
        }
        let mut plan = RegistryPlan::new(&self.pkg);
        plan.stage_part(&self.pkg, &target.part, target.doc)?;
        self.finish(plan)
    }

    /// Removes a modern reply or a whole modern thread including its replies.
    pub fn delete_comment(&mut self, slide: usize, id: &CommentId) -> Result<()> {
        let mut target = self.locate_comment(slide, id, false)?;
        let mut ids = self.comment_ids.clone();
        let mut plan = RegistryPlan::new(&self.pkg);
        if let Some((list, reply)) = target.reply {
            ids.insert(id.0.clone());
            if at(target.thread(), list).elements().count() == 1 {
                target
                    .doc
                    .lens_mut_at::<pml::P188Comment>(&[target.thread])?
                    .remove_at(list);
            } else {
                target
                    .doc
                    .lens_mut_at::<pml::CommentReplyList>(&[target.thread, list])?
                    .remove_at(reply);
            }
            plan.stage_part(&self.pkg, &target.part, target.doc)?;
        } else {
            ids.insert(id.0.clone());
            if let Some(list) = child(target.thread(), q(P188_NS, "replyLst")) {
                ids.extend(
                    list.elements()
                        .filter_map(|node| attr(node, "id").map(normalized_id)),
                );
            }
            if target.doc.root().elements().count() == 1 {
                let mut slide = self.tree(&target.source)?.clone();
                if drop_comment_rel_for(&mut slide, &target.part, &target.rid)? {
                    plan.stage_part(&self.pkg, &target.source, slide)?;
                }
                plan.remove_parts(&self.pkg, &[&target.part], &[MODERN_COMMENTS_REL])?;
            } else {
                target
                    .doc
                    .lens_mut::<pml::P188CommentList>()?
                    .remove_at(target.thread);
                plan.stage_part(&self.pkg, &target.part, target.doc)?;
            }
        }
        self.finish(plan)?;
        self.comment_ids = ids;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Anchor, Presentation};
    use std::{assert_matches, time::Duration};

    fn open(path: &str) -> Presentation {
        Presentation::open(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../reference/fixtures/pptx")
                .join(path),
        )
        .unwrap()
    }

    fn comment() -> NewComment {
        NewComment {
            author: CommentAuthor {
                name: "Ada Lovelace".into(),
                identity: AuthorIdentity::Local,
                initials: None,
            },
            text: "A & B\r\n\rC\u{b}D\t>".into(),
            created: Some(UNIX_EPOCH + Duration::from_millis(951_782_400_123)),
            lang: None,
        }
    }

    fn refuses<T: std::fmt::Debug>(
        deck: &mut Presentation,
        expected: impl FnOnce(Error),
        operation: impl FnOnce(&mut Presentation) -> Result<T>,
    ) {
        let before = deck.to_bytes().unwrap();
        expected(operation(deck).unwrap_err());
        assert_eq!(deck.to_bytes().unwrap(), before);
    }

    fn thread_part(deck: &Presentation) -> (String, String, String) {
        let source = deck.slides[0].part.clone().unwrap();
        let rels = deck.pkg.relationships(&source).unwrap();
        let edge = rels.by_type(MODERN_COMMENTS_REL).next().unwrap();
        (source, rels.resolve(edge).unwrap(), edge.id.clone())
    }

    fn existing_thread(deck: &mut Presentation) -> CommentId {
        let view = deck.deck().unwrap();
        let comments = view.slide(0).unwrap().comments().unwrap();
        CommentId::parse(comments[0].id.unwrap()).unwrap()
    }

    #[test]
    fn modern_comment_lifecycle_round_trip() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        let (source, part, _) = thread_part(&deck);
        let before_slide = deck.pkg.read_part(&source).unwrap();
        let (body_xml, anchor_xml) = {
            let doc = deck.pkg.xml_part(&part).unwrap();
            let thread = doc.root().elements().next().unwrap();
            let body = child(thread, q(P188_NS, "txBody")).unwrap();
            let anchor = thread.elements().next().unwrap();
            (
                doc.source()[span_range(body)].to_owned(),
                doc.source()[span_range(anchor)].to_owned(),
            )
        };

        let mut response = comment();
        response.author.name = "試験 花子".into();
        response.author.identity = AuthorIdentity::Account {
            user_id: "test@example.com".into(),
            provider_id: "AD".into(),
        };
        let reply = deck.reply_to_comment(0, &thread, response.clone()).unwrap();
        let second = deck.reply_to_comment(0, &thread, response).unwrap();
        let with_replies = String::from_utf8(deck.pkg.read_part(&part).unwrap()).unwrap();
        assert!(
            with_replies.find("<p188:replyLst").unwrap() < with_replies.find(&body_xml).unwrap()
        );
        assert!(with_replies.contains(&anchor_xml));
        assert_eq!(deck.pkg.read_part(&source).unwrap(), before_slide);

        let before_edit = deck.to_bytes().unwrap();
        deck.set_comment_text(0, &reply, "A & B\r\n\rC\u{b}D\t>")
            .unwrap();
        assert_eq!(deck.to_bytes().unwrap(), before_edit);
        deck.set_comment_text(0, &reply, "edited\r\nreply\u{b}more")
            .unwrap();
        deck.set_comment_resolved(0, &thread, true).unwrap();
        {
            let view = deck.deck().unwrap();
            let comments = view.slide(0).unwrap().comments().unwrap();
            let record = &comments[0];
            assert_eq!(record.replies[0].text, "edited\nreply\u{b}more");
            assert_eq!(record.replies[0].author.as_ref().unwrap().name, "試験 花子");
            assert_eq!(record.replies[0].author, record.replies[1].author);
            assert_eq!(record.replies[0].created, Some("2000-02-29T00:00:00.123"));
            assert_eq!(record.replies[1].id, Some(second.as_str()));
            assert_eq!(record.anchor, Anchor::Shapes(vec![2]));
            assert!(matches!(
                record.status,
                Some(ooxml_core::EnumValue::Known(pml::CommentStatus::Resolved))
            ));
        }
        assert!(
            String::from_utf8(deck.pkg.read_part(&part).unwrap())
                .unwrap()
                .contains("complete=\"100000\"")
        );
        deck.set_comment_resolved(0, &thread, false).unwrap();
        let reopened = String::from_utf8(deck.pkg.read_part(&part).unwrap()).unwrap();
        assert!(!reopened.contains("complete="));
        assert!(!reopened.contains("status="));

        deck.delete_comment(0, &reply).unwrap();
        assert!(
            deck.pkg
                .read_part(&part)
                .unwrap()
                .windows("replyLst".len())
                .any(|bytes| bytes == b"replyLst")
        );
        deck.delete_comment(0, &second).unwrap();
        let without_replies = String::from_utf8(deck.pkg.read_part(&part).unwrap()).unwrap();
        assert!(!without_replies.contains("replyLst"));
        assert!(without_replies.contains(&body_xml));
        assert!(without_replies.contains(&anchor_xml));
    }

    #[test]
    fn add_delete_last_add_reserves_relationship_and_guid() {
        let mut deck = open("poi/sample.pptx");
        let mut seed = 0;
        let first = deck
            .add_comment_with_random(0, CommentAnchor::Slide, comment(), |bytes| {
                seed += 1;
                bytes[0] = seed;
                Ok(())
            })
            .unwrap();
        let (source, first_part, first_rid) = thread_part(&deck);
        deck.delete_comment(0, &first).unwrap();
        assert!(!deck.pkg.contains(&first_part));
        assert!(
            deck.pkg
                .relationships(&source)
                .unwrap()
                .by_type(MODERN_COMMENTS_REL)
                .next()
                .is_none()
        );
        assert!(deck.pkg.contains("ppt/authors.xml"));
        let mut next = 1;
        let second = deck
            .add_comment_with_random(0, CommentAnchor::Slide, comment(), |bytes| {
                next += 1;
                bytes[0] = next;
                Ok(())
            })
            .unwrap();
        assert_eq!(next, 3, "deleted GUID must not be reallocated");
        assert_ne!(second, first);
        let (_, part, rid) = thread_part(&deck);
        assert_eq!(part, first_part);
        assert!(
            rid.strip_prefix("rId").unwrap().parse::<u32>().unwrap()
                > first_rid
                    .strip_prefix("rId")
                    .unwrap()
                    .parse::<u32>()
                    .unwrap()
        );
        let content_types =
            String::from_utf8(deck.pkg.read_part("[Content_Types].xml").unwrap()).unwrap();
        assert_eq!(content_types.matches(&part).count(), 1);
    }

    #[test]
    fn deleting_last_thread_preserves_another_modern_relationship() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let first = existing_thread(&mut deck);
        let (source, first_part, first_rid) = thread_part(&deck);
        let second_id = "{2181819A-DF87-4200-ACDB-91FFABA52382}";
        let first_bytes = String::from_utf8(deck.pkg.read_part(&first_part).unwrap()).unwrap();
        let second_bytes = first_bytes.replace(first.as_str(), second_id);
        assert_ne!(first_bytes, second_bytes);
        // SYNTHETIC: a second, independently owned modern comment part.
        let mut plan = RegistryPlan::new(&deck.pkg);
        let second_part = plan
            .add_part(
                &deck.pkg,
                PartNameRequest::Exact("ppt/comments/modernComment_100_2.xml".into()),
                COMMENTS_CT,
                XmlDocument::parse_with(second_bytes.as_bytes(), &deck.pkg.parse_options())
                    .unwrap(),
            )
            .unwrap();
        let second_rid = plan
            .add_relationship(
                &deck.pkg,
                Some(&source),
                MODERN_COMMENTS_REL,
                Target::Part(second_part.clone()),
            )
            .unwrap();
        let mut slide = deck.tree(&source).unwrap().clone();
        let mut root = slide.lens_mut::<pml::Slide>().unwrap();
        let mut ext_list = root.child_mut::<pml::SlideExtensionList>().unwrap();
        let mut ext = ext_list.insert::<pml::SlideExtension>().unwrap();
        ext.set_attr(q("", "uri"), COMMENT_EXT).unwrap();
        let mut rel = ext
            .insert_with_ns::<pml::CommentRelationship>(&[NsDecl::new("p188", P188_NS)])
            .unwrap();
        rel.set_attr(q(R_NS, "id"), &second_rid).unwrap();
        plan.stage_part(&deck.pkg, &source, slide).unwrap();
        deck.finish(plan).unwrap();
        let second_ext = format!(
            "<p:ext uri=\"{COMMENT_EXT}\"><p188:commentRel xmlns:p188=\"{P188_NS}\" r:id=\"{second_rid}\"/></p:ext>"
        );
        let slide_before = String::from_utf8(deck.pkg.read_part(&source).unwrap()).unwrap();
        assert!(slide_before.contains(&second_ext));
        deck.delete_comment(0, &first).unwrap();
        assert!(!deck.pkg.contains(&first_part));
        assert_eq!(
            deck.pkg.read_part(&second_part).unwrap(),
            second_bytes.as_bytes()
        );
        let rels = deck.pkg.relationships(&source).unwrap();
        let edges = rels.by_type(MODERN_COMMENTS_REL).collect::<Vec<_>>();
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].id, second_rid);
        let slide_after = String::from_utf8(deck.pkg.read_part(&source).unwrap()).unwrap();
        assert!(slide_after.contains(&second_ext));
        assert!(!slide_after.contains(&format!("r:id=\"{first_rid}\"")));
    }

    #[test]
    fn lifecycle_refusals_preserve_bytes() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        let reply = deck.reply_to_comment(0, &thread, comment()).unwrap();
        let (_, part, _) = thread_part(&deck);
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentNotFound { .. }),
            |d| d.set_comment_resolved(0, &reply, true),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentNotFound { .. }),
            |d| d.reply_to_comment(0, &reply, comment()),
        );
        let original = deck.pkg.read_part(&part).unwrap();
        patch_xml(
            &mut deck,
            &part,
            "<p188:cm id=",
            "<p188:cm status=\"closed\" id=",
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentClosed { .. }),
            |d| d.delete_comment(0, &reply),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentClosed { .. }),
            |d| d.set_comment_text(0, &reply, "edited"),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentClosed { .. }),
            |d| d.set_comment_resolved(0, &thread, false),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentClosed { .. }),
            |d| d.reply_to_comment(0, &thread, comment()),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentClosed { .. }),
            |d| d.delete_comment(0, &thread),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentClosed { .. }),
            |d| d.set_comment_text(0, &thread, "edited"),
        );
        deck.pkg.set_part(&part, original).unwrap();
        // SYNTHETIC: a mention-like body with a field instead of a plain run.
        patch_xml(&mut deck, &part, "<a:p><a:r>", "<a:p><a:fld/><a:r>");
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentBodyNotPlain { .. }),
            |d| d.set_comment_text(0, &reply, "edited"),
        );
    }

    #[test]
    fn editing_reply_refuses_extensions_on_its_thread() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        let reply = deck.reply_to_comment(0, &thread, comment()).unwrap();
        let (_, part, _) = thread_part(&deck);
        // SYNTHETIC: extension payload on the parent thread can refer to its reply text.
        patch_xml(&mut deck, &part, "</p188:cm>", "<p188:extLst/></p188:cm>");
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentBodyNotPlain { id } if id == reply.as_str()),
            |d| d.set_comment_text(0, &reply, &comment().text),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentBodyNotPlain { id } if id == thread.as_str()),
            |d| d.set_comment_text(0, &thread, "edited"),
        );
    }

    #[test]
    fn editing_reply_refuses_its_own_extensions() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        let reply = deck.reply_to_comment(0, &thread, comment()).unwrap();
        let (_, part, _) = thread_part(&deck);
        // SYNTHETIC: the reply itself carries a text-dependent extension.
        patch_xml(
            &mut deck,
            &part,
            "</p188:reply>",
            "<p188:extLst/></p188:reply>",
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentBodyNotPlain { id } if id == reply.as_str()),
            |d| d.set_comment_text(0, &reply, "edited"),
        );
        deck.set_comment_text(0, &thread, "unrelated thread text")
            .unwrap();
    }

    #[test]
    fn unordered_comment_children_refuse_edits_without_changes() {
        for is_reply in [false, true] {
            let mut deck = open("project/powerpoint-shape-comment.pptx");
            let thread = existing_thread(&mut deck);
            let id = if is_reply {
                deck.reply_to_comment(0, &thread, comment()).unwrap()
            } else {
                thread
            };
            let (_, part, _) = thread_part(&deck);
            // SYNTHETIC: the first txBody is preceded by an extension list, which belongs last.
            patch_xml(
                &mut deck,
                &part,
                "<p188:txBody>",
                "<p188:extLst/><p188:txBody>",
            );
            refuses(
                &mut deck,
                |e| assert_matches!(e, Error::CommentPartNotEditable { reason, .. } if reason == "unexpected comment child or order"),
                |d| d.delete_comment(0, &id),
            );
        }
    }

    #[test]
    fn lifecycle_legacy_and_missing_id_refusals_preserve_bytes() {
        let mut deck = open("poi/sample.pptx");
        let thread = deck
            .add_comment(0, CommentAnchor::Slide, comment())
            .unwrap();
        let missing = CommentId::parse("{2181819A-DF87-4200-ACDB-91FFABA52382}").unwrap();
        for (slide, id) in [(0, &missing), (1, &thread)] {
            refuses(
                &mut deck,
                |e| assert_matches!(e, Error::CommentNotFound { id: missing } if missing == id.as_str()),
                |d| d.delete_comment(slide, id),
            );
        }

        let mut legacy = open("poi/45545_Comment.pptx");
        refuses(
            &mut legacy,
            |e| assert_matches!(e, Error::LegacyCommentsInDeck),
            |d| d.delete_comment(2, &thread),
        );
        refuses(
            &mut legacy,
            |e| assert_matches!(e, Error::LegacyCommentsInDeck),
            |d| d.set_comment_text(2, &thread, "edited"),
        );
    }

    #[test]
    fn lifecycle_text_author_and_random_refusals_preserve_bytes() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::EmptyCommentText),
            |d| d.set_comment_text(0, &thread, ""),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::InvalidXmlChar { ch: '\u{1}', .. }),
            |d| d.set_comment_text(0, &thread, "bad\u{1}"),
        );
        let mut invalid_author = comment();
        invalid_author.author.name.clear();
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::InvalidCommentAuthor { .. }),
            |d| d.reply_to_comment(0, &thread, invalid_author),
        );
        let mut new_author = comment();
        new_author.author.name = "New reply author".into();
        let mut draws = 0;
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::Random(message) if message == "test random failure"),
            |d| {
                d.reply_to_comment_with_random(0, &thread, new_author, |bytes| {
                    draws += 1;
                    if draws == 1 {
                        bytes[0] = 152;
                        Ok(())
                    } else {
                        Err(Error::Random("test random failure".into()))
                    }
                })
            },
        );
        assert_eq!(draws, 2, "failure after staging the new author");
    }

    #[test]
    fn replying_to_resolved_thread_preserves_its_status() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        deck.set_comment_resolved(0, &thread, true).unwrap();
        let reply = deck.reply_to_comment(0, &thread, comment()).unwrap();
        deck.set_comment_text(0, &reply, "line 1\n\nline 3")
            .unwrap();
        let view = deck.deck().unwrap();
        let comments = view.slide(0).unwrap().comments().unwrap();
        assert_eq!(
            comments[0].status,
            Some(ooxml_core::EnumValue::Known(pml::CommentStatus::Resolved))
        );
        let [stored] = comments[0].replies.as_slice() else {
            panic!("missing reply")
        };
        assert_eq!(stored.text, "line 1\n\nline 3");
        assert!(stored.status.is_none());
    }

    #[test]
    fn last_thread_deletion_refuses_unrelated_children_inside_comment_extension() {
        for marker in [
            "<?preserve data?>",
            "<!-- retain -->",
            "unmodeled text",
            "<![CDATA[ ]]>",
            "<![CDATA[unmodeled text]]>",
            r#"<foreign:metadata xmlns:foreign="urn:metadata"/>"#,
        ] {
            let mut deck = open("project/powerpoint-shape-comment.pptx");
            let thread = existing_thread(&mut deck);
            let (slide, _, _) = thread_part(&deck);
            patch_xml(
                &mut deck,
                &slide,
                "<p188:commentRel ",
                &format!("{marker}<p188:commentRel "),
            );
            refuses(
                &mut deck,
                |e| assert_matches!(e, Error::CommentPartNotEditable { reason, .. } if reason == "comment extension contains other children"),
                |d| d.delete_comment(0, &thread),
            );
        }
    }

    #[test]
    fn last_thread_deletion_accepts_formatting_whitespace_in_comment_extension() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        let (slide, part, rid) = thread_part(&deck);
        let mut control = open("project/powerpoint-shape-comment.pptx");
        control.delete_comment(0, &thread).unwrap();
        patch_xml(&mut deck, &slide, "<p188:commentRel ", "\n  <p188:commentRel ");
        patch_xml(
            &mut deck,
            &slide,
            &format!(r#"r:id="{rid}"/></p:ext></p:extLst></p:sld>"#),
            &format!("r:id=\"{rid}\"/>\r\n\t</p:ext>\n</p:extLst></p:sld>"),
        );
        deck.delete_comment(0, &thread).unwrap();
        let saved = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
        assert!(!saved.pkg.contains(&part));
        assert!(!saved.pkg.content_types().overrides().iter().any(|(name, _)| name == &part));
        assert!(saved.pkg.relationships(&slide).unwrap().by_id(&rid).is_none());
        assert_eq!(saved.pkg.read_part(&slide).unwrap(), control.pkg.read_part(&slide).unwrap());
    }

    #[test]
    fn last_thread_deletion_preserves_extension_list_markup() {
        // SYNTHETIC: lexical siblings in the slide-level extension list,
        // with and without a second extension that itself contains a PI.
        for marker in [
            "<!-- preserve --><?test preserve?>",
            concat!(
                "<!-- preserve --><?test preserve?>",
                r#"<p:ext uri="urn:unrelated"><?test inside-unrelated?></p:ext>"#,
            ),
        ] {
            let mut deck = open("project/powerpoint-shape-comment.pptx");
            let thread = existing_thread(&mut deck);
            let (slide, _, _) = thread_part(&deck);
            patch_xml(
                &mut deck,
                &slide,
                "</p:extLst></p:sld>",
                &format!("{marker}</p:extLst></p:sld>"),
            );
            deck.delete_comment(0, &thread).unwrap();
            let xml = String::from_utf8(deck.pkg.read_part(&slide).unwrap()).unwrap();
            assert!(xml.contains(&format!("<p:extLst>{marker}</p:extLst></p:sld>")));
        }
    }

    #[test]
    fn extra_extension_child_refuses_removing_last_thread() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        let (slide, _, rid) = thread_part(&deck);
        // SYNTHETIC: a second payload in the extension holding commentRel.
        let suffix = format!("r:id=\"{rid}\"/></p:ext>");
        patch_xml(
            &mut deck,
            &slide,
            &suffix,
            &format!("r:id=\"{rid}\"/><extra/></p:ext>"),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentPartNotEditable { .. }),
            |d| d.delete_comment(0, &thread),
        );
    }

    #[test]
    fn duplicate_thread_and_reply_id_refuses_even_for_resolve() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let thread = existing_thread(&mut deck);
        let reply = deck.reply_to_comment(0, &thread, comment()).unwrap();
        let (_, part, _) = thread_part(&deck);
        // SYNTHETIC: a thread/reply collision makes the edit target ambiguous.
        patch_xml(&mut deck, &part, reply.as_str(), thread.as_str());
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentPartNotEditable { .. }),
            |d| d.set_comment_resolved(0, &thread, true),
        );
    }

    fn patch_xml(deck: &mut Presentation, part: &str, old: &str, new: &str) {
        let xml = String::from_utf8(deck.pkg.read_part(part).unwrap()).unwrap();
        assert!(xml.contains(old), "{part} is missing {old}");
        deck.pkg
            .set_part(part, xml.replacen(old, new, 1).into_bytes())
            .unwrap();
        *deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
    }

    #[test]
    fn local_author_reused_with_different_user_id() {
        // SYNTHETIC: signed-out author stored with a different userId.
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let part = "ppt/authors.xml";
        patch_xml(
            &mut deck,
            part,
            r#"userId="Ada Lovelace""#,
            r#"userId="Anonymous_X""#,
        );
        let before = deck.pkg.read_part(part).unwrap();

        deck.add_comment(0, CommentAnchor::Slide, comment())
            .unwrap();

        assert_eq!(deck.pkg.read_part(part).unwrap(), before);
        let view = deck.deck().unwrap();
        let comments = view.slide(0).unwrap().comments().unwrap();
        assert_eq!(comments[0].author, comments[1].author);
    }

    #[test]
    fn author_without_provider_is_never_reused() {
        // SYNTHETIC: an existing author in LibreOffice's provider-less form.
        for identity in [
            AuthorIdentity::Local,
            AuthorIdentity::Account {
                user_id: "Ada Lovelace".into(),
                provider_id: "AD".into(),
            },
        ] {
            let mut deck = open("project/powerpoint-shape-comment.pptx");
            patch_xml(&mut deck, "ppt/authors.xml", r#" providerId="None""#, "");
            let mut new = comment();
            new.author.identity = identity;
            deck.add_comment(0, CommentAnchor::Slide, new).unwrap();

            let view = deck.deck().unwrap();
            let comments = view.slide(0).unwrap().comments().unwrap();
            assert_ne!(
                comments[0].author.as_ref().unwrap().id,
                comments[1].author.as_ref().unwrap().id,
            );
        }
    }

    #[test]
    fn new_part_name_uses_uppercase_hex_for_both_ids() {
        let mut deck = open("poi/sample.pptx");
        let main = deck.main.clone();
        patch_xml(
            &mut deck,
            &main,
            r#"<p:sldId id="256""#,
            r#"<p:sldId id="431""#,
        );
        let source = deck.slides[0].part.clone().unwrap();
        patch_xml(
            &mut deck,
            &source,
            "</p:cSld>",
            &format!(
                r#"<p:extLst><p:ext uri="{CREATION_EXT}"><p14:creationId xmlns:p14="{P14_NS}" val="2748"/></p:ext></p:extLst></p:cSld>"#
            ),
        );

        deck.add_comment(0, CommentAnchor::Slide, comment())
            .unwrap();

        assert_eq!(
            target(
                &deck.pkg,
                &source,
                MODERN_COMMENTS_REL,
                CommentPart::Threads
            )
            .unwrap()
            .as_deref(),
            Some("ppt/comments/modernComment_1AF_ABC.xml"),
        );
    }

    #[test]
    fn new_comment_round_trip_and_locality() {
        let mut deck = open("poi/sample.pptx");
        let before = deck.to_bytes().unwrap();
        let mut draw = 0;
        let id = deck
            .add_comment_with_random(0, CommentAnchor::Slide, comment(), |bytes| {
                draw += 1;
                bytes.fill(draw);
                Ok(())
            })
            .unwrap();
        assert_eq!(id.as_str(), "{02020202-0202-4202-8202-020202020202}");
        let mut output = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
        let view = output.deck().unwrap();
        let slide = view.slide(0).unwrap();
        let [entry] = slide.comments().unwrap().try_into().unwrap();
        assert_eq!(entry.id, Some(id.as_str()));
        assert_eq!(entry.anchor, Anchor::Slide);
        assert_eq!(entry.created, Some("2000-02-29T00:00:00.123"));
        assert_eq!(entry.text, "A & B\n\nC\u{b}D\t>");
        assert_eq!(entry.author.unwrap().initials, Some("AL"));
        let input = Presentation::from_bytes(before).unwrap();
        let source = input.slides[0].part.as_deref().unwrap();
        let slide_xml = output.pkg.read_part(source).unwrap();
        let declaration = format!(r#"xmlns:p14="{P14_NS}""#);
        let creation = format!("<p14:creationId {declaration} val=\"");
        assert!(
            slide_xml
                .windows(creation.len())
                .any(|bytes| bytes == creation.as_bytes())
        );
        assert_eq!(
            slide_xml
                .windows(declaration.len())
                .filter(|bytes| *bytes == declaration.as_bytes())
                .count(),
            1,
        );
        let rels = ooxml_core::opc::rels_part_name(Some(source));
        let main_rels = ooxml_core::opc::rels_part_name(Some(&input.main));
        for part in input.pkg.part_names() {
            if [
                source,
                rels.as_str(),
                main_rels.as_str(),
                "[Content_Types].xml",
            ]
            .contains(&part)
            {
                continue;
            }
            assert_eq!(
                input.pkg.read_part(part).unwrap(),
                output.pkg.read_part(part).unwrap(),
                "{part}"
            );
        }
    }

    #[test]
    fn append_flat_monikers_and_keep_existing_author() {
        let mut deck = open("project/powerpoint-comment-anchor-kinds.pptx");
        let mut checked = 0;
        for index in 0..deck.slide_count() {
            let source = deck.slides[index].part.clone().unwrap();
            let xml = deck.pkg.read_part(&source).unwrap();
            let shapes: Vec<_> = deck
                .slide(index)
                .unwrap()
                .shapes()
                .into_iter()
                .map(|shape| shape.id().unwrap())
                .collect();
            for id in shapes {
                let guid = deck
                    .add_comment(index, CommentAnchor::Shape(id), comment())
                    .unwrap();
                let view = deck.deck().unwrap();
                let slide = view.slide(index).unwrap();
                let comments = slide.comments().unwrap();
                let new = comments.last().unwrap();
                assert_eq!(new.id, Some(guid.as_str()));
                assert_eq!(new.anchor, Anchor::Shapes(vec![id]));
                checked += 1;
            }
            assert_eq!(deck.pkg.read_part(&source).unwrap(), xml);
        }
        assert!(checked >= 5);

        let mut local = open("project/powerpoint-shape-comment.pptx");
        let xml = local.pkg.read_part("ppt/authors.xml").unwrap();
        local
            .add_comment(0, CommentAnchor::Shape(2), comment())
            .unwrap();
        assert_eq!(local.pkg.read_part("ppt/authors.xml").unwrap(), xml);
    }

    #[test]
    fn comment_extension_follows_alternate_content() {
        let mut deck = open("poi/bug68703.pptx");
        let source = deck.slides[0].part.clone().unwrap();
        let before = deck.tree(&source).unwrap();
        let alternate = before
            .root()
            .elements()
            .find(|node| node.is(q(MC_NS, "AlternateContent")))
            .unwrap();
        let span = alternate.span().unwrap();
        let original = before.source()[span.start..span.end()].to_owned();
        deck.add_comment(0, CommentAnchor::Slide, comment())
            .unwrap();
        let after = deck.tree(&source).unwrap().serialize();
        assert!(after.contains(&original));
        assert!(after.find(&original).unwrap() < after.find(COMMENT_EXT).unwrap());
    }

    #[test]
    fn unranked_alternate_content_refuses_comment_without_changes() {
        let mut deck = open("poi/bug68703.pptx");
        let source = deck.slides[0].part.clone().unwrap();
        let slide = deck.tree(&source).unwrap();
        let alternate = slide
            .root()
            .elements()
            .find(|node| node.is(q(MC_NS, "AlternateContent")))
            .unwrap();
        let span = alternate.span().unwrap();
        let mut xml = slide.source().to_owned();
        xml.replace_range(
            span.start..span.end(),
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:v="urn:vendor"><mc:Choice Requires="v"><v:unknown/></mc:Choice></mc:AlternateContent>"#,
        );
        deck.pkg.set_part(&source, xml.into_bytes()).unwrap();
        let mut deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::Core(ooxml_core::Error::UnresolvedSibling(_))),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
    }

    #[test]
    fn account_identity_uses_provider_and_user() {
        let mut deck = open("poi/sample.pptx");
        let mut c = comment();
        c.author.identity = AuthorIdentity::Account {
            user_id: "user".into(),
            provider_id: "AD".into(),
        };
        deck.add_comment(0, CommentAnchor::Slide, c.clone())
            .unwrap();
        let first = deck.pkg.read_part("ppt/authors.xml").unwrap();
        c.author.name = "Renamed Display Name".into();
        deck.add_comment(0, CommentAnchor::Slide, c.clone())
            .unwrap();
        assert_eq!(deck.pkg.read_part("ppt/authors.xml").unwrap(), first);
        c.author.identity = AuthorIdentity::Account {
            user_id: "user".into(),
            provider_id: "Other".into(),
        };
        deck.add_comment(0, CommentAnchor::Slide, c.clone())
            .unwrap();
        let view = deck.deck().unwrap();
        let comments = view.slide(0).unwrap().comments().unwrap();
        let authors: Vec<_> = comments
            .iter()
            .map(|c| c.author.as_ref().unwrap())
            .collect();
        assert_eq!(authors[0], authors[1]);
        assert_ne!(authors[1].id, authors[2].id);
        c.author.identity = AuthorIdentity::Account {
            user_id: "user".into(),
            provider_id: "None".into(),
        };
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::InvalidCommentAuthor { .. }),
            |d| d.add_comment(0, CommentAnchor::Slide, c),
        );
    }

    #[test]
    fn validation_and_random_refuse_atomically() {
        let mut legacy = open("poi/45545_Comment.pptx");
        refuses(
            &mut legacy,
            |e| assert_matches!(e, Error::LegacyCommentsInDeck),
            |d| d.add_comment(2, CommentAnchor::Slide, comment()),
        );
        let mut deck = open("poi/sample.pptx");
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::SlideIndexOutOfRange { index: 2, count: 2 }),
            |d| d.add_comment(2, CommentAnchor::Slide, comment()),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::ShapeNotFound),
            |d| d.add_comment(0, CommentAnchor::Shape(u32::MAX), comment()),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::Random(_)),
            |d| d.add_comment_with_random(0, CommentAnchor::Slide, comment(), |_| Ok(())),
        );
        let invalid: [(NewComment, fn(Error)); 6] = [
            (
                NewComment {
                    text: "".into(),
                    ..comment()
                },
                |e| assert_matches!(e, Error::EmptyCommentText),
            ),
            (
                NewComment {
                    text: "\u{1}".into(),
                    ..comment()
                },
                |e| assert_matches!(e, Error::InvalidXmlChar { .. }),
            ),
            (
                NewComment {
                    lang: Some("en--US".into()),
                    ..comment()
                },
                |e| assert_matches!(e, Error::InvalidCommentLang),
            ),
            (
                NewComment {
                    created: Some(UNIX_EPOCH - Duration::from_secs(1)),
                    ..comment()
                },
                |e| assert_matches!(e, Error::InvalidCommentTime),
            ),
            (
                NewComment {
                    // 10000-01-01T00:00:00Z.
                    created: Some(UNIX_EPOCH + Duration::from_secs(253_402_300_800)),
                    ..comment()
                },
                |e| assert_matches!(e, Error::InvalidCommentTime),
            ),
            (
                NewComment {
                    author: CommentAuthor {
                        initials: Some("A L".into()),
                        ..comment().author
                    },
                    ..comment()
                },
                |e| assert_matches!(e, Error::InvalidCommentAuthor { .. }),
            ),
        ];
        for (comment, check) in invalid {
            refuses(&mut deck, check, |d| {
                d.add_comment(0, CommentAnchor::Slide, comment)
            });
        }
    }

    #[test]
    fn structural_refusals_are_atomic() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let source = deck.slides[0].part.clone().unwrap();
        let part = target(
            &deck.pkg,
            &source,
            MODERN_COMMENTS_REL,
            CommentPart::Threads,
        )
        .unwrap()
        .unwrap();
        deck.pkg.set_content_type(&part, "application/xml").unwrap();
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentPartNotEditable { reason, .. } if reason == "unexpected content type"),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
        deck.pkg.set_content_type(&part, COMMENTS_CT).unwrap();
        let xml = String::from_utf8(deck.pkg.read_part(&part).unwrap()).unwrap();
        for fragment in [
            "<p188:extLst/>",
            "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"/>",
        ] {
            let patched = xml.replace("</p188:cmLst>", &format!("{fragment}</p188:cmLst>"));
            deck.pkg.set_part(&part, patched.into_bytes()).unwrap();
            deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
            refuses(
                &mut deck,
                |e| assert_matches!(e, Error::CommentPartNotEditable { .. }),
                |d| d.add_comment(0, CommentAnchor::Slide, comment()),
            );
        }
        deck.pkg.set_part(&part, xml.into_bytes()).unwrap();
        let authors = String::from_utf8(deck.pkg.read_part("ppt/authors.xml").unwrap()).unwrap();
        let duplicate = &authors
            [authors.find("<p188:author ").unwrap()..authors.find("</p188:authorLst>").unwrap()];
        deck.pkg
            .set_part(
                "ppt/authors.xml",
                authors
                    .replace(
                        "</p188:authorLst>",
                        &format!("{duplicate}</p188:authorLst>"),
                    )
                    .into_bytes(),
            )
            .unwrap();
        deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::AuthorsPartNotEditable { .. }),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
        deck.pkg
            .set_part("ppt/authors.xml", authors.into_bytes())
            .unwrap();
        let slide = String::from_utf8(deck.pkg.read_part(&source).unwrap()).unwrap();
        let invalid = slide.replace("val=\"3181846367\"", "val=\"not-a-u32\"");
        assert_ne!(slide, invalid);
        deck.pkg.set_part(&source, invalid.into_bytes()).unwrap();
        deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::UnsupportedContent(_)),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
    }

    #[test]
    fn invalid_slide_creation_ids_are_refused_atomically() {
        let mut converted = open("project/powerpoint-mixed-deck-resaved.pptx");
        refuses(
            &mut converted,
            |e| assert_matches!(e, Error::UnsupportedContent(reason) if reason == "missing slide p14:creationId for existing comments part"),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );

        let mut misplaced = open("poi/sample.pptx");
        let source = misplaced.slides[0].part.clone().unwrap();
        patch_xml(
            &mut misplaced,
            &source,
            "</p:cSld>",
            &format!(r#"<p14:creationId xmlns:p14="{P14_NS}" val="1"/></p:cSld>"#),
        );
        refuses(
            &mut misplaced,
            |e| assert_matches!(e, Error::UnsupportedContent(reason) if reason == "invalid slide p14:creationId extension"),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );

        let mut exhausted = open("poi/sample.pptx");
        let other = exhausted.slides[1].part.clone().unwrap();
        patch_xml(
            &mut exhausted,
            &other,
            "</p:cSld>",
            &format!(
                r#"<p:extLst><p:ext uri="{CREATION_EXT}"><p14:creationId xmlns:p14="{P14_NS}" val="4294967295"/></p:ext></p:extLst></p:cSld>"#
            ),
        );
        refuses(
            &mut exhausted,
            |e| assert_matches!(e, Error::CreationIdsExhausted),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
    }

    #[test]
    fn comment_relationship_refusals_are_atomic() {
        let mut orphan_extension = open("poi/sample.pptx");
        let source = orphan_extension.slides[0].part.clone().unwrap();
        patch_xml(
            &mut orphan_extension,
            &source,
            "</p:sld>",
            &format!(r#"<p:extLst><p:ext uri="{COMMENT_EXT}"/></p:extLst></p:sld>"#),
        );
        refuses(
            &mut orphan_extension,
            |e| assert_matches!(e, Error::CommentPartNotEditable { reason, .. } if reason == "comment extension without a relationship"),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );

        for (link_slide, reason) in [
            (1, "ambiguous part ownership"),
            (0, "multiple relationships"),
        ] {
            let mut deck = open("poi/sample.pptx");
            deck.add_comment(0, CommentAnchor::Slide, comment())
                .unwrap();
            let source = deck.slides[0].part.as_deref().unwrap();
            let part = target(&deck.pkg, source, MODERN_COMMENTS_REL, CommentPart::Threads)
                .unwrap()
                .unwrap();
            deck.pkg
                .add_relationship(
                    deck.slides[link_slide].part.as_deref(),
                    MODERN_COMMENTS_REL,
                    Target::Part(part),
                )
                .unwrap();
            refuses(
                &mut deck,
                |e| assert_matches!(e, Error::CommentPartNotEditable { reason: actual, .. } if actual == reason),
                |d| d.add_comment(0, CommentAnchor::Slide, comment()),
            );
        }
    }

    #[test]
    fn occupied_comment_part_name_is_refused_atomically() {
        // SYNTHETIC: a preexisting unrelated part has the selected OPC name.
        let mut deck = open("poi/sample.pptx");
        deck.pkg
            .add_part(
                PartNameRequest::Exact("ppt/comments/modernComment_100_1.xml".into()),
                "application/xml",
                b"<unrelated/>".to_vec(),
            )
            .unwrap();
        refuses(
            &mut deck,
            |e| {
                assert_matches!(
                    e,
                    Error::Core(ooxml_core::Error::RegistryRefused {
                        reason: ooxml_core::RegistryRefusal::NameInUse { .. },
                        ..
                    })
                )
            },
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
    }

    #[test]
    fn invalid_comment_namespace_is_refused_atomically() {
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        let source = deck.slides[0].part.as_deref().unwrap();
        let part = target(&deck.pkg, source, MODERN_COMMENTS_REL, CommentPart::Threads)
            .unwrap()
            .unwrap();
        patch_xml(
            &mut deck,
            &part,
            "<p188:cmLst ",
            r#"<p188:cmLst xmlns:ac="urn:conflict" "#,
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentPartNotEditable { reason, .. } if reason == "conflicting namespace prefix ac"),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
    }

    #[test]
    fn authors_part_refusals_are_atomic() {
        let part = "ppt/authors.xml";
        let mut deck = open("project/powerpoint-shape-comment.pptx");
        patch_xml(
            &mut deck,
            part,
            "/></p188:authorLst>",
            &format!(
                r#"><mc:AlternateContent xmlns:mc="{MC_NS}"/></p188:author></p188:authorLst>"#
            ),
        );
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::AuthorsPartNotEditable { reason, .. } if reason == "AlternateContent in list"),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );

        let mut deck = open("project/powerpoint-shape-comment.pptx");
        deck.pkg.set_part(part, b"<".to_vec()).unwrap();
        let mut deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::AuthorsPartNotEditable { reason, .. } if reason.starts_with("id scan:")),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );

        let mut deck = open("project/powerpoint-shape-comment.pptx");
        deck.pkg
            .add_relationship(Some(&deck.main), AUTHORS_REL, Target::Part(part.into()))
            .unwrap();
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::AuthorsPartNotEditable { reason, .. } if reason == "multiple relationships"),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
    }

    #[test]
    fn invalid_shape_anchors_are_refused_atomically() {
        type AnchorRefusal = (&'static str, fn(Error));
        let cases: [AnchorRefusal; 3] = [
            (
                r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="p"><p:sp><p:nvSpPr><p:cNvPr id="42" name="Wrapped"/></p:nvSpPr></p:sp></mc:Choice></mc:AlternateContent>"#,
                |e| assert_matches!(e, Error::InsideAlternateContent),
            ),
            (
                r#"<p:sp><p:nvSpPr><p:cNvPr id="42" name="First"/></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="42" name="Second"/></p:nvSpPr></p:sp>"#,
                |e| assert_matches!(e, Error::AmbiguousShapeId { id: 42 }),
            ),
            (
                r#"<p:contentPart r:id="rId99"><p:nvContentPartPr><p:cNvPr id="42" name="Unsupported"/></p:nvContentPartPr></p:contentPart>"#,
                |e| assert_matches!(e, Error::UnsupportedCommentAnchor(kind) if kind == "contentPart"),
            ),
        ];
        for (fragment, check) in cases {
            let mut deck = open("poi/sample.pptx");
            let source = deck.slides[0].part.clone().unwrap();
            patch_xml(
                &mut deck,
                &source,
                "</p:spTree>",
                &format!("{fragment}</p:spTree>"),
            );
            refuses(&mut deck, check, |d| {
                d.add_comment(0, CommentAnchor::Shape(42), comment())
            });
        }
    }

    #[test]
    fn delete_slide_skips_unreadable_comment_parts_and_reserves_removed_ids() {
        let mut deck = open("poi/sample.pptx");
        let mut draw = 0;
        let removed_id = deck
            .add_comment_with_random(0, CommentAnchor::Slide, comment(), |bytes| {
                draw += 1;
                bytes.fill(draw);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            removed_id.as_str(),
            "{02020202-0202-4202-8202-020202020202}"
        );
        let first = deck.slides[0].part.as_deref().unwrap();
        let removed_part = target(&deck.pkg, first, MODERN_COMMENTS_REL, CommentPart::Threads)
            .unwrap()
            .unwrap();

        deck.add_comment(1, CommentAnchor::Slide, comment())
            .unwrap();
        let second = deck.slides[1].part.as_deref().unwrap();
        let unreadable = target(&deck.pkg, second, MODERN_COMMENTS_REL, CommentPart::Threads)
            .unwrap()
            .unwrap();
        let valid = deck.pkg.xml_part(&unreadable).unwrap().clone();
        deck.pkg.set_part(&unreadable, b"<".to_vec()).unwrap();
        // Reopen so the removed GUID is only present in the part on disk.
        let mut deck = Presentation::from_bytes(deck.to_bytes().unwrap()).unwrap();

        deck.delete_slide(0).unwrap();

        assert_eq!(deck.slide_count(), 1);
        assert!(!deck.pkg.part_names().any(|part| part == removed_part));
        assert_eq!(deck.pkg.read_part(&unreadable).unwrap(), b"<");
        let mut plan = RegistryPlan::new(&deck.pkg);
        plan.stage_part(&deck.pkg, &unreadable, valid).unwrap();
        deck.pkg.apply(plan).unwrap();
        let new_id = deck
            .add_comment_with_random(0, CommentAnchor::Slide, comment(), |bytes| {
                bytes.fill(draw);
                draw += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(new_id.as_str(), "{03030303-0303-4303-8303-030303030303}");
    }

    #[test]
    fn unrelated_ids_and_unreadable_parts() {
        // SYNTHETIC: an unreferenced comment part still owns its GUID.
        let mut deck = open("poi/sample.pptx");
        let mut plan = RegistryPlan::new(&deck.pkg);
        let fragment = "<p188:cm id=\"{00000000-0000-4000-8000-000000000000}\"/>";
        let part = plan
            .add_part(
                &deck.pkg,
                PartNameRequest::Exact("ppt/comments/orphan.xml".into()),
                COMMENTS_CT,
                new_list(CommentPart::Threads, fragment, &deck.pkg.parse_options()).unwrap(),
            )
            .unwrap();
        deck.pkg.apply(plan).unwrap();
        let mut draw = 0;
        let id = deck
            .add_comment_with_random(0, CommentAnchor::Slide, comment(), |bytes| {
                bytes.fill(draw);
                draw += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(id.as_str(), "{02020202-0202-4202-8202-020202020202}");
        deck.pkg.set_part(&part, b"<".to_vec()).unwrap();
        refuses(
            &mut deck,
            |e| assert_matches!(e, Error::CommentPartNotEditable { reason, .. } if reason.starts_with("id scan:")),
            |d| d.add_comment(0, CommentAnchor::Slide, comment()),
        );
    }
}

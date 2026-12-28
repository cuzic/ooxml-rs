//! Errors of `ooxml-docx` (ADR-0004 §6).

use crate::RunContext;
use crate::replace::Refusal;

/// Errors from `ooxml-docx`.
///
/// Every refusal fires before any mutation: a failed call leaves the
/// document unchanged. The row names (`O1`, `W2`, …) refer to ADR-0004 §6.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Could not obtain randomness for a content control identifier.
    #[error("could not allocate a random content control identifier")]
    SdtIdRandomness,
    /// The content control kind or shape does not support the requested edit.
    #[error("unsupported content control")]
    UnsupportedControl,
    /// The control's contents are locked.
    #[error("content control is locked")]
    ControlLocked,
    /// The binding cannot be resolved to a supported writable store element.
    #[error("unsupported content control binding")]
    UnsupportedBinding,
    /// The wrapped text and the existing store value differ.
    #[error("content control text differs from the binding value")]
    BindingMismatch,
    /// The Word date picture contains a token that cannot be formatted.
    #[error("unsupported date format token {token:?}")]
    UnsupportedDateFormat {
        /// The token that requires caller-supplied display text.
        token: String,
    },

    /// A tracked mark at this position has no paragraph to merge with.
    #[error("no following paragraph for the tracked paragraph mark")]
    NoFollowingParagraph,
    /// Tracked insertion inherits the previous paragraph's mark.
    #[error("tracked insertion does not accept explicit paragraph formatting")]
    TrackedParagraphFormatting,
    /// A bookmark range crosses a story or block container boundary.
    #[error("bookmark spans containers")]
    BookmarkSpansContainers,
    /// A bookmark is referenced by a field or hyperlink.
    #[error("bookmark {name:?} is referenced")]
    BookmarkReferenced { name: String },
    /// A bookmark name is already defined.
    #[error("duplicate bookmark name {name:?}")]
    DuplicateBookmarkName { name: String },
    /// A field already mentions the requested bookmark name.
    #[error("bookmark name {name:?} is already referenced by a field")]
    NameReferencedByField { name: String },
    /// A bookmark cannot be matched to exactly one start and end marker.
    #[error("invalid or ambiguous bookmark {name:?}")]
    InvalidBookmark { name: String },
    /// Malformed or ambiguous comment data.
    #[error("invalid comment part or anchor")]
    InvalidCommentPart,
    /// A range must cover runs in document order within one story.
    #[error("invalid comment text range")]
    InvalidTextRange,
    /// The requested comment does not exist.
    #[error("no comment with id {0}")]
    NoSuchComment(i32),
    /// The related commentsExtended part uses the pre-release namespace.
    #[error("legacy commentsExtended part")]
    LegacyCommentsExtended,
    /// Phase3 cannot create a reply to a reply.
    #[error("cannot reply to a reply")]
    NestedReply,
    /// A comment's last paragraph cannot acquire a usable paragraph id.
    #[error("parent comment is not addressable")]
    ParentNotAddressable,
    /// The required extension namespace is not ignorable at the edit site.
    #[error("namespace {0} is not ignorable")]
    NotIgnorable(&'static str),
    /// The system could not generate a paragraph or durable id.
    #[error("could not generate a comment identifier")]
    CommentIdRandomness,
    /// The annotation registry has reached Word's integer limit.
    #[error("annotation ids exhausted")]
    AnnotationIdsExhausted,
    /// A style chain cycles or exceeds the supported depth.
    #[error("cyclic or more than 64 styles in a basedOn chain")]
    StyleCycle,
    /// A note part or identifier could not be resolved unambiguously.
    #[error("invalid or ambiguous note part or id")]
    InvalidNotePart,
    /// The note registry has reached Word's integer limit.
    #[error("note ids exhausted")]
    NoteIdsExhausted,
    /// Numbering definitions or direct numbering are missing or ambiguous.
    #[error("invalid or ambiguous numbering")]
    InvalidNumbering,
    /// A list id is not defined.
    #[error("unknown numbering id {id}")]
    UnknownNumId { id: u32 },
    /// The numbering id registry has reached Word's integer limit.
    #[error("numbering ids exhausted")]
    NumberingIdsExhausted,
    /// There is no usable styles part.
    #[error("no styles part")]
    NoStylesPart,
    /// Word reserves this name for a latent built-in style.
    #[error("built-in style name {name:?}")]
    BuiltInStyleName { name: String },
    /// A style already has this name.
    #[error("duplicate style name {name:?}")]
    DuplicateStyleName { name: String },
    /// A style id is already defined or referenced.
    #[error("style id {id:?} is already used")]
    StyleIdInUse { id: String },
    /// A style is still referenced.
    #[error("style {id:?} is still referenced")]
    StyleInUse { id: String },
    /// An error from `ooxml-core`. Notable cases:
    ///
    /// - O1 [`ooxml_core::Error::EncryptedPackage`] (CFB/OLE file);
    /// - O2 [`ooxml_core::Error::DtdNotAllowed`] (a parsed or scanned part
    ///   has a `<!DOCTYPE>`);
    /// - O3 [`ooxml_core::Error::StrictNotSupported`] (Strict relationship
    ///   type, or the main part's root in a Strict namespace);
    /// - O5 [`ooxml_core::Error::TooDeep`] (a parsed or scanned part nests
    ///   elements deeper than the core parser's limit, 256 by default);
    /// - A1 [`ooxml_core::Error::UnresolvedSibling`] (append into a body
    ///   with an `mc:AlternateContent` child);
    /// - [`ooxml_core::Error::WrongElement`] (the main part is not a
    ///   `w:document`).
    #[error(transparent)]
    Core(#[from] ooxml_core::Error),

    /// O4: the package has no `officeDocument` relationship, or its target
    /// part is missing.
    #[error("the package has no main document part (officeDocument relationship or its target is missing)")]
    MainPartMissing,

    /// The main part has no `w:body`, so there is nowhere to append.
    #[error("the main document part has no w:body")]
    NoBody,

    /// A2: the body has no `w:sectPr` of its own and ends with a paragraph
    /// whose `w:pPr` holds the last section's `w:sectPr`. A paragraph
    /// appended after it would fall into a new section with default page
    /// settings, so append is refused (Phase0 does not move `w:sectPr`).
    #[error("the body ends with a section break in its last paragraph; appending would start a new section")]
    SectionBreakAtEnd,

    /// Deleting the tracked paragraph mark would also delete a section break.
    #[error("tracked paragraph deletion would remove a section break")]
    TrackedSectionBreakDeletion,

    /// W1: `w:trackRevisions` is on in `settings.xml`. An untracked edit
    /// would break the author's expectation that every change is recorded.
    #[error("track changes is on (settings w:trackRevisions); untracked edits are refused")]
    TrackRevisionsOn,

    /// W3: `w:documentProtection` is enforced with an editing restriction
    /// other than `none` (`readOnly`, `comments`, `trackedChanges`, `forms`,
    /// or a value ooxml-rs does not know).
    #[error("the document is protected (w:documentProtection edit={edit:?} is enforced)")]
    DocumentProtected {
        /// The `w:edit` value as written (empty if absent).
        edit: String,
    },

    /// W2: a story part has a field whose cached result depends on the
    /// document's content, or whose code ooxml-rs cannot classify, or field
    /// markup ooxml-rs cannot follow. Writes would leave its result silently
    /// stale.
    #[error("the document has fields whose cached results could go stale: {codes:?}")]
    StaleFieldRisk {
        /// The refused keys ([`crate::fields::field_key`]), sorted, without
        /// duplicates: the upper-cased code (`=` for formulas), with the
        /// classifying argument for `INFO`/`DOCPROPERTY` (`INFO NUMWORDS`)
        /// and `BARCODE \b`, or a marker such as
        /// [`crate::fields::MALFORMED`].
        codes: Vec<String>,
    },

    /// R1: the run is inside a complex field (instruction or result,
    /// between `fldChar begin` and its `end`, nesting included) or inside
    /// `w:fldSimple`, or it holds a `w:fldChar` itself. For
    /// `append_paragraph`: the body ends inside an unterminated field.
    #[error("the run is inside a field")]
    InsideField,

    /// R2: the run is inside a tracked change (`w:ins`, `w:del`,
    /// `w:moveFrom`, `w:moveTo`).
    #[error("the run is inside a tracked change ({context:?})")]
    InsideRevision {
        /// The revision context.
        context: RunContext,
    },

    /// R3: an ancestor between the run and `w:body` is something other than
    /// `w:p`, `w:hyperlink`, `w:tbl`, `w:tr` or `w:tc` (content controls,
    /// smart tags, custom XML, bidi wrappers, ruby).
    #[error("the run is inside {ancestor}, which Phase0 does not edit")]
    UnsupportedContext {
        /// The ancestor's qualified name, e.g. `w:sdt`.
        ancestor: &'static str,
    },

    /// R4: the run holds something other than text-only content
    /// (`w:rPr`, `w:t`, `w:tab`, a text-wrapping `w:br`, `w:cr`,
    /// `w:noBreakHyphen`, `w:softHyphen`, `w:lastRenderedPageBreak`,
    /// whitespace between them).
    #[error("the run holds {child}, not only text")]
    RunNotTextOnly {
        /// What was found: an element's `prefix:local` name, `comment`,
        /// `processing instruction` or `text`.
        child: String,
    },

    /// T1: the text contains a character XML 1.0 cannot carry.
    #[error("character U+{:04X} cannot be written to XML 1.0", u32::from(*ch))]
    InvalidXmlChar {
        /// The offending character.
        ch: char,
    },

    /// `find`/`replace` with an empty needle (ADR-0007 §1.1).
    #[error("the needle is empty")]
    EmptyNeedle,

    /// `replace` refused at least one match and `on_refused` is
    /// `Refuse`: nothing was written (ADR-0007 §1.4). Every refused match is
    /// listed.
    #[error("{} match(es) refused, nothing replaced (first: {})", refused.len(), refused.first().map(|r| r.reason.to_string()).unwrap_or_default())]
    ReplaceRefused {
        /// The refused matches, in document order.
        refused: Vec<Refusal>,
    },

    /// `replace_at` / `replace_matches` with a [`crate::Match`] from another
    /// document, from before the last write to its paragraph, or whose text
    /// is no longer at its range (ADR-0007 §7).
    #[error("the match is stale: its paragraph changed since find, or it belongs to another document")]
    StaleMatch,

    /// `replace_matches` with two matches that overlap.
    #[error("two matches overlap")]
    OverlappingMatches,

    /// No story at that index or with that id.
    #[error("no such story")]
    NoSuchStory,

    /// A property element to write occurs twice in one `w:rPr`/`w:pPr`
    /// (or `w:updateFields` twice in `w:settings`): which copy wins is not
    /// specified, so nothing is written (ADR-0007 §4, fail closed).
    #[error("{name} occurs more than once in its parent")]
    DuplicateProperty {
        /// The element, e.g. `w:sz`.
        name: String,
    },

    /// A value outside what Phase1 writes (an empty font name, …).
    #[error("invalid {what}: {value:?}")]
    InvalidValue {
        /// What was invalid.
        what: &'static str,
        /// The value.
        value: String,
    },

    /// The run's `w:rPr` (or the paragraph's `w:pPr`, or its mark's `w:rPr`)
    /// records a tracked property change; a direct write would overwrite
    /// the state rejecting the change must restore (ADR-0007 §4 targets).
    #[error("the target carries a tracked property change ({element})")]
    TrackedPropertyChange {
        /// `w:rPrChange` or `w:pPrChange`.
        element: &'static str,
    },

    /// The paragraph's style chain (`w:basedOn`) loops or is deeper than 32
    /// levels (ADR-0007 §4, fail closed).
    #[error("the style chain is cyclic or deeper than 32 levels")]
    StyleChainTooDeep,

    /// No `w:style` with this exact `w:styleId` (or no styles part).
    /// `latent_only`: Word knows a built-in style by that name
    /// (`w:latentStyles/w:lsdException`), but the document does not define
    /// it; creating one is Phase2 (ADR-0007 §5).
    #[error("no style with id {id:?}{}", if *latent_only { " (latent only)" } else { "" })]
    UnknownStyle {
        /// The id asked for.
        id: String,
        /// A latent-style entry has that name.
        latent_only: bool,
    },

    /// The style exists with another `w:type`.
    #[error("style {id:?} is a {found} style, not a {expected} style")]
    StyleTypeMismatch {
        /// The id.
        id: String,
        /// `paragraph` or `character`.
        expected: &'static str,
        /// The type found, as written (an absent type is `paragraph`).
        found: String,
        /// The linked style (`w:link`), if any: the usual fix when a
        /// paragraph style id is given as a run style.
        linked: Option<String>,
    },

    /// Two `w:style` elements have this id, exactly or ignoring case.
    #[error("style id {id:?} is defined more than once")]
    AmbiguousStyle {
        /// The id.
        id: String,
    },

    /// The main part has more than one styles relationship: which one Word
    /// reads is not specified, so the style setters refuse (fail closed).
    #[error("the document has more than one styles part")]
    AmbiguousStylesPart,

    /// `enable_update_fields_on_open` on a package without a settings part
    /// (creating one is Phase2).
    #[error("the document has no settings part")]
    NoSettingsPart,

    /// The main part has more than one settings relationship.
    #[error("the document has more than one settings part")]
    AmbiguousSettings,

    /// `w:settings` has two `w:updateFields` elements.
    #[error("w:settings has {name} more than once")]
    DuplicateSetting {
        /// The element.
        name: &'static str,
    },

    /// The paragraph is already the last paragraph of its section (ADR-0011 §6).
    #[error("the paragraph already ends a section")]
    AlreadySectionEnd,

    /// No `w:sectPr` ends the section that holds the paragraph.
    #[error("the section has no w:sectPr")]
    NoSectionProperties,

    /// A relationship id ooxml-docx would write is already used by an `r:`
    /// attribute of the part without being one of its relationships
    /// (ADR-0011 §1 item 4, review N4), or a reference to copy names an id
    /// the part does not have.
    #[error("relationship id {id:?} is referenced but not defined")]
    RelIdReferenced {
        /// The id.
        id: String,
    },

    /// No bookmark of the document has that name (ignoring case).
    #[error("no bookmark named {name:?}")]
    UnknownBookmark {
        /// The name asked for.
        name: String,
    },

    /// A hyperlink would be inserted inside an existing `w:hyperlink`.
    #[error("hyperlinks cannot be nested")]
    NestedHyperlink,

    /// A table operation needs a consistent grid: for every row,
    /// `gridBefore`, the cells' `gridSpan`s and `gridAfter` add up to the
    /// number of `w:gridCol`, and the table has a `w:tblGrid` (ADR-0011 §7).
    #[error("the table's grid is inconsistent or missing")]
    InconsistentGrid,

    /// No table with that index in the story.
    #[error("no table {0}")]
    NoSuchTable(usize),

    /// No section with that index in the main body.
    #[error("no section {0}")]
    NoSuchSection(usize),

    /// The table has no cell at the requested row and cell indices.
    #[error("no cell {cell} in row {row}")]
    NoSuchCell {
        /// Row index.
        row: usize,
        /// Cell index within the row.
        cell: usize,
    },

    /// A non-text element prevents replacing the whole paragraph.
    #[error("paragraph contains a non-text boundary ({boundary})")]
    ParagraphNotSimple {
        /// The non-text boundary.
        boundary: String,
    },

    /// The paragraph mark formatting would hide a newly inserted run.
    #[error("the paragraph mark has hidden formatting")]
    MarkHidden,

    /// The paragraph mark property cannot be copied to a new run.
    #[error("cannot copy paragraph mark property {child}")]
    UnsupportedMarkProperties {
        /// The property QName.
        child: String,
    },

    /// The cell continues a vertical or horizontal merge.
    #[error("the cell is a merge continuation")]
    MergedContinuation,

    /// The cell cannot be edited as a single paragraph.
    #[error("cell is not a single paragraph ({paragraphs} paragraphs, {tables} tables)")]
    CellNotSimple {
        /// The number of direct paragraphs.
        paragraphs: usize,
        /// The number of direct tables.
        tables: usize,
    },

    /// Removed content holds a footnote or endnote reference (ADR-0011 §7,
    /// review M6).
    #[error("the removed content holds a note reference")]
    WouldRemoveNote,

    /// Removed content holds a revision element (ADR-0011 §7, review M6).
    #[error("the removed content holds a revision ({element})")]
    RevisionInRange {
        /// The element, e.g. `w:ins`.
        element: String,
    },

    /// Removed rows hold a range marker whose partner stays, or a comment
    /// anchor or reference (ADR-0011 §7.2).
    #[error("removing the rows would break {marker}")]
    AnchorWouldBreak {
        /// The marker, e.g. `w:bookmarkStart`.
        marker: String,
    },

    /// The table would be left without rows or grid columns.
    #[error("the table would be empty")]
    TableWouldBeEmpty,

    /// A row would be left without a cell (ADR-0011 §7.3).
    #[error("a row would be left without cells")]
    RowWouldBeEmpty,

    /// A cell to remove is not empty (one paragraph, nothing but `w:pPr`).
    #[error("the cell is not empty")]
    CellNotEmpty,

    /// A merge rectangle's edge cuts a cell span or a vertical merge.
    #[error("the merge rectangle cuts an existing span or merge")]
    MergeOverlaps,

    /// A cell to merge (other than the top-left one) is not empty.
    #[error("a cell to merge is not empty")]
    MergeNonEmpty,

    /// The bytes are not a PNG, JPEG or GIF image whose header gives a pixel
    /// size (ADR-0011 §3; SVG is Phase4).
    #[error("unsupported image (PNG, JPEG and GIF are supported)")]
    UnsupportedImage,

    /// The next drawing id would exceed 2³¹ − 1 (ADR-0011 §2).
    #[error("no drawing id is left")]
    DrawingIdsExhausted,

    /// No paragraph with that index.
    #[error("no paragraph {0}")]
    NoSuchParagraph(usize),

    /// No run with that index in the paragraph.
    #[error("paragraph {paragraph} has no run {run}")]
    NoSuchRun {
        /// Paragraph index.
        paragraph: usize,
        /// Run index within the paragraph.
        run: usize,
    },
}

/// `Result` with [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    /// The variant name, e.g. `"MergedCell"`. Stable: renaming a variant is a
    /// breaking change recorded in the owning ADR (ADR-0023 §8).
    pub fn kind(&self) -> &'static str {
        match self {
            Error::SdtIdRandomness => "SdtIdRandomness",
            Error::UnsupportedControl => "UnsupportedControl",
            Error::ControlLocked => "ControlLocked",
            Error::UnsupportedBinding => "UnsupportedBinding",
            Error::BindingMismatch => "BindingMismatch",
            Error::UnsupportedDateFormat { .. } => "UnsupportedDateFormat",
            Error::NoFollowingParagraph => "NoFollowingParagraph",
            Error::TrackedParagraphFormatting => "TrackedParagraphFormatting",
            Error::BookmarkSpansContainers => "BookmarkSpansContainers",
            Error::BookmarkReferenced { .. } => "BookmarkReferenced",
            Error::DuplicateBookmarkName { .. } => "DuplicateBookmarkName",
            Error::NameReferencedByField { .. } => "NameReferencedByField",
            Error::InvalidBookmark { .. } => "InvalidBookmark",
            Error::InvalidCommentPart => "InvalidCommentPart",
            Error::InvalidTextRange => "InvalidTextRange",
            Error::NoSuchComment(..) => "NoSuchComment",
            Error::LegacyCommentsExtended => "LegacyCommentsExtended",
            Error::NestedReply => "NestedReply",
            Error::ParentNotAddressable => "ParentNotAddressable",
            Error::NotIgnorable(..) => "NotIgnorable",
            Error::CommentIdRandomness => "CommentIdRandomness",
            Error::AnnotationIdsExhausted => "AnnotationIdsExhausted",
            Error::StyleCycle => "StyleCycle",
            Error::InvalidNotePart => "InvalidNotePart",
            Error::NoteIdsExhausted => "NoteIdsExhausted",
            Error::InvalidNumbering => "InvalidNumbering",
            Error::UnknownNumId { .. } => "UnknownNumId",
            Error::NumberingIdsExhausted => "NumberingIdsExhausted",
            Error::NoStylesPart => "NoStylesPart",
            Error::BuiltInStyleName { .. } => "BuiltInStyleName",
            Error::DuplicateStyleName { .. } => "DuplicateStyleName",
            Error::StyleIdInUse { .. } => "StyleIdInUse",
            Error::StyleInUse { .. } => "StyleInUse",
            Error::Core(e) => e.kind(),
            Error::MainPartMissing => "MainPartMissing",
            Error::NoBody => "NoBody",
            Error::SectionBreakAtEnd => "SectionBreakAtEnd",
            Error::TrackedSectionBreakDeletion => "TrackedSectionBreakDeletion",
            Error::TrackRevisionsOn => "TrackRevisionsOn",
            Error::DocumentProtected { .. } => "DocumentProtected",
            Error::StaleFieldRisk { .. } => "StaleFieldRisk",
            Error::InsideField => "InsideField",
            Error::InsideRevision { .. } => "InsideRevision",
            Error::UnsupportedContext { .. } => "UnsupportedContext",
            Error::RunNotTextOnly { .. } => "RunNotTextOnly",
            Error::InvalidXmlChar { .. } => "InvalidXmlChar",
            Error::EmptyNeedle => "EmptyNeedle",
            Error::ReplaceRefused { .. } => "ReplaceRefused",
            Error::StaleMatch => "StaleMatch",
            Error::OverlappingMatches => "OverlappingMatches",
            Error::NoSuchStory => "NoSuchStory",
            Error::DuplicateProperty { .. } => "DuplicateProperty",
            Error::InvalidValue { .. } => "InvalidValue",
            Error::TrackedPropertyChange { .. } => "TrackedPropertyChange",
            Error::StyleChainTooDeep => "StyleChainTooDeep",
            Error::UnknownStyle { .. } => "UnknownStyle",
            Error::StyleTypeMismatch { .. } => "StyleTypeMismatch",
            Error::AmbiguousStyle { .. } => "AmbiguousStyle",
            Error::AmbiguousStylesPart => "AmbiguousStylesPart",
            Error::NoSettingsPart => "NoSettingsPart",
            Error::AmbiguousSettings => "AmbiguousSettings",
            Error::DuplicateSetting { .. } => "DuplicateSetting",
            Error::AlreadySectionEnd => "AlreadySectionEnd",
            Error::NoSectionProperties => "NoSectionProperties",
            Error::RelIdReferenced { .. } => "RelIdReferenced",
            Error::UnknownBookmark { .. } => "UnknownBookmark",
            Error::NestedHyperlink => "NestedHyperlink",
            Error::InconsistentGrid => "InconsistentGrid",
            Error::NoSuchCell { .. } => "NoSuchCell",
            Error::ParagraphNotSimple { .. } => "ParagraphNotSimple",
            Error::MarkHidden => "MarkHidden",
            Error::UnsupportedMarkProperties { .. } => "UnsupportedMarkProperties",
            Error::MergedContinuation => "MergedContinuation",
            Error::CellNotSimple { .. } => "CellNotSimple",
            Error::NoSuchSection(..) => "NoSuchSection",
            Error::NoSuchTable(..) => "NoSuchTable",
            Error::WouldRemoveNote => "WouldRemoveNote",
            Error::RevisionInRange { .. } => "RevisionInRange",
            Error::AnchorWouldBreak { .. } => "AnchorWouldBreak",
            Error::TableWouldBeEmpty => "TableWouldBeEmpty",
            Error::RowWouldBeEmpty => "RowWouldBeEmpty",
            Error::CellNotEmpty => "CellNotEmpty",
            Error::MergeOverlaps => "MergeOverlaps",
            Error::MergeNonEmpty => "MergeNonEmpty",
            Error::UnsupportedImage => "UnsupportedImage",
            Error::DrawingIdsExhausted => "DrawingIdsExhausted",
            Error::NoSuchParagraph(..) => "NoSuchParagraph",
            Error::NoSuchRun { .. } => "NoSuchRun",
        }
    }

    /// The A1 cell the error is about, for variants that carry one.
    pub fn cell(&self) -> Option<&str> {
        match self {
            Error::SdtIdRandomness => None,
            Error::UnsupportedControl => None,
            Error::ControlLocked => None,
            Error::UnsupportedBinding => None,
            Error::BindingMismatch => None,
            Error::UnsupportedDateFormat { .. } => None,
            Error::NoFollowingParagraph => None,
            Error::TrackedParagraphFormatting => None,
            Error::BookmarkSpansContainers => None,
            Error::BookmarkReferenced { .. } => None,
            Error::DuplicateBookmarkName { .. } => None,
            Error::NameReferencedByField { .. } => None,
            Error::InvalidBookmark { .. } => None,
            Error::InvalidCommentPart => None,
            Error::InvalidTextRange => None,
            Error::NoSuchComment(..) => None,
            Error::LegacyCommentsExtended => None,
            Error::NestedReply => None,
            Error::ParentNotAddressable => None,
            Error::NotIgnorable(..) => None,
            Error::CommentIdRandomness => None,
            Error::AnnotationIdsExhausted => None,
            Error::StyleCycle => None,
            Error::InvalidNotePart => None,
            Error::NoteIdsExhausted => None,
            Error::InvalidNumbering => None,
            Error::UnknownNumId { .. } => None,
            Error::NumberingIdsExhausted => None,
            Error::NoStylesPart => None,
            Error::BuiltInStyleName { .. } => None,
            Error::DuplicateStyleName { .. } => None,
            Error::StyleIdInUse { .. } => None,
            Error::StyleInUse { .. } => None,
            Error::Core(e) => e.cell(),
            Error::MainPartMissing => None,
            Error::NoBody => None,
            Error::SectionBreakAtEnd => None,
            Error::TrackedSectionBreakDeletion => None,
            Error::TrackRevisionsOn => None,
            Error::DocumentProtected { .. } => None,
            Error::StaleFieldRisk { .. } => None,
            Error::InsideField => None,
            Error::InsideRevision { .. } => None,
            Error::UnsupportedContext { .. } => None,
            Error::RunNotTextOnly { .. } => None,
            Error::InvalidXmlChar { .. } => None,
            Error::EmptyNeedle => None,
            Error::ReplaceRefused { .. } => None,
            Error::StaleMatch => None,
            Error::OverlappingMatches => None,
            Error::NoSuchStory => None,
            Error::DuplicateProperty { .. } => None,
            Error::InvalidValue { .. } => None,
            Error::TrackedPropertyChange { .. } => None,
            Error::StyleChainTooDeep => None,
            Error::UnknownStyle { .. } => None,
            Error::StyleTypeMismatch { .. } => None,
            Error::AmbiguousStyle { .. } => None,
            Error::AmbiguousStylesPart => None,
            Error::NoSettingsPart => None,
            Error::AmbiguousSettings => None,
            Error::DuplicateSetting { .. } => None,
            Error::AlreadySectionEnd => None,
            Error::NoSectionProperties => None,
            Error::RelIdReferenced { .. } => None,
            Error::UnknownBookmark { .. } => None,
            Error::NestedHyperlink => None,
            Error::InconsistentGrid => None,
            Error::NoSuchCell { .. } => None,
            Error::ParagraphNotSimple { .. } => None,
            Error::MarkHidden => None,
            Error::UnsupportedMarkProperties { .. } => None,
            Error::MergedContinuation => None,
            Error::CellNotSimple { .. } => None,
            Error::NoSuchSection(..) => None,
            Error::NoSuchTable(..) => None,
            Error::WouldRemoveNote => None,
            Error::RevisionInRange { .. } => None,
            Error::AnchorWouldBreak { .. } => None,
            Error::TableWouldBeEmpty => None,
            Error::RowWouldBeEmpty => None,
            Error::CellNotEmpty => None,
            Error::MergeOverlaps => None,
            Error::MergeNonEmpty => None,
            Error::UnsupportedImage => None,
            Error::DrawingIdsExhausted => None,
            Error::NoSuchParagraph(..) => None,
            Error::NoSuchRun { .. } => None,
        }
    }
}


fn __refusal_sample() -> crate::replace::Refusal {
    crate::replace::Refusal {
        para: crate::story::ParaRef::new(crate::story::StoryIndex(0), 0),
        range: 0..0,
        reason: crate::replace::RefusalReason::InsideField,
    }
}

/// One value of every variant (for the kind()/cell() tests and the binding table test).
#[doc(hidden)]
pub fn __error_samples() -> Vec<(Error, Option<&'static str>)> {
    vec![
        (Error::SdtIdRandomness, None),
        (Error::UnsupportedControl, None),
        (Error::ControlLocked, None),
        (Error::UnsupportedBinding, None),
        (Error::BindingMismatch, None),
        (Error::UnsupportedDateFormat { token: String::from("x") }, None),
        (Error::NoFollowingParagraph, None),
        (Error::TrackedParagraphFormatting, None),
        (Error::BookmarkSpansContainers, None),
        (Error::BookmarkReferenced { name: String::from("x") }, None),
        (Error::DuplicateBookmarkName { name: String::from("x") }, None),
        (Error::NameReferencedByField { name: String::from("x") }, None),
        (Error::InvalidBookmark { name: String::from("x") }, None),
        (Error::InvalidCommentPart, None),
        (Error::InvalidTextRange, None),
        (Error::NoSuchComment(0), None),
        (Error::LegacyCommentsExtended, None),
        (Error::NestedReply, None),
        (Error::ParentNotAddressable, None),
        (Error::NotIgnorable("x"), None),
        (Error::CommentIdRandomness, None),
        (Error::AnnotationIdsExhausted, None),
        (Error::StyleCycle, None),
        (Error::InvalidNotePart, None),
        (Error::NoteIdsExhausted, None),
        (Error::InvalidNumbering, None),
        (Error::UnknownNumId { id: 0 }, None),
        (Error::NumberingIdsExhausted, None),
        (Error::NoStylesPart, None),
        (Error::BuiltInStyleName { name: String::from("x") }, None),
        (Error::DuplicateStyleName { name: String::from("x") }, None),
        (Error::StyleIdInUse { id: String::from("x") }, None),
        (Error::StyleInUse { id: String::from("x") }, None),
        (Error::Core(ooxml_core::Error::EncryptedPackage), None),
        (Error::MainPartMissing, None),
        (Error::NoBody, None),
        (Error::SectionBreakAtEnd, None),
        (Error::TrackedSectionBreakDeletion, None),
        (Error::TrackRevisionsOn, None),
        (Error::DocumentProtected { edit: String::from("x") }, None),
        (Error::StaleFieldRisk { codes: vec![String::from("x")] }, None),
        (Error::InsideField, None),
        (Error::InsideRevision { context: RunContext::Direct }, None),
        (Error::UnsupportedContext { ancestor: "x" }, None),
        (Error::RunNotTextOnly { child: String::from("x") }, None),
        (Error::InvalidXmlChar { ch: 'x' }, None),
        (Error::EmptyNeedle, None),
        (Error::ReplaceRefused { refused: vec![__refusal_sample()] }, None),
        (Error::StaleMatch, None),
        (Error::OverlappingMatches, None),
        (Error::NoSuchStory, None),
        (Error::DuplicateProperty { name: String::from("x") }, None),
        (Error::InvalidValue { what: "x", value: String::from("x") }, None),
        (Error::TrackedPropertyChange { element: "x" }, None),
        (Error::StyleChainTooDeep, None),
        (Error::UnknownStyle { id: String::from("x"), latent_only: false }, None),
        (Error::StyleTypeMismatch { id: String::from("x"), expected: "x", found: String::from("x"), linked: None }, None),
        (Error::AmbiguousStyle { id: String::from("x") }, None),
        (Error::AmbiguousStylesPart, None),
        (Error::NoSettingsPart, None),
        (Error::AmbiguousSettings, None),
        (Error::DuplicateSetting { name: "x" }, None),
        (Error::AlreadySectionEnd, None),
        (Error::NoSectionProperties, None),
        (Error::RelIdReferenced { id: String::from("x") }, None),
        (Error::UnknownBookmark { name: String::from("x") }, None),
        (Error::NestedHyperlink, None),
        (Error::InconsistentGrid, None),
        (Error::NoSuchCell { row: 0, cell: 0 }, None),
        (Error::ParagraphNotSimple { boundary: String::from("w:drawing") }, None),
        (Error::MarkHidden, None),
        (Error::UnsupportedMarkProperties { child: String::from("w:fitText") }, None),
        (Error::MergedContinuation, None),
        (Error::CellNotSimple { paragraphs: 0, tables: 0 }, None),
        (Error::NoSuchSection(0), None),
        (Error::NoSuchTable(0), None),
        (Error::WouldRemoveNote, None),
        (Error::RevisionInRange { element: String::from("x") }, None),
        (Error::AnchorWouldBreak { marker: String::from("x") }, None),
        (Error::TableWouldBeEmpty, None),
        (Error::RowWouldBeEmpty, None),
        (Error::CellNotEmpty, None),
        (Error::MergeOverlaps, None),
        (Error::MergeNonEmpty, None),
        (Error::UnsupportedImage, None),
        (Error::DrawingIdsExhausted, None),
        (Error::NoSuchParagraph(0), None),
        (Error::NoSuchRun { paragraph: 0, run: 0 }, None),
    ]
}

/// Every error kind as it surfaces to callers (`Core` excluded: a wrapped
/// core error surfaces as `("core", kind)`).
#[doc(hidden)]
pub fn __surface_kinds() -> Vec<&'static str> {
    __error_samples().into_iter().filter(|(e, _)| !matches!(e, Error::Core(_))).map(|(e, _)| e.kind()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_matches_debug_name() {
        for (error, _) in __error_samples() {
            if matches!(error, Error::Core(_)) {
                continue;
            }
            let debug = format!("{error:?}");
            let kind = error.kind();
            assert!(debug.starts_with(kind), "{debug}");
            // A prefix of another variant's name (Package/PackageTooLarge)
            // must not pass: the next character ends the identifier.
            assert!(debug[kind.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_'), "{debug}");
        }
        let inner = ooxml_core::Error::EncryptedPackage;
        let (k, dbg) = (inner.kind().to_string(), format!("{inner:?}"));
        assert_eq!(Error::Core(inner).kind(), k);
        assert!(dbg.starts_with("EncryptedPackage"));
    }

    #[test]
    fn samples_cover_every_variant() {
        // A new variant without a sample would escape __surface_kinds and
        // fall silently into the binding's base class (ADR-0023 m2): the
        // deduped sample kinds (minus the Core sample, which surfaces as
        // core) must equal the kind() arms minus the delegating Core arm.
        let source = include_str!("error.rs");
        let start = source.find("pub fn kind(").expect("kind fn");
        let end = start + source[start..].find("pub fn cell(").expect("cell fn");
        let arms = source[start..end].matches("=>").count();
        let mut kinds: Vec<_> = __error_samples()
            .into_iter()
            .filter(|(e, _)| !matches!(e, Error::Core(_)))
            .map(|(e, _)| e.kind())
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(kinds.len(), arms - 1, "a variant lacks a sample");
    }

    #[test]
    fn cell_reports_carrying_variants() {
        for (error, expected) in __error_samples() {
            assert_eq!(error.cell(), expected);
        }
    }
}


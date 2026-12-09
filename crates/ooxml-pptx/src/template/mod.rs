//! Analysis of PowerPoint templates described by ADR-0028.
//!
//! The notes directive `description:` always describes the layout. A
//! top-level field named `description` cannot receive a description or type
//! hint through notes directives.

mod checks;
mod data;
mod inline;
#[cfg(feature = "json")]
mod json;
mod notes;
mod parse;
mod render;
mod scope;

pub use data::{Data, DataError, DataErrorCode, SlideData, Value};

use std::collections::BTreeSet;
use std::ops::Range;

use sha2::{Digest, Sha256};

use crate::{LayoutRef, Presentation, Result};

/// The analysis of one original PPTX package.
#[derive(Debug)]
pub struct Template {
    layouts: Vec<Layout>,
    problems: Vec<Problem>,
    // Used by T3 to ensure the saved positions are applied to the same bytes.
    fingerprint: Option<[u8; 32]>,
    bodies: Vec<Vec<Body>>,
}

/// One template slide and the fields it accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub name: String,
    pub description: Option<String>,
    pub slide_index: usize,
    pub slide_layout: Option<LayoutRef>,
    /// Fields in first tag occurrence order, with speaker notes scanned last.
    pub fields: Vec<Field>,
}

/// A field inferred from the tags and speaker notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ty: FieldType,
    pub description: Option<String>,
    pub single_line: bool,
    pub occurrences: Vec<Occurrence>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldType {
    Text,
    Bool,
    TextList,
    /// Item properties in first tag occurrence order.
    ObjectList(Vec<Field>),
}

/// Location of a field on the source slide or its notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub shape_id: u32,
    pub shape_name: Option<String>,
    pub placeholder: Option<(String, u32)>,
    pub notes: bool,
    pub cell: Option<(usize, usize)>,
    /// Zero-based paragraph index within the text body.
    pub paragraph: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "json", serde(rename_all = "lowercase"))]
pub enum Severity {
    Error,
    Warning,
}

/// An issue found while analysing a template.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Problem {
    pub severity: Severity,
    /// Zero-based source slide index.
    pub slide: usize,
    #[cfg_attr(feature = "json", serde(skip_serializing_if = "Option::is_none"))]
    pub shape: Option<u32>,
    #[cfg_attr(feature = "json", serde(skip_serializing_if = "Option::is_none"))]
    pub paragraph: Option<usize>,
    pub code: ProblemCode,
    pub message: String,
}

macro_rules! problem_codes {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[non_exhaustive]
        #[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
        pub enum ProblemCode { $($name),+ }

        impl ProblemCode {
            /// The stable spelling of this problem code.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$name => stringify!($name)),+ }
            }
        }
    };
}

problem_codes!(
    InvalidTag,
    UnclosedTag,
    UnopenedTag,
    TagWhitespace,
    ReservedName,
    UnclosedSection,
    UnopenedSection,
    MismatchedSection,
    SectionPlacement,
    FieldInTag,
    BreakInTag,
    LockedText,
    UnsupportedParagraph,
    SectionCopy,
    InvalidDirective,
    DuplicateDirective,
    DirectiveLike,
    UnresolvedDirective,
    ConflictingHint,
    DuplicateLayout,
    RecursiveSection,
    ValueSectionConflict,
    ListTypeConflict,
    CurrentItemOutsideList,
    ShadowedName,
    SlideRead,
    SlideDuplicate,
    SlideDelete,
    SlideLink,
    SlideZoom,
    NoLayouts,
);

#[derive(Debug, Default)]
struct Body {
    // Notes use the speaker-notes body. Slide bodies retain their shape and cell.
    target: Option<SlideBody>,
    tags: Vec<LocatedTag>,
    directives: Vec<usize>,
}

#[derive(Debug)]
struct SlideBody {
    shape: crate::read::ShapePath,
    cell: Option<(usize, usize)>,
}

#[derive(Clone, Debug)]
enum Kind {
    Value,
    Current,
    Open { inverted: bool },
    Close,
}

#[derive(Debug)]
struct LocatedTag {
    name: String,
    kind: Kind,
    occurrence: Occurrence,
    range: Range<usize>,
    // Index of the enclosing opening tag and of the paired tag in this body.
    parent: Option<usize>,
    pair: Option<usize>,
    single_line: bool,
}

struct Diagnostics {
    slide: usize,
    problems: Vec<Problem>,
}

impl Diagnostics {
    fn add(
        &mut self,
        severity: Severity,
        code: ProblemCode,
        at: Option<&Occurrence>,
        message: impl Into<String>,
    ) {
        self.problems.push(Problem {
            severity,
            slide: self.slide,
            shape: at.map(|o| o.shape_id),
            paragraph: at.map(|o| o.paragraph),
            code,
            message: message.into(),
        });
    }

    fn error(&mut self, code: ProblemCode, at: Option<&Occurrence>, message: impl Into<String>) {
        self.add(Severity::Error, code, at, message);
    }
}

impl Template {
    /// Reads every slide and reports template problems together. An unreadable
    /// presentation package is returned as an error.
    pub fn analyze(pptx: &[u8]) -> Result<Self> {
        let mut presentation = Presentation::from_bytes(pptx.to_vec())?;
        let mut result = Self {
            layouts: Vec::new(),
            problems: Vec::new(),
            fingerprint: Some(Sha256::digest(pptx).into()),
            bodies: Vec::new(),
        };
        if presentation.slide_count() == 0 {
            result.problems.push(Problem {
                severity: Severity::Error,
                slide: 0,
                shape: None,
                paragraph: None,
                code: ProblemCode::NoLayouts,
                message: "The template has no slides.".into(),
            });
            return Ok(result);
        }
        let layouts = presentation.layouts();
        let cleanup = checks::remove_slide_references(&mut presentation);
        let mut names = BTreeSet::new();
        for slide_index in 0..presentation.slide_count() {
            let mut diag = Diagnostics {
                slide: slide_index,
                problems: Vec::new(),
            };
            if let Err(error) = &cleanup {
                diag.error(ProblemCode::SlideRead, None, error.to_string());
            }
            let slide_layout = match &layouts {
                Ok(layouts) => checks::slide_layout(&presentation, slide_index, layouts)
                    .inspect_err(|error| {
                        diag.error(ProblemCode::SlideRead, None, error.to_string())
                    })
                    .unwrap_or(None),
                Err(error) => {
                    diag.error(ProblemCode::SlideRead, None, error.to_string());
                    None
                }
            };
            let (bodies, definitions) = checks::analyze_slide(&mut presentation, &mut diag);
            let fields = scope::fields(&bodies, &definitions, &mut diag);
            let name = definitions
                .layout
                .as_ref()
                .map_or_else(|| format!("slide{}", slide_index + 1), |d| d.value.clone());
            if !names.insert(name.clone()) {
                diag.error(
                    ProblemCode::DuplicateLayout,
                    definitions.layout.as_ref().map(|d| &d.at),
                    format!("duplicate layout {name:?}"),
                );
            }
            result.layouts.push(Layout {
                name,
                description: definitions.description,
                slide_index,
                slide_layout,
                fields,
            });
            result.bodies.push(bodies);
            result.problems.extend(diag.problems);
        }
        Ok(result)
    }

    pub fn layouts(&self) -> &[Layout] {
        &self.layouts
    }

    /// Errors prevent rendering. Warnings report suspicious notes paragraphs.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }
}

fn occurrence(
    shape: Option<&crate::ShapeRef<'_>>,
    notes: bool,
    cell: Option<(usize, usize)>,
) -> Occurrence {
    Occurrence {
        shape_id: shape.and_then(|s| s.id().ok()).unwrap_or_default(),
        shape_name: shape.and_then(crate::ShapeRef::name).map(str::to_owned),
        placeholder: shape.and_then(crate::ShapeRef::placeholder).and_then(|p| {
            let idx = p.idx().ok()?;
            Some((p.kind().as_str().to_owned(), idx))
        }),
        notes,
        cell,
        paragraph: 0,
    }
}

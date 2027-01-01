//! # ooxml-core
//!
//! The format-agnostic foundation of ooxml-rs (ADR-0001, ADR-0002):
//!
//! - **Layer 1** — [`Package`]: an OPC zip whose untouched parts are copied
//!   through with their original compressed bytes.
//! - **Layer 2** — [`XmlDocument`] / [`RawNode`]: a lossless XML tree with
//!   per-element source spans and dirty flags, so untouched subtrees are
//!   written back byte-for-byte; [`Lens`] / [`LensMut`]: typed views and the
//!   schema-aware write primitives.
//! - **Layer 3** — [`opc`]: `[Content_Types].xml` and relationship
//!   registries, written only by `Package`'s append-only primitives
//!   (`add_part`, `add_relationship`, `set_content_type`) and by
//!   `remove_part`.
//!
//! Schema knowledge ([`ElementSpec`] implementations) is generated into the
//! `ooxml-schema` crate; see `README.md` for the API tour.

/// Is the hand mutant `$m` (`xml::mutant`, ADR-0024 C6) switched on? Always `false` outside tests.
macro_rules! mutated {
    ($m:ident) => {{
        #[cfg(test)]
        let on = crate::xml::mutant::on(crate::xml::mutant::Mutant::$m);
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

pub mod doc_props;
pub mod error;
pub mod lens;
pub mod name;
pub mod opc;
pub mod package;
pub mod parts;
pub mod schema;
pub mod value;
pub mod xml;

pub use error::{DetachRefusal, Error, MoveRefusal, Result, WellFormedness};
#[doc(hidden)]
pub use error::__surface_kinds;
pub use lens::{Detached, Lens, LensMut, MoveSource, NsDecl, SamePartDetached, SamePartOptions};
pub use name::{QName, XName};
#[doc(hidden)]
pub use package::{ArchiveId, ChunkBoundaries, ChunkKey, ChunkedEntry, PartMemo, PartRev, PartView, SourceId};
#[doc(hidden)]
pub use xml::DocToken as TreeId;
pub use package::{
    IncomingRelationship, Package, PartContent, PartNameRequest, PartState, PartStateKind, Rebase, RebaseDeclined, RegistryPlan, RegistryRefusal, RemoveRefusal,
    RemovedPart, RemovedParts, Target, write_atomic,
};
pub use schema::{AttrError, AttrSpec, ChildOf, Content, Detachable, ElementSpec, EnumType, EnumValue, SameType, SimpleType, Slot, UniqueAttr, Wildcard};
pub use xml::{DEFAULT_MAX_DEPTH, DEFAULT_MAX_PACKAGE_BYTES, DEFAULT_MAX_PART_BYTES, ElementSpan, LeafStep, ParseOptions, RawAttr, RawItem, RawNode, RawText, RebaseDeclineReason, XmlDocument};

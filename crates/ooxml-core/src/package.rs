//! Layer 1: OPC part-level passthrough (ADR-0001).
//!
//! Every part is in one of three states:
//!
//! - [`PartState::Raw`] — never parsed; written with
//!   `ZipWriter::raw_copy_file` (name, compression method, CRC-32 and
//!   compressed bytes unchanged).
//! - [`PartState::Parsed`] — parsed into an [`XmlDocument`]. While the tree
//!   has no dirty node it is *also* raw-copied: parsing for inspection never
//!   changes the output.
//! - [`PartState::Replaced`] — new bytes from [`Package::set_part`]; written
//!   fresh. A `Parsed` part with dirty nodes is re-serialized by the Layer 2
//!   rules and written fresh as well.
//!
//! [`Package::open`] reads the whole file into memory, and [`Package::save`]
//! writes a temporary file in the destination directory and renames it into
//! place, so saving over the source path is safe and a crash never leaves a
//! half-written file behind.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{BufWriter, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{Error, Result};
use crate::name::STRICT_NS_PREFIX;
use crate::opc::{CONTENT_TYPES_PART, ContentTypes, REL_OFFICE_DOCUMENT, Relationships, normalize_part_name, rels_part_name, same_part_name, xml_trim};
use crate::xml::{ParseOptions, XmlDocument};

mod add;
mod chunked;
mod memo;
mod rebase;
#[doc(hidden)]
pub use memo::{ArchiveId, PartMemo, PartRev, PartView, SourceId};
#[doc(hidden)]
pub use chunked::{ChunkBoundaries, ChunkKey, ChunkedEntry};
pub use rebase::{Rebase, RebaseDeclined, RebasableBytes};
pub use add::{
    IncomingRelationship, PartContent, PartNameRequest, RELATIONSHIPS_CONTENT_TYPE, RegistryPlan, RegistryRefusal, RemovedParts, Target,
};

/// `[Content_Types].xml` or a relationships part.
fn is_opc_metadata(name: &str) -> bool {
    name == CONTENT_TYPES_PART || name.ends_with(".rels")
}

/// OLE/CFB compound file signature (encrypted or legacy binary Office files).
const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// The state of one part.
#[derive(Clone, Debug)]
pub enum PartState {
    /// Never parsed; raw-copied on save.
    Raw,
    /// Parsed; raw-copied on save unless the tree is dirty.
    Parsed(XmlDocument),
    /// Replaced wholesale; written fresh on save.
    Replaced(Vec<u8>),
}

/// What [`Package::remove_part`] removed besides the part itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemovedPart {
    /// `(relationships part, relationship Id)` of every relationship that
    /// pointed at the part, in package order.
    pub relationships: Vec<(String, String)>,
    /// Whether an `Override` for the part was removed from
    /// `[Content_Types].xml`.
    pub content_type_override: bool,
}

/// Why [`Package::remove_part`] refused (nothing was changed).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RemoveRefusal {
    /// `[Content_Types].xml` or a relationships part.
    RegistryPart,
    /// The part has a relationships part of its own.
    HasOwnRelationships {
        /// That relationships part.
        rels: String,
    },
    /// A relationship to the part has a type the caller did not allow (the
    /// part may be referenced implicitly by that type).
    RelationshipTypeNotAllowed {
        /// The relationships part.
        rels: String,
        /// The relationship `Id`.
        id: String,
        /// Its `Type`.
        rel_type: String,
    },
    /// The source part still refers to a relationship that would be removed.
    StillReferenced {
        /// The source part.
        source: String,
        /// The relationship `Id`.
        id: String,
    },
    /// The source part could not be scanned for references.
    SourceNotScannable {
        /// The source part.
        source: String,
        /// Why.
        reason: String,
    },
    /// A relationship's target has the part's file name as its last segment
    /// (unescaped, percent-decoded, `\` counted as a separator) but resolves
    /// to no existing part: a spelling this code does not resolve might still
    /// point at the part (safety net; refusing is the safe side). An
    /// *unreadable* relationships part that mentions the file name refuses
    /// with [`RemoveRefusal::RegistryNotEditable`] instead.
    UnresolvedMention {
        /// The relationships part.
        rels: String,
    },
    /// A registry part that must change cannot be edited in place.
    RegistryNotEditable {
        /// The registry part.
        part: String,
        /// Why (replaced wholesale, not well-formed, wrong root).
        reason: String,
    },
}

impl std::fmt::Display for RemoveRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RemoveRefusal::RegistryPart => write!(f, "registry parts cannot be removed"),
            RemoveRefusal::HasOwnRelationships { rels } => {
                write!(f, "the part has relationships of its own ({rels}); cascading removal is not supported")
            }
            RemoveRefusal::RelationshipTypeNotAllowed { rels, id, rel_type } => {
                write!(f, "relationship {id} in {rels} has type {rel_type}, which the caller did not allow")
            }
            RemoveRefusal::StillReferenced { source, id } => write!(f, "{source} still refers to relationship {id}"),
            RemoveRefusal::SourceNotScannable { source, reason } => write!(f, "cannot scan {source} for references: {reason}"),
            RemoveRefusal::UnresolvedMention { rels } => {
                write!(f, "a relationship in {rels} has the part's file name but resolves to no part")
            }
            RemoveRefusal::RegistryNotEditable { part, reason } => write!(f, "{part} cannot be edited in place: {reason}"),
        }
    }
}

/// [`PartState`] without the payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartStateKind {
    /// See [`PartState::Raw`].
    Raw,
    /// See [`PartState::Parsed`]; `dirty` = has edited nodes.
    Parsed {
        /// The tree has at least one dirty node.
        dirty: bool,
    },
    /// See [`PartState::Replaced`].
    Replaced,
}

#[derive(Clone, Debug)]
struct Part {
    name: String,
    /// Index of the original zip entry (meaningless for an added part).
    index: usize,
    /// The content is not the original entry's: an added part, or an
    /// existing part given a new tree by a registry plan (`stage_part`,
    /// review of PR #38 M2). It is always written fresh, whatever its state,
    /// and `read_part` serializes it.
    detached: bool,
    compression: CompressionMethod,
    state: PartState,
    /// The part's revision number and what is memoized for it.
    rev: Rev,
    /// The chunks of this part's entry that a later save may reuse (ADR-0030 §4).
    /// Set by every rebase, to the table of the output or to none.
    deflated: Option<chunked::ChunkTable>,
}

/// A part's revision number (ADR-0032 §2: `PartRev::Edited(n)` while the part
/// is not raw-copied) and the memo that belongs to it: a new number starts
/// with an empty memo, so the memo is keyed by the revision (M7).
#[derive(Clone, Debug, Default)]
struct Rev {
    n: u64,
    /// Internal targets as seen by registry name allocation.
    name_targets: std::sync::OnceLock<Vec<(String, String)>>,
}

/// An OPC package (zip of parts) opened for lossless editing.
#[derive(Debug)]
pub struct Package {
    archive: ZipArchive<Cursor<Arc<[u8]>>>,
    /// Names `archive`'s bytes (ADR-0032 §3).
    archive_id: ArchiveId,
    parts: Vec<Part>,
    part_indices: std::collections::HashMap<String, usize>,
    content_types: ContentTypes,
    package_rels: Relationships,
    parse_options: ParseOptions,
    /// Process-unique id, so a [`RegistryPlan`] is applied only to the
    /// package it was planned against.
    id: u64,
    /// Bumped by every change; a plan made before a change is stale.
    generation: u64,
    /// Parts removed in this session (never reused by numbered names).
    removed_names: Vec<String>,
    /// `(relationships part, Id)` removed in this session: a new `Id` stays
    /// above them (session high-water; ADR-0009 review m2).
    removed_rel_ids: Vec<(String, String)>,
    /// Chunk boundary functions by content type (ADR-0030 §2).
    chunk_boundaries: Vec<(String, ChunkBoundaries)>,
    /// The DEFLATE level of fresh parts (ADR-0030 D4).
    deflate_level: u32,
}

impl Package {
    /// Creates an independent editing candidate from the current package state.
    ///
    /// The original ZIP bytes are shared. Parsed parts and staged edits are
    /// copied, and registry plans belong to their original package only.
    pub fn fork(&self) -> Self {
        Self {
            archive: self.archive.clone(),
            archive_id: self.archive_id,
            parts: self.parts.clone(),
            part_indices: self.part_indices.clone(),
            content_types: self.content_types.clone(),
            package_rels: self.package_rels.clone(),
            parse_options: self.parse_options,
            id: add::new_package_id(),
            generation: self.generation,
            removed_names: self.removed_names.clone(),
            removed_rel_ids: self.removed_rel_ids.clone(),
            chunk_boundaries: self.chunk_boundaries.clone(),
            deflate_level: self.deflate_level,
        }
    }

    /// Opens a package file. The whole file is read into memory first.
    ///
    /// Errors: [`Error::EncryptedPackage`] for an OLE/CFB file,
    /// [`Error::StrictNotSupported`] for ECMA-376 Strict packages,
    /// [`Error::Package`] `"duplicate part name …"` when two zip entries
    /// name the same OPC part (equal after ASCII case folding and
    /// percent-decoding; an invalid package, ADR-0001 Layer 1 note).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::from_bytes(fs::read(path)?)
    }

    /// Opens a package from bytes.
    pub fn from_bytes(data: impl Into<Arc<[u8]>>) -> Result<Self> {
        Self::from_bytes_with(data, ParseOptions::default())
    }

    /// [`Self::open`] with explicit XML [`ParseOptions`].
    pub fn open_with(path: impl AsRef<Path>, options: ParseOptions) -> Result<Self> {
        Self::from_bytes_with(fs::read(path)?, options)
    }

    /// [`Self::from_bytes`] with explicit XML [`ParseOptions`], used for
    /// the parts parsed through [`Self::xml_part`] / [`Self::xml_part_mut`].
    ///
    /// OPC metadata (`[Content_Types].xml` and `.rels` parts) is never
    /// parsed with a limit below [`DEFAULT_MAX_DEPTH`](crate::xml::DEFAULT_MAX_DEPTH):
    /// the open-time readers and [`Self::relationships`] use
    /// [`ParseOptions::default`], and `xml_part` on a metadata part uses
    /// the larger of the default and `options.max_depth`. A lowered limit
    /// therefore never turns valid package metadata into an error.
    pub fn from_bytes_with(data: impl Into<Arc<[u8]>>, options: ParseOptions) -> Result<Self> {
        Self::from_bytes_under(data, options, ArchiveId::fresh())
    }

    /// [`Self::from_bytes_with`] under a given [`ArchiveId`] (ADR-0032 §3: the
    /// Journal opens every shadow of its Base under the Base's id). The caller
    /// guarantees that `id` names these bytes and no others.
    #[doc(hidden)]
    pub fn from_bytes_under(data: impl Into<Arc<[u8]>>, options: ParseOptions, id: ArchiveId) -> Result<Self> {
        let id = if mutated!(ArchiveIdIgnored) { ArchiveId::fresh() } else { id };
        let data: Arc<[u8]> = data.into();
        if data.starts_with(&CFB_MAGIC) {
            return Err(Error::EncryptedPackage);
        }
        let len = data.len() as u64;
        let mut archive = ZipArchive::new(Cursor::new(data))?;
        let mut parts = Vec::with_capacity(archive.len());
        let mut declared: u64 = 0;
        // OPC part-name equivalence (ASCII case-insensitive, an IRI entry
        // name equals its percent-encoded form; review N8): each name is
        // normalized once, so the check is linear (review N11).
        let mut part_indices = std::collections::HashMap::with_capacity(archive.len());
        let mut seen = std::collections::HashSet::with_capacity(archive.len());
        for index in 0..archive.len() {
            let file = archive.by_index_raw(index)?;
            let name = file.name()?.into_owned();
            // Raw copy writes `compressed_size` bytes from `data_start`: data
            // that is not all inside the archive would come out different
            // (fuzz finding F-2), so such an entry is refused here.
            let end = file.data_start().map_or(u64::MAX, |start| start.saturating_add(file.compressed_size()));
            if end > len {
                return Err(Error::TruncatedEntry { part: name, end, len });
            }
            declared = declared.saturating_add(file.size());
            if !seen.insert(normalize_part_name(&name)) {
                return Err(Error::Package(format!("duplicate part name {name:?}")));
            }
            part_indices.insert(name.clone(), index);
            parts.push(Part { name, index, detached: false, compression: file.compression(), state: PartState::Raw, rev: Rev::default(), deflated: None });
        }
        if declared > options.max_package_bytes {
            return Err(Error::PackageTooLarge { size: declared, limit: options.max_package_bytes });
        }
        let mut pkg = Package {
            archive,
            archive_id: id,
            parts,
            part_indices,
            content_types: ContentTypes::default(),
            package_rels: Relationships::empty(None),
            parse_options: options,
            id: add::new_package_id(),
            generation: 0,
            removed_names: Vec::new(),
            removed_rel_ids: Vec::new(),
            chunk_boundaries: Vec::new(),
            deflate_level: chunked::LEVEL,
        };
        pkg.content_types = ContentTypes::parse(&pkg.read_part(CONTENT_TYPES_PART)?)?;
        // matched as the registry matches it (OPC names are case-insensitive;
        // PR #38 review round 3, n13)
        if let Some(i) = pkg.find_ci(&rels_part_name(None)) {
            let rels_name = pkg.parts[i].name.clone();
            pkg.package_rels = Relationships::parse(None, &pkg.read_part(&rels_name)?)?;
        }
        if let Some(strict) = pkg.package_rels.iter().find(|r| r.rel_type.starts_with(STRICT_NS_PREFIX)) {
            return Err(Error::StrictNotSupported(strict.rel_type.clone()));
        }
        Ok(pkg)
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.part_indices.get(name).copied()
    }

    fn get(&self, name: &str) -> Result<&Part> {
        self.find(name).map(|i| &self.parts[i]).ok_or_else(|| Error::PartNotFound(name.into()))
    }

    /// The XML parse options this package uses.
    pub fn parse_options(&self) -> ParseOptions {
        self.parse_options
    }

    /// Part (zip entry) names in original order.
    pub fn part_names(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().map(|p| p.name.as_str())
    }

    /// Original ZIP modification time as year, month, day, hour, minute and second.
    pub fn part_modified(&self, name: &str) -> Option<[u16; 6]> {
        let part = self.get(name).ok()?;
        if part.detached {
            return None;
        }
        let mut archive = self.archive.clone();
        let time = archive.by_index_raw(part.index).ok()?.last_modified()?;
        Some([time.year(), time.month().into(), time.day().into(), time.hour().into(),
            time.minute().into(), time.second().into()])
    }

    /// The stored zip entry name for an OPC-equivalent part name, if present.
    pub fn part_name(&self, name: &str) -> Option<&str> {
        self.find_ci(name).map(|i| self.parts[i].name.as_str())
    }

    /// Does the package have this part?
    pub fn contains(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// Current state of a part.
    pub fn state(&self, name: &str) -> Option<PartStateKind> {
        self.find(name).map(|i| match &self.parts[i].state {
            PartState::Raw => PartStateKind::Raw,
            PartState::Parsed(d) => PartStateKind::Parsed { dirty: d.is_dirty() },
            PartState::Replaced(_) => PartStateKind::Replaced,
        })
    }

    /// Decompresses a part's original bytes, within
    /// [`ParseOptions::max_part_bytes`]. The declared size only decides the
    /// refusal, never the allocation (fuzz finding F-6: a 10-byte entry can
    /// declare 4 GB); the buffer grows with the data actually read.
    fn read_original(&self, part: &Part) -> Result<Vec<u8>> {
        self.read_original_with_limit(part, self.parse_options.max_part_bytes)
    }

    fn read_original_with_limit(&self, part: &Part, limit: u64) -> Result<Vec<u8>> {
        /// First allocation; `read_to_end` grows the buffer from there.
        const INITIAL: u64 = 64 * 1024;
        let too_large = || Error::PartTooLarge { part: part.name.clone(), limit };
        let mut archive = self.archive.clone();
        let file = archive.by_index(part.index)?;
        let declared = file.size();
        if declared > limit {
            return Err(too_large());
        }
        let mut buf = Vec::with_capacity(declared.min(INITIAL) as usize);
        file.take(limit.saturating_add(1)).read_to_end(&mut buf)?;
        if buf.len() as u64 > limit {
            return Err(too_large());
        }
        Ok(buf)
    }

    /// The current (decompressed) content of a part: original bytes, the
    /// serialized tree, or the replacement bytes.
    pub fn read_part(&self, name: &str) -> Result<Vec<u8>> {
        self.read_current(self.get(name)?, self.parse_options.max_part_bytes)
    }

    fn read_current(&self, part: &Part, limit: u64) -> Result<Vec<u8>> {
        match &part.state {
            PartState::Raw => self.read_original_with_limit(part, limit),
            PartState::Parsed(d) if !d.is_dirty() && !part.detached => {
                self.read_original_with_limit(part, limit)
            }
            PartState::Parsed(d) => Ok(d.serialize().into_bytes()),
            PartState::Replaced(b) => Ok(b.clone()),
        }
    }

    fn parse_current(&self, part: &Part, mut options: ParseOptions) -> Result<XmlDocument> {
        options.max_depth = options.max_depth.min(self.parse_options.max_depth);
        if is_opc_metadata(&part.name) {
            options.max_depth = options.max_depth.max(crate::xml::DEFAULT_MAX_DEPTH);
        }
        let limit = self.parse_options.max_part_bytes.min(options.max_part_bytes);
        let bytes = self.read_current(part, limit)?;
        let mut doc = if options.defer.is_empty() {
            XmlDocument::parse_with(&bytes, &options)
        } else {
            XmlDocument::parse_inflated(bytes, &options)
        }?;
        // the text is the original entry exactly when the part is raw-copied (ADR-0032 §1)
        if let Some(PartRev::Original(id)) = self.rev_of(part) {
            doc.set_source_id(id);
        }
        Ok(doc)
    }

    /// Parses the current content of a part into a fresh, owned XML tree.
    ///
    /// The part state and package generation are unchanged. An existing
    /// cached tree is left in place.
    pub fn parse_part(&self, name: &str) -> Result<XmlDocument> {
        self.parse_part_with(name, &self.parse_options)
    }

    /// Parses the current content with explicit options, without caching it.
    ///
    /// The stricter package and explicit depth limits apply, subject to the
    /// OPC metadata depth floor. When the bytes come from the original ZIP
    /// entry, the stricter per-part inflation limit applies.
    pub fn parse_part_with(&self, name: &str, options: &ParseOptions) -> Result<XmlDocument> {
        self.parse_current(self.get(name)?, *options)
    }

    /// Releases a clean cached tree that is backed by the original ZIP entry.
    ///
    /// Returns whether the tree was released. On success, previously built
    /// registry plans for this package become stale.
    pub fn release_part(&mut self, name: &str) -> bool {
        let Some(i) = self.find(name) else {
            return false;
        };
        let part = &mut self.parts[i];
        if part.detached || !matches!(&part.state, PartState::Parsed(doc) if !doc.is_dirty()) {
            return false;
        }
        part.state = PartState::Raw;
        // the table holds the old source text; a reparse gets a new one, so it is never consulted again
        part.deflated = None;
        self.changed(i, "release_part");
        true
    }

    fn ensure_parsed(&mut self, name: &str, options: ParseOptions) -> Result<usize> {
        let i = self.find(name).ok_or_else(|| Error::PartNotFound(name.into()))?;
        match self.parts[i].state {
            PartState::Parsed(_) => {}
            PartState::Raw => {
                let doc = self.parse_current(&self.parts[i], options)?;
                self.parts[i].state = PartState::Parsed(doc);
            }
            PartState::Replaced(_) => {
                return Err(Error::Package(format!("part {name:?} was replaced and cannot be parsed in place")));
            }
        }
        Ok(i)
    }

    /// Parses a part (once) and returns its tree. Parsing alone never changes
    /// the saved output.
    pub fn xml_part(&mut self, name: &str) -> Result<&XmlDocument> {
        let options = self.parse_options;
        self.xml_part_with(name, &options)
    }

    /// Parses with the given options on first access. A cached tree keeps the
    /// options it was parsed with. On first access, the stricter byte and
    /// depth limits apply, subject to the OPC metadata depth floor.
    pub fn xml_part_with(&mut self, name: &str, options: &ParseOptions) -> Result<&XmlDocument> {
        let i = self.ensure_parsed(name, *options)?;
        match &self.parts[i].state {
            PartState::Parsed(d) => Ok(d),
            _ => unreachable!(),
        }
    }

    /// The tree of a part that [`Self::xml_part`] or [`Self::xml_part_mut`]
    /// already parsed, without parsing: `None` if the part is missing, still
    /// `Raw`, or `Replaced`. Lets a format crate parse its parts once (at
    /// open) and then serve reads through `&self`.
    pub fn parsed_part(&self, name: &str) -> Option<&XmlDocument> {
        match &self.parts[self.find(name)?].state {
            PartState::Parsed(d) => Some(d),
            _ => None,
        }
    }

    /// Parses a part (once) and returns its tree for editing through
    /// [`XmlDocument::lens_mut`].
    pub fn xml_part_mut(&mut self, name: &str) -> Result<&mut XmlDocument> {
        let i = self.ensure_parsed(name, self.parse_options)?;
        // The caller may edit the tree: a registry plan made before is stale.
        self.changed(i, "xml_part_mut");
        match &mut self.parts[i].state {
            PartState::Parsed(d) => Ok(d),
            _ => unreachable!(),
        }
    }

    /// Replaces an existing part's bytes wholesale. A name that is not a part
    /// is [`Error::NewPartUnsupported`]: new parts go through
    /// [`Self::add_part`], which registers the content type as well.
    pub fn set_part(&mut self, name: &str, bytes: impl Into<Vec<u8>>) -> Result<()> {
        let i = self.find(name).ok_or_else(|| Error::NewPartUnsupported(name.into()))?;
        self.parts[i].state = PartState::Replaced(bytes.into());
        self.parts[i].deflated = None;
        self.changed(i, "set_part");
        Ok(())
    }

    /// Whether the part is detached: re-registered by a registry plan, so it
    /// has no original bytes to go back to ([`Self::reset_part`] refuses it).
    /// `false` for a name that is not a part.
    pub fn is_detached(&self, name: &str) -> bool {
        self.find(name).is_some_and(|i| self.parts[i].detached)
    }

    /// Forgets a part's parsed edits: drops its tree so it reads and saves
    /// from its original bytes again (ADR-0024 C4: a registry part left with
    /// no session item goes back to its Base node, clean, and raw-copies on
    /// save). A part that was never parsed is already there. Refuses with
    /// [`Error::PartNotFound`] for a name that is not a part, and with
    /// [`Error::Package`] for a replaced or detached part, whose original
    /// bytes are not its content; both change nothing.
    pub fn reset_part(&mut self, name: &str) -> Result<()> {
        let i = self.find(name).ok_or_else(|| Error::PartNotFound(name.into()))?;
        if self.parts[i].detached {
            return Err(Error::Package(format!("part {name:?} is detached and has no original bytes")));
        }
        match self.parts[i].state {
            PartState::Parsed(_) => {
                self.parts[i].state = PartState::Raw;
                self.parts[i].deflated = None;
                self.changed(i, "reset_part");
                Ok(())
            }
            PartState::Raw => Ok(()),
            PartState::Replaced(_) => Err(Error::Package(format!("part {name:?} was replaced and cannot go back"))),
        }
    }

    /// Removes a part together with its registrations: every internal
    /// relationship (in any relationships part) that resolves to it, and every
    /// `Override` for it in `[Content_Types].xml`. A `Default` is never
    /// touched.
    ///
    /// This is the narrow exception to ADR-0001 Layer 3's append-only
    /// registries (ADR-0001 interim note of 2026-11-16, ADR-0003 §4.3): an
    /// entry is removed only together with the part it registers, and no
    /// remaining entry is renumbered. Each removed element goes together with
    /// the whitespace-only text immediately before it, so indented registry
    /// parts stay tidy; nothing else in those parts changes.
    ///
    /// `allowed_rel_types`: every relationship that points at the part must
    /// have one of these types. A part found by relationship **type** (styles,
    /// shared strings, theme, calcChain, …) is referenced implicitly, which no
    /// scan can see, so the caller states which types it knows to be safe to
    /// drop (xlsx Phase1 passes only [`crate::opc::REL_CALC_CHAIN`]). The
    /// match is exact: Strict types (e.g.
    /// [`crate::opc::REL_CALC_CHAIN_STRICT`]) are separate entries. An empty
    /// slice still removes a part that no relationship points at.
    ///
    /// Refusals, all decided by the same validation as
    /// [`Self::check_remove_part`] before anything changes (no part changes
    /// state either): [`Error::PartNotFound`], or
    /// [`Error::RemovePartRefused`] with a [`RemoveRefusal`]:
    ///
    /// - `RegistryPart`: `[Content_Types].xml` or a relationships part;
    /// - `HasOwnRelationships`: the part has a relationships part (no
    ///   cascading removal);
    /// - `RelationshipTypeNotAllowed`: a relationship to it has a type not in
    ///   `allowed_rel_types`;
    /// - `StillReferenced`: the source part of a removed relationship has an
    ///   attribute (in any namespace: `r:id`, VML `o:relid`, Strict, …) whose
    ///   value, after XML unescaping, is that relationship's `Id`;
    /// - `SourceNotScannable`: that source part is not well-formed XML;
    /// - `RegistryNotEditable`: a registry part that must change was replaced
    ///   wholesale or cannot be parsed (a relationships part that cannot be
    ///   parsed and does not mention the part's file name is ignored).
    ///
    /// - `UnresolvedMention`: a relationship's target has the part's file
    ///   name as its last segment but resolves to no existing part (safety
    ///   net).
    ///
    /// Part names follow OPC equivalence: ASCII case-insensitive and
    /// percent-decoded, for the part, source parts, `_rels` folders, its own
    /// `.rels`, targets and `Override`s; XML whitespace around `Target` and
    /// `Id` is collapsed (`xsd:anyURI`, `xsd:ID`). Only the root
    /// `_rels/.rels` holds package relationships. After a successful
    /// validation the removal itself cannot fail.
    pub fn remove_part(&mut self, name: &str, allowed_rel_types: &[&str]) -> Result<RemovedPart> {
        let (plan, removed) = self.plan_removal(name, allowed_rel_types)?;
        self.apply(plan)?;
        Ok(removed)
    }

    /// The validation of [`Self::remove_part`], without changing anything
    /// (not even part states). If it returns `Ok`, `remove_part` with the
    /// same arguments succeeds as long as the package is not changed in
    /// between: both run this same validation. Lets a format crate validate
    /// a multi-part edit before applying any of it.
    pub fn check_remove_part(&self, name: &str, allowed_rel_types: &[&str]) -> Result<()> {
        self.plan_removal(name, allowed_rel_types).map(drop)
    }

    /// `remove_part` is the one-part case of [`RegistryPlan::remove_parts`]
    /// (one implementation of the removal rules; review of PR #38 m7), plus
    /// the `HasOwnRelationships` refusal and its own error type.
    fn plan_removal(&self, name: &str, allowed_rel_types: &[&str]) -> Result<(RegistryPlan, RemovedPart)> {
        let idx = self.find_ci(name).ok_or_else(|| Error::PartNotFound(name.into()))?;
        let name = self.parts[idx].name.clone();
        let refuse = |reason: RemoveRefusal| Error::RemovePartRefused { part: name.clone(), reason };
        if name.eq_ignore_ascii_case(CONTENT_TYPES_PART) || is_rels_part(&normalize_part_name(&name)) {
            return Err(refuse(RemoveRefusal::RegistryPart));
        }
        if let Some(i) = self.find_ci(&rels_part_name(Some(&name))) {
            return Err(refuse(RemoveRefusal::HasOwnRelationships { rels: self.parts[i].name.clone() }));
        }
        let mut plan = RegistryPlan::new(self);
        let removed = plan.remove_parts(self, &[name.as_str()], allowed_rel_types).map_err(|e| match e {
            Error::RegistryRefused { reason: RegistryRefusal::Remove(r), .. } => refuse(r),
            Error::RegistryRefused { reason: RegistryRefusal::RegistryPart, .. } => refuse(RemoveRefusal::RegistryPart),
            Error::RegistryRefused { reason: RegistryRefusal::PartNotFound, .. } => Error::PartNotFound(name.clone()),
            e => e,
        })?;
        Ok((plan, RemovedPart { relationships: removed.relationships, content_type_override: removed.overrides > 0 }))
    }

    /// Revision of the package contents, for invalidating derived read caches.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Every change to the package goes through here: a registry plan made
    /// before it is stale (review of PR #38 m2).
    fn touch(&mut self) {
        self.generation += 1;
    }

    /// The content of part `i` changed (or may change through a borrow): it
    /// gets a new revision number, with an empty memo, and the package a new
    /// generation (ADR-0032 §2).
    fn changed(&mut self, i: usize, by: &'static str) {
        self.touch();
        #[cfg(test)]
        if crate::xml::mutant::on(crate::xml::mutant::Mutant::RevSkipped(by)) {
            return;
        }
        let _ = by;
        // the mutant: a counter per package, which a fork copies
        let n = if mutated!(RevPerPackage) { self.generation } else { memo::next_id() };
        self.parts[i].rev = Rev { n, name_targets: Default::default() };
    }

    /// The archive id of the package's original (ADR-0032 §3).
    #[doc(hidden)]
    pub fn archive_id(&self) -> ArchiveId {
        self.archive_id
    }

    /// The part's [`PartRev`] (ADR-0032 §1), or `None` for a name that is not
    /// a part. A read never changes it.
    #[doc(hidden)]
    pub fn part_rev(&self, name: &str) -> Option<PartRev> {
        self.rev_of(&self.parts[self.find(name)?])
    }

    fn rev_of(&self, part: &Part) -> Option<PartRev> {
        let raw_copied = match &part.state {
            PartState::Raw => true,
            PartState::Parsed(d) => !d.is_dirty() && !part.detached,
            PartState::Replaced(_) => false,
        };
        Some(if raw_copied { PartRev::Original(SourceId::entry(self.archive_id, part.index)) } else { PartRev::Edited(part.rev.n) })
    }

    /// The part equivalent to `name` under OPC part-name equivalence
    /// (ASCII case-insensitive, percent-decoded).
    fn find_ci(&self, name: &str) -> Option<usize> {
        self.parts.iter().position(|p| same_part_name(&p.name, name))
    }

    /// The relationships parts of the package, each with whom it belongs to
    /// (review of PR #14 N17, PR #38 M1: the **one** place that derives a
    /// relationships part's source and base). Source and base come from the
    /// part's **raw** name; looking the source up (`find_ci`) decodes once.
    /// A part that is a relationships part only after percent-decoding
    /// (`%5Frels`, `.rel%73`: invalid OPC names) cannot be attributed and is
    /// reported as [`RelsKind::Unattributable`].
    fn rels_parts(&self) -> impl Iterator<Item = (usize, RelsKind)> + '_ {
        self.parts.iter().enumerate().filter_map(|(i, p)| rels_kind(&p.name).map(|k| (i, k)))
    }

    /// `[Content_Types].xml`, as opened.
    pub fn content_types(&self) -> &ContentTypes {
        &self.content_types
    }

    /// Content type of a part.
    pub fn content_type(&self, name: &str) -> Option<&str> {
        self.content_types.content_type_of(name)
    }

    /// Package-level relationships (`_rels/.rels`), as opened.
    pub fn package_relationships(&self) -> &Relationships {
        &self.package_rels
    }

    /// Relationships of a part (empty if it has no relationships part).
    pub fn relationships(&self, source: &str) -> Result<Relationships> {
        // OPC equivalence, as the registry operations look it up (review of
        // PR #38 round 2, n5: `Sheet1.xml` with `_rels/sheet1.xml.rels`)
        let Some(i) = self.find_ci(&rels_part_name(Some(source))) else {
            return Ok(Relationships::empty(Some(source)));
        };
        Relationships::parse(Some(source), &self.read_part(&self.parts[i].name)?)
    }

    /// The stored ZIP entry for the package's internal `officeDocument`
    /// relationship under OPC part-name equivalence, e.g. `xl/workbook.xml`.
    /// If no entry matches, returns the resolved target as-is.
    pub fn main_document_part(&self) -> Option<String> {
        let rel = self.package_rels.by_type(REL_OFFICE_DOCUMENT).next()?;
        let target = self.package_rels.resolve(rel)?;
        if self.contains(&target) {
            return Some(target);
        }
        Some(self.part_name(&target).map(str::to_owned).unwrap_or(target))
    }

    /// Registers the chunk boundary function of a content type (ADR-0030 §2):
    /// a fresh `Deflated` part of that type with at least 1 MiB of text that
    /// `boundaries` cuts into two or more chunks is written as a chunked
    /// DEFLATE stream by [`Self::to_bytes`], [`Self::write_to`],
    /// [`Self::save`] and [`Self::to_bytes_rebasable`]. A second call for the
    /// same type replaces the first. Changes no content.
    #[doc(hidden)]
    pub fn set_chunk_boundaries(&mut self, content_type: &str, boundaries: ChunkBoundaries) {
        self.chunk_boundaries.retain(|(t, _)| t != content_type);
        self.chunk_boundaries.push((content_type.to_owned(), boundaries));
    }

    /// Sets the DEFLATE level (0–9, default 6) of the parts the next saves
    /// write fresh, chunked or not (ADR-0030 D4); raw-copied parts keep their
    /// bytes. A chunk table is reused only at the level it was written at.
    /// Changes no content.
    ///
    /// # Errors
    /// [`Error::Package`] for a level above 9; nothing changed.
    #[doc(hidden)]
    pub fn set_deflate_level(&mut self, level: u8) -> Result<()> {
        if level > 9 {
            return Err(Error::Package(format!("DEFLATE level {level} is not in 0..=9")));
        }
        self.deflate_level = u32::from(level);
        Ok(())
    }

    /// The number of chunks in the table the next save of `part` consults
    /// (ADR-0030 §4), or `None` when it consults none. For tests.
    #[doc(hidden)]
    pub fn chunk_table_len(&self, part: &str) -> Option<usize> {
        let part = self.get(part).ok()?;
        let PartState::Parsed(d) = &part.state else { return None };
        chunked::consulted(part.deflated.as_ref(), d.source_arc(), part.detached).map(|t| t.len())
    }

    fn chunk_boundaries_of(&self, part: &str) -> Option<ChunkBoundaries> {
        let content_type = self.content_type(part)?;
        self.chunk_boundaries.iter().find(|(t, _)| t == content_type).map(|&(_, f)| f)
    }

    /// Writes the package. `Raw` and dirty-free `Parsed` parts are
    /// raw-copied; part order is preserved.
    pub fn write_to<W: Write + Seek>(&self, writer: W) -> Result<W> {
        self.write_with_compression(writer, None, None, true, false)
    }

    /// `fresh_only` applies only with `compression: Some`: the requested
    /// method is used solely for the parts written fresh in this save
    /// (dirty `Parsed`, `Replaced`, detached), while `Raw` and dirty-free
    /// `Parsed` parts raw-copy whatever they use.
    fn write_with_compression<W: Write + Seek>(
        &self, writer: W, compression: Option<CompressionMethod>, deflate_level: Option<i64>, chunk: bool, fresh_only: bool,
    ) -> Result<W> {
        self.write_parts(writer, compression, deflate_level, chunk, fresh_only, Vec::new())
    }

    /// Writes the package as [`Self::write_to`] does, except that each part
    /// named in `entries` is taken from its [`ChunkedEntry`] (ADR-0042 §7): the
    /// part's own state is neither read nor serialized. Every name must be a
    /// part, or nothing is written.
    #[doc(hidden)]
    pub fn write_to_with_entries<W: Write + Seek>(&self, writer: W, entries: Vec<(String, ChunkedEntry)>) -> Result<W> {
        if let Some((name, _)) = entries.iter().find(|(name, _)| self.find(name).is_none()) {
            return Err(Error::PartNotFound(name.clone()));
        }
        self.write_parts(writer, None, None, true, false, entries)
    }

    fn write_parts<W: Write + Seek>(
        &self, writer: W, compression: Option<CompressionMethod>, deflate_level: Option<i64>, chunk: bool, fresh_only: bool,
        mut entries: Vec<(String, ChunkedEntry)>,
    ) -> Result<W> {
        let mut zw = ZipWriter::new(writer);
        let mut archive = self.archive.clone();
        for part in &self.parts {
            if let Some(i) = entries.iter().position(|(name, _)| *name == part.name) {
                entries.swap_remove(i).1.write_into(&mut zw, &part.name)?;
                continue;
            }
            let directory = part.name.ends_with('/');
            let requested = compression.map(|method| if directory { CompressionMethod::Stored } else { method });
            let rewrite_raw = !fresh_only && requested.is_some_and(|method| {
                method != part.compression || (method == CompressionMethod::Deflated && deflate_level.is_some())
            });
            let fresh = match &part.state {
                PartState::Raw => rewrite_raw.then(|| self.read_original(part)).transpose()?,
                PartState::Parsed(d) if !d.is_dirty() && !part.detached =>
                    rewrite_raw.then(|| self.read_original(part)).transpose()?,
                PartState::Parsed(d) => Some(d.serialize().into_bytes()),
                PartState::Replaced(b) => Some(b.clone()),
            };
            match fresh {
                None => zw.raw_copy_file(archive.by_index_raw(part.index)?)?,
                Some(bytes) => {
                    let method = requested.unwrap_or(match part.compression {
                        CompressionMethod::Stored => CompressionMethod::Stored,
                        _ => CompressionMethod::Deflated,
                    });
                    let options = if requested.is_some() && !part.detached {
                        archive.by_index_raw(part.index)?.options()
                    } else {
                        SimpleFileOptions::default()
                    };
                    let options = options
                        .compression_method(method)
                        .compression_level(deflate_level.filter(|_| method == CompressionMethod::Deflated));
                    if requested.is_none() {
                        let boundaries = self.chunk_boundaries_of(&part.name).filter(|_| chunk);
                        let reuse = match &part.state {
                            PartState::Parsed(d) => chunked::consulted(part.deflated.as_ref(), d.source_arc(), part.detached),
                            _ => None,
                        };
                        chunked::write_fresh(&mut zw, &part.name, &bytes, method, boundaries, chunked::ZIP32_LIMIT, reuse.as_deref(), self.deflate_level)?;
                    } else if directory && bytes.is_empty() {
                        zw.add_directory(part.name.as_str(), options)?;
                    } else {
                        // A fresh entry at or above 2^32 - 1 bytes needs ZIP64
                        // (#707 m2); below that the original entry's
                        // `large_file` flag is kept, since the compressed form
                        // can still need it (clearing it turns a save that
                        // used to work into `Err`).
                        let options = if chunked::needs_large_file(bytes.len() as u64) {
                            options.large_file(true)
                        } else {
                            options
                        };
                        zw.start_file(part.name.as_str(), options)?;
                        zw.write_all(&bytes)?;
                    }
                }
            }
        }
        Ok(zw.finish()?)
    }

    /// Serializes the package to bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(self.write_to(Cursor::new(Vec::new()))?.into_inner())
    }

    /// Serializes the complete package using DEFLATE or uncompressed storage.
    /// Entries already using the requested method can retain their raw bytes.
    /// A fresh entry of `u32::MAX` bytes or more is written with ZIP64.
    pub fn to_bytes_with_compression(&self, compressed: bool) -> Result<Vec<u8>> {
        let method = if compressed { CompressionMethod::Deflated } else { CompressionMethod::Stored };
        Ok(self.write_with_compression(Cursor::new(Vec::new()), Some(method), None, false, false)?.into_inner())
    }

    /// Serializes the package, writing the parts whose content is new in
    /// this save (dirty `Parsed`, `Replaced`, added parts) with DEFLATE
    /// or uncompressed storage, while parts copied from the input keep
    /// their original method and compressed bytes (the pptx `compression`
    /// option on a loaded deck, ADR-0037 §6). Like [`Self::to_bytes`], the
    /// copy rewrites the container fields, so an input entry written with
    /// a data descriptor is copied without one. A rewritten directory
    /// entry stays `Stored`; an untouched one keeps whatever it uses.
    /// Fresh parts ignore [`Self::set_deflate_level`] and never reuse a
    /// chunk table (ADR-0030): each is one stream at zip's default level.
    /// A fresh entry of `u32::MAX` bytes or more is written with ZIP64.
    /// An unchanged package serializes byte-identically to [`Self::to_bytes`].
    pub fn to_bytes_with_fresh_compression(&self, compressed: bool) -> Result<Vec<u8>> {
        let method = if compressed { CompressionMethod::Deflated } else { CompressionMethod::Stored };
        Ok(self.write_with_compression(Cursor::new(Vec::new()), Some(method), None, false, true)?.into_inner())
    }

    /// Serializes each file using DEFLATE at the requested compression level.
    pub fn to_bytes_with_deflate_level(&self, level: u8) -> Result<Vec<u8>> {
        Ok(self.write_with_compression(
            Cursor::new(Vec::new()), Some(CompressionMethod::Deflated), Some(i64::from(level)), false, false,
        )?.into_inner())
    }

    /// [`Self::to_bytes`] with every fresh part written as one stream, as
    /// before ADR-0030: what the xlsx export paths write (§2).
    #[doc(hidden)]
    pub fn to_bytes_unchunked(&self) -> Result<Vec<u8>> {
        Ok(self.write_with_compression(Cursor::new(Vec::new()), None, None, false, false)?.into_inner())
    }

    /// Saves atomically: writes a temporary file next to `path`, syncs it,
    /// then renames it over `path`. Saving to the path the package was
    /// opened from is safe.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        write_atomic_with(path.as_ref(), |file| {
            let writer = self.write_to(BufWriter::new(file))?;
            writer.into_inner().map_err(|e| Error::Io(e.into_error()))
        })
    }
}

/// Writes `bytes` to `path` atomically, the way [`Package::save`] writes a
/// package: a temporary file next to `path`, synced, then renamed over it. A
/// failure leaves no temporary file behind and `path` as it was.
pub fn write_atomic(path: impl AsRef<Path>, bytes: &[u8]) -> Result<()> {
    write_atomic_with(path.as_ref(), |mut file| {
        file.write_all(bytes)?;
        Ok(file)
    })
}

fn write_atomic_with(path: &Path, write: impl FnOnce(File) -> Result<File>) -> Result<()> {
    let file_name = path
        .file_name()
        .ok_or_else(|| Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, "path has no file name")))?;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let (tmp, file) = create_temp(&dir, file_name)?;
    let result = (|| -> Result<()> {
        write(file)?.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Whom a relationships part belongs to ([`Package::rels_parts`]).
#[derive(Debug, PartialEq, Eq)]
enum RelsKind {
    /// Its source and base, from the raw name.
    Of(RelsSource),
    /// A relationships part only after decoding, or one without a source:
    /// it may refer to anything, so an operation it might affect refuses if
    /// it mentions the name concerned.
    Unattributable,
}

fn rels_kind(raw_name: &str) -> Option<RelsKind> {
    if is_rels_part(raw_name) {
        Some(source_of_rels_part(raw_name).map_or(RelsKind::Unattributable, RelsKind::Of))
    } else if is_rels_part(&normalize_part_name(raw_name)) {
        Some(RelsKind::Unattributable)
    } else {
        None
    }
}

/// `…/_rels/….rels` (or the package's `_rels/.rels`).
fn is_rels_part(name: &str) -> bool {
    let (dir, file) = name.rsplit_once('/').unwrap_or(("", name));
    let dir_last = dir.rsplit('/').next().unwrap_or(dir);
    file.to_ascii_lowercase().ends_with(".rels") && dir_last.eq_ignore_ascii_case("_rels")
}

/// Who a relationships part belongs to (`_rels` matched ASCII
/// case-insensitively, as OPC part names are).
#[derive(Clone, Debug, PartialEq, Eq)]
enum RelsSource {
    /// The root `_rels/.rels` (and only it).
    Package,
    /// `dir/_rels/name.rels` → `dir/name`.
    Part(String),
    /// `dir/_rels/.rels` below the root: no part can own it; relative targets
    /// still resolve against `dir`.
    Orphan(String),
}

impl RelsSource {
    /// The base that relative targets resolve against (as a source part name).
    fn base(&self) -> Option<String> {
        match self {
            RelsSource::Package => None,
            RelsSource::Part(p) => Some(p.clone()),
            RelsSource::Orphan(dir) => Some(format!("{dir}/")),
        }
    }

    fn part(&self) -> Option<&str> {
        match self {
            RelsSource::Part(p) => Some(p),
            _ => None,
        }
    }
}

fn source_of_rels_part(rels: &str) -> Option<RelsSource> {
    let (dir, file) = rels.rsplit_once('/')?;
    let parent = if dir.eq_ignore_ascii_case("_rels") {
        ""
    } else {
        let cut = dir.len().checked_sub("/_rels".len())?;
        if !dir.is_char_boundary(cut) || !dir[cut..].eq_ignore_ascii_case("/_rels") {
            return None;
        }
        &dir[..cut]
    };
    let stem = &file[..file.len().checked_sub(".rels".len())?];
    Some(match (parent.is_empty(), stem.is_empty()) {
        (true, true) => RelsSource::Package,
        (false, true) => RelsSource::Orphan(parent.to_owned()),
        (true, false) => RelsSource::Part(stem.to_owned()),
        (false, false) => RelsSource::Part(format!("{parent}/{stem}")),
    })
}

/// Does any attribute, in any namespace (`r:id`, VML `o:relid`, Strict
/// relationships namespace, …), carry `id` after XML unescaping and
/// character-reference decoding? Over-matching only ever refuses a removal.
fn refers_to_rel_id(xml: &[u8], id: &str, require_document: bool) -> std::result::Result<bool, String> {
    scan_relationship_attributes(xml, require_document, |value| value == xml_trim(id))
}

/// A positive match can refuse immediately. A negative result for an XML
/// part requires a complete document, even if the event reader reached EOF.
fn scan_relationship_attributes(
    xml: &[u8],
    require_document: bool,
    mut matches: impl FnMut(&str) -> bool,
) -> std::result::Result<bool, String> {
    use quick_xml::XmlVersion;
    use quick_xml::events::Event;

    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut depth = 0usize;
    let mut seen_root = false;
    loop {
        let event = reader.read_event().map_err(|e| format!("not well-formed XML: {e}"))?;
        if require_document {
            match &event {
                Event::Start(_) | Event::Empty(_) if depth == 0 && seen_root => {
                    return Err("multiple XML root elements".into());
                }
                Event::Start(_) => {
                    seen_root = true;
                    depth += 1;
                }
                Event::Empty(_) => seen_root = true,
                // The reader checks that end tags match their opening tags.
                Event::End(_) => depth -= 1,
                Event::Eof if depth != 0 => return Err("unclosed XML element at end of input".into()),
                Event::Eof if !seen_root => return Err("missing XML root element".into()),
                _ => {}
            }
        }
        match event {
            Event::Start(e) | Event::Empty(e) => {
                for a in e.attributes().with_checks(true) {
                    let a = a.map_err(|e| e.to_string())?;
                    let value = a.normalized_value(XmlVersion::Implicit1_0).map_err(|e| e.to_string())?;
                    if matches(xml_trim(&value)) {
                        return Ok(true);
                    }
                }
            }
            Event::DocType(_) => return Err("DTD (<!DOCTYPE>) is not allowed".into()),
            Event::Eof => return Ok(false),
            _ => {}
        }
    }
}

fn create_temp(dir: &Path, destination: &OsStr) -> Result<(PathBuf, File)> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    // Bound the temporary basename length independently of the destination.
    // Use a different leading byte even when the destination does not exist.
    let prefix = if destination.as_encoded_bytes().starts_with(b".") {
        "_"
    } else {
        "."
    };
    let pid = std::process::id();
    let seed = RandomState::new();
    let candidates = (0..1000).map(|_| {
        let serial = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let token = seed.hash_one(serial);
        dir.join(format!("{prefix}ooxml.{pid}.{token:016x}.tmp"))
    });
    create_temp_from_candidates(candidates)
}

fn create_temp_from_candidates(candidates: impl IntoIterator<Item = PathBuf>) -> Result<(PathBuf, File)> {
    for tmp in candidates {
        match File::create_new(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::Io(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "could not create a temporary file")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AttrSpec, Content, ElementSpec, QName};

    #[test]
    fn write_atomic_writes_the_bytes_and_leaves_no_temporary() {
        let token = RandomState::new().hash_one(std::process::id());
        let dir = std::env::temp_dir().join(format!("ooxml-write-atomic-{token:016x}"));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("out.bin");
        write_atomic(&path, b"first").unwrap();
        write_atomic(&path, b"second, not a zip").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second, not a zip");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        // a failure (the destination is a directory) leaves nothing behind
        let sub = dir.join("sub");
        fs::create_dir(&sub).unwrap();
        assert!(write_atomic(&sub, b"x").is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        assert!(write_atomic(Path::new("/"), b"x").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn temporary_file_creation_is_distinct_and_exclusive() {
        let test_token = RandomState::new().hash_one(std::process::id());
        let dir = std::env::temp_dir().join(format!("ooxml-temp-collision-{test_token:016x}"));
        fs::create_dir(&dir).unwrap();
        for destination in [OsStr::new("book.xlsx"), OsStr::new(".book.xlsx")] {
            let (path, file) = create_temp(&dir, destination).unwrap();
            let basename = path.file_name().unwrap().as_encoded_bytes();
            assert_ne!(basename.first(), destination.as_encoded_bytes().first());
            assert!(basename.len() <= 38);
            drop(file);
            fs::remove_file(path).unwrap();
        }

        let occupied = dir.join("occupied.tmp");
        let available = dir.join("available.tmp");
        fs::write(&occupied, b"existing contents").unwrap();

        let (selected, file) = create_temp_from_candidates([occupied.clone(), available.clone()]).unwrap();
        drop(file);
        let sentinel = fs::read(&occupied).unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(selected, available);
        assert_eq!(sentinel, b"existing contents");
    }

    #[test]
    fn rels_part_names() {
        assert!(is_rels_part("_rels/.rels"));
        assert!(is_rels_part("xl/_rels/workbook.xml.rels"));
        assert!(is_rels_part("xl/_RELS/workbook.xml.RELS"));
        assert!(!is_rels_part("xl/workbook.xml"));
        assert!(!is_rels_part("xl/foo.rels"));
        assert!(!is_rels_part("xl/my_rels/foo.rels"));
        assert_eq!(source_of_rels_part("_rels/.rels"), Some(RelsSource::Package));
        assert_eq!(source_of_rels_part("_RELS/.rels"), Some(RelsSource::Package));
        assert_eq!(source_of_rels_part("foo/_rels/.rels"), Some(RelsSource::Orphan("foo".into())));
        assert_eq!(source_of_rels_part("xl/_RELS/workbook.xml.rels"), Some(RelsSource::Part("xl/workbook.xml".into())));
        assert_eq!(source_of_rels_part("_rels/top.xml.rels"), Some(RelsSource::Part("top.xml".into())));
        for s in ["xl/workbook.xml", "top.xml", "a/b/c.xml"] {
            assert_eq!(source_of_rels_part(&rels_part_name(Some(s))), Some(RelsSource::Part(s.into())));
        }
    }

    #[test]
    fn part_name_equivalence() {
        use crate::opc::same_part_name;
        assert!(same_part_name("xl/calc%E7%94%BB.xml", "xl/calc画.xml"));
        assert!(same_part_name("/XL/CalcChain.xml", "xl/calcchain.xml"));
        assert!(same_part_name("xl/calc%43hain.xml", "xl/calcChain.xml"));
        assert!(!same_part_name("xl/a.xml", "xl/b.xml"));
        assert!(!same_part_name("xl/a%2", "xl/a"));
    }

    const FRESH_FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/round_trip_corpus/fixture_minimal.xlsx");
    const FRESH_SHEET: &str = "xl/worksheets/sheet1.xml";
    const FRESH_SML: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

    /// (name, compression method, CRC-32, compressed payload) per entry.
    fn fresh_entries(bytes: &[u8]) -> Vec<(String, CompressionMethod, u32, Vec<u8>)> {
        let mut ar = ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..ar.len())
            .map(|i| {
                let mut f = ar.by_index_raw(i).unwrap();
                let mut raw = Vec::new();
                f.read_to_end(&mut raw).unwrap();
                (f.name().unwrap().into_owned(), f.compression(), f.crc32(), raw)
            })
            .collect()
    }

    fn fresh_decompressed(bytes: &[u8], name: &str) -> Vec<u8> {
        let mut ar = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut f = ar.by_name(name).unwrap();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        v
    }

    /// Rebuilds the fixture with the named entries stored and the rest
    /// deflated (entry order and contents unchanged).
    fn fresh_mixed_input(stored: &[&str]) -> Vec<u8> {
        let input = std::fs::read(FRESH_FIXTURE).unwrap();
        let mut ar = ZipArchive::new(Cursor::new(&input)).unwrap();
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..ar.len() {
            let mut f = ar.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            let mut v = Vec::new();
            f.read_to_end(&mut v).unwrap();
            if name.ends_with('/') {
                w.add_directory(name, SimpleFileOptions::default()).unwrap();
                continue;
            }
            let method = if stored.contains(&name.as_str()) { CompressionMethod::Stored } else { CompressionMethod::Deflated };
            w.start_file(name, SimpleFileOptions::default().compression_method(method)).unwrap();
            w.write_all(&v).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    /// Rebuilds the fixture through a streaming writer, so every file entry
    /// uses a data descriptor (general purpose bit 3), with the named entries
    /// stored and the rest deflated (entry order and contents unchanged).
    fn fresh_descriptor_input(stored: &[&str]) -> Vec<u8> {
        let input = std::fs::read(FRESH_FIXTURE).unwrap();
        let mut ar = ZipArchive::new(Cursor::new(&input)).unwrap();
        let mut w = ZipWriter::new_stream(Vec::new());
        for i in 0..ar.len() {
            let mut f = ar.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            let mut v = Vec::new();
            f.read_to_end(&mut v).unwrap();
            if name.ends_with('/') {
                w.add_directory(name, SimpleFileOptions::default()).unwrap();
                continue;
            }
            let method = if stored.contains(&name.as_str()) { CompressionMethod::Stored } else { CompressionMethod::Deflated };
            w.start_file(name, SimpleFileOptions::default().compression_method(method)).unwrap();
            w.write_all(&v).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    /// Local header bytes (up to the compressed data) per entry, in order.
    fn fresh_local_headers(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut ar = ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..ar.len())
            .map(|i| {
                let f = ar.by_index_raw(i).unwrap();
                let (start, end) = (f.header_start() as usize, f.data_start().unwrap() as usize);
                (f.name().unwrap().into_owned(), bytes[start..end].to_vec())
            })
            .collect()
    }

    /// `Worksheet` stand-in: only the root QName matters for `lens_mut`.
    enum FreshWorksheet {}
    impl ElementSpec for FreshWorksheet {
        const QNAME: QName = QName::new(FRESH_SML, "worksheet");
        const SDK_NAME: &'static str = "test:worksheet";
        const ATTRS: &'static [AttrSpec] = &[];
        const CONTENT: Content = Content::Unsupported(&[]);
    }

    /// #707 m1: with a data-descriptor input, untouched entries are copied
    /// without the descriptor, exactly as `to_bytes` copies them — the method
    /// and compressed bytes survive, the container fields do not.
    #[test]
    fn fresh_compression_drops_data_descriptors_like_to_bytes() {
        let input = fresh_descriptor_input(&["docProps/core.xml"]);
        // the input really uses descriptors on its file entries
        let mut files = 0;
        for (name, header) in fresh_local_headers(&input) {
            if name.ends_with('/') {
                continue;
            }
            files += 1;
            assert_ne!(header[6] & 0x08, 0, "{name}: expected a data descriptor flag");
        }
        assert!(files > 1);
        for compressed in [false, true] {
            let mut pkg = Package::from_bytes(input.clone()).unwrap();
            pkg.xml_part_mut(FRESH_SHEET).unwrap().lens_mut::<FreshWorksheet>().unwrap().set_attr(QName::new("", "probe"), "1").unwrap();
            let out = pkg.to_bytes_with_fresh_compression(compressed).unwrap();
            let plain = pkg.to_bytes().unwrap();
            // untouched entries are the same record `to_bytes` writes ...
            let (entries_out, entries_plain) = (fresh_entries(&out), fresh_entries(&plain));
            for updated in &entries_out {
                if updated.0 == FRESH_SHEET {
                    continue;
                }
                let want = entries_plain.iter().find(|entry| entry.0 == updated.0).unwrap();
                assert_eq!(updated, want, "{} changed (compressed={compressed})", updated.0);
            }
            let (headers_out, headers_plain) = (fresh_local_headers(&out), fresh_local_headers(&plain));
            for (name, header) in &headers_out {
                if name == FRESH_SHEET {
                    continue;
                }
                let want = headers_plain.iter().find(|(n, _)| n == name).unwrap();
                assert_eq!((name, header), (&want.0, &want.1), "{name}: not the `to_bytes` record (compressed={compressed})");
            }
            // ... and no descriptor survives anywhere in the output
            for (name, header) in &headers_out {
                assert_eq!(header[6] & 0x08, 0, "{name}: descriptor kept (compressed={compressed})");
            }
            // the rewritten part holds the new content
            let sheet = String::from_utf8(fresh_decompressed(&out, FRESH_SHEET)).unwrap();
            assert!(sheet.contains(r#" probe="1""#), "{sheet}");
        }
        // an unchanged descriptor package still matches `to_bytes` byte for byte
        let pkg = Package::from_bytes(input).unwrap();
        let plain = pkg.to_bytes().unwrap();
        assert_eq!(pkg.to_bytes_with_fresh_compression(false).unwrap(), plain);
        assert_eq!(pkg.to_bytes_with_fresh_compression(true).unwrap(), plain);
    }

    /// #707 m2: fresh entries below 4 GiB carry no ZIP64 extra (the `large_file`
    /// option stays off), on both compression-specifying paths.
    #[test]
    fn fresh_entries_below_4gib_use_no_zip64() {
        let input = fresh_mixed_input(&["docProps/core.xml"]);
        for compressed in [false, true] {
            let mut pkg = Package::from_bytes(input.clone()).unwrap();
            pkg.xml_part_mut(FRESH_SHEET).unwrap().lens_mut::<FreshWorksheet>().unwrap().set_attr(QName::new("", "probe"), "1").unwrap();
            for (tag, out) in [("with_compression", pkg.to_bytes_with_compression(compressed).unwrap()), ("fresh", pkg.to_bytes_with_fresh_compression(compressed).unwrap())] {
                // the size fields of a ZIP64 entry hold the 0xFFFFFFFF sentinel
                for (name, header) in fresh_local_headers(&out) {
                    assert!(header[18..22] != [0xFF; 4], "{tag} {name}: compressed size is the zip64 sentinel");
                    assert!(header[22..26] != [0xFF; 4], "{tag} {name}: uncompressed size is the zip64 sentinel");
                }
                assert_eq!(fresh_decompressed(&out, FRESH_SHEET), pkg.read_part(FRESH_SHEET).unwrap(), "{tag}");
            }
        }
    }

    /// Name of the entry that declares `u32::MAX` uncompressed bytes.
    const HUGE_VICTIM: &str = "xl/victim.bin";
    /// The compressed payload of that entry (actually small).
    const HUGE_DATA: &[u8] = b"0123456789abcdef";

    /// Writes one local file header plus its data, with a ZIP64 extra field
    /// when `uncompressed` is the `u32::MAX` sentinel or more.
    fn huge_push_local(out: &mut Vec<u8>, name: &str, data: &[u8], uncompressed: u64, crc: u32) {
        let name = name.as_bytes();
        let zip64 = uncompressed >= u64::from(u32::MAX);
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&(if zip64 { 45u16 } else { 20 }).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: Stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0x21u16.to_le_bytes()); // date: 1980-01-01
        out.extend_from_slice(&crc.to_le_bytes());
        if zip64 {
            out.extend_from_slice(&u32::MAX.to_le_bytes());
            out.extend_from_slice(&u32::MAX.to_le_bytes());
        } else {
            let len = u32::try_from(data.len()).expect("test data is small");
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
        }
        out.extend_from_slice(&u16::try_from(name.len()).expect("short test name").to_le_bytes());
        out.extend_from_slice(&(if zip64 { 20u16 } else { 0 }).to_le_bytes());
        out.extend_from_slice(name);
        if zip64 {
            out.extend_from_slice(&0x0001u16.to_le_bytes()); // ZIP64 extra id
            out.extend_from_slice(&16u16.to_le_bytes());
            out.extend_from_slice(&uncompressed.to_le_bytes());
            out.extend_from_slice(&u64::try_from(data.len()).expect("test data is small").to_le_bytes());
        }
        out.extend_from_slice(data);
    }

    /// Writes one central directory entry for an entry `huge_push_local` wrote.
    fn huge_push_central(out: &mut Vec<u8>, name: &str, data: &[u8], uncompressed: u64, crc: u32, offset: u32) {
        let name = name.as_bytes();
        let zip64 = uncompressed >= u64::from(u32::MAX);
        out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        out.extend_from_slice(&(0x0300u16 | 20).to_le_bytes()); // made by: Unix, 2.0
        out.extend_from_slice(&(if zip64 { 45u16 } else { 20 }).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: Stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0x21u16.to_le_bytes()); // date: 1980-01-01
        out.extend_from_slice(&crc.to_le_bytes());
        if zip64 {
            out.extend_from_slice(&u32::MAX.to_le_bytes());
            out.extend_from_slice(&u32::MAX.to_le_bytes());
        } else {
            let len = u32::try_from(data.len()).expect("test data is small");
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
        }
        out.extend_from_slice(&u16::try_from(name.len()).expect("short test name").to_le_bytes());
        out.extend_from_slice(&(if zip64 { 20u16 } else { 0 }).to_le_bytes());
        // comment, disk start, internal attributes
        for v in [0u16; 3] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(0o100_644u32 << 16).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(name);
        if zip64 {
            out.extend_from_slice(&0x0001u16.to_le_bytes());
            out.extend_from_slice(&16u16.to_le_bytes());
            out.extend_from_slice(&uncompressed.to_le_bytes());
            out.extend_from_slice(&u64::try_from(data.len()).expect("test data is small").to_le_bytes());
        }
    }

    /// A package whose [`HUGE_VICTIM`] entry declares `u32::MAX` uncompressed
    /// bytes (ZIP64) while holding only [`HUGE_DATA`], so `options()` reports
    /// `large_file` with nothing near 4 GiB allocated. `[Content_Types].xml`
    /// comes from the fixture so it always parses.
    fn huge_declared_input() -> Vec<u8> {
        let input = std::fs::read(FRESH_FIXTURE).unwrap();
        let mut archive = ZipArchive::new(Cursor::new(&input)).unwrap();
        let mut types = Vec::new();
        archive.by_name(CONTENT_TYPES_PART).unwrap().read_to_end(&mut types).unwrap();
        drop(archive);
        let mut out = Vec::new();
        huge_push_local(&mut out, CONTENT_TYPES_PART, &types, types.len() as u64, crc32fast::hash(&types));
        let victim_at = u32::try_from(out.len()).expect("test archive is small");
        huge_push_local(&mut out, HUGE_VICTIM, HUGE_DATA, u64::from(u32::MAX), crc32fast::hash(HUGE_DATA));
        let central_at = u32::try_from(out.len()).expect("test archive is small");
        huge_push_central(&mut out, CONTENT_TYPES_PART, &types, types.len() as u64, crc32fast::hash(&types), 0);
        huge_push_central(&mut out, HUGE_VICTIM, HUGE_DATA, u64::from(u32::MAX), crc32fast::hash(HUGE_DATA), victim_at);
        let central_len = u32::try_from(out.len()).expect("test archive is small") - central_at;
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        for v in [0u16, 0, 2, 2] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&central_len.to_le_bytes());
        out.extend_from_slice(&central_at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    /// #707 m2 (P1 review): replacing a large original with small bytes keeps
    /// the entry's ZIP64 `large_file` flag — the compressed form can still
    /// need it, and clearing it turns a save that used to work into `Err`.
    /// The victim declares `u32::MAX` bytes without holding them, so no
    /// gigabyte is allocated.
    #[test]
    fn replacing_huge_entry_with_small_bytes_keeps_zip64() {
        let input = huge_declared_input();
        // the victim really declares `u32::MAX` bytes from 16 stored ones
        {
            let mut archive = ZipArchive::new(Cursor::new(&input)).unwrap();
            let victim = archive.by_name(HUGE_VICTIM).unwrap();
            assert_eq!(victim.size(), u64::from(u32::MAX));
            assert_eq!(victim.compressed_size(), HUGE_DATA.len() as u64);
        }
        let options = ParseOptions::default().with_max_package_bytes(u64::MAX);
        for compressed in [false, true] {
            let mut pkg = Package::from_bytes_with(input.clone(), options).unwrap();
            pkg.set_part(HUGE_VICTIM, b"small replacement".to_vec()).unwrap();
            let saves = [
                ("with_compression", pkg.to_bytes_with_compression(compressed).unwrap()),
                ("fresh", pkg.to_bytes_with_fresh_compression(compressed).unwrap()),
            ];
            for (tag, out) in &saves {
                // the size fields of a ZIP64 entry hold the 0xFFFFFFFF sentinel
                let (_, header) = fresh_local_headers(out).into_iter().find(|(name, _)| name == HUGE_VICTIM).unwrap();
                assert_eq!(header[18..22], [0xFF; 4], "{tag}: compressed size lost the zip64 sentinel");
                assert_eq!(header[22..26], [0xFF; 4], "{tag}: uncompressed size lost the zip64 sentinel");
                assert_eq!(fresh_decompressed(out, HUGE_VICTIM), b"small replacement".to_vec(), "{tag}");
            }
        }
    }
}

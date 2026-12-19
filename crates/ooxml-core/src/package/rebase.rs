//! Layer 1 half of ADR-0024 C6 (`rebase_after_save`): make a saved output the
//! package's original, and every re-rendered tree's parse source, without
//! reparsing anything.
//!
//! [`Package::to_bytes_rebasable`] is `&self` and writes the same bytes as
//! [`Package::to_bytes`]; next to them it returns a [`Rebase`], which holds the
//! spans each re-rendered tree has in the output and the output as a ready
//! `ZipArchive`. [`Package::rebase_after_save`] then swaps it in. Nothing
//! fallible is left for that second call except noticing that the package
//! changed in between, which it checks before it changes anything, so an
//! `Err` leaves the package as it was.

use super::*;
use crate::xml::{RebaseDeclineReason, SpanPlan};

/// Why [`Package::to_bytes_rebasable`] produced no [`Rebase`]. The bytes it
/// returned are the same as [`Package::to_bytes`]'s; the caller fails the save
/// (ADR-0029).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RebaseDeclined {
    /// The part that cannot be rebased.
    pub part: String,
    /// Why.
    pub reason: RebaseDeclineReason,
}

impl std::fmt::Display for RebaseDeclined {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "part {:?} cannot be rebased: {}", self.part, self.reason)
    }
}

#[derive(Debug)]
enum PartPlan {
    /// Raw-copied: the part is the output's entry as it was.
    Keep,
    /// Re-rendered tree: its spans in the output.
    Tree(SpanPlan),
    /// Replaced bytes: an ordinary raw entry of the output.
    Bytes,
}

enum Fresh<'a> {
    Tree(Arc<str>),
    Bytes(&'a [u8]),
}

/// The state a package takes on when a saved output becomes its original
/// ([`Package::rebase_after_save`]). Made by [`Package::to_bytes_rebasable`];
/// valid only for the package state it was made from.
#[derive(Debug)]
pub struct Rebase {
    package: u64,
    generation: u64,
    parts: Vec<PartPlan>,
    archive: ZipArchive<Cursor<Arc<[u8]>>>,
    compression: Vec<CompressionMethod>,
    content_types: ContentTypes,
    package_rels: Relationships,
    /// Each part's chunk table in the output (ADR-0030 §4), or none.
    tables: Vec<Option<chunked::ChunkTable>>,
    /// Names the output's bytes (ADR-0032 §3); installed only by the rebase.
    archive_id: ArchiveId,
}

impl Rebase {
    /// The [`ArchiveId`] the output's parts have after
    /// [`Package::rebase_after_save`] (ADR-0032 §3).
    #[doc(hidden)]
    pub fn archive_id(&self) -> ArchiveId {
        self.archive_id
    }
}

/// What [`Package::to_bytes_rebasable`] returns: the output, and the rebase that
/// makes it the package's original (or why there is none).
pub type RebasableBytes = (Arc<[u8]>, std::result::Result<Rebase, RebaseDeclined>);

impl Package {
    /// [`Self::to_bytes`] that also prepares [`Self::rebase_after_save`].
    ///
    /// The returned bytes equal `to_bytes()`'s. The second value is the
    /// rebase, or why there is none (a re-rendered tree that cannot be
    /// rebased: [`RebaseDeclined`]). Changes nothing.
    ///
    /// # Errors
    ///
    /// The errors of [`Self::to_bytes`] and no others: whatever else keeps
    /// the output from becoming the original (a registry part that cannot be
    /// read, a size limit a reopen would refuse, ...) is a [`RebaseDeclined`].
    pub fn to_bytes_rebasable(&self) -> Result<RebasableBytes> {
        let mut plans = Vec::with_capacity(self.parts.len());
        let mut fresh: Vec<Option<Fresh<'_>>> = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            let (plan, content) = match &part.state {
                PartState::Raw => (PartPlan::Keep, None),
                PartState::Parsed(d) if !d.is_dirty() && !part.detached => (PartPlan::Keep, None),
                PartState::Parsed(d) => match d.serialize_for_rebase() {
                    Ok((out, plan)) => (PartPlan::Tree(plan), Some(Fresh::Tree(out))),
                    Err(reason) => {
                        let declined = RebaseDeclined { part: part.name.clone(), reason };
                        return Ok((Arc::from(self.to_bytes()?), Err(declined)));
                    }
                },
                PartState::Replaced(b) => (PartPlan::Bytes, Some(Fresh::Bytes(b))),
            };
            plans.push(plan);
            fresh.push(content);
        }
        // The same writing as `write_with_compression(None, None, true)`.
        let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
        let mut archive = self.archive.clone();
        // the chunks of each re-rendered tree's entry and the text they were cut from (§4)
        let mut written = Vec::with_capacity(self.parts.len());
        for (part, content) in self.parts.iter().zip(&fresh) {
            written.push(None);
            match content {
                None => zw.raw_copy_file(archive.by_index_raw(part.index)?)?,
                Some(content) => {
                    let method = match part.compression {
                        CompressionMethod::Stored => CompressionMethod::Stored,
                        _ => CompressionMethod::Deflated,
                    };
                    let bytes = match content {
                        Fresh::Tree(s) => s.as_bytes(),
                        Fresh::Bytes(b) => b,
                    };
                    let boundaries = self.chunk_boundaries_of(&part.name);
                    let reuse = match &part.state {
                        PartState::Parsed(d) => chunked::consulted(part.deflated.as_ref(), d.source_arc(), part.detached),
                        _ => None,
                    };
                    let chunks = chunked::write_fresh(&mut zw, &part.name, bytes, method, boundaries, chunked::ZIP32_LIMIT, reuse.as_deref(), self.deflate_level)?;
                    // round 2 n2: only a tree's table can be used (replaced bytes get a new source when parsed)
                    if let (Fresh::Tree(source), Some(chunks)) = (content, chunks) {
                        *written.last_mut().expect("pushed") = Some((source.clone(), chunks));
                    }
                }
            }
        }
        let output: Arc<[u8]> = Arc::from(zw.finish()?.into_inner());
        let rebase = self
            .rebase_of(&output, plans)
            .map(|mut r| {
                r.tables = self.chunk_tables(&mut r, &output, written);
                r
            })
            .map_err(|(part, reason)| RebaseDeclined { part, reason });
        Ok((output, rebase))
    }

    /// Each part's chunk table in the output (ADR-0030 §4): a re-rendered
    /// tree's chunks, and a kept part's table moved with its raw-copied entry.
    fn chunk_tables(
        &self, rebase: &mut Rebase, output: &Arc<[u8]>, written: Vec<Option<(Arc<str>, Vec<chunked::Chunk>)>>,
    ) -> Vec<Option<chunked::ChunkTable>> {
        let Rebase { parts: plans, archive, .. } = rebase;
        self.parts
            .iter()
            .zip(plans.iter())
            .zip(written)
            .enumerate()
            .map(|(i, ((part, plan), written))| {
                let data = archive.by_index_raw(i).ok()?.data_start().and_then(|d| usize::try_from(d).ok())?;
                match (written, &part.state, plan) {
                    (Some((source, chunks)), _, PartPlan::Tree(_)) => Some(chunked::ChunkTable::new(source, chunks, output.clone(), data, self.deflate_level)),
                    (None, PartState::Parsed(d), PartPlan::Keep) => part
                        .deflated
                        .as_ref()
                        .filter(|t| Arc::ptr_eq(t.source(), d.source_arc()) && !part.detached)
                        .map(|t| t.moved(output.clone(), data)),
                    _ => None,
                }
            })
            .collect()
    }

    /// What a fresh open of `output` reads and checks, or the reason a reopen
    /// would refuse it (or could not be matched by the rebase).
    fn rebase_of(&self, output: &Arc<[u8]>, plans: Vec<PartPlan>) -> std::result::Result<Rebase, (String, RebaseDeclineReason)> {
        use RebaseDeclineReason as Why;
        let unreadable = || (String::new(), Why::OutputUnreadable);
        let mut new_archive = ZipArchive::new(Cursor::new(output.clone())).map_err(|_| unreadable())?;
        if new_archive.len() != self.parts.len() {
            return Err(unreadable());
        }
        // The open-time size check (`from_bytes_with`), and the first part the save
        // wrote above `max_part_bytes` (ADR-0029 §4: declined after the metadata checks,
        // in a reopen's order; a part copied from the original is not checked).
        let mut declared: u64 = 0;
        let mut too_large = None;
        let mut compression = Vec::with_capacity(self.parts.len());
        for (i, plan) in plans.iter().enumerate() {
            let file = new_archive.by_index_raw(i).map_err(|_| unreadable())?;
            declared = declared.saturating_add(file.size());
            let written = !matches!(plan, PartPlan::Keep) || mutated!(PartLimitOnKeep);
            if too_large.is_none() && written && file.size() > self.parse_options.max_part_bytes {
                too_large = Some(i);
            }
            compression.push(file.compression());
        }
        if declared > self.parse_options.max_package_bytes && !mutated!(SizeLimitIgnored) {
            return Err((String::new(), Why::PackageTooLarge));
        }
        // What a fresh open of the output reads at open.
        let unread = |name: &str| (name.to_owned(), Why::RegistryUnreadable);
        let content_types = self
            .read_part(CONTENT_TYPES_PART)
            .and_then(|b| ContentTypes::parse(&b))
            .map_err(|_| unread(CONTENT_TYPES_PART))?;
        let package_rels = match self.find_ci(&rels_part_name(None)) {
            Some(i) => {
                let name = &self.parts[i].name;
                self.read_part(name).and_then(|b| Relationships::parse(None, &b)).map_err(|_| unread(name))?
            }
            None => Relationships::empty(None),
        };
        if package_rels.iter().any(|r| r.rel_type.starts_with(STRICT_NS_PREFIX)) {
            return Err((rels_part_name(None), Why::StrictPackage));
        }
        if let Some(i) = too_large {
            return Err((self.parts[i].name.clone(), Why::PartTooLarge));
        }
        Ok(Rebase { package: self.id, generation: self.generation, parts: plans, archive: new_archive, compression, content_types, package_rels, tables: Vec::new(), archive_id: ArchiveId::fresh() })
    }

    /// Makes the output of [`Self::to_bytes_rebasable`] the package's
    /// original, as if the package had just been opened from it: every
    /// re-rendered tree keeps its place with its spans in the output, is
    /// clean, and no longer refers to the previous source; replaced and
    /// detached parts are ordinary entries of the new original; parts removed
    /// or numbered in this session are forgotten; the parsed trees of clean
    /// parts are kept. The previous original is released.
    ///
    /// # Errors
    ///
    /// [`Error::Package`] when the rebase was made from another package or
    /// from an earlier state of this one (anything that changes the package
    /// bumps [`Self::generation`]). Nothing has changed then.
    pub fn rebase_after_save(&mut self, rebase: Rebase) -> Result<()> {
        let stale = || Error::Package("the rebase was made from another state of the package".into());
        if mutated!(ChunkTablesBeforeCheck) {
            for (part, table) in self.parts.iter_mut().zip(&rebase.tables) {
                part.deflated.clone_from(table);
            }
        }
        if rebase.package != self.id || (rebase.generation != self.generation && !mutated!(StaleAccepted)) || rebase.parts.len() != self.parts.len() {
            return Err(stale());
        }
        for (part, plan) in self.parts.iter().zip(&rebase.parts) {
            let fits = match (plan, &part.state) {
                (PartPlan::Keep, _) => true,
                (PartPlan::Tree(p), PartState::Parsed(d)) => Arc::ptr_eq(p.old_source(), d.source_arc()),
                (PartPlan::Bytes, PartState::Replaced(_)) => true,
                _ => false,
            };
            if !fits {
                return Err(stale());
            }
        }
        // Nothing below can fail.
        // The parts keep their revision numbers and memos (M7): the content does not
        // change, and since ADR-0029 R2 a written part above the inflation limit
        // declines, so the output's text reads back as the cached targets did
        // (PR #629 m3, ADR-0032 §5).
        let mut rendered = Vec::with_capacity(self.parts.len());
        for ((part, plan), compression) in self.parts.iter_mut().zip(rebase.parts).zip(rebase.compression) {
            rendered.push(matches!(plan, PartPlan::Tree(_)));
            match plan {
                PartPlan::Keep => {
                    // Not walked, but a preference set without an edit must go.
                    if let PartState::Parsed(d) = &mut part.state
                        && !mutated!(SpellingKeptOnKeep)
                    {
                        d.clear_spelling_preferences();
                    }
                }
                PartPlan::Tree(plan) => {
                    let PartState::Parsed(d) = &mut part.state else { unreachable!("checked above") };
                    d.apply_rebase(plan);
                }
                PartPlan::Bytes => {
                    if !mutated!(ReplacedKept) {
                        part.state = PartState::Raw;
                    }
                }
            }
            if !mutated!(DetachedKept) {
                part.detached = false;
            }
            if !mutated!(CompressionKept) {
                part.compression = compression;
            }
        }
        if !mutated!(IndexesKept) {
            for (i, part) in self.parts.iter_mut().enumerate() {
                part.index = i;
            }
        }
        // ADR-0030 §4: every part's table is the output's (or none), so none outlives its rebase
        for (part, table) in self.parts.iter_mut().zip(rebase.tables) {
            part.deflated = table;
        }
        if !mutated!(OldArchiveKept) {
            self.archive = rebase.archive;
        }
        // ADR-0032 §2: every part is `Original` under the output's id, and so is every tree's source
        if !mutated!(ArchiveIdKept) {
            self.archive_id = rebase.archive_id;
        }
        for (part, rendered) in self.parts.iter_mut().zip(rendered) {
            if let PartState::Parsed(d) = &mut part.state
                && !(rendered && mutated!(SourceIdKeptOnTree))
            {
                d.set_source_id(SourceId::entry(self.archive_id, part.index));
            }
        }
        if !mutated!(RegistriesKept) {
            self.content_types = rebase.content_types;
            self.package_rels = rebase.package_rels;
        }
        if !mutated!(RemovalHistoryKept) {
            self.removed_names.clear();
            self.removed_rel_ids.clear();
        }
        if !mutated!(GenerationKept) {
            self.touch();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

//! ADR-0024 C6 span-walk spike, Layer 1 half (throwaway). Mounted as
//! `package::spike_c6` by `#[path]` under the `spike-c6` feature.
//!
//! `Package::to_bytes_rebase` = `to_bytes` where each re-rendered tree is
//! serialized by `XmlDocument::rebase_serialize`; then the output becomes the
//! package's original archive, every part's zip index is the output's, a
//! detached or replaced part is an ordinary part of the new original, and the
//! session's removal history is cleared (as a fresh open has none).
//!
//! Failure atomicity: the trees are rebased while serializing, before the zip
//! is written. An `Err` after that leaves the package unusable for a further
//! save, which ADR-0024 §7.2 already allows (the stale mark stays and the
//! shadow is rebuilt by replay from the old Base). A real implementation could
//! record spans in a side table and apply them after the output exists.

use super::*;
use crate::xml::WalkStats;

enum Fresh {
    Tree(Arc<str>),
    Bytes,
}

impl Package {
    pub fn to_bytes_rebase(&mut self) -> Result<(Vec<u8>, WalkStats)> {
        let mut total = WalkStats::default();
        let mut fresh: Vec<Option<Fresh>> = Vec::with_capacity(self.parts.len());
        for part in &mut self.parts {
            let detached = part.detached;
            fresh.push(match &mut part.state {
                PartState::Raw => None,
                PartState::Parsed(d) if !d.is_dirty() && !detached => None,
                PartState::Parsed(d) => {
                    let (s, st) = d
                        .rebase_serialize()
                        .ok_or_else(|| Error::Package(format!("part {:?} cannot be rebased", part.name)))?;
                    total.rerendered += st.rerendered;
                    total.shifted += st.shifted;
                    total.copied_roots += st.copied_roots;
                    total.copied_bytes += st.copied_bytes;
                    total.texts += st.texts;
                    total.out_len += st.out_len;
                    Some(Fresh::Tree(s))
                }
                PartState::Replaced(_) => Some(Fresh::Bytes),
            });
        }
        let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
        let mut archive = self.archive.clone();
        for (part, f) in self.parts.iter().zip(&fresh) {
            match f {
                None => zw.raw_copy_file(archive.by_index_raw(part.index)?)?,
                Some(f) => {
                    let method = match part.compression {
                        CompressionMethod::Stored => CompressionMethod::Stored,
                        _ => CompressionMethod::Deflated,
                    };
                    let options = SimpleFileOptions::default().compression_method(method).compression_level(None);
                    zw.start_file(part.name.as_str(), options)?;
                    match (f, &part.state) {
                        (Fresh::Tree(s), _) => zw.write_all(s.as_bytes())?,
                        (Fresh::Bytes, PartState::Replaced(b)) => zw.write_all(b)?,
                        _ => unreachable!(),
                    }
                }
            }
        }
        let bytes = zw.finish()?.into_inner();
        let original: Arc<[u8]> = Arc::from(bytes.as_slice());
        let mut new_archive = ZipArchive::new(Cursor::new(original))?;
        for (i, part) in self.parts.iter_mut().enumerate() {
            part.index = i;
            part.compression = new_archive.by_index_raw(i)?.compression();
            part.detached = false;
            if matches!(part.state, PartState::Replaced(_)) {
                part.state = PartState::Raw;
            }
        }
        self.archive = new_archive;
        self.removed_names.clear();
        self.removed_rel_ids.clear();
        self.touch();
        Ok((bytes, total))
    }
}

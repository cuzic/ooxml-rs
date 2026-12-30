//! Where a large re-rendered worksheet is cut into DEFLATE chunks (ADR-0030 §2).
//! `ooxml-core` writes the chunks; this is the only part that knows about rows.

use std::sync::LazyLock;

use ooxml_core::ChunkKey;
use regex::bytes::Regex;

/// Rows per chunk (ADR-0030 §0 item 2).
const ROWS: u32 = 1024;

static ROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<row r="([0-9]+)""#).expect("valid"));

/// The text before the first row is the `Header` chunk; a row starts a new
/// chunk when its `(N - 1) div 1024` differs from the previous counted row's.
/// A match counts only when `N` fits in a `u32` and is not 0. Depends on the
/// text alone.
pub(crate) fn boundaries(text: &[u8]) -> Vec<(usize, ChunkKey)> {
    let mut out = vec![(0, ChunkKey::Header)];
    let mut previous = None;
    for m in ROW.captures_iter(text) {
        let digits = std::str::from_utf8(&m[1]).expect("ASCII digits");
        let Some(n) = digits.parse::<u32>().ok().filter(|&n| n != 0) else { continue };
        #[cfg(any(test, feature = "test-support"))]
        if crate::mutant_hooks::on(crate::mutant_hooks::Hook::ChunkModRows) {
            if n % ROWS == 1 {
                out.push((m.get(0).expect("match").start(), ChunkKey::Group(n / ROWS)));
            }
            continue;
        }
        let group = (n - 1) / ROWS;
        if previous != Some(group) {
            #[cfg(any(test, feature = "test-support"))]
            let header_joined = previous.is_none() && crate::mutant_hooks::on(crate::mutant_hooks::Hook::ChunkHeaderInFirstRows);
            #[cfg(not(any(test, feature = "test-support")))]
            let header_joined = false;
            let start = m.get(0).expect("match").start();
            if header_joined {
                out[0].1 = ChunkKey::Group(group);
            } else if start == 0 {
                out[0] = (0, ChunkKey::Group(group));
            } else {
                out.push((start, ChunkKey::Group(group)));
            }
            previous = Some(group);
        }
    }
    out
}

#[cfg(test)]
mod tests;

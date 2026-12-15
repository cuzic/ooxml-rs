use std::{fmt, ops::{Deref, Range}, sync::Arc};

/// Decoded XML content. Unchanged bytes share the document source, while
/// normalized and edited values keep a buffer of their own.
#[derive(Clone)]
pub(crate) struct SStr {
    source: Arc<str>,
    start: u32,
    end: u32,
}

impl SStr {
    pub(super) fn from_decoded(source: &Arc<str>, decoded: &str) -> Self {
        match source.substr_range(decoded) {
            Some(span) if !decoded.is_empty() => Self::span(source, span.start, span.end),
            _ if decoded.is_empty() => Self::span(source, 0, 0),
            _ => decoded.into(),
        }
    }

    pub(super) fn span(source: &Arc<str>, start: usize, end: usize) -> Self {
        Self {
            source: source.clone(),
            start: start as u32,
            end: end as u32,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        self
    }

    /// Moves this value from `old` to `new` after a rebase (ADR-0024 C6).
    /// A value that is a slice of `old` is repointed at `new` and shifted by
    /// `delta` when it lies inside `from` (the range of the old source that
    /// was copied byte for byte to the new one); any other slice of `old`
    /// (its bytes were re-rendered or are not in the output at that place)
    /// becomes an owned copy, so nothing keeps the old source alive. Owned
    /// values and slices of another source are left as they are.
    pub(super) fn relocate(&mut self, old: &Arc<str>, new: &Arc<str>, from: Option<&Range<usize>>, delta: isize) {
        if mutated!(OldSourceKept) {
            return;
        }
        if self.end < self.start || !Arc::ptr_eq(&self.source, old) {
            return;
        }
        if self.start == self.end {
            *self = Self::span(new, 0, 0);
        } else if from.is_some_and(|f| f.start <= self.start as usize && self.end as usize <= f.end) {
            self.source = new.clone();
            self.start = (self.start as isize + delta) as u32;
            self.end = (self.end as isize + delta) as u32;
        } else {
            *self = Self::from(self.as_str());
        }
    }

    /// Does this value borrow from `source`?
    #[cfg(test)]
    pub(super) fn is_slice_of(&self, source: &Arc<str>) -> bool {
        self.end >= self.start && Arc::ptr_eq(&self.source, source)
    }
}

impl From<&str> for SStr {
    fn from(value: &str) -> Self {
        // A reversed range denotes the entire owned buffer, including edited
        // values whose length need not fit in a parsed source offset.
        Self {
            source: Arc::from(value),
            start: 1,
            end: 0,
        }
    }
}

impl Deref for SStr {
    type Target = str;

    fn deref(&self) -> &str {
        if self.end < self.start {
            &self.source
        } else {
            &self.source[self.start as usize..self.end as usize]
        }
    }
}

impl PartialEq for SStr {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for SStr {}

impl fmt::Debug for SStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(f)
    }
}

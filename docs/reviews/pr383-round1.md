# PR #383 Opus review round 1

- 対象: test/xlsx-retain-revision-protection @ 7a132ac5083e87378ed8202d4f99914f07df32f0
- Blocker 0 / Major 1 / Minor 0 / nit 1
- converged: no

Not converged: Blocker 0 / Major 1 / Minor 0 / nit 1. The new test fails on the supplied run. It expects single-quoted attributes to keep their quotes, but a changed element's open tag is re-rendered with double quotes, a gap ADR-0001 accepts, because protect_workbook does not opt in to preserving attribute spelling. The attribute values and the unknown attribute are kept; I found no product defect. Fix the fixture or the expected text, then rerun and re-review.

- M1 (Major, test): replacing_workbook_protection_preserves_revision_attributes fails at phase4_part2.rs:280 (green.log). The fixture writes lockRevision='true', xmlns:ext='...' and ext:tag='keep' in single quotes and expects them unchanged. ooxml-core re-renders an own_dirty open tag with double quotes (xml/mod.rs:10, xml/write.rs:92-95) unless the node opted in through LensMut::preserve_attribute_spelling (lens.rs:1296, write.rs:39-42). protect_workbook (range.rs:477-488) does not opt in. ADR-0001 line 680 lists quote style on a dirty node's own tag as not kept, so this is not a defect against ADR-0001. Fix within the test-only scope: use double quotes in the fixture, or keep single quotes in the input and expect double quotes. The issue's phrase "元の表現" (original representation) then has to mean the value text, such as true versus 1, not the quote style. State that in the issue or PR
- n1 (nit, test): revisionsPasswordCharacterSet is the one revisions* attribute in the XSD that no case contains, so a mutant adding it to MANAGED_WORKBOOK would survive. Optional: add revisionsPasswordCharacterSet="x" to the legacy case

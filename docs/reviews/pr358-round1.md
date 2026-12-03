# PR #358 Opus review round 1

- 対象: fix/docx-ref-ruby-annotation @ c00362129f97df17a0aad58d4e7f4df0498c4e30
- converged: yes
- Blocker 0, Major 0, Minor 1, nit 3
- Review provenance: validated read-only Opus job `01a23c53-d2cf-7f10-bd63-952d203e33f6`.

The review confirmed that text exclusion is limited to annotation subtrees
entered while the bookmark is open. Bookmark markers and insertion
boundaries remain in traversal. Bookmarks that start within annotations and
the PAGEREF placeholder keep their existing behavior.

- m1: Add negative QName and ruby-parent test controls.
- n1: Revert unrelated formatting in the existing SEQ test.
- n2: Clarify that the result after Word updates a REF field is unverified.
- n3 (optional): Cover a bookmark extending from the annotation into base
  text and, independently, a paragraph embedded within the annotation.

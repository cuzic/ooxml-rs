# PR #905 review round 2

Head reviewed: f800aeb5. Verdict: **converged** (no Blocker/Major).

- M1 fixed: table runs split by raw `align` against the previous item, an item without
  options taking the cell's align (src/gen-xml.ts:1229-1235, where `itext.options || opts`).
- M2 fixed: `{text:0}` (object cell or run) is empty; a plain `0` cell stays "0"
  (src/gen-objects.ts:782-787).
- m1 recorded as a shared follow-up with addText; m2 tests added; m3 valign aliases accepted,
  `h: 0` and one-row `rowH:[0]` recorded as known differences.

Nit (no change needed): upstream's bullet split is in an `else if` after the align check;
here both are checked independently. The outcome is the same, since a new paragraph is started either way.

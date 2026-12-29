# ooxml-pptx: a table border API that writes only one cell's edge

Parent: #676. Needed by ADR-0037 M1 unit 11 (heading table). Owner decision 2026-12-29: add the API to ooxml-pptx first, then M1 accepts differing edges.

## Background
- `TableMut::set_border` (`crates/ooxml-pptx/src/write/table.rs`) follows ADR-0013 §3 and also writes the paired line of the neighbouring cell across the edge, so a shared edge never differs.
- PptxGenJS writes each cell's `a:lnL/lnR/lnT/lnB` independently, and M1 headings use this.
  For example: cell 0 has `a:lnR` (a divider) while cell 1 has `a:lnL` as `noFill`.
- PowerPoint resolves differing shared edges itself. This API is the explicit exception to ADR-0013 §3.

## Scope
- Add `TableMut::set_cell_edge(r, c, edge, &Line) -> Result<()>`.
  - It writes the `edge` line only on the cells of (r, c), or of its merged range if it is merged, that lie along that edge.
  - It does not touch the neighbour across the edge.
  - Validation (`check_line`, out of range → `CellNotFound`) and child order (`a:lnL, lnR, lnT, lnB, …` order inside `a:tcPr`) are the same as `set_border`.
- Keep `set_border` and `set_borders` unchanged.
- Add a post-acceptance note to ADR-0013 stating that `set_cell_edge` is the explicit exception to §3 and why (PptxGenJS compatibility).

## Acceptance criteria
- Tests:
  - With `set_cell_edge(0, 0, Right, solid)` followed by `set_cell_edge(0, 1, Left, None)`, cell 0 has `lnR` solid and cell 1 has `lnL` noFill.
  - On a merged range, every cell along the edge gets it and the neighbour does not change.
  - Out of range and an invalid line return an error that is byte-identical.
  - Locality: the span outside the cells you touched does not change.
  - Writing the same line twice is a no-op.
- Hand-written mutations: also write the neighbour (same as `set_border`); write only the anchor cell of a merged range.
  List in the PR body which test fails for each.
- Do not run cargo fmt, do not use git, and do not reduce the existing `#[test]` count.

## Files you may touch
- `crates/ooxml-pptx/src/write/table.rs`, `crates/ooxml-pptx/src/lib.rs`
- `crates/ooxml-pptx/tests/**`
- `docs/adr/0013-pptx-phase1b-tables-and-smartart.md` (post-acceptance note only)

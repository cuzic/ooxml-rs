# PR #903 review round 2

Head reviewed: 84130b11. Verdict: **converged** (no Blocker/Major).

- M1 fixed: `LayoutMut::add_picture_with_options` has an ooxml-pptx test (svg, crop, ellipse,
  three byte-identical refusals); the layout-background SVG refusal has a wasm no-output test
  that fails when the refusal is deleted; a defineSlideMaster JS e2e test covers layout images.
  The API and refusal are recorded in the ADR-0037 unit 12 note.
- M2 fixed: `Math.round(1e5 * (a / b))` as in src/gen-xml.ts:72-75, with the 7187 test.
- m1, n1 recorded as known differences; m2 refused at call time with `INVALID_VALUE`.

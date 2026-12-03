# PR #322 Round 1 — Opus

- 対象: fix/xlsx-journal-resolved-style-seeds @ 6d4ed9cf9823d322bd9c6749b4652875024c1e70
- Base: 7e3f005f1e1fc471a29385e51478e4a5eea51436
- converged: yes
- Blocker 0 / Major 0 / Minor 3 / Nit 2

Opus confirmed that the R3 comparison uses resolved XFs and Base presence
without changing the ordinary Workbook or the chosen stored XF index.
The review checked the POI reproduction and the redundant-seed and
dropped-presence mutation results.

- m1: Reuse a cached styles tree even if the registry cache is cleared
  by a structural operation.
- m2: Verify the carried presence case through the final cache output
  after an unrelated row edit.
- m3: Cover unresolved references, custom number format codes and
  named styles in the equality tests.
- n1: Keep the #319 note under the ADR's post-acceptance section.
- n2: Place resolver unit tests in the state test module.

# PR #349 Opus review round 1

- 対象: fix/docx-table-look-precedence @ 4b1eda8228da7c1fe214ecd47a07c13b89e73624
- converged: yes
- Blocker 0, Major 0, Minor 0, nit 2
- Review provenance: validated read-only Opus job `01a23c2a-25e8-74d6-b83f-1b6dbda21a7c`.

The reviewed change checks the presence of the six names by their
WordprocessingML QNames. On that path, absent or malformed flag values
resolve to false and the legacy bitmask is ignored. The named and bitmask
parsing otherwise use the existing operations. The reviewer confirmed the
synthetic regression, the mutation findings and the clean scratch merge
with the zero-band-size change in #342.

- n1 (optional): The positive-effect cases cover firstRow and noHBand. Each
  of the six named false attributes has a mixed-encoding regression.
  Additional positive coverage of the other flags is optional.
- n2: Clarify that false for malformed named values is a library policy.

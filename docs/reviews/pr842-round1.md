# PR #842 round 1 — M2 A-read (array formula reads)

Reviewer: Claude (Opus). Head reviewed: 0884a60d.

## Verdict

Converged: no Blocker, no Major.

## Checked

- No Journal op: the binding maps the existing `FormulaRole::ArrayAnchor` in a new read mode;
  `FormulaUnavailable` still raises under it as under `formula`.
- The compat layer is the only caller of `read_range(..., formulas=...)` in the openpyxl layer,
  so every read path (cell, `iter_rows`, `values_only`) goes through the mapping.
- Fail closed kept: a data-table anchor now raises instead of reading as `=text` (previously a
  silent wrong value); writing `ArrayFormula` raises before any write, byte-identical test.
- ADR-0039 § 3 post-acceptance text matches the behaviour.

## Minor / nit

- n1: `FormulaMode::parse`'s error message still lists only "value", "formula", "both"; the new
  mode is internal to the compat layer and not in `_native.pyi`. Fine as internal; mention it
  in the message or keep it undocumented on purpose.
- n2: `data_type`'s `_unwrap(v) if isinstance(v, _DataTable) else None` reads as an expression
  statement for its side effect; an `if` would be clearer.
- Open question 1 (`A1:A1` normalised to `A1`) is a harmless string difference; record it in
  § 10 if a corpus case ever hits it.

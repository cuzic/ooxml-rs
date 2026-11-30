# PR #178 review round 3 (Opus via herdr-cocla)

- range: 776dbbe..15638fa (docs only)
- verdict: YES (optional nit C1)
- job: 01a22abc-e9f2-7d8b-a7cf-8e3c4b212b54

SUMMARY: CONFIRMED. 15638fa only adds a 6-line J1 open-question note (B1) to the ADR-0024 post-acceptance notes. No code has changed since the converged 776dbbe. The note records B1 accurately.

## Check
- `git log 776dbbe..origin/fix/xlsx-ej-c3a-m1` shows only 15638fa; `git diff --stat` shows only `docs/adr/0024-xlsx-edit-journal.md`, +6.
- The note says: the R2 restore drops a supplied cache, `finish_calc` strips the cell while sequential keeps it, oracle 1's subset clause fails, and J1 decides and adds an oracle-1 fixed case. All of this matches round 2's B1.

## C1 (nit, optional)
**The note says "equals the Base's" where R2 compares with the cell's snapshot, and it covers only the case where an input changed**

Evidence: `docs/adr/0024-xlsx-edit-journal.md:442`, "R2 restores a formula whose text equals the Base's, dropping a supplied cache".

R2 compares against the open snapshot (§4.4), which is the Base only in epoch 0, and the comparison includes kind, the `f` attributes and `s`, not just the text. Without an input change, the Base `<v>` is kept rather than stripped: the output still differs from sequential but passes oracle 1. The two `finish_calc` tests that pass this write as a seed are not mentioned.

## Verdict
converged: **yes** (Blocker 0 / Major 0 / Minor 0 / nit 1)

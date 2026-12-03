# PR #335 Opus review round 1

- 対象: test/docx-cnf-cache-decoder @ 1e2b56024060013df3c7339c97cae32b47c627af
- converged: yes
- Blocker 0, Major 0, Minor 0, nit 0
- Review provenance: validated read-only Opus job `01a23ba0-90a4-78c5-90e6-efa82f1f6141`.

The review confirmed the NE, NW, SE, SW order and that any recognized named
WordprocessingML attribute suppresses the entire bitmask. Treating malformed
named values as uncounted is a diagnostic choice. The tests cover all twelve
positions and names, mixed attribute encodings, invalid values, and foreign
or unqualified attributes. The existing corpus selection and comparison
criteria remain as before. The reviewer inspected both directed mutation logs
and confirmed the change only touches the test module.

Merge after the required CI succeeds and the merge candidate incorporates
any required same-crate update from main.

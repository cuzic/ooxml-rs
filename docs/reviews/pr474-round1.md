# PR #474 review (Opus, round 1)

対象: test/xlsx-journal-dimension-by-sheet @ 906f33ea4ee88e124c35b196437fa22f39039727

converged: yes

Validated read-only Opus follow-up job `01a23ef1-1583-7f87-918c-1cde2da60061`. The initial code review used job `01a23eec-d509-7c5e-afb8-7c42f24d1eff` on `8c485561`.

- Blockers 0, Majors 0, Minors 0, nits 1. The follow-up closes m1 using the actual worksheet part for the moved sheet. Shrinking the dimension now fails coverage for H7; replacing stable cell IDs with current positions makes that test miss the error.
- The oracle observes accepted Journal barrier writes from serialized shadow bytes and retains stable identity across sheet epochs. Observation is limited to dimension and stays independent of the authoritative changed set. The sheet-operation exemption now uses stable sheet IDs; the structural-operation exemption is retained.
- The remaining nit concerns the separate affected-sheet-position mutant. The test detects it using the explicit stable exemption set before reaching the later behavioral check.
- This is a harness-only change on the exact #336 head `1a6f9a2d`; no #467 changes are included. The virtual merge with #467 was clean.

Local restored oracle-strength suite passed 15 tests; Oracle 1 passed 27 tests with three existing ignores, including structural and structural-chart cases. Package Clippy passed. All five targeted mutations were detected.

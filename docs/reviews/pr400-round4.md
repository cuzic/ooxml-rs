# PR #400 Opus review round 4

- 対象: fix/xlsx-print-reference-atomic @ b54743565e92da5e282ae0227d74bf8cb38d45ff
- Blocker 0 / Major 0 / Minor 0 / nit 0
- converged: yes

R4 converged by reading: Blocker 0 / Major 0 / Minor 0 / nit 0. R3 n1 is closed: the test now compares the whole xl/workbook.xml with the input plus one definedNames element after </sheets>. The only change is in that test, so product code is the same as R3. The tightened test's run had no result when read.


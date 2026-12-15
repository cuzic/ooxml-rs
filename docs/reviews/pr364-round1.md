# PR #364 Opus review round 1

- 対象: test/xlsx-ambiguous-named-style @ e2fcb7eab5cc272ab61fb861da955394e4c4f1de
- Blocker 0 / Major 0 / Minor 0 / nit 0
- converged: yes

Code review converged: Blocker 0 / Major 0 / Minor 0 / nit 0. By reading, the test proves the ADR-0006 5.6 refusal and byte identity, and fails if the first (or last) match is picked. No passing run was available: the supplied green log stopped at a Cargo dependency error before any test ran, and I found no mutation log. A passing run, the mutation result and CI are still required.

- Scope: one new test in crates/ooxml-xlsx/tests/phase2.rs, no product change
- Fixture: the duplicate book lists Good (xfId 0), Normal (xfId 0), Good (xfId 1). Both xfIds exist in cellStyleXfs (2 entries) and count is 3
- A missed string replacement cannot pass: without the duplicate, set_named_style succeeds and unwrap_err panics
- Discriminant: named() collects every case-folded match and returns AmbiguousStyleName only for two or more. The test checks the variant and the name
- Rollback: to_bytes() after the refusal is compared with the whole input archive
- Control: the same XML with only the first name changed to Other. Good must give a new cellXfs[2] with xfId=1, and A1 must get s=2 with its value kept. Taking the first cellStyle regardless of name would give xfId=0 and fail
- Specified mutation (first match wins), by reading: it selects valid xfId 0, returns Ok, and unwrap_err panics. Last match wins is caught the same way
- Names that differ only in case are also ambiguous in the product but are outside the issue and not tested here

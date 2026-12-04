# PR #378 Opus review round 1

- 対象: fix/xlsx-defined-name-lexical @ fda21159c129d807a23cecc655d5e04e3c00bbfd
- Blocker 0 / Major 0 / Minor 1 / nit 1
- converged: yes

Code review converged: Blocker 0 / Major 0 / Minor 1 / nit 1. The creation-only check, batch atomicity, malformed-name compatibility, lexical rules and InvalidName mappings match issue #374 and the ADR-0009 note. m1 is a test gap for two non-ASCII clauses; no product defect found. XLSX package, clippy, Python tests and CI are still required.

- m1 (Minor, test): two clauses of validate_new_defined_name are not pinned. Removing first.is_whitespace() || first.is_control() passes, because no test name starts with a non-ASCII whitespace or control character. Removing the non-ASCII is_control() also passes, because U+0085 counts as whitespace too. Add "\u{3000}A", "\u{80}A" and "A\u{80}B" to the bad list in phase3_smoke.rs. By reading, not run
- n1 (nit, docs): the rustdoc of set_defined_name(s) and the global setters does not mention InvalidName or that stored names are exempt. The ADR note also does not say that a SheetJS XLSX export with a name such as one containing a space now fails with WORKBOOK_EDIT_REFUSED

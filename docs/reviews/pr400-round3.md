# PR #400 Opus review round 3

- 対象: fix/xlsx-print-reference-atomic @ 8c4895dfe4e08df42cf6ad1bedbe7f9fe51fa4d9
- Blocker 0 / Major 0 / Minor 0 / nit 1
- converged: yes

R3 converged: Blocker 0 / Major 0 / Minor 0 / nit 1. The merge 5ec7fb3d of main cd4fbcc4 (#391 and #389) has an empty remerge diff. After it, the PR adds one test only, with no source change. With #391, Package::main_document_part returns the stored name xl/workbook.xml for a root target spelled XL/WORKBOOK.XML; Workbook keeps that name, and stage_part and the rebuild in finish use it. The test pins this and checks that every other part is byte-identical. Package and CI results for this SHA were still running.

- n1 (nit, test): print_references_edit_the_opc_equivalent_workbook_part checks workbook.xml with contains(expected), so extra changes inside workbook.xml (for example a second definedNames) would pass. The input has no definedNames, so the whole expected text is the input with <definedNames>...</definedNames> after </sheets>; assert_eq on it, as print_reference_scoped_replacement_round_trips does

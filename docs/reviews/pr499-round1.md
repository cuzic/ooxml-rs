# PR #499 round 1

- 対象: fix/core-opc-target-xml-space @ 86b260e9a7eaf710a31b5759677f31cdc8c9c8a9
- Reviewer: Claude Opus via herdr-cocla, read-only job `01a23f4b-8f00-760e-a52e-bd27f95077d3`
- Record prepared by Codex from the validated review result.
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 0
- converged: yes

The reviewer verified the central resolver change applies only the XML whitespace set before the query and fragment split. This resolves design M1 and m1. The central placement covers both the package relationship API and direct PowerPoint readers. RegistryPlan already trims and continues to handle empty or fragment-only targets the same way. Raw relationship values, exact Id/Type/mode handling, external targets, percent escapes and non-XML whitespace retain their existing behavior.

The review checked the tests for all three public format opens and byte-identical saves, the Excel child target, the direct PowerPoint chart target, and the Core resolver boundary. Codex independently verified the official ECMA-376 Part 2 PDF identifies Target as xsd:anyURI. Codex also ran the targeted tests and Clippy and detected four mutants, then verified the restored source. The reviewed three files match the integrated branch.

- n1 (note): The PR description records the public resolver contract.
- n2 (optional note): The slide-advance and Word child readers share the same resolver. Dedicated tests for those paths were optional.

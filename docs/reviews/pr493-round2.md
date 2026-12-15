# PR #493 · Opus integrated review

- 対象: fix/docx-customprops-opc-target @ 1033fe546f6eca095a5bb795e7af389dcf911801
- converged: yes
- Reviewer: Claude Opus via herdr-cocla
- Validated job: `01a23f43-2328-7c5c-ac80-16c0a9b3b9f5`
- Severity: 0 Blocker, 0 Major, 0 Minor, 1 nit
- Base: `c86820a75fb4e6f2de1408e7756a7af2d3ed0239`
- Reviewed tree: `f183d38e033989a4ca506093d2c8786dcf7ee975`

The integration has an empty remerge diff. Its product patch matches the prior converged source review at `1a78f68363ab84a5efb20f21e298aab41c8501e3` (job `01a23f3f-e39a-78aa-b423-0b09f35ec05a`). The settings lookup and tests from #486 match main. The custom-property change preserves ADR-0004 §6 and ADR-0015 §7/D3e.

The PR body addresses n1. Malformed XML at an OPC-equivalent custom-property target now reports the existing canonical open error. An existing unlinked aliased custom field now participates in the existing freshness gate. Linked-field refusal is preserved.

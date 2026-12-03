# PR #437 Opus review round 1

- 対象: fix/docx-retain-raw-formatting-markup @ bc0962e27a7a5e1007fd4d6cce33fb20af05fe89
- converged: yes
- Reviewer: Claude Opus via herdr-cocla
- Validated job: 01a23dd7-0b82-7c1f-8281-d1e36b4cf6bc
- Base: 9753d0aac8a85fa7f0545bc7e50fb979852ba8be
- Product tree: 13dd4fbdc681153741a500c48798ae88da52da9d
- Findings: 0 Blocker, 0 Major, 0 Minor, 0 Nit

Opus confirmed the same ordinary layout whitespace predicate is used for pruning cleared property containers and attribute-level property elements. Raw XML children and significant characters are preserved. Existing explicit whole-property clears and cleanup of genuinely empty containers remain valid. Shared formatting planners retain their existing interfaces and tracked edits still stage and serialize their prior properties.

The regression suite checks exact body bytes, untouched ZIP entries, and reopening, including a retained font attribute and raw markup. The four directed mutations independently broke container cleanup, attribute-element cleanup, CDATA handling and ordinary whitespace cleanup.

# PR #495 round 1

- 対象: fix/pptx-preset-token-noop @ 18f3fbc6bc9a7f04ee9cde0fc7a1f6314b3b4eff
- Reviewer: Claude Opus via herdr-cocla, read-only job `01a23f42-df23-7218-bddc-371f5e16ee0c`
- Record prepared by Codex from the validated review result.
- Blocker: 0
- Major: 0
- Minor: 0
- Nit: 0
- converged: yes

The reviewer verified that the private preset lookup uses the existing XML-whitespace-aware and case-sensitive enum parser. Both the preset setter and guide lookup use that parsed value. Unsupported shape, custom geometry and AlternateContent checks run before the parser. Setting an equivalent value preserves the package and guides. A genuinely different or unrecognized value still takes the existing replacement path. The guide-edit sequence preserves the original attribute spelling and completes guides in preset order.

The reviewer checked four equivalent spellings, seven distinct or unknown forms, byte-exact expected slide XML with a processing instruction preserved, successful guide adjustment and byte-identical refusal cases. This resolves design M1 and m1. Codex additionally ran 22 shape-property tests, targeted Clippy and four independent mutants. The two reviewed files remain byte-identical after integrating main.

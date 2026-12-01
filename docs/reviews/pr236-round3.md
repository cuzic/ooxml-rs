# PR #236 — Opus review, round 3

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
対象: plan/pptx-bar-cache @ 7ddb2761e4c405fc0728368dc485644893a907e6

converged: yes

Converged: YES for PR #236 at plan/pptx-bar-cache = 7ddb2761e4c405fc0728368dc485644893a907e6 (design gate). Against main the PR changes only docs: ADR-0027 and the reviews pr236-round1.md and pr236-round2.md. Revision 3 (a2a3a7a) resolves round 2's m4 (ChartPartUnavailable limited to availability and parse failure; wrong root and an AlternateContent around c:chart → UnsupportedContent; missing or duplicate c:chart/plotArea → ChartCacheMalformed), m5 (kinds, cell None, NotAChart→InvalidInput, others→Refused) and n1 ('are ignored'). Revision 4 (7ddb276) is Accepted, removes the 'proposed' and 'revisit' wording, folds Q2's literal support into the contract text, and records the owner decisions Q1–Q5; an OWNER comment on #234 (2026-12-01T09:54Z) confirms the approval at 7ddb276. There is no scope change beyond the owner's Q2 choice and no Blocker or Major. Merge is not yet ready: the 'test, clippy, codegen --check (Rust 1.99)' check is still IN_PROGRESS on 7ddb276; the other 7 checks passed. Two nits.

Recording note from Codex: the cited #234 comment records the owner decision relayed to Codex. It is not a separate owner approval.

## F1 — Docs-only against main

- git diff --stat origin/main...7ddb276: ADR-0027 (+78), docs/reviews/pr236-round1.md (+113), docs/reviews/pr236-round2.md (+68)
- commits since e5cb056: b36a272 (round-1 record), a2a3a7a (rev 3), 7ddb276 (rev 4)

## F2 — Round-2 Minors and nit resolved in revision 3

- docs/adr/0027-pptx-bar-chart-cache.md@7ddb276 lookup table row 3 (ChartPartUnavailable: missing/ambiguous/wrong-type/external relationship, missing target, parse failure), row 4 (wrong root → UnsupportedContent)
- docs/adr/0027-pptx-bar-chart-cache.md@7ddb276 cardinality paragraph (missing or duplicate direct c:chart/plotArea → ChartCacheMalformed; chartSpace-level AlternateContent with a c:chart descendant → UnsupportedContent first; 'Comments and processing instructions are ignored')
- docs/adr/0027-pptx-bar-chart-cache.md@7ddb276 error paragraph (four kind() strings, cell() = None, NotAChart→InvalidInput, others→Refused) and Q5

## F3 — Revision 4 reflects owner Q1–Q5 with no unapproved scope change

- Status → Accepted (revision 4); 'Proposed contract' → 'Accepted contract'; 'Revisit the numeric projection before acceptance' removed (Q3 decided)
- Q2: data-source paragraph now supports strLit/numLit and literal tx c:v (one string point); multiLvlStrRef stays Unsupported with its formula
- Q1, Q4 and Q5 text matches the previous recommendations; API, gates, sparse model and grammar unchanged
- issue #234 OWNER comment 2026-12-01T09:54:08Z: 'Owner approved ADR-0027 Q1–Q5. Accepted revision 4 is in #236 at 7ddb276.'

## G1 — One required check still running

merge-pr requires every check green; wait for this job before merging. A docs-only change makes failure unlikely, but it is not yet verified.

- statusCheckRollup on 7ddb276: 'test, clippy, codegen --check (Rust 1.99)' IN_PROGRESS; 7 others COMPLETED SUCCESS

## n1 — Leftover conditional in the Q3 decision row

The decision is 'both', so this sentence is stale recommendation text. It can be dropped in the implementation PR's ADR note; not blocking.

- docs/adr/0027-pptx-bar-chart-cache.md@7ddb276 L62 ('If raw-only is preferred, specify the malformed-number behavior independently of conversion.')

## n2 — Review records not in the ADR review location

Consistency only; not blocking.

- docs/reviews/pr236-round{1,2}.md vs CLAUDE.md review-pr convention docs/adr/NNNN-opus-review-roundK.md (ADR-0026 adopted it)
- the header has no 'Review:' line; links live in the Review provenance section instead

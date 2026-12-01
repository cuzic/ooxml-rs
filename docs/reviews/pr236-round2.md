# PR #236 — Opus design review, round 2

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
Reviewed commit: e5cb056.

ADR-0027 at e5cb056: converged, with 0 Blocker and 0 Major. Round-1 M1–M3, m1–m3 and n1 are resolved (grammar L50, API and gate table L28–L36, cardinalities and the AlternateContent/foreign rule L38–L42, decoding and unsigned values L46/L48, defaults L38, idx alignment L48). The sparse model (L48, L61) is correct. Remaining: 2 Minor (a wrong chart root falls under two different errors at L34 and L35, and an AlternateContent wrapping c:chart itself has no stated outcome; the new error variants lack their ADR-0023 kind and Python category) and 1 nit (comments/PIs 'may' be ignored). Per CLAUDE.md, Minor fixes need CI only, with no further review round. The owner must still answer Q1–Q4, with Q3 (numeric projection) explicitly marked 'revisit before acceptance', and confirm the error categories before Accepted.

## R1 — Round-1 findings fixed



- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L50 (M1 regex; overflow refused, underflow and signed zero accepted)
- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L28-L36 (M2: signature, types, gate table with exact URIs, namespace-based r:id, group members included, content type not checked as for SmartArt)
- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L38-L42 (M3 cardinalities by expanded name, no element children in v/f/formatCode, AlternateContent and foreign elements refused on the data path, extLst ignored)
- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L46 (m1: XML-decoded, _xHHHH_ kept), L48 (m1 unsigned digits; m3 idx alignment), L38 (m2 defaults; absent grouping stays absent)
- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L71 (n1 census scope noted)

## S0 — Sparse model

Allocation is bounded by explicit points; holes have no record; idx at or beyond a declared ptCount is refused; absent, ptCount=0 and omitted-count caches stay distinct. Correct.

- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L48, L61

## m4 — Overlapping or missing outcomes for the root and the c:chart wrapper

A target that parses but has a root other than c:chartSpace matches both L34 ('wrong-type target') and L35 ('wrong root'). An mc:AlternateContent wrapping c:chart itself (a chartSpace child, 0 in the corpus) fails 'one direct c:chart', but neither ChartCacheMalformed nor UnsupportedContent is named for it.

L34: ChartPartUnavailable only for relationship/target availability and parse failure. L35: any parsed root other than Transitional c:chartSpace → UnsupportedContent. L40/L42: an AlternateContent sibling or ancestor of c:chart under chartSpace → UnsupportedContent; a missing or duplicated c:chart or c:plotArea → ChartCacheMalformed.

- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L34 ('unreadable or wrong-type relationship or target' → ChartPartUnavailable)
- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L35 ('non-Transitional or wrong root' → UnsupportedContent)
- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L40 ('Require one direct c:chart'), L42 (AlternateContent refused on 'chart/plotArea/...')

## m5 — New error variants lack their ADR-0023 kind and Python category

Add one line per variant: kind() string, cell() = None, and the Python category (recommended: NotAChart → InvalidInput, since the caller chose a wrong frame; ChartPartUnavailable, ChartCacheMalformed and UnsupportedContent → Refused). The Python API itself stays out of scope.

- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L32-L36 (NotAChart, ChartPartUnavailable, ChartCacheMalformed proposed)
- bindings/python/src/errors.rs (pptx kinds map to Refused / InvalidInput categories; UnsupportedContent → Refused)
- AGENTS.md: new public APIs and refusals are recorded in the ADR or PR body

## n1 — 'may be ignored' is permissive

Say 'are ignored' so that implementations agree.

- git show e5cb056:docs/adr/0027-pptx-bar-chart-cache.md L40

## Owner questions

**Q1** Multiple bar groups and combo charts: return each 2D bar group plus the other plot group names, and UnsupportedContent when there is no 2D bar group?

Accept.

**Q2** Include c:strLit, c:numLit and the literal series c:v in slice 1?

Accept (schema-valid, cheap; 0 in the corpus, so cover them with synthetic tests).

**Q3** Numeric projection (L50 says 'revisit before acceptance'): raw string plus a strictly parsed finite f64, or raw only?

Raw plus f64 under the L50 grammar; remove the 'revisit' sentence once decided.

**Q4** Defer external-data metadata?

Defer; formulas verbatim and unresolved.

**Q5** Confirm the error-variant categories in m5?

NotAChart → InvalidInput; ChartPartUnavailable, ChartCacheMalformed and UnsupportedContent → Refused.

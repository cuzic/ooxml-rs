# ADR-0026 review (Claude Opus, round 2)

Claude Opus performed the read-only review on `d2f03b8` through herdr-cocla job `01a22fe4-cf5e-7c44-aef5-33b2b6cc16c3`. Codex recorded the result.

Round 2 on PR #211 at d2f03b8: converged, with 0 Blocker and 0 Major remaining. M1–M3 and m1–m3 from round 1 are fixed in the text (L38–L72, L113–L121), and the native figures match the three JSONLs in /tmp/ooxml-pptx211-results. One new Minor: an above-cap request (caller input) is mapped to UnsupportedContent, a Refused category in the Python mapping. pptx's established caller-range error is ValueOutOfRange (InvalidInput). Three nits remain: Q3 slightly overstates layout playback evidence, the cap and chain-default paths need mutations, and the review-file location and header follow no convention. Per CLAUDE.md, Minor/nit fixes need no further review round. The ADR can move to Accepted once the owner answers the acceptance questions below.

## Findings

### R1-M1 (resolved) — Lexical grammar pinned

Exact tokens advClick ∈ {true,false,1,0}; advTm = ASCII digits fitting u32 (leading zeros allowed); whitespace and signs refused, with named examples. Canonical write form is stated. Each accepted token reads back identically: parse_bool on an exact token, and str::parse::<u32> accepts leading zeros (deckread.rs:628-629).

- docs/adr/0026-pptx-slide-advance-triggers.md@d2f03b8 L54, L58, L117

### R1-M2 (resolved) — Chain proof covers both the default and the non-default path

Table rows 44–46 require a proven transition-free chain for both. Native data: master-only advanced (final=2); layout-only showed the inherited 1.25 s timer and fade in the object model, but playback was inconclusive (final=null), as L100 states. A local 500 ms bare carrier overrode both (effect=0, 0.5 s).

- docs/adr/0026-pptx-slide-advance-triggers.md@d2f03b8 L44-L46, L68, L100
- /tmp/ooxml-pptx211-results/inheritance.jsonl

### R1-M3 (resolved) — Carrier classifier is explicit

Any-depth search under a top-level AC; Choice-only is a deliberate exclusion; refusals run before the equality and no-op checks; the same classifier applies to layout and master; 'resolved' is defined (exactly one internal layout and one master relationship, both parse, correct root).

- docs/adr/0026-pptx-slide-advance-triggers.md@d2f03b8 L38, L48, L50, L70

### R1-m1..m3 (resolved) — Owner question order, write promotion and error list

Questions now run grammar → shape/range → chain → wrapper → delivery, and the 78%/2-slide numbers are in Q3. Write promotion is dropped. Core insertion errors propagate unchanged.

- docs/adr/0026-pptx-slide-advance-triggers.md@d2f03b8 L60, L72, L80, L113-L121

### m4 (Minor) — An above-cap request uses a content-refusal error instead of the pptx caller-range error

advance.after_ms > 2,147,483,646 is a caller-argument error, but L72 and Q2 return UnsupportedContent. Every existing pptx setter reports out-of-range arguments as ValueOutOfRange, which the Python layer classifies as InvalidInput. UnsupportedContent is classified as Refused (a document-content problem). Malformed existing attribute values, ambiguity and the chain checks rightly stay UnsupportedContent.

Map the above-cap request to Error::ValueOutOfRange { what: "advTm" } (kind 'ValueOutOfRange', cell None), and update L72, Q2 and acceptance item 2.

- docs/adr/0026-pptx-slide-advance-triggers.md@d2f03b8 L32, L72, L118
- crates/ooxml-pptx/src/error.rs:314-319 ValueOutOfRange{what}
- crates/ooxml-pptx/src/write/formatting.rs:49,405,441; write/formatting/paragraph.rs:34,112,242 (existing caller-range uses)
- bindings/python/src/errors.rs:317 (pptx UnsupportedContent → Refused) vs :349 (pptx ValueOutOfRange → InvalidInput)
- docs/adr/0023-xlsx-range-io-and-python-binding.md:679-696 (caller-input vs content split)

### n1 (nit) — Q3 states layout inheritance more strongly than the playback shows

For layouts, inheritance is shown by the object model only; playback is confirmed for the master. L100 is accurate, but L68 and Q3 ('both layout and master can change the result') should say 'object model (layout) / playback (master)'. The rule is unaffected: refusing is the safe side either way.

- docs/adr/0026-pptx-slide-advance-triggers.md@d2f03b8 L68, L119
- inheritance.jsonl layout-only final=null

### n2 (nit) — Mutations for the new rules are missing

Add: skipping the chain check on the default path, a cap off by one (allowing 2,147,483,647), accepting a whitespace-padded or '+' timer token, and running semantic equality before carrier classification.

- docs/adr/0026-pptx-slide-advance-triggers.md@d2f03b8 L110

### n3 (nit) — Governance bookkeeping

The ADR review transcript sits under docs/reviews/pr211-round1.md rather than docs/adr/0026-opus-review-round1.md, and the header has no 'Review:' line with per-round convergence (compare ADR-0023 L34). Move or link the transcript, and record 'round 2: converged' when accepting.

- docs/adr/0026-pptx-slide-advance-triggers.md@d2f03b8 L3
- docs/reviews/pr211-round1.md
- CLAUDE.md (review-pr: ADR reviews go in docs/adr/NNNN-opus-review-roundK.md)

## Questions

- **G1 (Q1).** Accept the exact write grammar: advClick ∈ {true,false,1,0}; advTm = ASCII digits fitting u32 (leading zeros allowed, no whitespace or sign); everything else refused; canonical decimal on write? Accept.
- **G2 (Q2).** Accept one set_advance(Advance{on_click, after_ms: Option<u32>}) with requests capped at 2,147,483,646 ms (existing larger values kept, editable downward), and which error does an above-cap request return? Accept the shape and the cap; return ValueOutOfRange{what:"advTm"} (InvalidInput) rather than UnsupportedContent (m4).
- **G3 (Q3).** With no own carrier, require a proven transition-free layout/master chain for both the default no-op and bare insertion, and include ranked bare insertion in P4b-0? Accept: it refuses 2 of 1,226 carrier-less slides in the corpus versus 78% for an existing-carrier-only scope; layout inheritance is unproven in playback, but refusing is the safe side.
- **G4 (Q4).** Edit only the complete form (≥1 Choice plus a terminal Fallback, one p:transition per branch); refuse Choice-only, nested, multiple and semantically divergent carriers; malformed content and chain failures → UnsupportedContent; Core insertion errors propagated? Accept.
- **G5 (Q5).** Gate implementation acceptance on repeating the native use-timings playback check on implementation outputs, and defer the Python API? Accept; also have the implementation PR include the mutations listed in n2.
- **G6.** Mark ADR-0026 Accepted (revision 3) after G1–G5, with m4 and n1–n3 fixed without another review round (per the CLAUDE.md convergence rule)? Yes.

## Verification

- worktree HEAD = d2f03b8be93fad19dd9a0277e63c6a2b1b0e7153; commits since 358e4a4: d2f03b8 only (ADR +54/−21 lines, review transcript added)
- read the whole ADR (123 lines) and the round-1 transcript
- cross-checked L98–L102 against playback.jsonl, inheritance.jsonl and bounds.jsonl (1,564/1,591 ms; 4,391−1,626 and 3,376−591 ≥ 2.75 s; layout final=null; 2,147,483,646 preserved; ≥2,147,483,647 → 1.84467440737096E13)
- checked the read path (deckread.rs:628-629, value.rs:51) against the L54 grammar
- checked pptx error.rs ValueOutOfRange uses and the Python bindings errors.rs categories (:317, :349); ADR-0023 caller-input split
- no project edits, posting, VM access or merge

Converged: yes.

# PR #211 review (Claude Opus, round 1)

Claude Opus performed the read-only review on `358e4a4` through herdr-cocla job `01a22fda-57af-7961-b5e6-88eedcd75114`. Codex recorded the result.

ADR-0026 (PR #211, head 358e4a4) is the right slice and matches the #202 intake, but is not yet acceptable: 0 Blocker, 3 Major, 3 Minor, 3 nit. Majors: (M1) 'applicable schema lexical rules' is ambiguous — the repo has three different rules for advClick/advTm (read path, Core value_is_valid, XSD whitespace-collapse) and the choice decides whether a 'successful' no-op reads back differently; (M2) the inheritance guard protects insertion but not the default no-op, which is inconsistent with its own masking rationale; (M3) the whole-carrier classifier leaves nesting depth, the no-Fallback case (narrower than ADR-0020 §3.1 which it cites) and the layout/master classifier implicit. New measurement for Q3: of 1,580 referenced slides in 747 packages, 1,226 have no own carrier and 1,224 of those have a transition-free layout/master chain (2 master-only), so guarded insertion costs ~0.2% refusals while narrowing to existing carriers would refuse 78% of slides. Decide the lexical set before Q2, and the inheritance rule before Q3.

## Findings

### M1 (Major) — Lexical validity of advClick/advTm is not pinned; read-back can contradict a successful no-op

L52 says 'applicable schema lexical rules' and L56 keeps bytes when the 'valid current value already means the requested value'. Three definitions exist: the XSD (whitespace collapse; unsignedInt also admits '+', leading zeros and '-0'), Core value_is_valid (no surrounding whitespace, '+' accepted, '-0' rejected), and the read path (advClick trims whitespace via parse_bool; advTm via str::parse::<u32>, no whitespace). Failure: advTm=' 1250' is XSD-valid, so a request of 1250 is a no-op that keeps the bytes, but DeckSlide::transition().advance_after_ms reads None, which breaks acceptance item 1. advClick=' 0' is accepted by the read path but refused by value_is_valid. L56 also does not fix the written form ('unsigned decimal integer' admits '+1250'/'01250').

State the exact accepted sets, for example advClick ∈ {true,false,1,0} with no surrounding whitespace and advTm = 1–10 ASCII digits ≤ u32::MAX with no sign or whitespace (leading zeros are a semantic no-op). Require every accepted value to parse identically through the read path, refuse everything else, and give the written form as canonical decimal (format_into) and '0' for advClick. Add tests for ' 1250', '+1250', '-0', ' 0', 'TRUE'.

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L52, L56, L95
- crates/ooxml-pptx/src/deckread.rs:628-629
- crates/ooxml-core/src/value.rs:51 (parse_bool trims XML whitespace)
- crates/ooxml-core/src/schema.rs:483-496 (value_is_valid rejects surrounding whitespace; UInt32 = u32::from_str_radix, accepts '+')
- reference/ecma-376-transitional-xsd/pml.xsd CT_SlideTransition (advClick xsd:boolean, advTm xsd:unsignedInt)

### M2 (Major) — The inheritance guard covers insertion but not the default no-op, which contradicts its own rationale

L66 guards insertion because a local carrier 'may mask an inherited effect' (inheritance is unverified, ADR-0008 §3.4/M3). But L44 and L66 make 'no own carrier + default request' an unconditional success. If inheritance is real, a slide whose layout or master carries advTm/advClick=0 keeps a non-default effective advance after set_advance(default) returns Ok. If it is not real, the insertion guard is unnecessary. Either way the two rows rest on opposite assumptions.

Run the chain check before both 'no own carrier' rows: refuse when the chain is transition-bearing or unresolved, whatever the request (corpus cost: 2 of 1,226 carrier-less slides). Alternatively settle inheritance with the ADR-0008 M3 PowerPoint probe (a layout with a transition and a slide without one) and drop the guard. Separately, L32 should say the contract is the slide's own XML, not effective behaviour.

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L44-L45, L66

### M3 (Major) — Whole-carrier classification is not explicit enough to implement identically

(a) Depth: L38 'a transition in its branch content' does not say direct child of a branch or any descendant. A transition reachable only through a nested AC is called 'unsupported' but would not be classified as a carrier under the direct reading. The default request would then succeed past a hidden transition, and the insertion path would surface Core AlreadyPresent (ADR-0020 §5) instead of the ADR's refusal. (b) Fallback: L48 requires 'one terminal Fallback' yet says it validates 'against ADR-0020 §3.1', where a Choice-only AC is well-formed. The stricter rule is acceptable, but it must be stated as a deliberate narrowing and refusal, or Choice-only must be accepted, since every branch still gets the pair. (c) Precedence: say explicitly that classification refusals run before the equal-pair and default no-op returns. (d) Layout/master: L66 must say the chain check uses the same classifier (direct or top-level AC with p:transition at any depth, effect-less '<p:transition/>' included) and define 'resolved': exactly one internal slideLayout relationship, its exactly one slideMaster relationship, both parse, no malformed AC. It should also name the reader methods (DeckSlide::layout()/master()) and the error each failure maps to.

Add a classifier table: for each top-level child of p:sld and each p:transition descendant, the result (direct carrier / complete wrapper / unsupported / not a carrier). Apply that one classifier to slide, layout and master, and add the nested-AC, Choice-only and layout-AC cases to the refusal tests.

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L38, L46, L48, L66
- docs/adr/0020-alternatecontent-rank.md:262 (no Fallback is well-formed, 248 in corpus), :270-280 §3.1, :431-445 §5 (nested ACs count recursively; get_or_insert returns AlreadyPresent)

### m1 (Minor) — Owner decision order is inverted, and Q3 lacks its decisive number

Q2 (preserve valid explicit defaults) depends on the lexical set buried in Q4 (M1), and Q3 depends on M2/inheritance. Q3 offers 'narrow to existing carriers' without its cost: in the package-model probe 1,226 of 1,580 referenced slides (78%) have no own carrier, so the narrowed API refuses most slides. The guard itself refuses only 2.

Reorder: Q4a lexical set → Q2 → inheritance rule or probe → Q3 → Q4b error category → Q1 range → Q5. Add the numbers to Q3.

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L101-L109

### m2 (Minor) — Promoting p:transition to [write] is not required and widens the public generated surface

set_attr/remove_attr and get_or_insert::<Transition> already work on the read-only spec. Promotion would generate a public TransitionViewMut with a string advTm setter that bypasses M1's validation.

Either drop the promotion, or justify it and pair it with a set_type UInt32 override for advTm, recorded in an ADR-0002 note.

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L58
- crates/ooxml-core/src/lens.rs:1274 (check_attr_write only checks ATTRS_INCOMPLETE)
- crates/ooxml-schema/src/generated/pml.rs:8790 (advTm SimpleType::String), :7911 ChildOf<Slide>

### m3 (Minor) — Error mapping is incomplete

Q4 maps structural refusals to UnsupportedContent, but the inheritance refusal (unresolved or transition-bearing chain), relationship and read failures in the chain, and Core AlreadyPresent/UnresolvedSibling on the insertion path have no stated variant or kind()/cell() mapping (ADR-0023).

List each refusal row with its Error variant.

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L46, L64, L108

### n1 (nit) — The Opus survey is described with the wrong method

The 271/83 over 1,675 slides in 831 packages came from a sha256-deduplicated raw slide-part scan, not a package-model walk. The 25 '<p:transition advTm=N/>' and 2 'advClick=0 advTm' counts came from a raw part grep (rechecked with dedupe: 25 and 2, 843 hashes). The package-model numbers measured in this review: 747 packages, 1,580 referenced slides, 354 own carriers, 1,226 without, chain free 1,224 / master-only 2.

Correct the attribution and optionally add the package-model numbers.

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L72

### n2 (nit) — Attribute order on edit differs from Office order

Setting advClick='0' on an existing carrier that has advTm appends advClick after advTm, while Office and the L64 insertion write advClick before advTm. This is harmless but should be stated so the oracle does not assert order.

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L56, L64

### n3 (nit) — Acceptance item 6 lists the Python binding CI though no binding changes

- docs/adr/0026-pptx-slide-advance-triggers.md@358e4a4 L99

## Questions

- **Q-A (before Q2).** Which lexical forms of advClick/advTm are valid for a write, and what is the written form? Strict and read-consistent: advClick ∈ {true,false,1,0} with no whitespace; advTm = ASCII digits only, ≤ u32::MAX, with no sign or whitespace (leading zeros allowed as a semantic no-op); refuse everything else; write canonical decimal and advClick='0'.
- **Q-B (before Q3).** How should a carrier-less slide whose layout or master carries, or may carry, a transition be handled? Apply the chain check to both default and non-default requests (refuse if the chain is transition-bearing or unresolved). The corpus cost is 2 slides. Optionally run the ADR-0008 M3 PowerPoint probe and remove the guard if layouts/masters are not inherited.
- **Q3.** Guarded insertion now, or existing carriers only? Guarded insertion now. Narrowing would refuse 1,226 of 1,580 slides (78%), while the guard refuses 2.
- **Q-C.** A Choice-only transition wrapper (well-formed per ADR-0020 §3.1): refuse or edit? Refuse in P4b-0, stated explicitly (0 in the pptx corpus); revisit with evidence.
- **Q-D.** Promote p:transition to the [write] allowlist? No. Use the existing read spec with set_attr/get_or_insert, and keep validation in ooxml-pptx.
- **Q1/Q5.** Range and playback/binding scope as proposed? Accept: u32 schema range, document any Office cap if measured; owner playback check at delivery; Python binding as a follow-up.

## Verification

- gh pr view 211: draft, head 358e4a48646174ba6c20df32a7d4e101d19b5712, one file; worktree HEAD = 358e4a4
- read the whole ADR-0026 (111 lines) at head; ADR-0020 §3, §3.1, §5; deckread.rs:618-700; core value.rs:51, schema.rs:483-496, lens.rs:1274; generated pml.rs Transition spec; vendored pml.xsd CT_SlideTransition
- probe chain.py (python3 -I, rels-following, sha256 dedupe, DTD parts skipped) over the ADR-0019 pinned corpus: 747 packages, 1,580 slides, 354 own carriers, 1,226 without; chain free 1,224, master-only 2
- probe bare.py: '<p:transition advTm=N/>' 25 and 'advClick=0 advTm=N' 2 after dedupe (843 hashes, raw slide parts)
- no file edits, posting, VM access or merge; probes live only in the session scratchpad

Converged: no.

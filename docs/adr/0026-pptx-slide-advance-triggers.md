# ADR-0026 — PowerPoint slide advance triggers

- Status: **Accepted** (revision 4, 2026-12-01)
- Date: 2026-12-01
- Review: [round 1](0026-opus-review-round1.md) found three Major issues. [Round 2](0026-opus-review-round2.md) converged. Revision 3 addresses its Minor and nits.
- Tracks [#202](https://github.com/cuzic/ooxml-rs/issues/202)
- Depends on [ADR-0008](0008-pptx-phase1-deck-reading.md) §3.4 and [ADR-0020](0020-alternatecontent-rank.md)
- The owner approved Q1–Q5 on 2026-12-01. Codex recorded the decision.
- Production implementation starts from the merged ADR on `main`.

## Context

A presentation author needs to set whether a slide advances on click, after a delay, or on either trigger. The transition effect can already be inspected with `DeckSlide::transition()`, `transition_branches()`, `layout_transition()` and `master_transition()`. The read API exposes `advance_on_click` and `advance_after_ms`. PowerPoint exposes equivalent slide-level triggers through `SlideShowTransition`. Its separate slideshow setting `AdvanceMode` controls whether a show uses slide timings. [Microsoft PowerPoint object model](https://learn.microsoft.com/en-us/office/vba/api/PowerPoint.SlideShowTransition.AdvanceTime)

The slide's own `p:transition` may be a direct child of `p:sld` or occur in the branches of `mc:AlternateContent`. ADR-0020 ranks a sibling insertion relative to a wrapper and counts possible occurrences. It leaves the semantics of a write **inside** a branch to the format. Editing only the understood Choice would leave fallback readers with the previous advance rule.

The vendored Transitional `pml.xsd` defines optional `advTm` as an unsigned integer and optional `advClick` as boolean with default true. The trigger delay is measured in milliseconds. The generated `pml::Transition` currently has read accessors and markers for both attributes. Its `advTm` accessor is lexical because the SDK entry is a string. The PPTX read convenience layer's parse fallbacks should stay independent of write validation.

## Decision

One API updates the two triggers of one slide atomically.

~~~rust
pub struct Advance {
    pub on_click: bool,
    pub after_ms: Option<u32>,
}

impl SlideMut<'_> {
    pub fn set_advance(&mut self, advance: Advance) -> Result<()>;
}
~~~

`None` disables the timer. `Some(0)` is an enabled timer with a zero delay. The write range is 0 through 2,147,483,646 milliseconds inclusive. Refuse a higher requested delay before staging a change. A schema-valid larger delay already in a file can still be edited down to this range. Both triggers may be active. Both may also be disabled. Use exactly the supplied pair, with no automatic edits to the show-wide advance mode. The product's playback can still depend on `AdvanceMode`; this API edits the slide's XML. A different API may eventually expose and change show-wide settings.

P4b-0 preserves the effect child and its attributes, speed, duration, sound actions, relationship IDs, transition extensions, timing and animation, namespace declarations, compatibility attributes, layout and master parts, and all other content. The API has no shape, layout, master or presentation-level write operation. Applying an effect, changing `spd` or `p14:dur`, editing sound and media, removing a transition, and changing the PowerPoint Python binding are separate designs.

### 1. Locate and validate the carrier

Inspect the slide root before checking whether any value is already equal. A carrier candidate is a direct child `p:transition` or any descendant with that expanded name under a top-level `mc:AlternateContent`. The wrapper search includes nested branches and deeper element paths. An occurrence under a wrapper is writable only in the complete form below. Keep the ordinary child scopes separate from slide-wide transitions. A transition-shaped descendant of an ordinary direct `p:sld` child does not count as a slide carrier.

| Existing slide carrier | Action |
|---|---|
| One direct `p:transition` | Plan edits to its two trigger attributes. |
| One complete transition wrapper | Plan the same trigger pair for every branch. |
| No own carrier, proven transition-free layout/master chain, and default request | Return success with no document changes. |
| No own carrier, proven transition-free layout/master chain, and non-default request | Insert a minimal direct carrier at the generated slide slot. |
| Multiple carriers, unsupported wrapper, or a transition-bearing or unresolved chain when there is no own carrier | Refuse before editing or returning a semantic no-op. |

A complete wrapper has one or more direct Choices and one terminal Fallback. It has no foreign element or non-whitespace text at the wrapper level. Each branch contains exactly one direct `p:transition` element and no other element or non-whitespace text. A Choice-only transition wrapper is valid under ADR-0020 §3.1 and is explicitly outside P4b-0. Comments, processing instructions and whitespace stay verbatim.

Validate each Choice's nonempty `Requires` list and prefix bindings in scope under ADR-0020 §3.1, including declarations on the slide, wrapper or Choice. A well-formed bound namespace need not be understood by this library. Preserve the bindings and edit its transition too. Refuse nested carrier occurrences, duplicate or mixed carrier candidates, unsupported wrapper shapes, and malformed Choice bindings before inspecting any branch's semantic equality.

P4b-0 refuses pre-existing **semantic** disagreement in the advance pair across branches. Explicit true and missing `advClick` agree. Absent `advTm` and `advTm="0"` disagree. The corpus showed no disagreement. This refusal keeps asymmetric branch policies intact until a design can say how to replace one. Effect elements, speed, duration, and their namespace bindings can differ across branches and do not prevent the trigger-only edit.

The accepted present `advClick` values for writing are exactly `true`, `false`, `1` and `0`. The accepted present `advTm` values are one or more ASCII digits whose parsed value fits in `u32`. Leading zeros are allowed. Reject whitespace, signs and other forms outside those sets. In particular, refuse `advTm=" 1250"`, `"+1250"` and `"-0"`, plus `advClick=" 0"` and `"TRUE"`. These sets are a deliberate restriction of the broader XML Schema lexical space. Each accepted pair reads back identically through the existing PPTX read path. The reader's existing fallback behavior stays as-is.

### 2. Plan values and preserve spelling

Interpret a missing `advClick` as true. Interpret a missing `advTm` as no timer. For each attribute independently, keep its bytes when its valid current value already means the requested value. An explicit `advClick="1"` or `advClick='true'` therefore survives a semantic no-op. When the click setting changes to true, remove the attribute. When it changes to false, set `advClick="0"`. Remove `advTm` when disabling an enabled timer. Write a changed enabled delay as canonical decimal ASCII digits with no sign or leading zeros. Write zero as `0`. Preserve existing attribute positions and the spellings of unaffected attributes. New attributes on an existing carrier are appended in the lens order, so a native attribute order is outside the comparison. Preserve comments, whitespace, nested XML and the closing tag.

Reuse the current generated read spec with Core's typed lens, attribute-spelling preservation and ranked insertion. The spec already supports these operations without generating a public mutable Transition view with a lexical timer setter. No schema-promotion change, new public Core operation or cross-part registry write is required. Attribute names are unprefixed and require no namespace declarations.

The operation validates all carriers, branches, attribute values, and insertion prerequisites before the first package-visible mutation. A fallible multi-branch operation should stage its XML changes on a local copy before committing, or demonstrate that the preflight covers all fallible applications. Applying the edit to the first Choice and only then checking the Fallback would violate the byte-identical-refusal guarantee. An equal pair returns without staging or dirtying any node.

### 3. Insertion and inherited effects

A bare `p:transition` can carry a non-default advance pair. Use the generated ranked slide insertion to place it after `clrMapOvr`, before `timing` and `extLst`. Omit an attribute for each default component and write the non-default component. For example, a timer-only slide set to 1.25 seconds has `<p:transition advClick="0" advTm="1250"/>`. Do not synthesize an effect, speed or modern duration. If another wrapper prevents a proved position, Core's insertion refusal applies. The carrier classifier routes a wrapper that contains a transition before considering insertion.

PowerPoint reported inherited advance settings and a fade from both linked ancestor types in the slide object model. Master-only playback also advanced in the probe. Adding a bare local carrier masked the ancestor effect in the object model. When the slide has no own carrier, returning success for a default request could leave a non-default inherited timer active. Both the default no-op and non-default insertion therefore require a proven transition-free chain.

Require exactly one slide-layout relationship from the slide and exactly one slide-master relationship from that layout. Both edges must be internal. The expected layout and master parts must exist, parse, and have the matching PresentationML root. Use the same direct-child and top-level-wrapper carrier search as on the slide and count bare carriers too. Refuse an ancestor with any candidate or malformed top-level compatibility wrapper. See the relationship model used by `DeckSlide::layout()` and `master()`. Hierarchy proof is needed only when the slide has no own carrier.

Use the existing `Error::ValueOutOfRange { what: "advTm" }` for an above-cap request. It reports `kind() == "ValueOutOfRange"` and `cell() == None`. Use `Error::UnsupportedContent` for malformed existing triggers, carrier/branch ambiguity, and a transition-bearing or unresolved chain. Missing, malformed or external relationships and read failures encountered while proving the chain belong to the last category. These cases use `kind() == "UnsupportedContent"` and `cell() == None`. Preserve the existing Core error and projection for a rejected ranked insertion. In particular, propagate Core's `UnresolvedSibling` or `AlreadyPresent` if the insertion helper returns it. An accepted transition wrapper should be handled before insertion, so it cannot cause `AlreadyPresent` in the normal path.

## Evidence

### Corpus

A SHA-256-deduplicated survey of the ADR-0019 pinned corpora plus committed fixtures found 853 distinct files, 841 readable ZIPs, and 1,614 Transitional slide XML parts using the standard slide-part name. Of those parts, 293 contained a direct transition and 83 contained a transition wrapper. This raw-part survey can count unreferenced slide parts. A separate Opus raw-part pass found 271 direct and 83 wrapped transitions over 1,675 slide parts in 831 readable packages. Both passes found the same agreement of existing click and delay settings in all 83 wrappers. All wrappers in the Opus pass used one Choice and one Fallback. Some effects and speeds differed across branches, and 82 of the first pass's raw wrappers differed when duration and speed were included. A deduplicated raw grep found 25 bare carriers with only `advTm` and two with a timer plus disabled click over 843 package hashes.

The Opus round-1 relationship-following probe separately counted 747 packages and 1,580 referenced slides. Of those, 354 had an own carrier. Of the 1,226 without one, 1,224 had no ancestor transition and two had a master transition. An existing-carrier-only feature would exclude approximately 78% of slides in that probe. Guarded insertion targets the much larger transition-free group while keeping the observed master effects intact.

The survey treats fixtures as untrusted input, uses `python3 -I`, and skips DTD or external-entity XML. Counts are design evidence for the pinned corpus, with a separate test matrix for conforming shapes outside it and malformed cases.

### Microsoft 365

PowerPoint build 16.0.20326.20318 ran in the existing interactive Windows session. The direct fixture was the first slide of `project/powerpoint-legacy-deck-comment.pptx`. Wrapped inputs were the first presentation slide of `poi/bug68703.pptx` and the sole slide of `libreoffice/airplane-transition.pptx` (its OPC part is `slide2.xml`). Controls were opened and saved without changing trigger options. Only disposable copies were edited.

| Observation | Result |
|---|---|
| Direct and wrapped 1.25 s timer / zero timer | PowerPoint wrote `advTm="1250"` or `advTm="0"`. |
| Click enabled / both triggers disabled | PowerPoint omitted `advClick` when enabled and wrote `advClick="0"` without `advTm` when both were disabled. |
| Clear a previously set timer | The saved XML omitted `advTm`. The session's COM numeric delay still reported the previous value. |
| Equal advance attributes in both branches | Observed for both wrapped fixtures. The fade's Choice duration stayed 100 ms. The airplane fixture kept `prstTrans` in Choice, `fade` in Fallback and the 1,250 ms Choice duration when both triggers were enabled. |
| Native non-default trigger on a blank slide | PowerPoint created a kind-less Choice/Fallback wrapper. Both used slow speed and Choice included `p14:dur="2000"`. Click-only and clearing the timed advance left no carrier in the blank slide. |
| Synthetic bare direct carrier on the same blank input | PowerPoint opened it with click off, timer on, 1.25 seconds and no effect. It saved the direct carrier with the same two attributes and no effect children. |
| Deck-wide advance setting | COM reported unchanged `AdvanceMode` in the measured per-slide cases. |

The initial probe measured opening, object state and serialization. A follow-up on the same PowerPoint build ran a windowed two-slide show on disposable decks and sampled `CurrentShowPosition`. In use-timings mode the synthetic bare carrier and native wrapped 1,250 ms examples moved from slide 1 to 2 at approximately 1,564 and 1,591 ms from the call to `Run`, including startup. The zero-delay input was already on slide 2 at the first observation. The click-only control and the 1,250 ms input in manual mode remained on slide 1 for at least 2.75 seconds after startup. These observations establish which trigger took effect. They do not establish millisecond playback precision.

Additional copies seeded a 1,250 ms timer with a fade on the linked layout or master while leaving slide 1 without its own carrier. The slide object model reported the fade and inherited timer in both cases. The master case was also observed advancing to slide 2. The layout-only window-position probe was inconclusive. Adding a 500 ms bare local carrier to each copy changed the slide object model to no effect and a 0.5-second timer. These cases show why the no-own-carrier path needs to check the chain.

Opening and saving a synthetic direct carrier preserved exact timers of 600,000, 5,999,999, 6,000,000, 86,399,999, 2,147,483,000 and 2,147,483,646 ms. At 2,147,483,647, 2,147,483,648, 4,294,967,294 and 4,294,967,295 ms the same build reported a huge COM time and saved `advTm="1.84467440737096E13"`, outside the integer lexical space of the vendored XSD. That observed boundary motivates the cap for new writes. The long-delay check tested open and re-save only.

## Acceptance plan

1. **Domain read-back and locality.** Direct and complete-wrapper writes reopen with the requested pair. The XML checker counts carriers and inspects both attributes on every branch, including unknown-but-bound Choices. Compare original and output bytes outside the affected transition start tags. In insertion cases the only slide change is the bare element at the proved slot. All other ZIP parts stay byte-identical. Tests include effects, sound, branch-specific duration, aliases and nonstandard attribute quoting.
2. **No-op and refusal.** Check an explicit true, leading-zero valid time, default on a transitionless slide, and independent equal attributes when changing the other field. Check byte-identical output on the exact malformed tokens in §1, an above-cap request, multiple carriers, Choice-only/incomplete/nested wrappers, unbound or empty `Requires`, extra branch content, divergent triggers, ambiguity in the Core insertion slot, and unresolved or transition-bearing layout/master chains for both default and non-default requests.
3. **Fixtures.** Use the native-probe fixtures above, the SDK animation fixture with an unrecognized-but-bound Choice, and synthetic exact inputs for an insertion before `timing`/`extLst`, a second Choice, and each refusal. Use the pinned corpus for package-level sweep, trigger read-back and the allowlisted refusal accounting. Keep the survey and any synthetic mutations isolated from the immutable fixture inputs.
4. **Independent checks.** An independent Python XML oracle in the PowerPoint suite checks expected attributes, source ranges and order. python-pptx separately opens the before/after decks and verifies unrelated structure. Use LibreOffice open/re-save for independent package validation. Record retained trigger timing on that app if supported. The Microsoft 365 check should open without repair, display the expected trigger controls, preserve the settings on re-save, and verify a slideshow with its use-timings option enabled on a disposable copy.
5. **Mutations.** Detect updating only Choice, confusing advance time with the modern duration, inserting after `timing`, inserting for the default on a slide without a carrier, losing unchanged lexical attributes, and treating zero as a disabled timer. Detect skipping ancestor validation on the default path, a cap off by one that admits 2,147,483,647, accepting a padded or plus-signed delay, and checking equality before classification. Include a mutation that edits before the final branch preflight.
6. **Repository gates.** Workspace tests, Clippy, codegen check and the existing python-pptx oracle run under the repository gates. No binding API changes are included. Production changes land in a separate implementation PR.

## Owner decisions

| Decision | Approved rule |
|---|---|
| Q1. Accepted input grammar and equality | Use the four exact boolean tokens and unsigned ASCII digit lexicals in §1, so every successful no-op reads back identically. Keep valid equal spelling. Omit an attribute only when changing to its default. |
| Q2. Request shape, range and refusal | One Rust `set_advance` call with an `Advance` pair. Keep milliseconds as `Option<u32>` and reject requests above 2,147,483,646 ms as `ValueOutOfRange { what: "advTm" }`. Accept schema-valid larger input values for editing downward. Preserve the distinction between zero and disabled. |
| Q3. Ancestor proof and insertion | Require a proven transition-free chain for both default and non-default requests with no own carrier. Include ranked bare insertion on a confirmed free chain. The object model reported inherited values for both ancestor types. Native playback also confirmed the master case. |
| Q4. Wrapper scope | Edit all branches of the complete form only. Refuse Choice-only wrappers, nesting and existing semantic disagreement, and keep the existing error projection. Reuse the generated read spec. |
| Q5. Delivery evidence | Repeat the native playback check on implementation outputs, with use-timings enabled on a disposable copy. Keep Python API exposure for a follow-up. |

Claude Opus provided read-only design consultation through herdr-cocla. The corpus observations and native evidence are recorded in issue #202.

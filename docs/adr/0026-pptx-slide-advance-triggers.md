# ADR-0026 — PowerPoint slide advance triggers

- Status: **Proposed** (revision 1)
- Date: 2026-12-01
- Tracks [#202](https://github.com/cuzic/ooxml-rs/issues/202)
- Depends on [ADR-0008](0008-pptx-phase1-deck-reading.md) §3.4 and [ADR-0020](0020-alternatecontent-rank.md)
- Production implementation waits for acceptance.

## Context

A presentation author needs to set whether a slide advances on click, after a delay, or on either trigger. The transition effect can already be inspected with `DeckSlide::transition()`, `transition_branches()`, `layout_transition()` and `master_transition()`. The read API exposes `advance_on_click` and `advance_after_ms`. PowerPoint exposes equivalent slide-level triggers through `SlideShowTransition`. Its separate slideshow setting `AdvanceMode` controls whether a show uses slide timings. [Microsoft PowerPoint object model](https://learn.microsoft.com/en-us/office/vba/api/PowerPoint.SlideShowTransition.AdvanceTime)

The slide's own `p:transition` may be a direct child of `p:sld` or occur in the branches of `mc:AlternateContent`. ADR-0020 ranks a sibling insertion relative to a wrapper and counts possible occurrences. It leaves the semantics of a write **inside** a branch to the format. Editing only the understood Choice would leave fallback readers with the previous advance rule.

The vendored Transitional `pml.xsd` defines optional `advTm` as an unsigned integer and optional `advClick` as boolean with default true. The trigger delay is measured in milliseconds. The generated `pml::Transition` currently has read accessors and markers for both attributes. Its `advTm` accessor is lexical because the SDK entry is a string. The PPTX read convenience layer's parse fallbacks should stay independent of write validation.

## Proposal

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

`None` disables the timer. `Some(0)` is an enabled timer with a zero delay. Both triggers may be active. Both may also be disabled. Use exactly the supplied pair, with no automatic edits to the show-wide advance mode. The product's playback can still depend on `AdvanceMode`; this API edits the slide's XML. A different API may eventually expose and change show-wide settings.

P4b-0 preserves the effect child and its attributes, speed, duration, sound actions, relationship IDs, transition extensions, timing and animation, namespace declarations, compatibility attributes, layout and master parts, and all other content. The API has no shape, layout, master or presentation-level write operation. Applying an effect, changing `spd` or `p14:dur`, editing sound and media, removing a transition, and changing the PowerPoint Python binding are separate designs.

### 1. Locate and validate the carrier

Inspect the slide root ahead of any write. A **carrier** is either a direct `p:transition` or a top-level `mc:AlternateContent` with a transition in its branch content. A nested attempt to represent the slide-level transition under a wrapper is an unsupported carrier. Elements inside ordinary `p:sld` children have their own scopes.

| Existing slide carrier | Proposed action |
|---|---|
| One direct `p:transition` | Plan edits to its two trigger attributes. |
| One complete transition wrapper | Plan the same trigger pair for every branch. |
| No own carrier and default request | Return success with no document changes. |
| No own carrier and non-default request, known transition-free layout/master chain | Insert a minimal direct carrier at the generated slide slot. |
| Multiple carriers, unsupported wrapper, or unresolved inheritance on a required insertion | Refuse before editing. |

A complete wrapper has one or more direct Choices and one terminal Fallback. Each contains exactly one direct `p:transition` element and no other element or non-whitespace text. Comments, processing instructions and whitespace stay verbatim. Validate the wrapper's form and each Choice's nonempty `Requires` list with namespaces in scope, including URI bindings declared on the slide, wrapper and Choice. A well-formed bound namespace need not be understood by this library. Preserve the bindings and edit its transition too. Validate the classification against ADR-0020 §3.1 and use the same namespace-resolution rules as the read path.

The proposed first release refuses pre-existing **semantic** disagreement in the advance pair across branches. Explicit true and missing `advClick` agree. Absent `advTm` and `advTm="0"` disagree. The corpus showed no disagreement. This refusal keeps asymmetric branch policies intact until a design can say how to replace one. Effect elements, speed, duration, and their namespace bindings can differ across branches and do not prevent the trigger-only edit.

Validate the trigger attributes with the applicable schema lexical rules before comparing values. Malformed existing values are a write refusal even when the requested pair would replace them. The existing read methods continue to apply their own fallbacks.

### 2. Plan values and preserve spelling

Interpret a missing `advClick` as true. Interpret a missing `advTm` as no timer. For each attribute independently, keep its bytes when its valid current value already means the requested value. An explicit `advClick="1"` or `advClick='true'` therefore survives a semantic no-op. When the click setting changes to true, remove the attribute. When it changes to false, set `advClick="0"`. Remove `advTm` when disabling an enabled timer. Write a changed enabled delay as an unsigned decimal integer, including `0`. Preserve the existing attribute positions and the spellings of the unaffected attributes. Preserve comments, whitespace, nested XML and the closing tag.

Promote the existing Transition spec to write support under ADR-0002. Regenerate the schema and keep the exported type name. Use the existing typed lens and attribute-spelling preservation on each preflighted raw path. No new public Core operation or cross-part registry write is required. Attribute names are unprefixed and require no namespace declarations.

The operation validates all carriers, branches, attribute values, and insertion prerequisites before the first package-visible mutation. A fallible multi-branch operation should stage its XML changes on a local copy before committing, or demonstrate that the preflight covers all fallible applications. Applying the edit to the first Choice and only then checking the Fallback would violate the byte-identical-refusal guarantee. An equal pair returns without staging or dirtying any node.

### 3. Insertion and inherited effects

A bare `p:transition` can carry a non-default advance pair. Use the generated ranked slide insertion to place it after `clrMapOvr`, before `timing` and `extLst`. Omit an attribute for each default component and write the non-default component. For example, a timer-only slide set to 1.25 seconds has `<p:transition advClick="0" advTm="1250"/>`. Do not synthesize an effect, speed or modern duration. If another wrapper prevents a proved position, Core's insertion refusal applies. A wrapper already carrying a transition is routed to the wrapper path and never to insertion.

ADR-0008 §3.4 separates layout/master transitions from the slide's own transition because their inheritance in PowerPoint was unverified. Inserting a bare local element may mask an inherited effect. The proposed default permits creation only when the relevant layout and master can be resolved and shown to have no transition carrier. The check applies only when inserting for a non-default request. The no-op and edits to existing carriers do not depend on inheritance. Treat any hierarchy where the absence of transitions cannot be established as unresolved. The owner can narrow the first delivery to existing carriers if this read prerequisite is too large for P4b-0.

## Evidence

### Corpus

A SHA-256-deduplicated survey of the ADR-0019 pinned corpora plus committed fixtures found 853 distinct files, 841 readable ZIPs, and 1,614 Transitional slide XML parts using the standard slide-part name. Of those parts, 293 contained a direct transition and 83 contained a transition wrapper. This raw part survey can count unreferenced slide parts. The independent Opus consultation followed the package model on a different denominator and found 271 direct and 83 wrapped transitions across 1,675 slides in 831 readable packages. Both surveys found the same agreement of existing click and delay settings in all 83 wrappers. In the package-level pass, all 83 wrappers used one Choice and one Fallback. Some effects and speeds differed across the branches, and 82 of the raw wrappers differed when duration and speed were included. The package-level pass found 25 bare transitions with only `advTm` and two with a timer plus disabled click.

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

These are opening, object-model and serialization measurements. Actual slideshow timing and very large times were outside this probe. The project can accept the unsigned schema range for the file API while documenting the smaller Office/UI range if the owner measures it.

## Acceptance plan

1. **Domain read-back and locality.** Direct and complete-wrapper writes reopen with the requested pair. The XML checker counts carriers and inspects both attributes on every branch, including unknown-but-bound Choices. Compare original and output bytes outside the affected transition start tags. In insertion cases the only slide change is the bare element at the proved slot. All other ZIP parts stay byte-identical. Tests include effects, sound, branch-specific duration, aliases and nonstandard attribute quoting.
2. **No-op and refusal.** Check an explicit true, leading-zero valid time, default on a transitionless slide, and independent equal attributes when changing the other field. Check byte-identical output on malformed booleans/unsigned times, multiple carriers, incomplete or nested wrappers, unbound or empty `Requires`, extra branch content, divergent triggers, ambiguity in the Core insertion slot, and relevant unresolved or transition-bearing layout/master chains.
3. **Fixtures.** Use the native-probe fixtures above, the SDK animation fixture with an unrecognized-but-bound Choice, and synthetic exact inputs for an insertion before `timing`/`extLst`, a second Choice, and each refusal. Use the pinned corpus for package-level sweep, trigger read-back and the allowlisted refusal accounting. Keep the survey and any synthetic mutations isolated from the immutable fixture inputs.
4. **Independent checks.** A Python XML oracle out of the existing PowerPoint suite checks expected attributes, source ranges and order; python-pptx independently opens the before/after decks and verifies unrelated structure. Use LibreOffice open/re-save for independent package validation. Record retained trigger timing on that app if supported. The Microsoft 365 check should open without repair, display the expected trigger controls, preserve the settings on re-save, and verify a slideshow with its use-timings option enabled on a disposable copy.
5. **Mutations.** Detect updating only Choice, confusing advance time with the modern duration, inserting after `timing`, inserting for the default on a slide without a carrier, losing unchanged lexical attributes, and treating zero as a disabled timer. Include a mutation that edits before the final branch preflight.
6. **Repository gates.** Workspace tests, Clippy, codegen check, python-pptx and Python binding CI. Any code or generated files land in an implementation PR after acceptance.

## Owner decisions

| Question | Recommendation for review |
|---|---|
| Q1. Public request shape and range | One `set_advance` call with an `Advance` pair. Use milliseconds with `Option<u32>`. Distinguish zero from disabled. Confirm schema-wide range or an Office-specific cap backed by a measurement. |
| Q2. Existing valid defaults and canonical writes | Preserve semantic no-ops per attribute, including explicit defaults. Omit an attribute when an edit changes it to the default. |
| Q3. Insertion without an own carrier | Support a minimal direct transition on a confirmed transition-free layout/master chain. Refuse other non-default insertions pending inheritance evidence. Confirm this restriction or defer all insertion explicitly. |
| Q4. Wrapper and parse refusals | Require complete preflight of all branches, refuse inconsistent advance states and malformed existing values, and reuse `Error::UnsupportedContent` for these structural cases. Keep any insertion placement error from Core. |
| Q5. Playback and binding scope | Record an owner Microsoft 365 playback check during delivery, alongside the independent saved-file oracles. Keep Python API exposure for a follow-up. |

Claude Opus provided read-only design consultation through herdr-cocla. The corpus observations and native evidence are recorded in issue #202.

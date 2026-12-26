# ADR-0035 — PowerPoint slide size

- Status: **Accepted** (draft 3, 2026-12-26)
- Review: [round 1](0035-opus-review-round1.md) found one Major (notes master); draft 2 addresses it and the Minors.
- Date: 2026-12-26
- The owner approved the defaults on 2026-12-26: Q1 size only (no scaling) on existing decks, Q2 per-axis scaling of the template, Q3 default size unchanged.
- Tracks [#676](https://github.com/cuzic/ooxml-rs/issues/676) G5 (the slide-size part; document properties are #683)
- Depends on [ADR-0012](0012-pptx-phase2-slides-and-shapes.md) §8 (`Presentation::new()`), [ADR-0001](0001-lossless-round-trip-architecture.md) (locality)
- The number may change if the PptxGenJS compatibility ADR takes it first.

## Context

PptxGenJS sets the slide size for the whole presentation with `pres.layout`
(`LAYOUT_16x9` = 9,144,000 × 5,143,500 EMU, its default; `LAYOUT_16x10`,
`LAYOUT_4x3`, `LAYOUT_WIDE` = 12,192,000 × 6,858,000) or `defineLayout`
(any width and height in inches). It writes `p:sldSz` and lays out its own
master and layouts for that size.

ooxml-pptx has two starting points:

1. `Presentation::new()` loads the built-in template (ADR-0012 §8): 16:9 at
   12,192,000 × 6,858,000, with PowerPoint's 11 layouts whose placeholders
   are positioned for that size.
2. An existing deck, whose masters, layouts and slides were designed for
   its own `p:sldSz`.

Writing a new `p:sldSz` changes nothing else in the file, but every
absolute position (`a:xfrm` in masters, layouts and slides) keeps its old
value. PowerPoint's own "Slide Size" dialog never does that: it scales
every object ("Maximize" or "Ensure Fit"), and with "Ensure Fit" it also
scales font sizes. Scaling an arbitrary existing deck touches every
drawing part, group transforms, charts, SmartArt drawings, pictures' crop,
text sizes and line widths; it is not a span-local edit and cannot be
lossless in ADR-0001's sense.

The built-in template is ours: its parts are known and small (one master,
11 layouts, a theme, no slides). Scaling it is a closed problem.

`p:sldSz@cx/@cy` are `ST_SlideSizeCoordinate` (914,400 ..= 51,206,400).
`@type` is `ST_SlideSizeType` with default `custom`; a stale `type`
(e.g. `screen4x3` on a 16:9 size) is wrong metadata.

## Decision

### 1. New decks: size at creation

```rust
pub struct NewOptions {
    // existing: created time
    pub slide_size: Option<(i64, i64)>, // (cx, cy) in EMU; None = 12,192,000 × 6,858,000
}
```

`Presentation::new_with(options)` builds the template at the requested
size before any caller edit:

- `p:sldSz` gets the new `cx`/`cy`; `@type` is removed (= `custom`).
- Every `a:off`/`a:ext` and `a:chOff`/`a:chExt` (present, all zero, in
  every group transform of the template) in the master and the 11 layouts is scaled
  independently on each axis: `x' = round(x · cx'/cx)`, `y' = round(y · cy'/cy)`,
  likewise for extents. Font sizes, line widths and insets are **not**
  scaled (PptxGenJS's own masters use fixed point sizes, and the template's
  text sizes are the theme's defaults).
- `p:notesSz` is unchanged. The notes master's slide-image placeholder
  (`p:ph type="sldImg"`) is refitted to the new aspect ratio inside its
  original box (keep the width and set the height to `width · cy/cx`; if
  that exceeds the box, keep the height instead; centre in the box), so
  ADR-0016 §8's rule that the slide image matches the slide size holds
  (review M1).
- `docProps/app.xml` `PresentationFormat` becomes `Custom` when the size
  differs from the default (review m2).
- `NewOptions` gains the field; the in-repo struct literals
  (`examples/manual_check.rs`, `structure_cases.rs`, `tests/new_deck.rs`)
  are updated to `..NewOptions::default()` in the same PR (review m3).
  `NewOptions` stays exhaustive; the field addition is recorded in the
  ADR-0012 §8 note as a source-breaking change for struct literals.
- Out-of-range sizes are refused with `ValueOutOfRange` before anything
  is built.

The template is generated, so this is not an edit of user content and
needs no locality argument; it is tested by checking that every scaled
placeholder lies inside the new slide and that a deck built at the
default size is byte-identical to today's `Presentation::new()`.

### 2. Existing decks: size only, no scaling

```rust
impl Presentation {
    // reading stays DeckRead::slide_size() -> Option<(i64, i64)> (review m4)
    pub fn set_slide_size(&mut self, cx: i64, cy: i64) -> Result<()>;
}
```

`set_slide_size` changes only `p:sldSz@cx/@cy` and removes `@type` when the
size actually changes (an equal size is a no-op, byte-identical). A deck
without `p:sldSz` (it is optional in the schema) gets one at its schema
position (review m4). No `a:xfrm` anywhere is rewritten, and `app.xml` is
left alone (ADR-0012 §7: counts only). The doc comment states that
objects keep their absolute positions, unlike PowerPoint's dialog, and
that the notes master and existing notes slides keep the old slide-image
proportions (review nit). Out-of-range values
refuse (`ValueOutOfRange`, nothing changed).

Rationale: the compatibility layer's differentiator is "open an existing
deck and add slides" (#676); in that flow the deck's size is the design
and PptxGenJS code that sets `pres.layout` usually just restates a
default. The compatibility ADR decides whether `pres.layout` on an
existing deck maps to `set_slide_size`, to a refusal when it differs, or
is ignored. Scaling existing content is left out (§Alternatives).

### 3. Refusals

| Error | When |
|---|---|
| `ValueOutOfRange` | `cx` or `cy` outside 914,400 ..= 51,206,400 |
| `InsideAlternateContent` | `p:sldSz` inside `mc:AlternateContent` |

## Consequences

- PptxGenJS-from-blank output can match PptxGenJS's 16:9 default size with
  correctly placed template placeholders.
- On existing decks the API is honest but blunt; a caller who changes the
  size of a populated deck gets misplaced objects, as documented.

## Implementation note (2026-12-26, #695)

Implemented as decided: `NewOptions::slide_size` and the template
rescaling in `crates/ooxml-pptx/src/slide_size.rs` (`rescale_template`)
plus `new_deck.rs`, `Presentation::set_slide_size` in the same module,
and the notes-master refit as `slides::notes::refit_slide_images`, which
calls the same `fit` (truncating division included) as `scaled_master`.
Tests are `crates/ooxml-pptx/tests/slide_size.rs` and the `slide_size`
unit tests (the four transform kinds, the range bounds). Round 2's nits
are settled: the rounding is `fit`'s by construction, and `NewOptions`
stays exhaustive (recorded in the ADR-0012 §8 note).

## Alternatives considered

- **Scale everything in existing decks (PowerPoint's "Maximize/Ensure Fit").**
  Rejected for now: touches every drawing part and many element kinds,
  not lossless, large test surface. Can be a later ADR if needed.
- **Refuse `set_slide_size` when the deck has slides.** Simpler to explain,
  but blocks a legitimate "this template is really 4:3, fix the metadata"
  use and does not help the masters/layouts problem, which exists even
  with zero slides.
- **Only `new_with` (no `set_slide_size`).** Possible; then the
  compatibility layer cannot honour `pres.layout` on an existing deck at
  all.

## Open questions for the project owner

- **Q1** Existing decks: provide `set_slide_size` without scaling (default),
  refuse it when slides exist, or leave existing decks out entirely?
- **Q2** New decks: scale the template's positions independently on each
  axis and keep font sizes (default), or scale uniformly (keeping aspect)
  and centre?
- **Q3** Should the built-in default stay 12,192,000 × 6,858,000 (default:
  yes; the compatibility layer passes PptxGenJS's 9,144,000 × 5,143,500
  explicitly)?

## Sources

- ECMA-376 Part 1, `p:sldSz`, `ST_SlideSizeCoordinate`, `ST_SlideSizeType`.
- PptxGenJS 4.0.1 `src/core-enums.ts` (`LAYOUT_*` sizes) and `src/gen-xml.ts` (`p:sldSz`).
- PowerPoint "Slide Size" dialog (Maximize / Ensure Fit).

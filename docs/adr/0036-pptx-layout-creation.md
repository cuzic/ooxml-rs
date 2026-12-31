# ADR-0036 — Creating slide layouts

- Status: **Accepted** (draft 3, 2026-12-26)
- Review: [round 1](0036-opus-review-round1.md) found two Majors (shape setters on layouts, idx overflow); draft 2 addresses them and the Minors.
- Date: 2026-12-26
- The owner approved the defaults on 2026-12-26: Q1 existing masters only, Q2 `LayoutMut` sharing the slide creation code, Q3 new layouts start empty.
- Tracks [#676](https://github.com/cuzic/ooxml-rs/issues/676) G8
- Depends on [ADR-0012](0012-pptx-phase2-slides-and-shapes.md) §2–§4 (registry transaction, id allocation, shape creation), [ADR-0008](0008-pptx-phase1-deck-reading.md) (layouts and placeholder inheritance)
- The number may change if the PptxGenJS compatibility ADR takes it first.

## Context

PptxGenJS `defineSlideMaster({ title, background, objects, slideNumber })`
defines a named template that later `addSlide({ masterName })` calls use.
In its output each definition becomes a `p:sldLayout` under PptxGenJS's
single master, with:

- a name (`p:cSld@name`),
- a background (colour or image),
- placeholders (`objects: [{ placeholder: { options: { name, type, x, y, w, h }, text } }]`
  with `type` in title, body, pic, chart, tbl, media). PptxGenJS 4.0.1
  writes every placeholder with a text body, gives every one `idx` 100+n
  (the title too), writes `type` only for title and body, and turns
  `text` into a custom prompt (`hasCustomPrompt="1"`) (review m1),
- fixed objects drawn on every slide that uses the layout (text, shapes,
  images, lines),
- an optional slide-number placeholder.

ooxml-pptx can read layouts and create slides from them (ADR-0012 §4.1),
but cannot create a layout. For the compatibility line's main scenario
(open an existing deck, add slides with the PptxGenJS API) a
`defineSlideMaster` must become a new layout **under an existing master**
of that deck, so the new slides keep the deck's theme, fonts and master
graphics.

Package facts (ECMA-376 Part 1 §19.2.1.x, §19.3.1.x):

- A layout part (`application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml`)
  has a `slideMaster` relationship to its master; the master has a
  `slideLayout` relationship to it and lists it in
  `p:sldLayoutIdLst/p:sldLayoutId@id @r:id`.
- `sldLayoutId@id` and `sldMasterId@id` share one space: unique across
  the presentation, ≥ 2,147,483,648.
- A slide placeholder inherits from the layout placeholder with the same
  `idx` (or the same `type` for title-like types); a layout placeholder
  inherits from the master by `type`.
- PowerPoint marks user-made layouts with `p:sldLayout@preserve="1"` and
  `@userDrawn="1"`; `@type` defaults to `cust`.

## Decision

### 1. Creating the layout

```rust
impl Presentation {
    /// Adds an empty layout at the end of `master`'s layout list.
    pub fn add_layout(&mut self, master: usize, name: &str) -> Result<LayoutRef>;
    /// Opens a layout for editing.
    pub fn layout_mut(&mut self, layout: &LayoutRef) -> Result<LayoutMut<'_>>;
}
```

One `RegistryPlan`: a new part `ppt/slideLayouts/slideLayout{}.xml`
(`Numbered`), its `slideMaster` relationship, the master's `slideLayout`
relationship, and the master staged with a new `p:sldLayoutId` appended
to `p:sldLayoutIdLst` (created if missing, at its schema position after
`p:clrMap` and before `p:transition`/`p:timing`/`p:hf`/`p:txStyles`/
`p:extLst`, review m4). The id is
`max(all sldMasterId and sldLayoutId ids, 2,147,483,647) + 1`; above
`u32::MAX` → `LayoutIdsExhausted`.

The new part:

```xml
<p:sldLayout preserve="1" userDrawn="1">
  <p:cSld name="{name}">
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sldLayout>
```

No placeholders are copied from the master (PptxGenJS layouts contain
only what the definition lists). `docProps/app.xml` is unchanged (layouts
are not counted).

### 2. Editing the layout

`LayoutMut` offers the slide creation operations that make sense on a
layout, sharing their implementation with `SlideMut` (the shape-tree code
takes a part name, not a slide):

- `add_text_box`, `add_shape` (#678), `add_picture` (#677), `add_table`
  (#682): fixed objects; same rules as on a slide.
- `set_background` (#680): same `SlideBackground` values, written to
  `p:sldLayout/p:cSld/p:bg`.
- `add_placeholder(kind: PlaceholderKind, rect: Rect, name: Option<&str>) -> Result<ShapeMut>`:
  `p:sp` with `p:nvPr/p:ph type=… idx=…`, `a:xfrm` from `rect`, and a
  `p:txBody` for every kind (as PptxGenJS writes them, review m1).
  `PlaceholderKind` = Title, Body, Picture, Chart, Table, Media,
  SlideNumber. `idx`: Title gets none (slides match it by type, which is
  semantically what PptxGenJS's `type="title" idx=100` gives); every
  other kind gets the **smallest unused** value ≥ 10 among the idx values
  of this layout, its master, and every slide that uses this layout (so a
  leftover slide placeholder never starts inheriting from the new one,
  round 2 m1) (not `max + 1`: PptxGenJS output carries
  `idx="4294967295"` on slide-number placeholders, review M2). A second
  Title on one layout is refused with `DuplicatePlaceholder` (review m3).
  `prompt: Option<&str>` writes the text and `p:ph@hasCustomPrompt="1"`
  (review m2).
- **Part kind in `ShapeMut`** (review M1): `ShapeMut` carries whether its
  part is a slide or a layout. Setters that resolve inherited geometry
  (`set_rotation`, `set_flip_*`, `set_slide_rect`, …) walk layout →
  master for a layout shape instead of slide → layout → master, tested on layout placeholders without
  their own `a:xfrm`. Only the sheet `inherited_xfrm`
  (`write/shape_properties.rs`) starts from changes; `resolve.rs` already
  handles layout → master (round 2 nit). Link and action setters (`set_action`, run links)
  are refused on layout shapes with `UnsupportedAction` in this ADR.
- `PlaceholderKind` → `p:ph@type`: Title → `title`, Body → `body`,
  Picture → `pic`, Chart → `chart`, Table → `tbl`, Media → `media`,
  SlideNumber → `sldNum` (round 2 nit).
- Tests the implementation must include beyond the usual ones: a master
  carrying `idx="4294967295"` gives the new placeholder idx 10; a slide of
  the layout with a leftover idx 10 makes the new placeholder take 11
  (round 2 m1, m2).
- `shape_mut_by_id` and the existing `ShapeMut` setters (fill, line,
  text) work on layout shapes as they do on slide shapes.

Slides are then created with the existing `add_slide(&layout, at)`, which
clones the layout's placeholders (ADR-0012 §4.1; `sldNum` is skipped per
Q5, and #681's `add_slide_number` adds it on request).

### 3. Out of scope

Creating a slide master or a theme; deleting or renaming a layout;
editing existing layouts beyond what `LayoutMut` adds (they stay
read-only otherwise); `p:hf`; layout transitions and timing.

### 4. Refusals (`Err`, nothing changed)

| Error | When |
|---|---|
| `MasterIndexOutOfRange` | `master` not in `p:sldMasterIdLst` |
| `LayoutNotFound` | `layout_mut` of a layout not reachable from a listed master |
| `LayoutIdsExhausted` | §1 |
| `InvalidXmlChar` | `name`, `prompt` |
| `DuplicatePlaceholder` | a second Title placeholder on one layout |
| `UnsupportedAction` | link or action setters on a layout shape |
| `UnsupportedContent` | the master's `p:sldLayoutIdLst` is inside `mc:AlternateContent`, or a listed id is not a number |
| `Core(…)` | any registry refusal |

## Consequences

- `defineSlideMaster` maps to `add_layout` + `layout_mut` on the deck's
  first master (the compatibility ADR decides which master and how names
  map).
- Making the shape-creation code part-generic is a refactor of the code
  added by #677/#678/#680/#682; G8's implementation lands after them.

## Alternatives considered

- **Declarative `LayoutSpec` passed to `add_layout`.** One call, but it
  duplicates every object kind's options in a second type and cannot
  reuse the setters.
- **Create a new master per definition** (as PptxGenJS does for blank
  decks). Loses the existing deck's master graphics and theme; contradicts
  the "existing deck" goal. Could be added later for blank decks.
- **Copy the master's placeholders into the new layout** (PowerPoint's
  "Insert Layout"). Not what PptxGenJS produces; callers can add the
  placeholders they want.

Manual check (owner): a deck with two masters plus a new layout opens
in PowerPoint without repair (review m4; the id rule follows ECMA but is
unconfirmed in PowerPoint).

## Open questions for the project owner

- **Q1** Only under existing masters (default), or also create a new
  master + theme for blank decks?
- **Q2** Editing API: `LayoutMut` reusing the slide creation operations
  (default), or a declarative `LayoutSpec`?
- **Q3** New layouts start empty (default, PptxGenJS behaviour), or with
  the master's title/body placeholders like PowerPoint's "Insert Layout"?

## Sources

- ECMA-376 Part 1 §13.3.9 (Slide Layout part), §19.3.1.39 `sldLayout`, §19.2.1.37 `sldLayoutId`.
- PptxGenJS 4.0.1 `src/gen-xml.ts` (`makeXmlLayout`, placeholder idx) and `src/pptxgen.ts` (`defineSlideMaster`).

## Implementation note (post-acceptance, #698)

Implemented as specified. Public API: `Presentation::add_layout`,
`Presentation::layout_mut`, `LayoutMut` (`add_text_box`, `add_shape`,
`add_picture`, `add_table`, `set_background`, `shape_mut`,
`shape_mut_by_id`, `add_placeholder`), `PlaceholderKind`
(Title/Body/Picture/Chart/Table/Media/SlideNumber), new refusals
`LayoutIdsExhausted` and `DuplicatePlaceholder` (both `Refused` in the
Python binding). `MasterIndexOutOfRange` already existed and is reused.

Sharing: `insert_sp`/`insert_picture`/`insert_table`/`set_background_on`
and `shape_mut_at`/`shape_mut_by_id_in` take an `EditPart` plus a
`SheetId` (slide or layout) instead of a `SlideMut`; `SlideMut` and
`LayoutMut` are thin callers. `ShapeMut` carries the `SheetId`:
`inherited_xfrm` loads the deck with no slide entries for layouts and
resolves from the layout sheet (layout → master). The text cursor
(`write.rs` `Cursor`) gained a `SlideLayout` root so `set_text` works on
layout text boxes and placeholder prompts. Link and action setters
refuse on layouts with `UnsupportedAction`: `ShapeMut::set_action`
checks the `SheetId`, and the shared link writer checks the part root
so run and field links refuse too.

Decisions within the spec's latitude: the default placeholder name is
`"{Kind} {id - 1}"` (e.g. `Text Placeholder 2`); a duplicate `Title` is
any existing `p:ph type="title"` on the layout; idx collection parses
without trimming (resolve's rule); an unreadable slide using the layout
fails the idx search closed (its idx is unknown); an unresolvable
master entry is `BrokenChain`. The `p:sldLayoutIdLst` insert uses the
generated `SlideLayoutIdList`/`SlideLayoutId` types (added to the
`pml` write allowlist), whose slots place the list after `p:clrMap`.
`LayoutMut::add_placeholder` with all kinds writes `p:txBody`, Title
without `idx`, others with the smallest free idx ≥ 10.

- **Post-implementation note (2026-12-26, review round 1 M1/m1, #699):**
  `layout_mut` scans `p:timing` exactly like `slide_mut`, so an edit
  that changes the paragraph or character count of an animated shape on
  an existing layout is refused with `AnimatedParagraphs` /
  `AnimatedCharacters` (byte-identical). `DuplicatePlaceholder` counts
  `p:ph type="ctrTitle"` as a title as well as `type="title"`.

### Post-acceptance: `LayoutMut::add_slide_number` (PR #877 M1)

New public API `LayoutMut::add_slide_number(rect: Rect) -> Result<ShapeMut<'_>>`.
It is `add_placeholder(PlaceholderKind::SlideNumber, rect, None, None)` plus
a refusal: `Error::SlideNumberExists` when the layout already has a `sldNum`
placeholder (`Err` leaves the package byte-identical). Behaviour change:
the `SlideNumber` placeholder's paragraph now holds one
`a:fld type="slidenum"` (deterministic `id` as for `SlideMut::add_slide_number`,
cached text `‹#›`) instead of an empty paragraph, so run formatting
(`format_range`) applies to it. Only the layout part changes.

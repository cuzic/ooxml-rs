# ADR-0036 — Creating slide layouts

- Status: **Proposed** (draft 1, 2026-12-26)
- Date: 2026-12-26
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
  with `type` in title, body, pic, chart, tbl, media),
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
to `p:sldLayoutIdLst` (created if missing). The id is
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
  `p:sp` with `p:nvPr/p:ph type=… idx=…`, `a:xfrm` from `rect`, an empty
  text body (`p:txBody` for title/body; none for pic/chart/tbl/media, as
  PowerPoint writes them). `PlaceholderKind` = Title, Body, Picture,
  Chart, Table, Media, SlideNumber. `idx`: Title gets none (type match);
  every other kind gets `max(idx in this layout and its master) + 1`,
  at least 10, so a slide placeholder later created with that idx
  inherits from this layout only.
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
| `InvalidXmlChar` | `name` |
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

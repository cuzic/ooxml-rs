# ADR-0028 — PowerPoint templates filled from JSON, in the browser

- Status: **Proposed** (revision 1, 2026-12-08)
- Date: 2026-12-08
- Depends on [ADR-0005](0005-pptx-phase0.md) (text edits), [ADR-0008](0008-pptx-phase1-deck-reading.md) §4
  (cross-run replace), [ADR-0012](0012-pptx-phase2-slides-and-shapes.md) (duplicate, delete, move),
  [ADR-0021](0021-xlsx-browser-js-compatibility.md) (the xlsx Wasm package this one mirrors)
- Spike: [`spikes/pptx-template/`](../../spikes/pptx-template/README.md)
- The owner decided Q1–Q5 on 2026-12-08 (§ "Owner decisions").

## Context

A Claude artifact (a static page, no server) should turn a PowerPoint template into a deck:

1. the user uploads a `.pptx` with a slide master and **template slides**;
2. the page analyses it and derives a JSON Schema: one template slide is one *layout*, one tag
   is one *field*; it also writes instructions for the model;
3. the model answers `{ "slides": [ { "layout": …, …fields } ] }`; the page duplicates the
   template slides in that order, fills the tags, removes the template slides and hands the
   user a `.pptx`.

The output must open in PowerPoint and in Google Slides. Images and table-row repetition are out
of scope for v1.

What exists on `main`:

| Need | Existing API | Gap |
|---|---|---|
| open / save from bytes | `Presentation::from_bytes`, `to_bytes` | — |
| copy a template slide, any order, any count | `duplicate_slide(index, at)` (ADR-0012 §4.4) | refuses charts, SmartArt, OLE and other relationship types outside `DUPLICATE_TYPES`; there is no way to ask in advance |
| remove the template slides | `delete_slide` (cascades notes, media only it uses) | sections that become empty stay |
| fill a tag split over runs | `replace_all` with `Scope::Slide(i)` (ADR-0008 §4): start run keeps its `a:rPr`, proofing attributes ignored | — |
| repeat a paragraph | — | no paragraph copy; `add_paragraph` appends a bare `a:p` at the end |
| copy runs between two tags inside a paragraph (inline section) | split logic in `replace.rs` (crate-internal) | no copy of a run segment |
| placeholder type / idx, layout | `ShapeRef::placeholder`, `Deck::slide(i).layout()`, `layouts()` | — |
| notes text | `notes(i)`, `notes_mut(i).body_mut()` | — |
| Wasm / JS | `ooxml-xlsx-wasm`, `packages/xlsx` (xlsx only) | no pptx crate or package |

The spike (below) built analyse and render on the public API alone, with one shortcut for the
repeated paragraph. It shows the slide-level part needs nothing new.

### Constraints from the artifact runtime

From the artifact page rules (claude.ai artifacts, checked 2026-12-08):

- `fetch`/XHR to other hosts is blocked; scripts may come from `cdn.jsdelivr.net/npm/`,
  `unpkg.com` and a few others, or from the artifact's **own files**. A `.wasm` on a CDN is not
  guaranteed to load, so the package ships a build with the Wasm **inlined**.
- A page is at most 16 MiB.
- Downloads started by the page (`<a download>`, script) are refused by the viewer's frame. How the
  artifact hands the `.pptx` to the user (a capability, a copy-out) is the artifact's problem, not
  this library's; the JS API returns bytes.

## Spike results

`spikes/pptx-template/` (2026-12-08, `main` at 303a5def). The spike crate depends on
`ooxml-pptx` by path and uses only public API; the template is generated with python-pptx 1.0.2
(`mk_tpl.py`) with `{{title}}` written as three runs `{{` / `title` / `}}`.

| Measure | Result |
|---|---|
| analyse (2 template slides), native | tags, placeholder type/idx, layout name, notes directives all recovered |
| render 4 slides (split tag, Japanese field name, list of 4 and of 1, empty string), native | 27 ms; python-pptx reads it back with the expected text and layouts |
| render 60 slides (30 × 2 layouts, 5 items each), native, release | 434–464 ms (3 runs) |
| same, Wasm in Node 26, `opt-level="s"`, LTO | 652–807 ms (5 runs); init 35 ms; analyse 28 ms; slide XML byte-identical to native |
| Wasm size (analyse + render + serde_json, before `wasm-opt`) | 1,613,306 B raw, 443,199 B gzip -9; base64-inlined ≈ 2.15 MB |
| an unknown layout | surfaces in JS as a thrown `Error` with the Rust message |
| PowerPoint (M365, COM on the Windows VM): open + export PNG + save as | see "PowerPoint check" below |

The spike's repeat is wrong on purpose: it fills the first item into the tag paragraph and
**appends** the rest at the end of the body, so a fixed paragraph after the tag ends up between
items (`[売上を伸ばす, 固定の行, 費用を抑える, …]`). The real design copies the paragraphs of a section in
place (§2).

## Owner decisions (2026-12-08)

| # | Question | Decision |
|---|---|---|
| Q1 | Repeat grammar | first answer: one paragraph `{{#x}}` with `{ text, level }` items. **Replaced the same day** (Q5) |
| Q2 | Where layout names and field descriptions live | **Speaker notes** of the template slide (`layout: cover`, `title: 20字以内の見出し`); removed from the output; default name `slide<N>` |
| Q3 | Who builds the JSON Schema and the model instructions | **Schema in Rust**, instructions in JS (`buildPrompt`, replaceable by the page) |
| Q4 | Package and delivery | crate **`ooxml-pptx-wasm`**, package **`@ooxml-rs/pptx`**, entry `./template`; plus a **single-file ESM** with the Wasm inlined that the artifact ships as its own file; no npm publication needed |
| Q5 | After the survey of existing template syntaxes (§ "Prior art") | **A docxtemplater-compatible subset**: sections `{{#x}}…{{/x}}` serve as loops and conditions, `{{^x}}` is the inverted section |

## Prior art

Surveyed 2026-12-08 (documentation only; no code run):

| Library | Text | Repetition | Conditions | Split runs / format |
|---|---|---|---|---|
| SheetJS, ExcelJS | — (no template syntax) | — | — | — |
| [docxtemplater](https://docxtemplater.com/docs/tag-types/) (docx, pptx, xlsx; core MIT) | `{name}`, delimiters configurable | `{#users}…{/users}`, `{/}` closes the innermost; `paragraphLoop` drops paragraphs holding only a tag; slides: paid module `{:users}` or explicit `slides: [{ $slide: 1, … }]` | the same section on a boolean; `{^x}` inverted (else) | undocumented |
| [xlsx-template](https://github.com/jdugh/xlsx-template) | `${name}` | `${table:people.name}`: the row holding it repeats, no end tag | — | cell keeps its format |
| [Carbone](https://carbone.io/documentation/design/repetitions/with-arrays.html) | `{d.client}` | `{d.items[i].x}` row/bullet + `{d.items[i+1].x}` next row, which is removed | `:ifEQ(…):showBegin` … `:showEnd`, `:elseShow`, `:drop(row)` | "the value takes the formatting of its tag" |
| [@office-kit/pptx](https://github.com/office-kit/pptx) | `{{name}}` (`replaceTokensInPresentation`) | in code (`duplicateSlide`, `setShapeParagraphs`) | — | undocumented |
| [pptx-automizer](https://unpkg.com/pptx-automizer@0.7.2/README.md) | `{{tag}}` (`replaceText`) | in code (`addSlide` per item) | — | "inherited from template or updated by the modifier" |
| [PptxGenJS](https://gitbrent.github.io/PptxGenJS/docs/masters) | — (generates new files; master placeholders filled in code) | — | — | — |

The docxtemplater section is the best known loop-and-condition syntax and the only one of these
that runs on pptx text. Taking a subset of it, with `{{ }}` delimiters (the token style of
@office-kit/pptx and pptx-automizer), means a template that uses only the subset renders the same
in docxtemplater configured with `delimiters: { start: "{{", end: "}}" }, paragraphLoop: true`.
That is a property we can test (§8). No surveyed library documents how a tag split over runs is
handled or which format the value takes; §4 does.

## Decision

### 1. Tags

Tags are found in the text of one paragraph as `ParagraphRef::text` gives it (runs joined, `a:br`
= `\v`, `a:fld` = its cached text).

```
tag      = "{{" sp* body sp* "}}"
body     = name                ; value tag
         / "."                 ; the current item
         / "#" sp* name        ; section start
         / "^" sp* name        ; inverted section start
         / "/" sp* name / "/"  ; section end ({{/}} closes the innermost open section)
name     = 1*( any char except  { } # ^ / . : whitespace control )
sp       = U+0020
```

- Names are case-sensitive and may use any script (`{{見出し}}`). `layout` is reserved at the top
  level (§3).
- Not in the subset (analysis error, so a template never half-works): expressions and filters
  (`{{a.b}}`, `{{x | upper}}`), raw XML `{{@x}}`, the dash syntax `{{-a:p x}}`, slide tags
  `{{:x}}`, custom delimiters. Slides repeat through the top-level `slides` list (§6), the
  equivalent of docxtemplater's explicit slides mode.
- A `{{…}}` that does not parse, or a section that is not closed, is an analysis error naming the
  slide, shape and paragraph. Text with one brace (`{x}`) is ordinary text.
- A tag covering part of an `a:fld` or an `a:br`, or in text ADR-0005 §6 locks (character-animated,
  comment-anchored, merged cell), is an analysis error.
- Tags in the slide master and layouts are not fields and are not looked at.

### 2. Sections

`{{#x}}…{{/x}}` renders its content according to the value of `x`:

| Value | Rendered |
|---|---|
| `false`, `null`, `[]` | nothing |
| `true` | the content once, in the current scope |
| array of objects | the content once per item; the item is the innermost scope |
| array of strings | the content once per item; `{{.}}` is the item |

`{{^x}}…{{/x}}` renders its content once exactly when `{{#x}}` would render nothing.

Inside a section, a name resolves in the innermost scope first, then outwards (Mustache, as
docxtemplater). For the schema (§6) a name inside a section is a property of the item **unless** the
same name is used outside every section of that slide; then it is the outer field.

**Where a section may be.** Its start and end tags are in one text body (a shape, a table cell,
the notes body), and either

- **inline**: both tags in one paragraph. The runs between them (split at the tag boundaries) are
  repeated in place inside that paragraph: `{{#tags}}{{.}}、{{/tags}}`, `{{#vip}}（重要）{{/vip}}`;
- **paragraphs**: each tag alone in its own paragraph (spaces aside). Both tag paragraphs are
  removed, and the paragraphs strictly between them are repeated in place, each copy a subtree copy
  (`a:pPr`, `a:endParaRPr`, runs) — docxtemplater's `paragraphLoop`.

Any other placement — tags in different shapes or cells, a start tag sharing its paragraph with
other text while the end tag is in another paragraph — is an analysis error. Table-row loops
(start in the first cell, end in the last cell of a row) are v2 (O3).

Sections nest in either form, and inline sections may sit inside paragraph sections:

```
{{#points}}            ← removed
{{head}}               ← level-0 paragraph, once per point
{{#details}}           ← removed
{{.}}                  ← level-1 paragraph, once per detail
{{/details}}           ← removed
{{/points}}            ← removed
```

The bullet level of each paragraph is the template's; nesting in the template is how levels vary.
(The first answer to Q1 had `{ text, level }` items; that is not docxtemplater syntax and is
dropped.)

When removing tag paragraphs or rendering a section zero times would leave the text body without an
`a:p` (the schema requires one), one empty paragraph remains: the first removed paragraph with
every run removed and its `a:pPr`/`a:endParaRPr` kept.

A paragraph section whose paragraphs hold an `a:fld` is an analysis error (a copied field keeps its
`a:fld@id`, which must be unique), and so is one whose body is targeted by a paragraph build
(`p:bldP`) or `p:txEl/p:pRg` (copies shift paragraph indices).

### 3. Template definitions in the speaker notes

A notes paragraph is a **directive** when its text matches

```
directive = sp* key sp* ( ":" / "：" ) value
key       = "layout" / "description" / path
path      = name *( "." name )        ; a field of this slide; "points.head" is a property of an item of points
```

(`：` is the full-width colon a Japanese IME produces.)

- `layout: <name>` names the layout; `<name>` follows the tag `name` rule. Without it the layout
  is `slide<N>` (1-based position of the template slide). Two template slides with one layout name
  is an analysis error.
- `description: …` describes the layout (what the slide is for); it becomes the schema
  description of that layout variant.
- `<path>: …` describes a field (`title: 20字以内の見出し`, `points: 3〜5 個`,
  `points.head: 要点を一文で`). A path naming no field is a warning.
- Other notes paragraphs are not directives. In the output, directive paragraphs are removed from
  each copy's notes (one empty paragraph remains if nothing else is left); other notes text stays
  and may itself hold tags, rendered like slide tags (they are fields of the layout too, so the
  model can write speaker notes). Notes and slide tags share one scope per slide.
- Every template slide is a layout. A deck that should keep a fixed slide (a closing slide) makes it
  a layout without fields; the model then lists it like any other.

### 4. Filling a value tag

Exactly the ADR-0008 §4 rules with `MixedFormat::Allow` and `OnRefusal::Abort`, in the copy only:

- the run where the tag starts keeps its `a:rPr`; the value takes that format (the owner's "書式は
  目印の run のものを引き継ぐ"; Carbone's rule too);
- covered runs are removed or trimmed; proofing attributes never split a tag (`lang`, `altLang`,
  `err`, `dirty`, … — `PROOFING_ATTRIBUTES`);
- in a value, `\r\n` and `\r` become `\n`, and `\n` becomes a line break (`a:br`, the `\v` rule of
  `replace_all`): the model writes `\n`, PowerPoint shows a soft return. A value never creates
  paragraphs; paragraph sections do;
- characters XML 1.0 cannot hold are refused by validation (§6), before any change;
- an empty string leaves an empty run. An empty placeholder shows its prompt text ("Click to add
  title") in PowerPoint's edit view but not in the show or in exports. v1 keeps it (O1). A template
  author who wants a box to disappear wraps its text in a section.

Section tags are removed by the same rules (a section tag is replaced by nothing); the runs of an
inline section are cut at the tag boundaries before copying, so a section whose tags are split over
runs works like a split value tag.

### 5. Core additions to `ooxml-pptx`

One primitive in `write.rs`, with ADR-0005 guard rules and `Err ⇒ byte-identical`:

```rust
impl TextBodyMut<'_> {
    /// Subtree copy of paragraph `index`, inserted at `at` (≤ paragraph_count).
    /// Refused: the paragraph holds an a:fld (FieldInParagraph), the body is
    /// paragraph-animated or comment-anchored (existing guards).
    pub fn duplicate_paragraph(&mut self, index: usize, at: usize) -> Result<ParagraphMut<'_>>;
}
```

Inline sections need run-segment copies inside one paragraph; that stays crate-internal in the
`template` module (built on the split logic of `replace.rs`), because its only caller is the
renderer.

And two read checks in `slides.rs`, so analysis can warn before the user writes data:

```rust
impl Presentation {
    /// The reason duplicate_slide(index, _) would be refused, without changing anything.
    pub fn check_duplicate(&mut self, index: usize) -> Result<Option<Error>>;
    /// The reason delete_slide(index) would be refused (custom shows, sldId references).
    pub fn check_delete(&mut self, index: usize) -> Result<Option<Error>>;
}
```

`duplicate_slide` and `delete_slide` call the same checks, so the two cannot drift.

### 6. The `template` module of `ooxml-pptx`

```rust
pub mod template {
    pub struct Template { /* layouts, problems */ }
    impl Template {
        /// Reads every slide of `pres` as a template slide. Never changes `pres`.
        pub fn analyze(pres: &mut Presentation) -> Result<Template>;
        pub fn layouts(&self) -> &[Layout];
        /// Errors make render impossible; warnings do not.
        pub fn problems(&self) -> &[Problem];
        /// JSON Schema 2020-12 of the data (feature "json").
        #[cfg(feature = "json")] pub fn json_schema(&self) -> String;
    }
    pub struct Layout { pub name: String, pub description: Option<String>,
                        pub slide_index: usize, pub slide_layout: Option<LayoutRef>,
                        pub fields: Vec<Field>, pub duplicable: Result<(), Problem> }
    pub struct Field { pub name: String, pub ty: FieldType, pub description: Option<String>,
                       pub occurrences: Vec<Occurrence> }
    pub enum FieldType {
        Text,                    // {{x}}
        Bool,                    // {{#x}}…{{/x}} / {{^x}} with no tag inside
        TextList,                // a section holding {{.}} and no named tag
        ObjectList(Vec<Field>),  // a section holding named tags: its item's properties
    }
    pub struct Occurrence { pub shape_id: u32, pub shape_name: Option<String>,
                            pub placeholder: Option<(String /* type */, u32 /* idx */)>,
                            pub notes: bool, pub cell: Option<(usize, usize)>, pub paragraph: usize }

    pub struct Data { pub slides: Vec<SlideData> }
    pub struct SlideData { pub layout: String, pub values: Vec<(String, Value)> }
    pub enum Value { Text(String), Bool(bool), List(Vec<Value>), Object(Vec<(String, Value)>) }

    impl Template {
        /// Every error at once, with a JSON-Pointer path (`/slides/3/points/1/head`).
        pub fn validate(&self, data: &Data) -> Vec<DataError>;
        /// Validates, then builds the deck in `pres` (the one analysed).
        pub fn render(&self, pres: &mut Presentation, data: &Data) -> Result<RenderReport>;
    }
    #[cfg(feature = "json")] impl Data { pub fn from_json(s: &str) -> Result<Data, Vec<DataError>>; }
}
```

**Type inference.** docxtemplater has no types; the schema needs them, so a field's type comes from
how the slide uses it (table in `FieldType`). One name used in two ways on a slide (`{{x}}` and
`{{#x}}…{{/x}}`, or a section with `{{.}}` in one place and named tags in another) is an analysis
error. `{{^x}}` takes the type of `{{#x}}` when both exist (`{{^items}}該当なし{{/items}}` beside
`{{#items}}…`), else `Bool`. A `TextList` or `ObjectList` section used as a condition (render once
if non-empty) needs no extra syntax: `[]` renders nothing.

Render:

1. `validate`: unknown layout, missing key, unknown key, wrong JSON type, a character XML cannot
   hold, an empty `slides` list, a template problem of kind error. **Strict**: a missing or extra
   key is an error, because the page's loop is "show the errors to the model and ask again", and a
   silent default hides a wrong answer. (docxtemplater renders a missing value as empty through
   its `nullGetter`; strictness is the one intended difference.) Nothing changes on any error.
2. Snapshot the package; for each entry, `duplicate_slide(layout's template, end)` and render each
   text body of the copy and its notes (§2–§4). Then delete the template slides; drop sections
   (`p14:sectionLst`) left empty by that.
3. Any `Err` in step 2 (a bug: the checks of step 1 and of `analyze` cover every refusal) restores
   the snapshot and returns the error, so `Err ⇒ byte-identical` holds.

The output's slide part names have gaps (`slide3.xml`…), and copies keep their relationship ids;
both are legal and PowerPoint renumbers on its next save.

JSON Schema shape (draft 2020-12; `anyOf` and `enum` rather than `oneOf` and `const`, which some
structured-output modes reject). For the nested example of §2 with a title and a flag:

```json
{ "type": "object", "required": ["slides"], "additionalProperties": false,
  "properties": { "slides": { "type": "array", "minItems": 1, "items": { "anyOf": [
    { "type": "object", "description": "<layout description>",
      "required": ["layout", "title", "vip", "points"], "additionalProperties": false,
      "properties": {
        "layout": { "enum": ["points"] },
        "title":  { "type": "string", "description": "<field description>" },
        "vip":    { "type": "boolean" },
        "points": { "type": "array", "items": {
                      "type": "object", "required": ["head", "details"], "additionalProperties": false,
                      "properties": { "head":    { "type": "string" },
                                      "details": { "type": "array", "items": { "type": "string" } } } } } } }
  ] } } } }
```

The feature `json` adds `serde_json` to `ooxml-pptx` (optional); the Python binding can later use
the same functions.

### 7. Wasm crate and JS package

`crates/ooxml-pptx-wasm` (cdylib; same pinned `wasm-bindgen`, `js-sys` and `getrandom` features as
`ooxml-xlsx-wasm`) exports two functions taking and returning JSON strings and bytes; all logic is
in `ooxml_pptx::template`.

`packages/pptx` (`@ooxml-rs/pptx`), entry `./template`:

```ts
export interface TemplateInfo {
  layouts: LayoutInfo[];          // name, description, slideLayout {name, type}, fields (typed tree), duplicable
  problems: Problem[];            // { severity: "error" | "warning", slide, shape?, paragraph?, code, message }
  schema: object;                 // the JSON Schema of §6
}
export function analyzeTemplate(pptx: Uint8Array | ArrayBuffer): Promise<TemplateInfo>;
export function validateData(info: TemplateInfo, data: unknown): DataError[];   // no Wasm call
export function renderPptx(pptx: Uint8Array | ArrayBuffer, data: unknown): Promise<Uint8Array>;
export function buildPrompt(info: TemplateInfo, opts?: { lang?: "ja" | "en" }): string;
export class TemplateError extends Error { errors: DataError[] }   // thrown by renderPptx
export interface DataError { path: string; code: string; message: string }
```

- Wasm initialises on first use (one shared instance); there is no separate `init` to forget.
- `validateData` runs the same checks as Rust from `info.layouts` so the page can loop with the
  model without a Wasm round trip; `renderPptx` validates again in Rust (the authority). A test
  feeds both the same invalid inputs and compares the errors.
- `buildPrompt` writes: what the deck is, each layout with its description and fields (nested), the
  output format (one JSON object, no prose), `\n` for line breaks, `true`/`false` for flags. The
  page may ignore it and write its own.
- Builds: `wasm/` + `src/` (ESM, for bundlers and Node) and **`dist/template.bundle.js`**: one ESM
  file, no imports, the Wasm inlined as base64 and instantiated with `WebAssembly.instantiate`
  (no `fetch`). Size budget: ≤ 3 MB for the bundle (spike: ≈ 2.15 MB before `wasm-opt`).
  `dist/template.bundle.d.ts` beside it.
- CI: a `pptx-node` job like `xlsx-node`: build the Wasm, run Node tests (analyse and render the
  fixtures, error paths, the bundle loads with `fetch` deleted from `globalThis`), check the
  bundle size budget.

### 8. Compatibility checks

- **docxtemplater differential test** (Node, `pptx-node` job; docxtemplater as a pinned
  devDependency under its MIT licence, not shipped): for one-slide templates using only the subset,
  render with ours and with docxtemplater (`delimiters: {{ }}`, `paragraphLoop: true`, a
  `nullGetter` that throws) and compare each shape's paragraph texts and levels. Formats are not
  compared (docxtemplater does not document them).
- python-pptx oracle (existing job): render fixtures read back with expected text, levels, layouts.
- PowerPoint (M365, Windows VM): each fixture output opens without a repair prompt, exports PNGs,
  saves; the spike's outputs did (below).
- Google Slides: the owner imports the `manual-check` outputs (`cargo xtask manual-check` gains a
  `template` case: split tags, Japanese names, nested paragraph sections, inline sections, a flag
  on and off, empty list, notes tags, table-cell tags). This is the only check that cannot be
  automated here.
- A fixture made in real PowerPoint (`powerpoint_probe.ps1`) for the split patterns PowerPoint
  produces.

### 9. Units of implementation

| Unit | Scope | Depends on |
|---|---|---|
| T1 | `duplicate_paragraph`, `check_duplicate`, `check_delete` (+ refusal tests, mutants) | — |
| T2 | `ooxml_pptx::template`: tag parser, section structure check, type inference, notes directives, analyse, validate, schema (`json`) | T1 |
| T3 | render: value tags, inline and paragraph sections (nested), notes, slide assembly, snapshot restore | T2 |
| T4 | `ooxml-pptx-wasm`, `packages/pptx` (ESM + single-file bundle + d.ts + `buildPrompt` ja/en), `pptx-node` CI with the docxtemplater differential test | T3 |
| T5 | `manual-check` template case; PowerPoint VM run; owner's Google Slides check | T4 |

After T4 merges, the JS API summary goes to the artifact session (cuzic-29). T2 can be sent earlier:
`analyzeTemplate`'s output shape is fixed there.

## Alternatives considered

- **One paragraph `{{#x}}` with `{ text, level }` items, no end tag** (Q1 first answer, like
  xlsx-template's `${table:…}`): simplest for one list, but no conditions, no multi-paragraph
  items, and a syntax no other tool reads. Replaced by Q5.
- **Full docxtemplater** (expressions, filters, `{{-a:p}}`, raw XML, custom delimiters): needs an
  expression language and type inference cannot follow expressions; raw XML lets data write
  markup.
- **Carbone `[i]`/`[i+1]`**: two sample rows per loop; it works on rows and bullets, not on blocks of
  paragraphs, and its conditions are formatter chains.
- **Definitions inside tags** `{{title|20字以内}}`, `{{@layout cover}}` (Q2, rejected): visible on
  the slide, long tags, and the layout tag must be removed from the slide.
- **Fill by placeholder type/idx without tags** (PptxGenJS-style): the template author cannot say
  which box gets what, and text boxes have no placeholder.
- **Generate a new deck with `add_slide(layout)` instead of copying template slides**: loses
  everything the author drew on the template slide (decorations, fixed text, positions).
- **Load the `.wasm` from a CDN**: blocked by the artifact runtime's `connect-src` (§ Context).

## Open questions

- **O1** Empty value → keep an empty run (v1) or remove the run's shape. Removing touches layouts
  of the slide; left for v2 with image replacement.
- **O2** Autofit: a value longer than the box keeps the template's `a:normAutofit@fontScale`.
  PowerPoint recomputes it when the text is next edited, not on open. Recomputing needs font
  metrics; v1 documents it, and the page can tell the model to respect the field descriptions.
- **O3** Images and table-row loops (docxtemplater's row form: start tag in the first cell, end tag
  in the last cell of a row): v2.
- **O4** docxtemplater compatibility is tested on text; if a difference shows up in a case the subset
  allows, ours changes to match unless it is the strict-validation difference.

## PowerPoint check

(filled from `powerpoint_probe.ps1` — see the spike README)

# ADR-0028 — PowerPoint templates filled from JSON, in the browser

- Status: **Accepted** (revision 6, 2026-12-08)
- Review: [round 1](0028-opus-review-round1.md) found six Major issues, fixed in revision 2; [round 2](0028-opus-review-round2.md) found one Major, fixed in revision 3; [round 3](0028-opus-review-round3.md) found one Major (empty text items), fixed in revision 4; [round 4](0028-opus-review-round4.md) found one Major (`minLength` in the schema), fixed in revision 5; [round 5](0028-opus-review-round5.md) converged. Revision 6 addresses its Minor and nit findings.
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
| PowerPoint (M365, COM on the Windows VM): open + export PNG + save as | 4- and 60-slide outputs open, export and save; see "PowerPoint check" below |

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
tag      = "{{" body "}}"
body     = name                ; value tag
         / "."                 ; the current item
         / "#" name            ; section start
         / "^" name            ; inverted section start
         / "/" name / "/"      ; section end ({{/}} closes the innermost open section)
name     = 1*( any char except  { } # ^ / . : ( ) whitespace control )
```

- **No spaces inside a tag.** docxtemplater's default parser does not trim (`{{ x }}` looks up the
  key `" x "`), so `{{ x }}`, `{{# x}}` and the like are analysis errors whose message shows the
  tag without spaces. (Review r1 M1.)
- Names are case-sensitive and may use any script (`{{見出し}}`). `layout` is reserved at the top
  level (§6).
- Not in the subset (analysis error, so a template never half-works): expressions and filters
  (`{{a.b}}`, `{{x|upper}}`), raw XML `{{@x}}`, the dash syntax `{{-a:p x}}`, slide tags
  `{{:x}}`, custom delimiters. Slides repeat through the top-level `slides` list (§6), the
  equivalent of docxtemplater's explicit slides mode.
- A `{{` that does not start a tag, a section that is not closed, and a `{{/x}}` that closes another
  name are analysis errors naming the slide, shape and paragraph. There is no escape for a literal
  `{{` (docxtemplater has none either); a template that needs one uses full-width `｛｛`. Text
  with single braces (`{x}`) is ordinary text.
- A tag covering part of an `a:fld` or an `a:br`, in a shape inside `mc:AlternateContent`, or in
  text ADR-0005 §6 locks (character-animated, comment-anchored, merged cell) is an analysis error.
- Tags in the slide master and layouts are not fields and are not looked at.

### 2. Sections

`{{#x}}…{{/x}}` renders its content according to the value of `x`:

| Type of `x` (§2.2) | Value | Rendered |
|---|---|---|
| `Bool` | `false` / `true` | nothing / the content once, in the enclosing scope |
| `TextList` | array of strings | the content once per item; `{{.}}` is the item |
| `ObjectList` | array of objects | the content once per item; the item is the innermost scope |

`[]` renders nothing, so a list section is also "show if non-empty". `{{^x}}…{{/x}}` renders its
content once, in the enclosing scope, exactly when `{{#x}}` would render nothing.

#### 2.1 Where a section may be

Its start and end tags are in one text body (a shape, a table cell, the notes body), and either

- **inline**: both tags in one paragraph. The runs between them (cut at the tag boundaries) are
  repeated in place inside that paragraph: `{{#tags}}{{.}}、{{/tags}}`, `{{#vip}}（重要）{{/vip}}`;
- **paragraphs**: the text of the start paragraph is exactly the start tag and the text of the end
  paragraph is exactly the end tag — no other character, spaces included (docxtemplater's
  `paragraphLoop` condition). Both tag paragraphs are removed, and the paragraphs strictly between
  them are repeated in place, each copy a subtree copy (`a:pPr`, `a:endParaRPr`, runs).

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
every run removed and its `a:pPr`/`a:endParaRPr` kept. docxtemplater would leave no `a:p`; this is
an intended difference (§8).

Content a section copies must be copyable; otherwise it is an analysis error, found by running the
copy checks on the template: an `a:fld` in the copied paragraphs or runs (a copied field keeps its
`a:fld@id`, which must be unique — inline sections too), `mc:AlternateContent` inside a copied
paragraph, an `a:rPr`/`a:pPr` ADR-0005 §9 cannot copy (`FormatNotCopyable`), depth beyond the core
limit (`TooDeep`), and a body targeted by a paragraph build (`p:bldP`) or `p:txEl/p:pRg` (copies
shift paragraph indices).

#### 2.2 Names, scopes and types

The slide's text bodies and its notes body form **one** tree of sections (notes tags are fields of
the layout too, so the model can write speaker notes). Only `#` sections are scopes; `^` sections
are not (they render in the enclosing scope, as in docxtemplater).

1. **Direct use.** A tag is used directly in the nearest `#` section enclosing it, or at the top
   level if there is none.
2. **Resolution.** A name `n` at a tag resolves to the **outermost** scope on the tag's path in
   which `n` is used directly (top level first). This is the scope-chain lookup of Mustache and
   docxtemplater read backwards: with strict data, an item never has a key that an outer scope
   provides, so the lookup falls through to the outer field.
3. **Fields of a scope** are the names that resolve to it, from value tags and section tags.
4. **Type of a section name `x`** (all its `#` occurrences resolving to the same scope together):
   - properties = fields of its scope; `dot` = a `{{.}}` used directly in it;
   - properties and `dot` → error; properties → `ObjectList(properties)`; `dot` → `TextList`;
     neither → `Bool`;
   - a type hint in the notes (§3) overrides the inference: `(bool)` makes `x` a `Bool` that is not a
     scope, so names inside resolve outwards.
   - `{{^x}}` with no `{{#x}}` in its scope: `Bool` (or the hint).
5. **Errors:** one name used as a value tag and as a section in one scope; `{{#x}}` inside
   `{{#x}}`; `{{.}}` with no enclosing list section; a `TextList`/`ObjectList` conflict.
6. **Shadowing check (agreement with docxtemplater).** At run time docxtemplater looks a name up
   from the innermost scope outwards. After steps 1–5 fix every scope's fields, each tag's
   runtime chain (the item scopes of the `ObjectList` sections enclosing it, innermost first, then
   the top level) is walked; the first scope that has the name as a field must be the scope step 2
   chose. Otherwise the tag is an analysis error ("`name` is also a property of `tags` here;
   rename one"). Example: `{{#tags}}{{name}}{{/tags}}` at the top and
   `{{#chapters}}{{name}}: {{#tags}}{{name}}{{/tags}}{{/chapters}}` — step 2 resolves the inner
   `{{name}}` to `chapters`, but `tags` items also have `name`, so docxtemplater would print the
   tag's name. With strict data, steps 1–6 make our lookup and docxtemplater's agree on every
   accepted template. (Review r2 M1.)
7. **Empty text items.** docxtemplater's default parser returns an empty-string item itself for
   every name looked up inside it, so outer names would print as empty. Validation therefore
   refuses `""` as a `TextList` item (`EmptyListItem`), and the item's schema `description` and
   `buildPrompt` say items are non-empty; an empty bullet is not expressible in v1. (Review r3 M1,
   r4 M1; a T2 test and a §8 fixture.)
8. **Names docxtemplater reads from the value itself** — `length` and names made only of digits
   (`hasOwn` on a string or array) — are analysis errors, as is a `}}` that closes no tag
   (docxtemplater rejects it as an unopened tag). (Review r2 m1.)

v1 limitation: "show this text if `x` is empty" with a text field (`{{x}}` and
`{{^x}}…{{/x}}` on one slide) is an analysis error (value and section in one scope). A template
uses a list field or a `(bool)` flag for that. (Review r2 n2.)

| Template | Result |
|---|---|
| `{{#vip}}（重要）{{/vip}}` | `vip: Bool` |
| `{{title}}` … `{{#vip}}（重要）{{title}}{{/vip}}` | `title: Text`, `vip: Bool` (title resolves to the top) |
| `{{#has_date}}日付: {{date}}{{/has_date}}` | `has_date: ObjectList{date}` — to make it a condition, add the hint `has_date (bool): …`, then `date: Text` at the top |
| `{{^x}}{{msg}}{{/x}}` alone | `x: Bool`, `msg: Text` at the top |
| `{{#items}}{{.}}{{/items}}` … `{{^items}}該当なし{{/items}}` | `items: TextList` |
| `{{#a}}{{x}}{{/a}}` and elsewhere `{{#a}}{{y}}{{/a}}` | `a: ObjectList{x, y}` |
| `{{#a}}{{x}}{{#b}}{{x}}{{/b}}{{/a}}` | `a: ObjectList{x, b: Bool}` (x resolves to a's item in both places) |
| `{{#a}}{{#b}}{{.}}{{/b}}{{/a}}` and top-level `{{#b}}{{.}}{{/b}}` | `b: TextList` at the top, `a: Bool` |
| `{{#x}}{{x}}{{/x}}` | error (value and section in one scope) |
| `{{#a}}…{{#a}}…{{/a}}…{{/a}}` | error |

These cases are acceptance tests of T2.

### 3. Template definitions in the speaker notes

A notes paragraph is a **directive** when its whole text matches

```
directive = key *sp [ ( "(" / "（" ) type ( ")" / "）" ) ] *sp ( ":" / "：" ) value
sp        = U+0020 / U+3000             ; half- or full-width space
key       = "layout" / "description" / path
path      = name *( "." name )        ; "points.head" is a property of an item of points
type      = "text" / "bool" / "list" / "objects"
```

**and** the key is `layout`, `description`, or a path every segment of which is a name used in some
tag of this slide (slide or notes). Recognition looks only at tag names, so it does not depend on
§2.2, which runs after the hints are read; a recognised path that then resolves to no field is an
analysis error (a typo the author must fix, not text to keep). (`：`
is the full-width colon a Japanese IME produces.) Any other paragraph — `URL: https://…`,
`10:00 開始`, `Q: …`, `注意：…` when no such field exists — is ordinary notes text and is kept.
(Review r1 M3.)

- `layout: <name>` names the layout; `<name>` follows the tag `name` rule. Without it the layout
  is `slide<N>` (1-based position of the template slide). Two template slides with one layout name
  is an analysis error.
- `description: …` describes the layout; it becomes the schema description of that variant.
- `<path>: …` describes a field (`title: 20字以内の見出し`, `points: 3〜5 個`,
  `points.head: 要点を一文で`). A type hint that contradicts what §2.2 allows (`(text)` on a
  section) is an analysis error.
- A directive whose value holds a tag is an analysis error.
- A paragraph that
  is not a directive but looks like one — its text before the first colon, with spaces and
  parentheses (half- or full-width) removed, starts with a tag name or `layout`/`description` — is
  a warning naming the paragraph (`title(bool):`, `title :`), so a typo is not silently kept.
  (Review r2 m3.)
- In the output, directive paragraphs are removed from each copy's notes (§4 order); one empty
  paragraph remains if nothing else is left. Other notes text stays and its tags are rendered.
- Every template slide is a layout. A deck that should keep a fixed slide (a closing slide) makes it
  a layout without fields; the model then lists it like any other.

### 4. Rendering a text body

**One pass, from the analysis.** Every tag is located once, at analysis, by paragraph and byte
range in the template's text. Rendering a copy walks those positions; values are inserted as text
and **never scanned again**, so a value `{{subtitle}}`, `{{/points}}` or `layout: x` is written
literally. In a copy's notes, directive paragraphs (by their analysis index) are removed before any
value is inserted. (Review r1 M2; acceptance tests of T3.)

A value tag is filled by the ADR-0008 §4 rules with `MixedFormat::Allow`:

- the run where the tag starts keeps its `a:rPr`; the value takes that format (the owner's "書式は
  目印の run のものを引き継ぐ"; Carbone's rule too). This includes `lang` and `altLang`,
  which can affect PowerPoint's East Asian font selection (see "PowerPoint check");
- covered runs are removed or trimmed; proofing attributes never split a tag (`lang`, `altLang`,
  `err`, `dirty`, … — `PROOFING_ATTRIBUTES`);
- in a value, `\r\n` and `\r` become `\n`, and `\n` becomes a line break (`a:br`, the `\v` rule of
  `replace_all`). docxtemplater does the same with `linebreaks: true` (§8). A value never creates
  paragraphs; paragraph sections do;
- whether a tag can take a line break is decided at analysis: rule 5 of ADR-0008 §4 copies the start
  run's `a:rPr`, refused for a link split by the break (`LinkSplitByBreak`) or a format that cannot
  be copied (`FormatNotCopyable`). A field with any such occurrence is **single-line**: validation
  refuses a line break there (`LineBreakInSingleLine`), before any change, and its schema
  `description` says so.
  (Review r1 M5.)
- characters XML 1.0 cannot hold, and `\v` (which `replace_all` would turn into `a:br`), are
  refused by validation, before any change;
- an empty string leaves an empty run. An empty placeholder shows its prompt text ("Click to add
  title") in PowerPoint's edit view but not in the show or in exports. v1 keeps it (O1). A template
  author who wants a box to disappear wraps its text in a section.

Section tags are removed by the same rules (replaced by nothing); the runs of an inline section are
cut at the tag boundaries before copying, so a section whose tags are split over runs works like a
split value tag.

### 5. Core additions to `ooxml-pptx`

One primitive in `write.rs`, with ADR-0005 guard rules and `Err ⇒ byte-identical`:

```rust
impl TextBodyMut<'_> {
    /// Subtree copy of paragraph `index`, inserted at `at` (≤ paragraph_count).
    /// Refused (nothing changes): an a:fld in the paragraph (FieldInParagraph),
    /// mc:AlternateContent in it, FormatNotCopyable / TooDeep by the ADR-0005 §9
    /// copy rules, and the existing guards (paragraph build, comment anchor).
    /// `check_duplicate_paragraph(index)` gives the same answer without changing anything.
    pub fn duplicate_paragraph(&mut self, index: usize, at: usize) -> Result<ParagraphMut<'_>>;
}
```

Inline sections need run-segment copies inside one paragraph; that stays crate-internal in the
`template` module (built on the split logic of `replace.rs`), because its only caller is the
renderer. It applies the same refusals, and analysis runs both checks on every section of the
template (§2.1).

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

`check_delete` on the input does not see references the **copies** would add. Two come from
`duplicate_slide` keeping relationships: a slide-jump link (`REL_SLIDE`) from a template slide to a
template slide, and a notes or tags part shared by two template slides. v1 makes the first an
analysis error (its target is removed; retargeting links to copies is v2) and relies on
`duplicate_slide` copying notes and tags per copy for the second. Analysis also refuses custom shows
and Slide Zoom references naming a template slide (every template slide is deleted). (Review r1 M5.)

### 6. The `template` module of `ooxml-pptx`

```rust
pub mod template {
    pub struct Template { /* layouts, problems */ }
    impl Template {
        /// Reads every slide of the package as a template slide.
        pub fn analyze(pptx: &[u8]) -> Result<Template>;
        pub fn layouts(&self) -> &[Layout];
        /// Errors make render impossible; warnings do not.
        pub fn problems(&self) -> &[Problem];
        /// JSON Schema 2020-12 of the data (feature "json").
        #[cfg(feature = "json")] pub fn json_schema(&self) -> String;
    }
    pub struct Layout { pub name: String, pub description: Option<String>,
                        pub slide_index: usize, pub slide_layout: Option<LayoutRef>,
                        pub fields: Vec<Field> }   // a slide that cannot be copied or deleted is a Problem of kind error
    pub struct Field { pub name: String, pub ty: FieldType, pub description: Option<String>,
                       pub single_line: bool,   // §4: some occurrence cannot take a:br
                       pub occurrences: Vec<Occurrence> }
    pub enum FieldType {
        Text,                    // a value tag
        Bool,                    // a section with no fields and no {{.}} in its scope, or a (bool) hint (§2.2)
        TextList,                // a section with {{.}} used directly in it
        ObjectList(Vec<Field>),  // a section with fields resolving to its scope: the item's properties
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
        /// Validates, then builds the deck from `pptx` in a Presentation of its own and returns
        /// the new package. The caller's bytes are only read. `pptx` must be the bytes analysed:
        /// the Template keeps their SHA-256 and refuses others (TemplateMismatch). (Review r2 m6.)
        pub fn render(&self, pptx: &[u8], data: &Data) -> Result<Vec<u8>>;
    }
    #[cfg(feature = "json")] impl Data { pub fn from_json(s: &str) -> Result<Data, Vec<DataError>>; }
}
```

**Types** come from §2.2 (docxtemplater has none; the schema needs them).

Render:

1. `validate`: unknown layout, missing key, unknown key, wrong JSON type, a character XML cannot
   hold or `\v`, a line break in a single-line field, an empty string as a `TextList` item, an
   empty `slides` list, a template problem of kind error. Each has a `DataError.code`
   (`UnknownLayout`, `MissingKey`, `UnknownKey`, `WrongType`, `InvalidChar`,
   `LineBreakInSingleLine`, `EmptyListItem`, `NoSlides`, `TemplateProblem`), plus `InvalidJson`
   from `Data::from_json`. (Review r5 n2: not `TemplateError`, the name of the JS class.) **Strict**: a missing or extra
   key is an error, because the page's loop is "show the errors to the model and ask again", and a
   silent default hides a wrong answer. (docxtemplater renders a missing value as empty through
   its `nullGetter`; strictness is the one intended difference.) Nothing changes on any error.
2. Open a private `Presentation` from the bytes. First remove what names template slides and
   would only refuse or dangle: the `p:ext` holding `p14:sectionLst` (and `p:extLst` if it becomes
   empty) and the slide range `p:presentationPr/p:showPr/p:sldRg`. Analysis runs its copy and
   delete checks on a package with the same removals, so section and show-range problems do not
   refuse a template. Then for each entry, `duplicate_slide(layout's template, end)`, clear
   `p:sld@show` on the copy (a template slide may be hidden; its copies are shown) and keep
   `docProps/app.xml` `HiddenSlides` equal to the hidden slides left, and render each text body of
   the copy and its notes (§2–§4). Then delete the template slides. Section Zoom and Summary Zoom
   objects on a template slide refer to sections and are an analysis error in v1. (Review r2 m4.)
3. Return the bytes only on success; on `Err` no bytes are returned, and nothing else exists to
   restore, because no state outlives the call. Analysis and validation cover every refusal that
   depends on the template's content or a value's text; what remains is a count: slide ids and
   `p14:creationId`s may run out for very large `slides` lists (`SlideIdsExhausted`,
   `CreationIdsExhausted`), reported as such. Every paragraph render touches — tag paragraphs,
   directive paragraphs, paragraphs holding value tags, copied paragraphs — is put through the
   same paragraph-shape check the write path uses (`para_shape` in `write.rs`:
   `mc:AlternateContent`, unknown or out-of-order children) at analysis, and is an analysis error if
   refused; `a:fld` is refused separately only where §2.1 and §3 say (copied content, tag and
   directive paragraphs), not in paragraphs that merely hold a value tag. (Review r2 m2, r3 m2.) (Review r1 M6: neither `Presentation` nor `Package` is `Clone`, so there is no
   snapshot.) T3's acceptance includes a `#[cfg(test)]` failure point after the k-th copy, asserting
   `Err` and that the input slice is unchanged.

The output's slide part names have gaps (`slide3.xml`…), and copies keep their relationship ids;
both are legal and PowerPoint renumbers on its next save.

JSON Schema shape (draft 2020-12). It uses only structural keywords that structured-output modes
accept — `type`, `properties`, `required`, `additionalProperties: false`, `items`, `anyOf`, `enum`,
`description` — and no value constraints. Claude's structured outputs reject some (`minLength`,
`maxLength`) and accept others only in part (`minItems` 0 or 1, simple `pattern`); keeping all value
rules in validation and in the descriptions avoids depending on that list. Structured outputs also
do not guarantee the capitalisation of `enum` values; a layout name returned differently is refused
as `UnknownLayout`, never matched loosely. The pre-T2 check (O5) sends the generated schema as is.
(Review r4 M1, r5 m1, n1.) For the nested example of §2 with a title and a flag:

```json
{ "type": "object", "required": ["slides"], "additionalProperties": false,
  "properties": { "slides": { "type": "array", "items": { "anyOf": [
    { "type": "object", "description": "<layout description>",
      "required": ["layout", "title", "vip", "points"], "additionalProperties": false,
      "properties": {
        "layout": { "type": "string", "enum": ["points"] },
        "title":  { "type": "string", "description": "<field description>" },
        "vip":    { "type": "boolean" },
        "points": { "type": "array", "items": {
                      "type": "object", "required": ["head", "details"], "additionalProperties": false,
                      "properties": { "head":    { "type": "string" },
                                      "details": { "type": "array", "items": { "type": "string", "description": "non-empty" } } } } } } }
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
  layouts: LayoutInfo[];          // name, description, slideLayout {name, type}, fields (typed tree, singleLine)
  problems: Problem[];            // { severity: "error" | "warning", slide, shape?, paragraph?, code, message }
  schema: object;                 // the JSON Schema of §6
}
export function analyzeTemplate(pptx: Uint8Array | ArrayBuffer): Promise<TemplateInfo>;
export function validateData(info: TemplateInfo, data: unknown | string): Promise<DataError[]>;   // Rust validate via Wasm; a string is parsed as JSON (InvalidJson on failure)
export function renderPptx(pptx: Uint8Array | ArrayBuffer, data: unknown): Promise<Uint8Array>;
export function buildPrompt(info: TemplateInfo, opts?: { lang?: "ja" | "en" }): string;
export class TemplateError extends Error { errors: DataError[] }   // thrown by renderPptx
export interface DataError { path: string; code: string; message: string }
```

- Wasm initialises on first use (one shared instance); there is no separate `init` to forget.
- `validateData` calls the Rust `validate` through Wasm (`info` carries the analysed template as
  JSON), so there is one implementation; `renderPptx` validates again. (Review r1 m3.)
- `buildPrompt` writes: what the deck is, each layout with its description and fields (nested), the
  output format (one JSON object, no prose), `\n` for line breaks, `true`/`false` for flags. The
  page may ignore it and write its own.
- Builds: `wasm/` + `src/` (ESM; the `.wasm` beside it, loaded by relative URL — an artifact
  published from files may ship both) and **`dist/template.bundle.js`**: one ESM file, no imports,
  the Wasm inlined as base64 and instantiated with `WebAssembly.instantiate` (for an artifact
  published as one HTML document). Size budget: ≤ 3 MB for the bundle (spike: ≈ 2.15 MB before
  `wasm-opt`). `dist/template.bundle.d.ts` beside it.
- **Gate before T4 merges:** a smoke artifact page loads each build, analyses and renders a fixture,
  and shows the result; the owner or the artifact session opens it. Whether the artifact's content
  security policy lets Wasm compile is not known from the published page rules, and Node cannot
  tell. (Review r1 m4.)
- CI: a `pptx-node` job like `xlsx-node`: build the Wasm, run Node tests (analyse and render the
  fixtures, error paths, the bundle loads with `fetch` deleted from `globalThis`), check the
  bundle size budget.

### 8. Compatibility checks

- **docxtemplater differential test** (Node, `pptx-node` job; docxtemplater as a pinned
  devDependency under its MIT licence, not shipped): for one-slide templates using only the subset,
  render with ours and with docxtemplater (`delimiters: { start: "{{", end: "}}" }`,
  `paragraphLoop: true`, `linebreaks: true`, a `nullGetter` that throws) and compare each shape's
  paragraph texts and levels. Formats are not compared (docxtemplater does not document them).
  Only slide text bodies are compared: docxtemplater does not render notes slides, and the
  fixtures have no tags in masters or layouts (which docxtemplater would render and we ignore).
  Intended differences, excluded from the comparison: strict validation (§6 step 1), a text body
  keeps one empty `a:p` (§2.1), single-line fields refuse `\n` (§4), spaces inside tags, shadowed names,
  `length`/digit names and stray `}}` are analysis errors (§1, §2.2).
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
| T1 | `duplicate_paragraph` (+ its check), `check_duplicate`, `check_delete` (+ refusal tests, mutants, locality: only the text body's child list changes, ADR-0001 T1/T2) | — |
| T2 | `ooxml_pptx::template`: tag parser, section placement, §2.2 resolution and types (its table as tests), notes directives and hints, copy and delete checks, single-line detection, analyse, validate, schema (`json`) | T1 |
| T3 | render: one pass from analysis positions (values containing tags as tests), value tags, inline and paragraph sections (nested), notes, slide assembly, `show` and `HiddenSlides`, section list and slide range removal, failure-point test, locality (masters, layouts, themes, media and every part not named in §6 step 2 byte-identical) | T2 |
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
- **O5** Some structured-output modes may restrict property names (non-ASCII such as `見出し`).
  **Before T2 starts** (the schema and data shape are fixed there), a check sends the schema of a
  Japanese-named fixture to the model the artifact uses; if refused, the schema gains ASCII
  aliases (`f1`, `f2`, … with the name in `description`) and `Data::from_json` maps them back.
  The same check sends a large fixture (many layouts, three levels of nesting) to see whether the
  API refuses the schema as too complex (HTTP 400). The page must handle that refusal by asking
  without structured outputs, using `buildPrompt` and `validateData`. (Review r2 m8, r3 m3, r5 m2.)
- **O4** docxtemplater compatibility is tested on text; if a difference shows up in a case the subset
  allows, ours changes to match unless it is one of the intended differences listed in §8.

## Post-acceptance notes

- **2026-12-08, artifact runtime (from the artifact session, runtime contract 0.2.107).** The
  artifact's model call has no structured-output mode: `sample.json` parses the reply leniently and
  rejects with `invalid_json` (raw reply in `e.text`). The schema therefore reaches the model as
  prompt text only, and O5 (property names, "too complex") does not apply to the artifact; the
  pre-T2 check is dropped. The retry loop is `buildPrompt` → model → `validateData` → errors back
  to the model. The page may also pass `validateData` to the model as a tool (`opts.tools`;
  `inputSchema` ≤ 4 KB, result ≤ 32 KB), so `validateData` accepts the data as a JSON string and
  returns plain `DataError[]`. T4 takes `opts?: { limit?: number }` (default 50). If there
  are more than `limit` errors, it returns the first `limit` followed by one
  `{ path: "", code: "Truncated", message: "<total> errors; the first <limit> are shown" }`
  so the tool can bound the returned list. Rust validation and `renderPptx`'s
  `TemplateError.errors` remain untruncated. Long decks may hit the model's output limit;
  the page may generate `slides` in chunks and concatenate them before `renderPptx`.

- **T1 implemented in #557.** `TextBodyMut::duplicate_paragraph` copies a paragraph subtree at a
  paragraph position. `TextBodyMut::check_duplicate_paragraph` checks the source and
  body without inserting. Both reuse `FieldInParagraph` for a field, use ADR-0005 copy
  refusals (including `FormatNotCopyable("a:p")` for Markup Compatibility), and retain
  the existing text structure guards. Invalid paragraph positions use `ParagraphNotFound`.
  `Presentation::check_duplicate` and `Presentation::check_delete` build the same
  pre-apply registry plans as the edits and discard them. All three check APIs return
  core read and parse errors (such as I/O, ZIP, XML and size-limit errors) as `Err(error)`.
  Other errors, including `DanglingSlide` for a slide check, return `Ok(Some(error))`
  as edit refusals.

- **T2a implemented in #558.** `ooxml_pptx::template` publishes `Template`,
  `Layout`, `Field`, `FieldType`, `Occurrence`, `Problem`, `Severity`, and
  `ProblemCode`. `Template::analyze` gathers template problems per slide and
  records the input SHA-256, paragraph-relative tag byte ranges, section
  pairings, and notes directive paragraph indexes for rendering. The Rust
  variant names are the strings returned by `ProblemCode::as_str()`.
  Layout fields and object-list properties follow first tag occurrence,
  scanning slide shapes in order, then paragraphs and tags in order, then the
  speaker notes. Duplicate directive keys report `DuplicateDirective` on
  every subsequent directive paragraph. The `description:` directive always
  describes the layout. A top-level field named `description` cannot receive
  a description or type hint through notes directives.

  **Follow-up.** Decks with `p:htmlPubPr/p:sldRg` report both `SlideDuplicate`
  and `SlideDelete` for every slide. The slide-edit checks also see this HTML
  publishing range after the show range is removed, and rendering uses the
  same preparation.

  | Area | Problem codes |
  |---|---|
  | Tags | `InvalidTag`, `UnclosedTag`, `UnopenedTag`, `TagWhitespace`, `ReservedName`, `FieldInTag`, `BreakInTag` |
  | Section placement and text editing | `UnclosedSection`, `UnopenedSection`, `MismatchedSection`, `SectionPlacement`, `LockedText`, `UnsupportedParagraph`, `SectionCopy` |
  | Field resolution | `RecursiveSection`, `ValueSectionConflict`, `ListTypeConflict`, `CurrentItemOutsideList`, `ShadowedName` |
  | Notes and layout names | `InvalidDirective`, `DuplicateDirective`, `DirectiveLike` (warning), `UnresolvedDirective`, `ConflictingHint`, `DuplicateLayout` |
  | Slide checks | `SlideRead`, `SlideDuplicate`, `SlideDelete`, `SlideLink`, `SlideZoom` |

- **§2.2 clarification (PR #558).** A scope is all `#` occurrences of one
  name that resolve to the same scope. “Used directly in s” means used
  directly in any of them. `{{#a}}{{x}}{{/a}} … {{#a}}{{#b}}{{x}}{{/b}}{{/a}}`
  gives `a` an `ObjectList` with `x: Text` and `b: Bool` in either occurrence
  order.

- **T2b implemented in #564.** The `template` module adds `Data`, `SlideData`,
  `Value`, `DataError`, `DataErrorCode`, and `Template::validate`. With feature
  `json`, it adds `Data::from_json`, `Template::json_schema`, `Template::info_json`,
  and `Template::from_info_json`.
  - `info_json` has `layouts`, `problems`, and `schema` (the §6 schema).
  - Each layout has `name`, optional `description` and `slideLayout { name, type }`,
    and `fields`. Each field has `name`, `type` (`text`, `bool`, `textList`,
    or `objectList`), optional `description`, `singleLine`, and `properties`
    for object-list items. Fields and properties retain first occurrence order.
  - Each problem has `severity` (`error` or `warning`), `slide`, optional
    `shape` and `paragraph`, `code`, and `message`. The wire format omits
    occurrence locations and the input fingerprint. Reconstructed templates
    support validation and carry no render fingerprint.
  - A zero-slide deck reports `NoLayouts` as an analysis error at slide 0.
    Its schema describes the `slides` array without `items`, since `anyOf`
    requires at least one alternative. Validation always reports `TemplateProblem`.
  - A repeated key reports `DuplicateKey` at its JSON Pointer for each repeat,
    in Rust data and JSON alike, to prevent silently choosing a value.
  - Invalid info returns `InvalidTemplateInfo`. Info rejects unknown keys and
    duplicate layout or same-scope field names, and requires a schema object.
    This also rejects reconstruction of an analyzed deck with duplicate layout names.
  - If `Data::from_json` reports shape errors, layout-aware validation waits for a successful parse.

- **T3 implemented in #566.** `Template::render` validates data before opening
  a private copy of the original PPTX. It reports `InvalidData(Vec<DataError>)`
  for validation errors and `TemplateMismatch` for a missing or different
  analysis fingerprint. The §6 step 2 edit set also includes `viewProps.xml`
  and its relationships part only when there is an outline reference to a
  template slide, following `delete_slide` (ADR-0012 §4.2).

- **T4 implemented in #568.** `@ooxml-rs/pptx/template` exposes analysis, validation,
  rendering and bilingual prompts. The default `buildPrompt` language is `en`.
  Both `validateData` and `renderPptx` accept JSON text. A `null` options argument to
  `validateData` uses its defaults. In addition to the §7 fields, `TemplateError.code`
  carries the Rust error kind (such as `InvalidTemplateInfo` or `InvalidData`).
  `TemplateMismatch` cannot occur through the JS API because `renderPptx` analyzes
  the bytes passed into each call before rendering them.
  The ESM package loads Wasm on first use, and `@ooxml-rs/pptx/bundle` embeds the same
  Wasm. CI exercises both builds and compares the shared subset against docxtemplater.

- **Combined JSON validation (#572).** With feature `json`, `Template::validate_json`
  checks JSON shape and validates readable slides against their layouts. Wasm
  `validate` uses this path for `validateData`. Validation keeps the original
  array indices and merges overlapping diagnostics for unsupported values.
  An unknown key also suppresses unsupported-value diagnostics below it.
  JSON shape errors precede template errors, so `limit` gives earlier errors
  priority. A syntax failure returns only `InvalidJson`. `Data::from_json`
  remains strict for rendering.

## PowerPoint check

Not run when the ADR was accepted: the Windows VM's shared session-1 lock was held by other work.
Run on 2026-12-08 after acceptance with `powerpoint_probe.ps1` (PowerPoint for Microsoft 365, COM;
the script must be saved as UTF-8 **with a BOM**, or Windows PowerShell 5 misreads its Japanese
literals and writes no log).

- **Spike outputs.** The 4-slide and 60-slide outputs both open without a repair prompt. PowerPoint
  exports PNGs of them and saves them again. The PNGs show the filled text in the template's
  layouts and formats: Japanese titles, bullets at their levels, and an auto-fit title wrapped onto
  two lines.
- **Split patterns from real authoring.** The tag runs differ only in proofing attributes. The
  script typed the text in pieces, bolded part of it and removed the bold again, and changed the
  language inside a tag. The saved XML:
  - `{{`, `title`, `}}` typed separately and `{{subtitle}}` bolded and unbolded: PowerPoint merges
    each into **one run** on save.
  - `提案：{{タイトル}}`: **four runs**, split by language at every switch between Japanese and
    Latin script (`lang="ja-JP" altLang="en-US"` ↔ `lang="en-US" altLang="ja-JP"`).
  - `{{#bullets}}` with a language change inside the name: **four runs** (`{{#` / `bull` / `ets` /
    `}}`), differing in `altLang` and `dirty` only.

  Every split seen differs only in `PROOFING_ATTRIBUTES`, so §4's rule (proofing attributes never
  split a tag) covers what PowerPoint produces. The replacement value takes the first run's
  `a:rPr`. A Japanese value in `提案：{{タイトル}}` therefore gets `lang="en-US" altLang="ja-JP"`
  from the `{{` run. PowerPoint can use those language attributes when selecting a font.
- **Notes.** Each directive is a single paragraph, possibly split by language
  (`title: 20` / `字以内の見出し`). The notes page also has its slide-number placeholder, a
  separate shape with an `a:fld type="slidenum"`. That field is never inside a tag or a directive
  line, and `duplicate_slide` copies it with the rest of the notes, as PowerPoint's own "Duplicate
  Slide" does.
- **For T5.** Add the probe's template (`probe1.pptx`, authored in PowerPoint) as a fixture,
  rewritten to the §1 grammar. Render it and open the output in PowerPoint. This covers the
  language-split tags and notes with a slide-number field, which the python-made spike template did
  not have.

T5: manual-check case added in #571.

- **T5 manual-check output.** In PowerPoint for Microsoft 365, the unfilled deck (2 slides) and the
  filled deck (3 slides) opened without a repair prompt and could be saved and reopened. PNG
  exports confirmed the expected paragraph levels, bold headings and italic table cell. The
  speaker notes matched the checklist and contained no directives.
- **T5 known limitation (v1).** A filled value inherits `lang` and `altLang` from the run where
  its tag starts. PowerPoint rendered Japanese bullet values from a `lang="en-US"` run without
  `altLang`, as can occur in an English authoring environment, in a different East Asian font
  from the adjacent fixed text. Adding `altLang="ja-JP"` made the bullet font match in the same
  deck. For Japanese values, author the template in a Japanese PowerPoint environment or set
  `altLang="ja-JP"` on the tag's starting run.

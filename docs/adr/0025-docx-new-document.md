# ADR-0025: Word `Document::new()`: blank Transitional document

- Status: **Proposed** (draft revision 5). The owner decisions of issue #192 are **inputs**, not
  acceptance. Fields marked **PENDING-M*n*** need the Word measurement of §11 before acceptance.
- Related: ADR-0001 (From-scratch path), ADR-0004 §1 (deferral, owner 2026-11-16), ADR-0007
  "Out of this ADR" item 10 and Q10, ADR-0011 (registries, lazily created parts), ADR-0012 §8
  (`Presentation::new()`), ADR-0015 §3.2 (Markup Compatibility m7/n4), ADR-0020 (AlternateContent
  rank), ADR-0023 U7 (no Python `new` for docx/pptx).
- Legend: *(u)* means unverified Word or LibreOffice behaviour, which a check in §10 or §11 must
  settle.

## Context

`ooxml-docx` opens and edits existing packages only. ADR-0007 sends `Document::new()` to its own
ADR, with three open topics: where the template comes from, page size, and East Asian defaults.
xlsx (`Workbook::new`/`new_at`, ADR-0001) and pptx (`Presentation::new`/`new_with`, ADR-0012 §8)
already open an embedded template, authored in this repository, through the normal read path,
and regenerate `docProps/core.xml` with an injectable time. There is no second writer.

What the template contains changes how existing APIs behave on a new document (review of #192, M1):

| Existing API behaviour | Source | Consequence for the template |
|---|---|---|
| Style setters resolve `w:styleId` exactly. Built-in styles are not created (ADR-0007 §5) | `styles.rs:110-126` | Styles the owner wants usable must be **in** the template |
| `add_style` refuses `BuiltInStyleName` only for names in the document's own `w:latentStyles` | `styles.rs:371` | The `latentStyles` choice changes a refusal (§4.3) |
| `add_style` needs a styles part (`NoStylesPart`) | `styles.rs:350` | `styles.xml` is required |
| `insert_hyperlink` uses the character style **named** "Hyperlink" when it exists | `structure.rs:532`, ADR-0011 §4 | Hyperlink style is in the template |
| `enable_update_fields_on_open` needs a settings part (`NoSettingsPart`), with children in schema order | `styles.rs:260`, ADR-0007 §6.3 | `settings.xml` is required and in `CT_Settings` order |
| `create_list` creates `word/numbering.xml` | ADR-0011 §5a, `numbering.rs:154` | numbering is **lazy** |
| `add_footnote`/`add_endnote` create both note parts with separators `-1`/`0`, the note styles by name, and `footnotePr`/`endnotePr` in settings | `notes.rs:300-430` | notes are **lazy**; settings order matters |
| `add_comment` creates `comments.xml` (declaring `w14`, `mc:Ignorable="w14"`), `commentsExtended` (2012), `commentsIds`, `commentsExtensible`, `people.xml` | ADR-0015 §3.2 | comments are **lazy**. The main part needs no `mc:Ignorable` (§3.4) |
| `insert_image` creates `word/media/imageN.ext`, a `Default` content type, and declares `wp`/`r` on the inserted element when the root lacks them | ADR-0011 §3 | images are **lazy**. The root does not need `wp` |
| `wrap_in_control` checkbox declares `w14` and `mc:Ignorable` on the created `w:sdt` | `controls/wrap.rs:470`, ADR-0015 §6 | no root declaration needed |
| `append_paragraph` inserts before the body-level `w:sectPr` | ADR-0004 §1, ADR-0011 §6 | a body-level `sectPr` avoids every A2 case |

There is no public API that creates a table (`tables.rs` has row and column operations on existing
tables only). The smoke matrix seeds a test-only table and verifies an ordinary table edit
(§9). No new table-creation API is in scope. Neither are
`TableGrid` or table styles beyond `TableNormal`.

## Decision

### 1. Scope

In scope: `Document::new()`, `Document::new_with(NewOptions)`, an embedded Transitional `.docx`
template authored in the repository, an `xtask` that builds and checks it, and the tests and
oracles of §9 and §10.

Out of scope in this proposal: Strict, encrypted and macro-enabled output; importing `Normal.dotm` or the
user's printer and system settings; Phase4 drawing and chart features; Python constructors (a later
binding ADR, for `Document` and `Presentation` together); unrelated Core refactoring; turning a
`.dotx` into a `.docx` or exposing public page-setup and language setters for existing documents.

For table acceptance (R1-M2), the owner selected editing a minimal test-only table seeded
into a copy of a newly created document. No table-creation API is in scope (see §9).

### 2. API

```rust
impl Document {
    /// A blank A4 document (§4–§6 defaults), created now.
    pub fn new() -> Result<Self>;                         // = new_with(NewOptions::default())
    /// A blank document with explicit options. Err ⇒ no Document.
    pub fn new_with(options: NewOptions) -> Result<Self>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewOptions { /* private fields including created: Option<SystemTime> */ }

impl Default for NewOptions { /* created: None, paper: A4, language: §6 default */ }

impl NewOptions {
    pub fn created(self, t: std::time::SystemTime) -> Self;
    pub fn paper(self, p: Paper) -> Self;
    pub fn language(self, l: LanguageProfile) -> Self;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Paper { #[default] A4, Letter }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageProfile { /* latin, east_asian: Option, complex: Option (BCP 47 tags) */ }
impl LanguageProfile {
    pub fn new(latin: &str) -> Result<Self>;              // validated, §6
    pub fn east_asian(self, tag: &str) -> Result<Self>;
    pub fn complex_script(self, tag: &str) -> Result<Self>;
    pub fn japanese() -> Self;                            // PENDING-M3 values
    pub fn english_us() -> Self;                          // PENDING-M3 values
}
```

- The struct is a builder, not public fields. pptx's `NewOptions { created }` has public fields and
  cannot gain fields without a breaking change. The pptx API is not changed here.
- Names follow pptx (`new_with`, `NewOptions`), not xlsx (`new_at`).
- The language is never inferred from the environment (owner). The default profile is a constant
  (§6). It is not read from the OS locale, `LANG` or the Word installation.

#### 2.1 Validation and application order

`new_with` does the following, in this order. Any error returns `Err` and no `Document`.

1. **Validate options.** Resolve an absent creation time with `SystemTime::now()`
   when `new_with` runs. It must be in the §7 range, otherwise return
   `Error::InvalidValue { what: "creation time" }`. Validate language tags when building
   the profile.
2. `Package::from_bytes(TEMPLATE)`.
3. **Apply options with the Layer 2 lens** on the opened package. These are the same typed
   `lens_mut` and `set_attr` used by the edit APIs. There is no string templating and no second
   writer (ADR-0001).
   - Only **attribute values of elements already in the template** change, so no element is
     inserted and schema order cannot break.
   - A value equal to the template's is **not written**. The part then stays `Raw`, and the
     defaults (A4, default language) leave `document.xml`, `styles.xml` and `settings.xml`
     byte-identical to the template.
   - Apply the mapping in §2.2. An absent optional tag removes the corresponding
     language attribute.
4. `pkg.set_part("docProps/core.xml", core_xml(created))`, as in xlsx and pptx (§7).
5. `Document::load(pkg)`: a `pub(crate)` constructor factored out of `from_bytes` (everything after
   `Package::from_bytes`). It computes the index, gates, registries and `generations = 0` on the
   final state, so a new document is indistinguishable from opening its own saved bytes.

The template is a constant, so steps 2 and 5 do not fail in practice. They still return `Result`,
as pptx does, and a unit test asserts `new()` is `Ok`.

#### 2.2 Option-to-value mapping (owner decision, R1-M1)

`Paper` selects the section geometry. `LanguageProfile` writes language tags only.
All four A4/Letter × Japanese/US English combinations use independent selections and
the same fixed layout defaults. The Japanese reference supplies those fixed values.
Do not infer layout from the presence of an East Asian language tag. The measurements
in §11.1 and §11.2 are corroboration from an English-UI profile.

| Target | Source |
|---|---|
| `document.xml:sectPr/pgSz` width/height, all seven `pgMar` attributes, and `cols@space` | `Paper` selects the dimensions, margins and column spacing from one reference per paper size (§5.1). |
| `document.xml:sectPr/docGrid@type,@linePitch` | Fixed values from B-ja-A4, including omission of `type` if absent. |
| `settings.xml:defaultTabStop@val` and `characterSpacingControl@val` | Fixed values from B-ja-A4, preserving measured presence. |
| `styles.xml:docDefaults` sizes, kerning and paragraph spacing | Fixed values from B-ja-A4. |
| `styles.xml` heading and `TableNormal` properties | B-ja-A4, with B-ja-styles for built-ins materialized on use. Replace theme color fallbacks using §6. |
| `styles.xml:docDefaults/w:rPrDefault/w:rPr/w:lang` and `settings.xml:themeFontLang` | `LanguageProfile` writes `val`, `eastAsia` and `bidi` to both targets. |
| `docProps/core.xml` created and modified | Resolved creation time (§7). |

For a fixed language, changing paper changes only the section geometry above. For a
fixed paper, changing language changes only the specified tag attributes. Test both
directions on the four combinations. A Japanese language override on Letter does not
adopt the A4 section geometry. English on A4 retains the A4 geometry.

### 3. Template: parts, relationships, content types

#### 3.1 Part list (ZIP entry order = `ORDER` file)

| # | Part | Content type (`Override` unless noted) | Present because |
|---|---|---|---|
| 1 | `[Content_Types].xml` | — | OPC |
| 2 | `_rels/.rels` | `Default rels` = `application/vnd.openxmlformats-package.relationships+xml` | OPC |
| 3 | `docProps/core.xml` | `application/vnd.openxmlformats-package.core-properties+xml` | replaced on every `new_with` (§7) |
| 4 | `docProps/app.xml` | `application/vnd.openxmlformats-officedocument.extended-properties+xml` | §7 |
| 5 | `word/document.xml` | `application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml` | main part |
| 6 | `word/_rels/document.xml.rels` | (Default rels) | |
| 7 | `word/styles.xml` | `…wordprocessingml.styles+xml` | §4 (`NoStylesPart`, style lookup) |
| 8 | `word/settings.xml` | `…wordprocessingml.settings+xml` | §5.2 (compat mode, `NoSettingsPart`) |
| 9 | `word/theme/theme1.xml` | `application/vnd.openxmlformats-officedocument.theme+xml` | theme fonts and colours that `effective.rs` resolves |

`Default Extension="xml" ContentType="application/xml"` is also present.

**Lazy (absent from the template)**, created by existing APIs: `numbering.xml`, `footnotes.xml`,
`endnotes.xml`, `comments*.xml`, `people.xml` and `media/*`. Header and footer parts are absent
as well. There is currently no public API to create them.

**Absent, pending the Word check:** `fontTable.xml` and `webSettings.xml`. Word does not require
them *(u)*, and no ooxml-rs code reads them. If check W1/W5 (§10.3) shows a repair, a font
problem or a layout difference caused by their absence, `fontTable.xml` is added with the
measured entries for the theme fonts only, in a later draft revision.

#### 3.2 Relationships

- `_rels/.rels`:
  - `rId1` `…/officeDocument/2006/relationships/officeDocument` → `word/document.xml`;
  - `rId2` `…/package/2006/relationships/metadata/core-properties` → `docProps/core.xml`;
  - `rId3` `…/officeDocument/2006/relationships/extended-properties` → `docProps/app.xml`.
- `word/_rels/document.xml.rels`: `rId1` styles, `rId2` settings, `rId3` theme (`Target`
  relative: `styles.xml`, `settings.xml`, `theme/theme1.xml`).
- Lazily created relationships use the core allocator (ADR-0011 §1). `rId4`+ never collides.
  The test checks this for each lazy path.

#### 3.3 `word/document.xml`

```xml
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:sectPr>
      <w:pgSz w:w="…" w:h="…"/>                     <!-- §5.1, A4 -->
      <w:pgMar w:top="…" w:right="…" w:bottom="…" w:left="…"
               w:header="…" w:footer="…" w:gutter="0"/>
      <w:cols w:space="…"/>                         <!-- PENDING-M1 -->
      <w:docGrid w:linePitch="…"/>                  <!-- PENDING-M1; w:type per §6 -->
    </w:sectPr>
  </w:body>
</w:document>
```

- **No paragraph** (owner). The first `append_paragraph` creates the first paragraph before the
  body `sectPr`. `paragraphs()` is empty. The `Place`-based inserts and the section-break API have
  no anchor until then; this is documented on `new()`.
- `sectPr` child order follows `CT_SectPr` (`pgSz`, `pgMar`, `cols`, `docGrid`). No
  `w:rsidR`/`w:rsidSect` and no `w14:paraId`.
- *(u)* Word opens a body with only `sectPr` without repair and puts the cursor in an implicit
  first paragraph. Check W2 (§10.3) records this. If Word repairs, the owner decision is revisited.
  ooxml-rs does not add a paragraph on its own.

#### 3.4 Markup Compatibility

- The template uses **no extension namespaces**. No part declares `mc` or `mc:Ignorable`, and no
  `w14`/`w15`/`w16*` element or attribute appears.
- `document.xml` declares exactly `w` and `r`. `r` is declared because ADR-0011's hyperlink and
  image inserts reuse an in-scope prefixed binding, and Word-written documents always bind `r` at
  the root. Removing it would only move the declaration into each inserted element.
- Existing APIs that write extensions do not need the main root's `mc:Ignorable`:
  - comments create their own parts declaring `w14`/`w15`/`w16cid`/`w16cex` and `mc:Ignorable`;
  - checkbox controls declare `w14` and `mc:Ignorable` on the created `w:sdt`.

  The smoke matrix (§9) proves this: `NotIgnorable` must not occur on a new document.
- The URI allowlist for `template_has_no_mc` is:
  - `http://schemas.openxmlformats.org/wordprocessingml/2006/main`
  - `http://schemas.openxmlformats.org/officeDocument/2006/relationships`
  - `http://schemas.openxmlformats.org/drawingml/2006/main`
  - `http://schemas.openxmlformats.org/package/2006/metadata/core-properties`
  - `http://purl.org/dc/elements/1.1/`, `http://purl.org/dc/terms/` and `http://purl.org/dc/dcmitype/`
  - `http://www.w3.org/2001/XMLSchema-instance`
  - `http://schemas.openxmlformats.org/officeDocument/2006/extended-properties`
  - `http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes`
  - `http://schemas.openxmlformats.org/package/2006/relationships`
  - `http://schemas.openxmlformats.org/package/2006/content-types`

### 4. Styles (`word/styles.xml`)

#### 4.1 Structure

`w:styles` (declaring `w` only) → `w:docDefaults` → *(no `w:latentStyles`, §4.3)* → the styles of
§4.2 in table order.

`docDefaults` with values pending from B-ja-A4 (M2). The English-UI numbers in §11.2 are comparison evidence.

```xml
<w:docDefaults>
  <w:rPrDefault><w:rPr>
    <w:rFonts w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorEastAsia"
              w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"/>
    <w:kern w:val="…"/>                        <!-- B-ja-A4, PENDING-M2 -->
    <w:sz w:val="…"/><w:szCs w:val="…"/>
    <w:lang w:val="…" w:eastAsia="…" w:bidi="…"/> <!-- §6 -->
  </w:rPr></w:rPrDefault>
  <w:pPrDefault><w:pPr>
    <w:spacing w:after="…" w:line="…" w:lineRule="auto"/> <!-- B-ja-A4, PENDING-M2 -->
  </w:pPr></w:pPrDefault>
</w:docDefaults>
```

Fonts are **theme references only**, never literal names in `rFonts`. `effective.rs` resolves
`*Theme` through `theme1.xml` and `settings/w:themeFontLang` (`effective.rs:249-280`), so one
template serves every language profile.

#### 4.2 Style set (owner: Normal, basic headings, Hyperlink, plus the defaults Word requires)

| `w:styleId` | `w:type` | `w:name` | `w:default` | `basedOn` | `next` | Properties | Reason |
|---|---|---|---|---|---|---|---|
| `Normal` | paragraph | `Normal` | 1 | — | — | `w:qFormat`. No direct properties (all in `docDefaults`) | ECMA-376 Part 1 §17.7.4 (style definitions; exact section to cite); `ParagraphSpec::Plain` targets it |
| `DefaultParagraphFont` | character | `Default Paragraph Font` | 1 | — | — | `uiPriority 1`, `semiHidden`, `unhideWhenUsed` | default character style; Hyperlink is based on it |
| `TableNormal` | table | `Normal Table` | 1 | — | — | `uiPriority 99`, `semiHidden`, `unhideWhenUsed`, `w:tblPr` with indent and cell margins from B-ja-A4 (PENDING-M2) | default table style (`w:default`), needed when tables come later; `effective.rs` reads table style rules |
| `NoList` | numbering | `No List` | 1 | — | — | `uiPriority 99`, `semiHidden`, `unhideWhenUsed` | default numbering style from B-ja-A4 (PENDING-M2). §11.2 is comparison evidence. List APIs do not refer to it |
| `Heading1` | paragraph | `heading 1` | — | `Normal` | `Normal` | `qFormat`, `uiPriority 9`, `outlineLvl 0`. Measure keep rules, spacing, font references, sizes and gallery visibility in the Japanese reference (PENDING-M2) | owner: basic headings; Word maps by the lower-case built-in name |
| `Heading2` | paragraph | `heading 2` | — | `Normal` | `Normal` | `outlineLvl 1`. Measure spacing, font references, sizes and gallery visibility in the Japanese reference (PENDING-M2) | |
| `Heading3` | paragraph | `heading 3` | — | `Normal` | `Normal` | `outlineLvl 2`. Measure spacing, font references, sizes and gallery visibility in the Japanese reference (PENDING-M2) | |
| `Hyperlink` | character | `Hyperlink` | — | `DefaultParagraphFont` | — | `uiPriority 99`, `unhideWhenUsed`, `rPr`: `w:color w:val="…" w:themeColor="hyperlink"` (fallback from the selected theme, D9), `w:u w:val="single"` | `insert_hyperlink` (found by name) |

The English-UI heading properties and visibility in §11.2 provide comparison evidence.
Use the Japanese reference for all measured heading properties and derive final color fallbacks
from the chosen theme (D9). Paired character styles remain D8.

- **Heading count: 1–3 (owner, D1).** The template defines Heading 1–3. Heading 4–9
  remain outside the initial style set. Whether to include the three matching linked
  character styles remains D8, based on W4.

- The built-in names (`heading 1`, `Normal Table`, `Default Paragraph Font`, `No List`,
  `Hyperlink`) come from the Word style evidence, with the saved reference check pending M2.
- Not included (owner: small set): Title, List Paragraph, Table Grid, the note and comment styles.
  The note and comment styles are created by name on first use.

#### 4.3 `latentStyles`: not included

- **Decision:** none in revision 1.
  - Word's `lsdException` list (about 370 entries) is Normal.dotm content.
  - A hand-written list would need a cited source for each name and flag (`uiPriority`,
    `semiHidden`, `qFormat`), and none of them changes ooxml-rs behaviour except the
    `BuiltInStyleName` refusal.
- **Consequence, recorded as a limitation:** on a new document, `add_style` does not refuse
  built-in names that are not in the template (for example `heading 4` or `Title`). Word could then
  treat the custom style as its built-in by name *(u)*. Check W4 records what Word does with an
  `add_style("heading 4")` document.
- **Follow-up (not here):** a fixed built-in-name table in `ooxml-docx` that `add_style` consults
  **in addition to** `latentStyles`, so the refusal no longer depends on the document. That is a
  behaviour change for existing documents, so it needs an ADR-0007 note.

### 5. Page and settings

#### 5.1 Paper and margins (twips)

| `Paper` | `pgSz` w × h | Basis | `pgMar` top / right / bottom / left / header / footer / gutter | `cols@space` | `docGrid` |
|---|---|---|---|---|---|
| `A4` (default) | 11906 × 16838 | Nominal conversion of 210 × 297 mm at 1440 twips/in. One Word profile produced 11907 × 16839; final preset **PENDING-M1** (see §11.1) | **PENDING-M1** | PENDING-M1 | PENDING-M1 |
| `Letter` | 12240 × 15840 | 8.5 × 11 in × 1440 (exact) | **PENDING-M1** | PENDING-M1 | PENDING-M1 |

- No orientation attribute (portrait is the default, ECMA §17.6.13).
- Margins come from the measured Word blank **for that paper size** (§11), not from memory.
  Candidates such as 1440 all round for Letter, or 1985/1701/1701/1701 with header and footer 851
  for Japanese A4, are recorded only as hypotheses for M1 to confirm or refute.
- **Owner decision D2.** Use one saved Japanese-UI A4 reference (B-ja-A4) for both
  page dimensions and all A4 margins and column spacing. Use B-en-Letter for the
  corresponding Letter attributes. Confirm the exact values from the paired
  measurements before acceptance. Use the same geometry for the Rust, python-docx,
  and LibreOffice checks.
- `docGrid@type` and `linePitch` are fixed template layout fields (§2.2). The
  selected language tag does not populate or remove them.

#### 5.2 `word/settings.xml`

Children in `CT_Settings` order. Elements Word writes but ooxml-rs does not need are left out
unless the M1/M3 measurement shows they change layout.

| Order | Element | Value | Basis |
|---|---|---|---|
| 1 | `w:zoom` | `w:percent="100"` | display only; PENDING-M1 (left out if Word omits it) |
| 2 | `w:defaultTabStop` | `w:val="…"` | Fixed from B-ja-A4 (PENDING-M1). |
| 3 | `w:characterSpacingControl` | `w:val="…"` | Fixed from B-ja-A4 (PENDING-M1). |
| 4 | `w:compat` | `w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"`, then the other `compatSetting`s Word 2013+ writes, if M1 shows Word writes them (candidates: `overrideTableStyleFontSizeAndJustification`, `enableOpenTypeFeatures`, `doNotFlipMirrorIndents`, `differentiateMultirowTableHeaders`, each `val="1"`) | [MS-DOCX §2.3.5](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-docx/90138c4d-eb18-4edc-aa6c-dfb799cb1d0d), [WdCompatibilityMode](https://learn.microsoft.com/en-us/office/vba/api/word.wdcompatibilitymode). W1 checks Word’s actual title and Info view |
| 5 | `w:themeFontLang` | `w:val`, `w:eastAsia`, `w:bidi` from the profile (§6) | `effective.rs` resolution of `minorEastAsia`/`majorEastAsia` |
| 6 | `w:clrSchemeMapping` | the identity mapping (`bg1="light1" t1="dark1" bg2="light2" t2="dark2" accent1..6 hyperlink followedHyperlink`) | needed for `themeColor` resolution (Hyperlink style); PENDING-M1 (compare with Word) |
| 7 | `w:decimalSymbol`, `w:listSeparator` | PENDING-M1 | Word writes them from the locale *(u)*; left out unless M1 shows a visible effect |

- No `w:rsids`, `w:proofState`, `w:documentProtection`, `w:trackRevisions`, `w:updateFields` or
  `w:attachedTemplate`. The template opens with no write gate.
- Order is checked by the test `settings_schema_order`: every child of every template part is
  placed by the generated slot tables, with no `UnresolvedSibling` or `OutOfOrder`. The test also
  runs `enable_update_fields_on_open` and `add_footnote` on `new()`, since those two insert into
  `settings.xml`.

### 6. Language profile and theme

- **Language values:** `docDefaults/w:rPr/w:lang` and `settings/w:themeFontLang` carry the
  profile.
  - Validate BCP 47 syntax without checking registration. Reject tags over the
    proposed library limit of 35 ASCII characters without truncation. ECMA `ST_Lang`
    is an unrestricted `xsd:string`. The limited-buffer minimum comes from
    [RFC 5646 §4.4.1](https://www.rfc-editor.org/rfc/rfc5646.html#section-4.4.1).
    Invalid input returns `InvalidValue { what: "language tag" }` before a document exists.
  - An explicit Bidi language is written to both text and theme defaults. This proposed
    engineering choice differs from the observed profile, which omitted the theme value.
    The resolver uses `themeFontLang@w:bidi` to match a theme script entry.
    The initial theme proposes no `Arab` entry and leaves `a:cs` empty. Effective
    theme font resolution for the complex-script slots of both presets is therefore
    `None`, even when the language tag maps to `Arab`. A later explicit script
    entry can use the tag without changing the language API.

- **Language presets (PENDING-M3).**

  | Preset | `w:val` | `w:eastAsia` | `w:bidi` | Reference |
  |---|---|---|---|---|
  | `japanese()` (default, D3) | PENDING | PENDING | PENDING | B-ja-A4 |
  | `english_us()` | PENDING | PENDING | PENDING | B-en-Letter |

- **Owner decision D3.** Use the measured Japanese preset as a constant default and
  allow English or caller-supplied tags explicitly. Read the text defaults' language
  attributes from each source, then apply them to both targets as specified in §2.2.
  Do not infer them at runtime.

- **Theme (`word/theme/theme1.xml`).** Derived from the repository's own pptx theme
  (`crates/ooxml-pptx/template/parts/ppt/theme/theme1.xml`): same `clrScheme`, `fmtScheme` and
  authorship.
  - Only `fontScheme` differs, adding per-script entries:

    ```xml
    <a:majorFont><a:latin typeface="…"/><a:ea typeface=""/><a:cs typeface=""/>
      <a:font script="Jpan" typeface="…"/> …</a:majorFont>
    <a:minorFont> … <a:font script="Jpan" typeface="…"/> …</a:minorFont>
    ```

  - D9 proposes retaining the repository theme's Calibri Light/Calibri Latin faces for
    the first version. The observed Word profile used Aptos Display/Aptos (§11.1).
    Derive style color fallbacks from the final theme. Use measured script faces where
    needed. Jpan is the initial candidate for a script-specific entry. For East Asian
    script tags without a theme entry, including Hans, Hant or Hang in that Jpan-only
    theme, an empty `a:ea` yields `None` from the effective-font resolver.
    Word or LibreOffice may display its own fallback face.
  - Font names are facts. No `a:font` list is copied from a Microsoft theme file.
- **Missing fonts.** If a theme font is not installed (LibreOffice CI on Linux; Word without the
  Japanese font pack), the reader substitutes. The ADR records the observed substitute
  (LibreOffice: the PDF font list from L2, §10.2; Word: check W6) and does not try to embed or
  substitute fonts itself.

### 7. Time, metadata, reproducibility

- **`docProps/core.xml`**, regenerated wholesale and installed with `Package::set_part` (part state
  `Replaced`), as in xlsx and pptx:

  ```xml
  <cp:coreProperties xmlns:cp=… xmlns:dc=… xmlns:dcterms=… xmlns:dcmitype=… xmlns:xsi=…>
    <dcterms:created xsi:type="dcterms:W3CDTF">YYYY-MM-DDThh:mm:ssZ</dcterms:created>
    <dcterms:modified xsi:type="dcterms:W3CDTF">YYYY-MM-DDThh:mm:ssZ</dcterms:modified>
  </cp:coreProperties>
  ```

  There is no `dc:creator`, `cp:lastModifiedBy`, `cp:revision`, `dc:title` or `cp:keywords`.
  Nothing is read from the environment (user name, host, path or locale).
- **Time value.**
  - The default is `SystemTime::now()`. An injected `created` is used for both `created` and
    `modified`.
  - It is formatted in UTC with second precision; sub-second parts are truncated.
  - Accepted range: `1970-01-01T00:00:00Z ..= 9999-12-31T23:59:59Z`. Outside it, `new_with`
    returns `InvalidValue { what: "creation time" }` (W3CDTF needs four-digit years; before 1970
    is refused rather than clamped).
  - This differs from pptx (silently clamps a pre-epoch time to 1970) and xlsx (accepts negative
    years). Aligning them is not part of this ADR. **Decision D4** confirms the range.
- **`docProps/app.xml`** (template, constant): `<Application>ooxml-rs</Application>` (pptx
  precedent, no version), `<DocSecurity>0</DocSecurity>`.
  - No `Template`, `TotalTime`, `Pages`, `Words`, `Characters`, `Lines`, `Paragraphs`,
    `Company`, `AppVersion` or `HyperlinksChanged`. Statistics would go stale on the first edit.
  - *(u)* Word recomputes statistics on open (check W1 notes any prompt).
- **ZIP.**
  - **Entry times are constants, not derived from `created`:** 1980-01-01 00:00:00 (DOS epoch,
    `zip::DateTime::default()`).
    - The template entries are written by the xtask with that time, as the pptx xtask does.
    - Entries written at save time use `SimpleFileOptions::default()`, which is the same value
      only because the workspace's `zip` dependency has no `time` feature (`Cargo.toml:24`).
    - Because no time is derived from `created`, there is no DOS-range (1980–2107) clamping
      question.
    - Test `zip_entry_times_fixed`: every entry of `new_with(fixed).to_bytes()` and of an edited
      document has last-modified 1980-01-01 00:00:00 (`Package::part_modified`). It fails if the
      `time` feature is ever enabled.
  - **Entry order** = `ORDER` (§3.1). Lazy parts are appended in creation order (core's rule).
  - **Compression:** template entries are deflated by the xtask and raw-copied on save. Replaced
    and edited parts are deflated by `ooxml-core` with its configured level.
  - **Guarantee:** for equal `NewOptions` (including `created`) and the same build (ooxml-rs plus
    dependency versions), `new_with(o).to_bytes()` is **byte-identical**. Across dependency
    upgrades only **part content** is guaranteed (names, order, uncompressed bytes).
- **Shared time helper.** `w3cdtf` exists twice (xlsx `core_props.rs`, pptx `new_deck.rs`), with
  different pre-epoch behaviour.
  - Use a docx-local W3CDTF formatter with the range check above. Factoring a common
    helper and migrating other formats is a separate Core task with its python-pptx gate.

### 8. Template provenance and build

- **Source of truth:** hand-written XML under `crates/ooxml-docx/template/parts/` plus an `ORDER`
  file, under the repository's licence.
- **Build:** `cargo xtask docx-template [--check]`, generalised from `xtask/src/pptx_template.rs`
  (shared code or a parameterised function).
  - It writes `crates/ooxml-docx/template/template.docx` with fixed entry times, the `ORDER` order
    and deflate.
  - `--check` compares **part content** (names, order, uncompressed bytes), not ZIP bytes, as
    ADR-0012 m10. Add a `docx-template --check` CI step beside the existing template
    and schema checks. Include it in the implementation task's AGENTS.md acceptance note.
  - Embedded with `include_bytes!`.
- **Not copied** (ADR-0012 Alternative 5 precedent): python-docx's `default.docx`, Word's
  `Normal.dotm`, Word-generated blanks, LibreOffice templates, Microsoft theme files.
  - Word-generated blanks (§11) are **measurement input only**. They are kept outside the
    repository and read as untrusted input (`python3 -I`, no entity resolution, DTD parts
    skipped).
  - Numbers and names taken from them are recorded as facts with their source row in §5 and §6.
- Validate each template part against the ECMA-376 Transitional XSDs in `reference/`
  with network access disabled. The bundled schemas import the XML namespace without
  a location. In scratch, provide the [W3C XML namespace schema](https://www.w3.org/2001/xml.xsd)
  with the SHA-256 pinned in §11.4 and resolve that import to the local file through an XML
  catalog or explicit local schema locations in scratch copies. Check the pinned hash first,
  disable external entity resolution, and record the validator, hash check and results in the
  PR. Do not alter the bundled XSDs.

### 9. Tests (in `crates/ooxml-docx/tests/new_document.rs`)

1. **Defaults.**
   - `new_with(fixed)` has 0 paragraphs, 1 section, the body `sectPr` pgSz/pgMar of A4, and the
     style ids of §4.2 with types and `basedOn`.
   - `settings` has `compatibilityMode=15`. `write_gate()` is `Ok`.
   - Assert mapped attributes for all four paper and preset combinations from §2.2.
2. **Package.** Each assertion is a test: Content Types (§3.1), relationships (§3.2), no `mc`
   (§3.4), schema order (§5.2), no rsid/paraId/creator.
3. **Reproducibility.**
   - `new_with(fixed)` twice gives equal bytes.
   - `core.xml` contains the fixed time and no `creator`.
   - The boundary times `1970-01-01T00:00:00Z` and `9999-12-31T23:59:59Z` are `Ok`;
     `UNIX_EPOCH - 1s` and `9999-12-31T23:59:59Z + 1s` are `Err`.
   - Sub-second times are truncated.
   - ZIP entry times are fixed (§7).
4. **Defaults stay raw.** With default options, every part except `core.xml` has a raw compressed
   entry (bytes and CRC) equal to `TEMPLATE`'s. With `Letter`, only `document.xml` differs, and
   only inside `w:pgSz`, `w:pgMar` and `w:cols` attribute spans selected by Paper.
5. **Locality after edits.**
   - Use two baselines: default paper and language with fixed time, and fixed time
     with explicit Letter and the non-default language preset. Save each after applying
     its options, producing two empty baselines.
   - For each option set, derive an anchored baseline by opening the empty document,
     appending one paragraph containing a single nonempty run, then saving. Reopen
     that saved version before operations requiring a paragraph or run. Start the
     `append_paragraph` row from the empty version. The table row uses its own seed below.
   - Every part not in the row's allowed list is raw-equal to its saved comparison input. In allowed parts, bytes
     outside the touched spans are unchanged (ADR-0001 T1/T1b/T2).
6. **Refusals (Err ⇒ byte-identical).** For each option set, use its empty baseline for append and add-style cases and its anchored baseline for the style setter:
   - `append_paragraph("\u{1}")` (`InvalidXmlChar`);
   - `set_paragraph_style` with an unknown id (`UnknownStyle`, `latent_only=false`);
   - `add_style` with the name `heading 1` (`DuplicateStyleName`).

   Each leaves `to_bytes()` equal to that baseline. Invalid options (time, tag) return `Err`, and no
   `Document` exists.
7. **Smoke matrix.** Run every row on both option sets. Select its empty, anchored
   or table-seeded input as in step 5, run the operation, save and reopen. Assert the
   model and whether each part came from the template or was created lazily.

   | Operation | Template or lazy | Allowed parts |
   |---|---|---|
   | `append_paragraph` | template (`document.xml`) | document |
   | `insert_paragraph` after the first | template | document |
   | `format_run`, `format_paragraph` | template | document |
   | `set_paragraph_style(Heading1)`, `set_run_style(Hyperlink)` | template styles | document |
   | `add_style` | template `styles.xml` | styles |
   | `create_list` + `apply_list` | **lazy** `numbering.xml` + rel + Override | document, numbering, `document.xml.rels`, Content Types |
   | `insert_rows` on the table in a test-only seeded copy | seeded copy, see below | document |
   | `insert_hyperlink` (external) | template Hyperlink style + lazy rel | document, rels |
   | `insert_image` (PNG) | **lazy** media + Default | document, rels, Content Types, media |
   | `add_footnote`, `add_endnote` | **lazy** both note parts + separators + settings `footnotePr`/`endnotePr` + note styles | document, footnotes, endnotes, styles, settings, rels, Content Types |
   | `add_comment` + `reply` + `set_resolved` | **lazy** comments and companions (2012 namespace) | document, comments, commentsExtended, commentsIds, commentsExtensible, people, styles, `document.xml.rels`, Content Types |
   | `add_bookmark` | template | document |
   | `insert_section_break` | template `sectPr` | document |
   | `wrap_in_control` (checkbox) | template | document |
   | `enable_update_fields_on_open` | template settings | settings |
   | `track_changes` edit | template | document |

   No row may return `NotIgnorable`, `NoStylesPart`, `NoSettingsPart` or `UnknownStyle`.
   The proposed initial theme resolves the effective complex-script face to `None` for
   both presets and for an omitted Bidi tag. Test those cases with no direct font overrides.
   A caller-chosen East Asian tag that contains a known script entry resolves that
   entry. Tags without a script entry fall back to the direct theme face, or `None`
   when it is empty.

   For the table row, byte-splice this literal into `word/document.xml` immediately
   before the direct body `sectPr` of a test-only copy of each empty baseline.
   Use the existing `w` namespace and save the seeded package. The splice belongs to
   the test, and the seeded package is the baseline for locality and refusals.

   ```xml
   <w:tbl>
     <w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr>
     <w:tblGrid><w:gridCol w:w="1800"/><w:gridCol w:w="1800"/></w:tblGrid>
     <w:tr>
       <w:tc><w:p><w:r><w:t>left</w:t></w:r></w:p></w:tc>
       <w:tc><w:p><w:r><w:t>right</w:t></w:r></w:p></w:tc>
     </w:tr>
   </w:tbl>
   ```

   Open it through `Document::from_bytes`, call `insert_rows` on the first table at
   position 1 with count 1 and `RowTemplate::Above`, save and reopen. Assert row
   count 2, two unchanged grid columns and unchanged original cell texts.
8. **Mutations** (each must fail a test):
   - drop `compatSetting`;
   - swap two `settings.xml` children;
   - change A4's `w:h`;
   - remove the `styles` relationship;
   - add `mc:Ignorable="w14"` to `document.xml`;
   - write the ZIP entry time from `created`;
   - drop `Hyperlink`.

### 10. Oracles and manual checks

#### 10.1 python-docx (CI `docx-readback`, python-docx 1.2.0, `python3 -I`)

A new script, `tests/oracle/new_document.py`, reads the outputs that
`examples/docx_manual_check.rs` writes for: the blank document (A4/ja), Letter/en-US, and the
smoke-matrix documents. It asserts:

- `Document(path)` opens;
- `len(paragraphs)`;
- `sections[0].page_width/page_height` and margins equal §5.1 (EMU = twips × 635);
- `styles['Heading 1'].type == PARAGRAPH` and `base_style.name == 'Normal'`;
- `styles['Hyperlink']`;
- `core_properties.created == fixed` and `author == ''`;
- for the smoke documents, paragraph texts, the `numbering_part` existence, and the footnote and
  comment parts through `part.package.parts` content types.

#### 10.2 LibreOffice (`libreoffice-check.yml`, the pinned version, PR-triggered)

The new cases are added to the manual-check bundle. LibreOffice converts each to PDF headless,
which asserts that it opens without error.

- **L1:** the PDF page size equals A4 or Letter within 1 pt (`pdfinfo` if present in the image,
  else Python `-I` reading the `/MediaBox` with no external packages).
- **L2:** the font list in the PDF is recorded, not asserted. It documents substitution for
  missing theme fonts.
- LibreOffice results are not Word results.

#### 10.3 Microsoft Word (owner, `cargo xtask manual-check` CHECKLIST.md docx section)

The checklist records the Word version/build, OS, UI language and editing languages.
Automated read-back is **not** accepted in place of these checks.

| Id | File | Check |
|---|---|---|
| W1 | blank A4/ja | opens with **no repair dialog** and **no "Compatibility Mode"/「互換モード」** in the title bar; File → Info shows no conversion offer |
| W2 | blank A4/ja | where the cursor is; typing works; Layout → Size = A4, Margins as §5.1; grid as §5.1 |
| W3 | blank Letter/en-US | as W1 and W2 with Letter |
| W4 | smoke styles document | Heading 1–3 appear in the Styles gallery and Navigation pane, and Hyperlink is styled. Record whether Word adds `*Char` linked styles or `latentStyles` on save. A document with `add_style("heading 4")`: record whether Word shows it as built-in or custom |
| W5 | list, image, notes and comment documents | each renders; no repair |
| W6 | blank A4/ja | Japanese IME input: the font box shows the expected East Asian theme font (§6); Latin input shows the Latin theme font. On a machine without that font, record the substitute |
| W7 | each file | save in Word, reopen in Word: no repair. Then reopen in ooxml-rs: `Document::open` is `Ok` |

### 11. Measurement procedure (fills every PENDING-M*n* field; no value may be guessed)

**Inputs (owner).** Freshly created, unedited Word blanks. For each, record the Word version/build
and channel, Windows version, Office UI language, editing languages and Windows region.

- **B-ja-A4:** Word in Japanese, Windows region Japan. File → New → Blank document, then save
  immediately as "Word Document (*.docx)" without typing.
- **B-en-Letter:** Word UI and sole editing language English (United States), Windows
  region United States, untouched default template. Save the blank as above. Record
  the editing language and template provenance. Use an already configured reference
  profile, leaving current user profiles unchanged.
- **B-en-A4 (optional comparison):** Word in English, region United Kingdom.
- **B-cursor:** from the ooxml-rs blank of this ADR, opened in Word, saved without typing. Shows
  what Word adds to a body with only `sectPr` (W2).

The files stay **outside the repository**. They are untrusted input and are not committed or
vendored. Record whether the source profile has an untouched or customized default
template. If unknown, label it as an observed configured profile with unknown template
provenance. WordOpenXML Flat OPC supplies preliminary M1–M3 part-level observations.
Comparable profiles are required for locale conclusions. Saved DOCX and Word UI tests
establish serialization and open/save behavior. The repository defines its own ZIP policy.

**Script.** `spikes/adr-0025/measure_blank.py`, run as `python3 -I`:

- `zipfile` plus `xml.etree.ElementTree` with no entity resolution;
- parts that contain `<!DOCTYPE` are skipped and reported;
- output is JSON only, with numbers, names and orders, and no markup.

It extracts:

- **M1 (page, settings):**
  - part names and content types, and the relationship types of the package and main part;
  - the root namespace declarations and `mc:Ignorable` of `document.xml`;
  - the body `sectPr`: every child and attribute (`pgSz`, `pgMar`, `cols`, `docGrid`);
  - the paragraph count;
  - the `settings.xml` children in order, with attributes, including every `compatSetting`
    (`name`, `uri`, `val`), `defaultTabStop`, `characterSpacingControl`, `themeFontLang`,
    `clrSchemeMapping`, `decimalSymbol` and `listSeparator`.
- **M2 (styles):**
  - `docDefaults` in full;
  - `latentStyles` attributes and the count of `lsdException` (count only; names are not
    exported);
  - for `Normal`, `DefaultParagraphFont`, `TableNormal`, `NoList`, `Heading1`–`Heading3` and
    `Hyperlink` (when present): `type`, `default`, `name`, `basedOn`, `next`, `link`,
    `uiPriority`, `semiHidden`, `unhideWhenUsed`, `qFormat`, and every `pPr`/`rPr`/`tblPr`
    property with its attributes;
  - whether the blank already contains `Heading1` and `Hyperlink`. Apply Heading 1–3 and
    insert a hyperlink in copies of B-ja-A4 and B-en-Letter, save, and compare the generated
    styles (**B-ja-styles**, **B-en-styles**). The English-UI probe found headings in the
    blank and Hyperlink after use (§11.2).
- **M3 (language, theme):**
  - `w:lang` in `docDefaults`, and `themeFontLang`;
  - in `theme1.xml`: `majorFont`/`minorFont` `latin`/`ea`/`cs` typefaces and every
    `a:font@script` with its typeface;
  - `fontTable.xml` font names (to decide §3.1);
  - `characterSpacingControl`, and the `docGrid` type.

**Recording.**

- Record JSON results and their table in `docs/reviews/` or a later ADR revision, with
  file-level provenance (configuration and Word build), never the files themselves.
- Each PENDING-M*n* cell in §5 and §6 is replaced by the measured value and its source column
  (B-ja-A4 / B-en-Letter …).
- Preserve the owner-selected source pairing (D2, D3). Report any differences across
  configurations and use the selected reference when filling the measured preset values.
- Compare A4 against the nominal 11906 × 16838. Use the measured dimensions from the
  reference selected for the A4 margins in D2 and record any difference.

#### 11.1 Preliminary Word measurement, English UI

On 2026-12-01 an isolated Microsoft Word process (Word 16.0, build 16.0.20326) created a
blank document through the installed profile with Windows UI culture `en-US` and Office UI
language 1033. The probe used Word's `PageSetup` and read-only `Document.WordOpenXML` for the
blank and for explicit A4 and Letter on that same document. It compared the object-model
dimensions in twips to `w:pgSz` and `w:pgMar` in Word's Flat OPC. Both representations agreed
on the values below. [WordOpenXML reference](https://learn.microsoft.com/en-us/office/vba/api/word.document.wordopenxml)

| Case | Width × height (twips) | Top / right / bottom / left | Header / footer / gutter | Column space | Grid |
|---|---|---|---|---|---|
| Blank on this profile | 12240 × 15840 (Letter) | 1440 / 1440 / 1440 / 1440 | 720 / 720 / 0 | 720 | line pitch 360, no explicit type |
| Explicit A4 | 11907 × 16839 | 1440 / 1440 / 1440 / 1440 | 720 / 720 / 0 | 720 | line pitch 360, no explicit type |
| Explicit Letter | 12240 × 15840 | 1440 / 1440 / 1440 / 1440 | 720 / 720 / 0 | 720 | line pitch 360, no explicit type |

- Body children were `p`, `sectPr`. The proposal retains the owner's choice to omit the
  initial paragraph in the ooxml-rs template. Word's handling of that template remains W2.
- `docDefaults` language attributes were `val=en-US`, `eastAsia=ja-JP`, and `bidi=ar-SA`.
  `themeFontLang` carried the same `val` and `eastAsia`, with no `bidi`. Settings had
  `compatibilityMode=15` and `characterSpacingControl=doNotCompress`. See §6 for the proposed Bidi difference.
- The Word theme used Aptos Display/Aptos for the major/minor Latin faces. The direct
  `ea` and `cs` face values were empty. The major/minor script overrides observed were
  Jpan 游ゴシック Light/游明朝, Hang 맑은 고딕/맑은 고딕, Hans 等线 Light/等线, and
  Hant 新細明體/新細明體.
- The Word-exported settings placed `compat` before `themeFontLang` and
  `clrSchemeMapping`. Flat OPC contained font and web settings parts. That shows what Word
  produced, while W1/W5 will determine whether the template needs those optional parts.
- The `latentStyles@count` attribute was 376. See §11.2 for a subsequent comparison of
  individual styles before and after use.

This is one configured English-UI profile with Japanese East Asian defaults and unknown Normal.dotm provenance. The explicit A4
row measures a paper change in that profile. The data does not represent an independent
Japanese-UI or factory-default profile. SaveAs2 stalled during the separate saved-DOCX probe,
so these values are Flat OPC and object-model observations. They do not verify the saved
DOCX package, Word repair dialog, compatibility-mode indicator, or another locale.

#### 11.2 Preliminary built-in style observation, English UI

On the same Word build and UI language as §11.1, a fresh blank Word document exported
`Normal` (paragraph), `DefaultParagraphFont` (character), `TableNormal` (table)
and `NoList` (numbering) as the default for their respective types. The blank already
contained Heading 1–9 and their linked character styles. It did not contain `Hyperlink`.
Applying Heading 1–3 and inserting a hyperlink added the `Hyperlink` style and cleared
`semiHidden` from the applied Heading 2 and 3 paragraph styles.

| Style | Based on / next | Link | Space before / after (twips) | Outline | Size (half-points) |
|---|---|---|---|---|---|
| Heading1 | Normal / Normal | Heading1Char | 360 / 80 | 0 | 40 |
| Heading2 | Normal / Normal | Heading2Char | 160 / 80 | 1 | 32 |
| Heading3 | Normal / Normal | Heading3Char | 160 / 80 | 2 | 28 |
| Hyperlink | DefaultParagraphFont / — | — | — | — | — |

- The headings keep with next and keep lines. All three used the `accent1` theme color
  with fallback `0F4761` and `themeShade=BF`. Heading1 and Heading2 declared major theme
  font references for all four script slots. Heading3 declared only East Asian and
  complex-script major references in its own run properties.
- Hyperlink used `themeColor=hyperlink` with fallback `467886`, single underline and
  `uiPriority=99`. The fallback values are observations of this Word theme. Derive the
  template's final fallback values from its chosen color scheme.
- Document default size and complex-script size were both 24 half-points, kerning was
  2 half-points, and default paragraph spacing was `after=160`, `line=278`,
  `lineRule=auto`. Word also exported an extension for standard contextual ligatures.
  The proposed handwritten template omits this extension pending the layout comparison.
- `latentStyles` carried 376 exceptions. Its defaults were unlocked, UI priority 99,
  visible, and without `unhideWhenUsed` or `qFormat`. This observation documents the
  omitted Word inventory. It does not propose importing it.
- The probe measured an isolated Word process's unsaved Flat OPC before and after applying
  styles. Both SaveAs2 and a separate SaveAs attempt with recent-file tracking disabled
  stopped making progress and wrote no DOCX. The owned Word window remained enabled
  with no visible modal window during SaveAs. The result supports style choices for this
  one configured profile. Saved samples, Japanese-profile defaults and W1–W7 remain open.

#### 11.3 Historical saved OOXML corroboration

Read-only ZIP/XML inspection of pinned Open XML SDK test assets found these independent
saved examples. The Application and AppVersion values are package metadata. The assets do
not establish the UI, default template, or exact sequence used to create each file.

| Asset | Reported Word | Observation |
|---|---|---|
| [Empty/empty.docx](https://github.com/dotnet/Open-XML-SDK/blob/431ab05cf160248cc3885a4a766026d4f8243792/test/DocumentFormat.OpenXml.Tests.Assets/assets/TestDataStorage/v2FxTestFiles/wordprocessing/Empty/empty.docx) | 12 | Body contains only `sectPr`. A4 11906 × 16838, all dimensions in twips. Text defaults include East Asian `zh-CN`. |
| [Of16-10-SymEx.docx](https://github.com/dotnet/Open-XML-SDK/blob/431ab05cf160248cc3885a4a766026d4f8243792/test/DocumentFormat.OpenXml.Tests.Assets/assets/TestFiles/Of16-10-SymEx.docx) | 16 | Mode 15. English-tagged Letter with 1440-twip side margins. Text Bidi is `ar-SA` while theme Bidi is absent, which independently agrees with the pattern in §11.1. |
| [Comment003.docx](https://github.com/dotnet/Open-XML-SDK/blob/431ab05cf160248cc3885a4a766026d4f8243792/test/DocumentFormat.OpenXml.Tests.Assets/assets/TestDataStorage/O15Conformance/WD/CommentExTest/Comments-Sample-15-12-01/Comment003.docx) and [Comment015.docx](https://github.com/dotnet/Open-XML-SDK/blob/431ab05cf160248cc3885a4a766026d4f8243792/test/DocumentFormat.OpenXml.Tests.Assets/assets/TestDataStorage/O15Conformance/WD/CommentExTest/Comments-Sample-15-12-01/Comment015.docx) | 15 | Both use East Asian `ja-JP` and A4 11906 × 16838. The first has four 1440-twip margins. The second has top 1985, other sides 1701, header 851 and footer 992. |

The examples demonstrate why the A4 measurement must include geometry and layout
together. They leave the fresh locale-qualified blanks and current Word UI checks pending.
The files remained outside the repository and were never opened in Office.

#### 11.4 Read-only structural Word probe

Two hand-authored, macro-free packages contained the same local parts and mode-15
setting. The control had one empty paragraph before `sectPr`. The candidate had
only `sectPr` in its body. The bundled Transitional WML XSD validated both
`document.xml` and `settings.xml` when the missing XML namespace import was
resolved using the [W3C XML namespace schema](https://www.w3.org/2001/xml.xsd)
in scratch. Sha256 of that schema was
`61960fb3131e38022caad5360e2f33a3382578ab3c80cd58bd74320ede61b20c`.
Python-docx independently read one section and the expected input paragraph counts
of one and zero.

In an isolated Word 16.0.20326 process, both packages opened with
`ReadOnly=true` and recent-file tracking disabled. Neither open required an
explicit repair call. Word reported compatibility mode 15, one section and
`Saved=true`. Its object model and Flat OPC showed one paragraph followed by
`sectPr` for both packages, including the candidate. After closing both
documents, their SHA-256 digests matched their inputs. [Word open API](https://learn.microsoft.com/en-us/office/vba/api/word.documents.open)

This is a structural observation for W2. It does not fill the Japanese/English
preset measurements, verify the final template, verify the compatibility-mode
title or prove typing and saving behavior. W1–W7 and the template schema validation
remain required.

### 12. Alternatives

1. **Open python-docx's `default.docx`.** Rejected: copied third-party and Microsoft markup;
   Letter; ADR-0012 Alternative 5.
2. **One empty paragraph, as in the observed Word blank.** Rejected by the owner: `append_paragraph` would leave a
   leading empty line.
3. **One template per paper and language.** Rejected: combinatorial. Options touch only attribute
   values, which the lens can set on one template.
4. **String-substituted XML before `Package::from_bytes`.** Rejected: a second writer (ADR-0001).
5. **Include Word's `latentStyles`.** Rejected for the initial template (§4.3).
6. **`fontTable.xml` and `webSettings.xml` up front.** Deferred until W1/W5 show a need.
7. **Python `Document.new` now.** Rejected by the owner. It conflicts with accepted ADR-0023 U7.

### 13. Consequences

- **Positive:**
  - A Word document can be created with the same edit, save and locality guarantees as an opened
    one, with no second writer.
  - The output is reproducible with an injected time.
  - Every lazily created part is exercised from a new document.
- **Negative:**
  - The template has 3 headings, no Title, List Paragraph or Table Grid, and no table-creation
    API.
  - `BuiltInStyleName` is not enforced for names absent from the template (§4.3).
  - The East Asian fonts depend on the reader's installed fonts. For a tag without a
    matching script entry and an empty direct theme face, effective font resolution
    reports `None` and the reader chooses its own display fallback.
  - The pptx and xlsx time behaviours stay inconsistent until the Core task.

## Open Questions (before acceptance)

- **D4:** the time range `1970..=9999` with rejection (proposed), or xlsx's acceptance of
  pre-1970 times.
- **D5:** whether `fontTable.xml` is added up front or only if W1/W5/W6 need it. Proposed: only if
  needed.
- **D6:** the follow-up fixed built-in-name table for `add_style` (§4.3). Proposed: a separate
  ADR-0007 note.
- **D7 (proposed engineering resolution):** write an explicit Bidi tag into both defaults.
  The initial theme has no matching complex-script entry, so §9 tests the expected
  `None` result and the tag serialization independently.

- **D8:** keep basic headings as standalone paragraph styles or include their matched
  linked character styles? Word emitted pairs in §11.2. Check whether Word preserves
  the standalone representation in W4 before selecting the final small style set.

- **D9 (proposed engineering decision):** retain the repository's Calibri theme generation,
  leaving Aptos for a later option. Validate the theme's direct color fallbacks.


## Recorded owner decisions (2026-12-01)

- **R1-M1 / D2 / D3:** Language options write tags only. Paper controls dimensions,
  margins and columns. A4 and the Japanese default language use the Japanese-UI
  reference. Fixed layout, including grid, tab stop, character spacing, document
  defaults, headings and TableNormal properties, comes from B-ja-A4 or the matching
  style-use copy as specified in §2.2. Values remain pending.
- **R1-M2:** The table smoke test uses a test-only seeded table and existing editing APIs.
- **D1:** Include Heading 1–3.

## Evidence pending

The interactive VM supplied preliminary Word evidence in §11.1 and §11.2. The probe used a new process
and a document window verified against that process. Its task and scratch files were removed,
and the pre-existing Word process was left running.

- **M1 and M3** still require the saved reference blanks B-ja-A4 and B-en-Letter to
  fill and compare the selected preset values. Optional B-en-A4 can supplement the direct
  A4 observation in §11.1.
- **M2** still needs saved-blank and Japanese style-use comparison. §11.2 supplies preliminary English-UI style values.
- **W1–W7** Word manual checks.
- **L1/L2** LibreOffice CI.
- The XSD validation run (§8).
- The ECMA section for `TableNormal`'s `w:default` role.

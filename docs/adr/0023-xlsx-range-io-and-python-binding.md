# ADR-0023: xlsx range reads and writes at workbook scope, and the Python binding policy

- Status: **Accepted** (revision 8; Opus review rounds 1–5, owner decisions 2026-11-30)
- Date: 2026-11-27 (accepted 2026-11-30)
- Repository baseline: `213e27a` (main after PR #170)
- Depends on:
  - [ADR-0001](0001-lossless-round-trip-architecture.md): Layer 1–3, T1/T1b/T2, `Err` ⇒
    byte-identical output, fail closed.
  - [ADR-0003](0003-xlsx-phase1-formula-and-calc-state.md): the census and its edit block
    (§1), cache invalidation of dependents and `fullCalcOnLoad`, plan → validate → apply with
    poisoning (§3.1), the shared-formula hand-off (§4.2), the array/spill guards (§5), the
    P5-pre batch `write_cells`.
  - [ADR-0006](0006-xlsx-phase2-shared-strings-and-styles.md): the shared-string table and
    the style registry (number formats, `EnsureDate`).
  - [ADR-0009](0009-xlsx-phase3-sheet-operations.md): sheet lookup by name and position.
  - [ADR-0014](0014-xlsx-phase4-range-features.md) §3: merged ranges; writes to the anchor are
    allowed, writes to other cells refused.
  - [ADR-0018](0018-xlsx-phase7-structural-edits.md): structural edits exposed by the binding;
    G2 `copy_sheet` (out of scope here).
  - **ADR-0021** (browser XLSX APIs) and **ADR-0022** (Rust worksheet projection),
    both Proposed; their Rust work has landed on `main` (PR #170). This ADR reuses their Rust
    API names and follows their rules: Rust owns parsing, edit guards, formula-cache policy
    and serialization; adapters own API shape and value projection; native and Wasm entry
    points share classifiers and guards; an incomplete classification fails closed; never
    invent cached results; native poisoning is not rollback.
  - [ADR-0024](0024-xlsx-edit-journal.md) (Accepted): the Edit Journal. Range batches are
    journal-op batches (§4.1 multi-op calls, validated per §4.5); unchanged-cell skipping is
    R1/R2 (§7.1); reads in a session go through the View in normalized mode (§6.1); rollback
    is `truncate(seq)` (§10.3) with save-during-transaction refused (Q5 (A)); the J1/J2/J3
    delivery order gates the units below. Owner decision Q4 required this rewrite before
    round 2 (revision 3).
- Roadmap: [`docs/roadmap/xlsx.md`](../roadmap/xlsx.md) (no phase number: this is an API
  layer over Phase0–Phase7, not a new format phase).
- Review: [round 1](0023-opus-review-round1.md) (not converged: M1–M9, m1–m13); [round 2](0023-opus-review-round2.md) (not converged: M1, m1–m4); [round 3](0023-opus-review-round3.md) (not converged: M1, M2, m1–m3); [round 4](0023-opus-review-round4.md) (not converged: M1, m1); [round 5](0023-opus-review-round5.md) (converged: yes; m1, n1 answered in revision 6). Revisions 6–7 were checked before acceptance (documentation of m1/n1 and the `InvalidArgument { cell }` shape): no new Blocker or Major, so no round 6.

## Revision history

- **Revision 1**: initial draft.
- **Revision 2** (review round 1: M1–M9, m1–m13). Each fix is in its section; the mapping is
  in "Review response" at the end.
  - **M1:** a transaction has an owner thread; other threads' calls on the handle wait (GIL
    released) until it ends, so a rollback can only discard the owner's own edits (§11.2).
  - **M2:** exception categories are keyed by `(crate, kind)`; core `Io` maps to `OSError`
    subclasses; U1 audits caller-input errors raised as `Malformed`/`InvalidValue` (§8,
    §11.3).
  - **M3:** `clear_range` and the skip-unchanged batch clear or replace a **whole** shared
    group in one plan (multi-row), and still refuse a partial group (§6.3).
  - **M4:** in Python, `None` means "leave this coordinate unchanged"; clearing needs the
    `ooxml_rs.CLEAR` sentinel or `clear()`. `write_range` skips values equal to what the
    cell already reads as, so a read → modify → write round trip changes only edited cells
    (§6.2, §11.4).
  - **M5:** `RangeCell` always records formula presence, `cm`, `vm` and storage; classification
    runs on `RangeRead` and returns the blocking error when roles are incomplete (§5.1, §9).
  - **M6:** `CellRole` is a struct with independent merge and formula roles (§5.1).
  - **M7:** name resolution is a new small resolver sharing only the fold and the parsed
    expression with the precedents analysis; `AmbiguousName` is distinct; names with an
    invalid `localSheetId` make a match ambiguous (fail closed) (§7).
  - **M8:** a number format is classified as date, time, date-time or elapsed (`DateKind`);
    reads and writes follow the kind; elapsed formats read as durations (§5.2, §6.1).
  - **M9:** decided (no longer Q3): the binding is a separate Cargo workspace under
    `bindings/python/`, outside `crates/*`, with its own CI job; the root workspace and the
    AGENTS.md commands are unchanged (§10).
  - Minor fixes m1–m13 in their sections.
- **Revision 3** (review round 2: M1, m1–m4; owner decision Q4, ADR-0024 §13.4).
  - **M1:** rebuilt on the Edit Journal: §6.2/§6.3 batches are journal-op batches
    (multi-op calls); unchanged-cell dropping shares C1's per-target report with R1
    (no bespoke comparison); reads in a session go through the View in normalized mode
    (§5); `fork()` transactions become `truncate(seq)` with Q5 (A) (§11.2); Delivery
    re-sequenced after the J series.
  - **m1:** multi-group plans: the clearing set holds several groups; replaced-group
    detection stays in the C1 plan machinery shared with the journal append path.
  - **m2:** the read cell struct is named `RangeCell` (`streaming::ReadCell` already exists).
  - **m3:** `CLEAR` and `clear()` map to `ClearValue`, which never creates blank cells.
  - **m4:** baseline, sequencing and U5 ownership updated (ADR-0021 has landed).
- **Revision 4** (review round 3: M1, M2, m1–m3).
  - **M1:** the drop predicate is a reads-only state-equality extracted from C1's §4.4
    core and shared with R1 (not C1's post-validation report, which cannot see past the
    guards); the F13 relation is stated (no divergence: the sequential twin drops
    identically). `write_changed_cells`/`clear_range` exist on both `Workbook` (sequential
    twin, part A) and `Journal`.
  - **M2:** `formulas="formula"` returns `ooxml_rs.Formula` objects (round-trippable; Q8
    already requires explicit `Formula()` for writing); value-mode writes back against a
    formula cell drop on cache equality (a 0023-specific rule, sequential twin identical);
    identical formula writes drop via the shared report (revision 5: replaced by
    effective-formula equality). Oracle 3 pins formula preservation.
  - **m1:** `clear_range` uses `ClearValue`; U2 adds the missing `CellCall` payloads with
    sequential references into oracle 1.
  - **m2:** cross-reference fixed to ADR-0024 §10.3. **m3:** Sources updated.
- **Revision 5** (review round 4: M1, m1).
  - **M1:** identical-`Formula` dropping uses a 0023-specific effective-formula equality
    (shared member = translated master text, array anchor = own text; kind and storage
    attributes not compared since writes lack them), explicitly not shared with R1 (which
    deliberately applies a member's own text). Unverifiable members never drop.
  - **m1:** in a session the drop predicate reads the normalized View (pending strips read
    cacheless), so it agrees with the sequential twin; oracle 3 pins the stale-cache case.
- **Revision 6** (review round 5: m1, n1).
  - **m1:** stale-cache write-back after an earlier input edit replaces the formula (intended);
    documented with workarounds in §6.2 and §11.4.
  - **n1:** superseded "shared report" wordings annotated.
- **Revision 7** (U1 implementation feedback, Opus consult 01a21c66): `InvalidArgument`
  carries the cell (`{ cell: Option<String>, message }`) so cell-level caller errors keep
  their cell; `None` for batch-level ones. xlsx `InvalidValue` stays the file-decoding
  error (oracle 11 unchanged).
- **Revision 8** (acceptance, 2026-11-30): owner decisions on Q1, Q2, Q4, Q6, Q8–Q12
  recorded (all as proposed except Q10: `defined_name_nodes` is deprecated now); §7 updated
  for Q10; post-acceptance notes for the landed units U1 (#171), U6 (#172), U7 (#173) and
  U9 (#174).

## Context

### Demand

The demand comes from PAD/UiPath migration (RPA tools) needing lossless, Office-free editing
that openpyxl/python-docx/python-pptx cannot give. Those tools run Excel, Word and PowerPoint
actions ("read range", "write range", "append", "get first free row", "read named cell",
"insert rows", "replace text", …). A migrated flow has to run without Office, and usually in
Python. openpyxl, the usual choice there, drops charts, drawings, form controls, x14
conditional formats and validations, and every formula's cached value
([`docs/roadmap/xlsx.md`](../roadmap/xlsx.md) §2). It also does not rewrite references when
rows or columns are inserted. ooxml-rs keeps unchanged parts as they are and already
rewrites references (ADR-0018 G1). It lacks two things, which this ADR adds:

1. **Owned, batch-shaped xlsx reads and writes at workbook scope.** Today a caller walks
   `Worksheet::cells()` and builds rows itself. There is no `used_range`, `read_range`,
   `first_free_row`, public defined-name struct, name resolution or stable error identifier.
   `Worksheet<'wb>` holds `&'wb mut Workbook`, and `CellRef<'a>`/`CellMut` borrow from it, so
   none of them can be held by a foreign-language object. A binding can hold only the
   `Workbook`.
2. **A Python binding.** The repository has no PyO3 or maturin configuration.

### What exists already, and what is pending

Read on current `main` (`213e27a`, post-#170). The ADR-0021/0022 Rust work has landed, so
the right column names shipped APIs:

| Need | Pre-existing | Landed in PR #170 |
|---|---|---|
| Batch write | `Worksheet::write_cells(&[(CellIndex, CellWrite)])`, all or nothing; `CellWrite::{Number, String, Formula, RemoveFormula}` | adds `CellWrite::{IsoDate, Error, Bool, Clear, FormulaWithResult}` and `write_cells_with_styles`; `clear_shared_formula_row` (one-row groups, `ClearingFormulaGroup::Shared`) |
| Single date write | `CellMut::set_datetime(ExcelDateTime)` (serial in the workbook's system, `EnsureDate` style rule) | `CellMut::set_iso_date` (`t="d"`) |
| Extent | — | `Worksheet::declared_range`, `declared_bound`, `stored_extent` |
| Classification | — | `CellRef::has_complex_value`, `has_non_scalar_content`, `ordinary_formula`, `shared_string_index`; `Worksheet::non_scalar_ranges`, `formula_result_ranges`, `array_formulas`, `shared_formula_at`, `translate_shared_formula`, `is_date_style`, `row_numbers`, `cells_before_row` |
| Defined names | private `sheet_ops::defined_names` | `Workbook::defined_name_nodes` (returns `RawNode`), `global_defined_names`, `global_defined_name_formulas`, `set_defined_name(s)` (scope `Option<u32>`), `set_global_defined_name(s)` |
| Sheets | `worksheet_by_name` (exact, then unique case-insensitive), `worksheet_by_index` (position in `<sheets>`), `sheet_names` | `worksheet_names`, `worksheet_identities` |
| Recovery | `Error::Poisoned`, `Workbook::edit_refusal` | `Workbook::fork`, `Package::fork`, `Package::generation` |
| Scalar classifier and batch I/O | — | **Wasm-private** in `ooxml-xlsx-wasm`: `classify_sheet`, `classify_cell`, `classify_scalar_value`, `classified_value`, `check_excel_edit`, `scalar_cell_write`, `unsupported`, the generation-keyed `scalar_read_ranges` cache; batch functions `sparse_cells`, `csv_scalar_cells`, `write_scalar_batch`, `write_excel_scalar_batch`, `defined_names`; errors reach JS as `to_string()` and adapter codes (`INVALID_VALUE`, `CELL_EDIT_REFUSED`, …) |

So about half of the request is pending in the ADR-0021 work. This ADR **must not** add
parallel APIs. It adds only what is missing, and it lifts the Wasm-private classifier into
`ooxml-xlsx` so that the Wasm adapter and the Python binding use one classifier (ADR-0021,
"Rust changes and transaction choice").

### Thread-safety, checked

A compile check (a throwaway crate outside the repository, asserting `T: Send` and `T: Sync`)
against `main` and against the ADR-0021 working tree gives the same result (review round 1
repeated it on `main`, adding `Mutex<Workbook>: Send + Sync`):

| Type | `Send` | `Sync` | Why |
|---|---|---|---|
| `ooxml_xlsx::Workbook` | yes | **no** | `graph::Graph::everything_closure: std::cell::OnceCell<Dependents>` |
| `ooxml_docx::Document` | yes | yes | — |
| `ooxml_pptx::Presentation` | yes | yes | — |
| `ooxml_xlsx::Error` | yes | yes | — |

No `Rc`, `RefCell` field or raw pointer is held by these types.

## Decision

### 1. Scope

In scope:

- **R (Rust, `ooxml-xlsx`, plus `kind()` in every format crate):** workbook-scoped batch
  reads and writes taking the sheet as an argument (§2–§6), defined names (§7), a stable
  error identifier (§8), and the lift of the Wasm-private classifier (§9).
- **P (Python):** the binding policy and the minimal API (§10–§12).

Out of scope, with pointers (§13): docx replace options and bookmarks, pptx text boxes and
pictures, `copy_sheet`, display-text rendering, sort/filter/find-and-replace/copy-paste.

Unchanged: every existing guard and refusal. Refusals (incomplete census, writes into merge
non-anchor cells, array/spill cells, rich-value cells, table headers, protected sheets, a
partial shared group, …) stay errors; `Err` ⇒ byte-identical; nothing here invents a cached
formula result.

### 2. Addressing: `SheetRef`, `Workbook::worksheet`, coordinates

```rust
pub enum SheetRef<'a> {
    /// Exact match first, then a unique case-insensitive match: the rules of
    /// `Workbook::worksheet_by_name` (Excel compares sheet names case-insensitively).
    Name(&'a str),
    /// 0-based position in `<sheets>` (hidden sheets, chartsheets, macro and
    /// dialog sheets counted), as `Workbook::worksheet_by_index` and `sheet_names()`.
    Index(usize),
}

impl Workbook {
    /// The one public entry from a `SheetRef` to a `Worksheet` (m7).
    pub fn worksheet_ref(&mut self, sheet: SheetRef<'_>) -> Result<Worksheet<'_>>;
}
```

(`worksheet_ref`, because `Workbook::worksheet()` already names the first visible sheet.)
Errors: `NoSuchSheet` (absent, or two names folding alike), `NotAWorksheet`. Every
workbook-scoped method in this ADR resolves its sheet through `worksheet_ref`, once, and then
delegates to the `Worksheet` method of the same name; the binding reaches the ADR-0018
`Worksheet` operations (`insert_rows`, …) the same way. **One matching rule for all native
entry points.** Journal calls resolve `SheetRef` to a `SheetId` at append; epochs absorb
renames within a session (revision 3). The Wasm `XlsxDocument::worksheet(name)` matches exactly. If that is
deliberate SheetJS/ExcelJS parity (U5 verifies it against the shipped adapter), the Wasm
adapter keeps an exact-match pre-check on its side and calls the shared Rust functions with
`SheetRef::Index`.

Rust coordinates stay 0-based `CellIndex`/`CellRange` (normalised top-left to bottom-right).
The Python binding converts (§11.4).

### 3. `used_range`

```rust
pub enum UsedRange { Values, Stored }
impl Worksheet<'_> { pub fn used_range(&self, mode: UsedRange) -> Result<Option<CellRange>>; }
impl Workbook     { pub fn used_range(&mut self, sheet: SheetRef<'_>, mode: UsedRange) -> Result<Option<CellRange>>; }
```

- **`Values`** (the default in the binding): the bounding box of every stored cell that
  **has content**, widened by every merged range whose anchor has content (m2). A cell has
  content when it has an `f` element, or when its value is not empty. This is the same
  "present" rule as the ADR-0021 row enumeration (`formula().is_some() || value != Empty`),
  so the two agree. An empty string is content (an explicit `t="s"`/`t="inlineStr"`/`t="str"`
  value); a style-only `<c r="B2" s="3"/>` is not. A formula with no cached value is content.
  A cell whose value cannot be decoded is an error (`InvalidValue`), not silently skipped.
- **`Stored`**: exactly `Worksheet::stored_extent()` as implemented (m1): **rows** from the
  first to the last `row` element (with or without cells), **columns** from stored cells only
  (styled-empty ones included); `None` when the sheet stores no cell at all, even if it has
  `row` elements. It is the nearest file-level equivalent of Excel's `UsedRange`, which
  includes formatted cells *(u)*.
- **`declared_bound`/`declared_range` are never used as the answer.** `dimension/@ref` is
  writer-maintained metadata: many writers emit `A1` whatever the data is. The doc comments
  of all four functions state the differences in one table.
- `None` when nothing qualifies. The box does not start at A1 unless content does.
- Cost (m6): one pass over the row/cell index. "Has content" is decided by a `pub(crate)`
  check that reads `t`, the presence of `v`/`is`/`f`, and for `t="s"` the item **length**
  through the shared-string item index (`shared_string_items`), without cloning the string
  that `CellRef::value()` would return.
- In a journal session the same functions run over the shadow with the View's normalized
  masking (§5 framing): `Values`-mode content checks test content, not caches, so pending
  strips do not change the answer.

### 4. `first_free_row`

```rust
impl Worksheet<'_> { pub fn first_free_row(&self, column: Option<u32>, mode: UsedRange) -> Result<Option<u32>>; }
impl Workbook     { pub fn first_free_row(&mut self, sheet: SheetRef<'_>, column: Option<u32>, mode: UsedRange) -> Result<Option<u32>>; }
```

- `column: None`: one past the last row of `used_range(mode)` (which, for `Values`, already
  includes merges with content, m2); `0` for an empty sheet.
- `column: Some(c)`: one past the last row that has a cell with content (per `mode`) in
  column `c`, or that is covered by a merge with content spanning column `c`; `0` when there
  is none. Not the first gap: rows below a gap are never overwritten by an append.
- `None` when that row would be past row 1,048,576 (the sheet is full). No error: the caller
  decides.

PAD's "Get first free row/column" is documented as relative to the used range; whether PAD
counts format-only cells is unverified *(u)* (Q6).

### 5. `read_range`

#### 5.1 API

```rust
pub struct ReadOptions {
    pub dates: DateRead,       // Typed (default) | Serial
    pub formulas: FormulaRead, // Omit (default) | Text
    pub max_cells: u64,        // default 1_000_000 (Q9, m4)
}

#[non_exhaustive]
pub struct RangeRead {
    pub range: CellRange,              // the range read (normalised)
    pub width: u32,                    // range columns
    pub cells: Vec<RangeCell>,          // row-major, len = rows × width, one per coordinate
    pub roles_incomplete: Option<&'static str>, // Some(kind) when the census or merge scan is incomplete (§5.6, m10)
}

#[non_exhaustive]
pub struct RangeCell {
    pub value: ReadValue,
    pub formula: FormulaText,    // §5.3
    pub role: CellRole,
    pub stored: bool,            // a `c` element exists at this coordinate
    pub has_formula: bool,       // the cell has an `f` element — always set, also with FormulaRead::Omit (M5)
    pub cell_metadata: bool,     // the cell carries `cm` (M5)
    pub rich_value: bool,        // the cell carries `vm` (e.g. an image in a cell)
    pub rich_text: bool,         // value came from a rich shared or inline string (runs)
    pub date_kind: Option<DateKind>, // the number format's kind (§5.2); None = not a date/time format
    pub style: u32,              // `s`, 0 for an absent cell
}

pub enum ReadValue {
    Blank,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(String),            // "#DIV/0!", …
    DateTime(ExcelDateTime),  // DateRead::Typed, DateKind::{Date, DateTime}, or Time with a serial ≥ 1
    Time(ExcelDateTime),      // DateRead::Typed, DateKind::Time, serial in [0, 1): time-only value
    Duration(f64),            // DateRead::Typed, DateKind::Elapsed: days, may exceed 1
}

pub enum FormulaText {
    None,                       // no formula, or FormulaRead::Omit
    Text(String),               // file form, no leading '='
    Unavailable(&'static str),  // has a formula whose text cannot be given (§5.3, m3)
}

#[non_exhaustive]
pub struct CellRole {           // M6: the two roles are independent and may both be set
    pub merge: Option<MergeRole>,
    pub formula: Option<FormulaRole>,
}
pub enum MergeRole { Anchor(CellRange), Member { anchor: CellIndex } }
pub enum FormulaRole {
    SharedMaster(CellRange),
    SharedMember { master: Option<CellIndex> },        // None: no verified master (ambiguous group, missing master)
    ArrayAnchor { range: CellRange, dynamic: bool, data_table: bool },
    ArrayMember { anchor: CellIndex },
}

impl Worksheet<'_> { pub fn read_range(&mut self, range: CellRange, opts: &ReadOptions) -> Result<RangeRead>; }
impl Workbook     { pub fn read_range(&mut self, sheet: SheetRef<'_>, range: CellRange, opts: &ReadOptions) -> Result<RangeRead>; }
```

- **Journal sessions read through the View in normalized mode** (ADR-0024 §6.1; revision
  3). The `Workbook`/`Worksheet` readers above are the sequential reference (ADR-0024 part
  A): U4 implements the read logic once over a shared read interface, and the session path
  runs it over the shadow with normalized masking — pending strips (R2) read cacheless and
  pending dimension growth applies. Native callers without a session use the direct methods
  and see sequential state; both paths share code, never duplicated logic.

`CellValue` keeps its meaning (`Date(String)` is the raw `t="d"` text). `ReadValue` is a new
owned projection; it does not add a variant to `CellValue`. `header` is **not** a Rust
parameter: splitting off the first row is a binding concern (§12), and Rust has no header
semantics to own.

`&mut self` because date classification goes through the style registry reads
(`Worksheet::is_date` takes `&mut self` today). The read does not change the package: no
dirty part, no registry activation (ADR-0006 m5), T1 holds after any number of reads.

A cell with both roles is reported with both: a merged anchor that is also a shared master
has `merge: Some(Anchor(..))` and `formula: Some(SharedMaster(..))`. No role takes priority
over the other; consumers (the classifier of §9, a caller's "fill merged") read the one they
need.

#### 5.2 Values and date kinds

**`DateKind`** (M8) is a new classifier next to `is_date_format`, in
`registry/format.rs`, applied to the cell's number format:

- `Elapsed`: a custom code whose first section has an `[h]`, `[m]` or `[s]` token (`[h]:mm:ss`,
  `[mm]:ss`), or built-in 46.
- `Date`: date tokens only (`y`, `d`, `m` read as month, era/locale date tokens), no time
  token; built-ins 14–17, and the East Asian date ids among 27–36 and 50–58.
- `Time`: time tokens only (`h`, `s`, `m` read as minutes after `h` or before `s`, `AM/PM`,
  `A/P`); built-ins 18–21, 45, 47, and the East Asian time ids among 27–36 and 50–58.
- `DateTime`: both; built-in 22.
- Tokens inside quotes, after `\`/`_`/`*`, and inside other `[...]` sections (colors,
  locales, conditions) are ignored, as in `is_date_format`. The built-in table for the
  locale-dependent ids 27–36 and 50–58 is written in U4 with its source (ECMA-376 Part 1
  §18.8.30 and the locale lists it references), each id tested.
- `is_date_format(x)` stays as it is and equals `date_kind(x).is_some_and(|k| k != Elapsed)`
  for built-ins, `date_kind(x).is_some()` for custom codes (the existing calamine rule, which
  counts `[h]` as a date); a unit test pins this relation so the two cannot drift.

| Stored cell | `value` with `DateRead::Typed` | with `Serial` |
|---|---|---|
| absent, or present without `v`/`is` (style-only) | `Blank` | `Blank` |
| number, `date_kind` `None` | `Number` | `Number` |
| number, `Date` or `DateTime` | `DateTime(from_serial(v, date1904))`; `Number` when `from_serial` is `None` (negative, beyond 9999-12-31, serial 60 in the 1900 system) | `Number` |
| number, `Time` | serial in `[0, 1)`: `Time` (time of day); serial ≥ 1: `DateTime` (the value carries a day part that the format hides; it is not dropped); negative or out of range: `Number` | `Number` |
| number, `Elapsed` | `Duration(v)` for finite `v ≥ 0`; `Number` otherwise | `Number` |
| `t="s"`, `t="inlineStr"`, `t="str"` | `Text` (rich runs concatenated, `_xHHHH_` decoded, phonetic runs excluded, as `CellRef::value()`); `rich_text` set for runs | same |
| `t="b"` | `Bool` | same |
| `t="e"` | `Error` | same |
| `t="d"` (ISO 8601) | date or date-time → `DateTime`; time-only → `Time`; parsed with the validator behind `set_iso_date` (lifted to a shared `pub(crate)` parser); unparsable → `Err(InvalidValue)` | `Number`: the serial of the parsed value in the workbook's system (time-only: the fraction); unparsable → `Err(InvalidValue)` |

- **1900/1904.** `date1904` is read once per call (`Workbook::date1904`). The 1900 system
  keeps Excel's false 1900-02-29 (serial 60 → `Number`). The binding never calls
  `set_date1904` (existing serials would change meaning).
- `date_kind` is reported for every cell (also with `Serial`), so a caller can apply its own
  rule.
- Precision: `from_serial` rounds to milliseconds.

#### 5.3 Formula cells: cached value and formula text, both explicit

- `value` is **always the cached result** stored in the file, decoded by the table above
  (`CellRef::value()` already returns the cache). A formula with no cache reads as `Blank`
  with `has_formula: true`. Nothing evaluates a formula and nothing synthesises a cache.
  After a formula write in the same session, the written cell and every dependent whose cache
  was stripped (ADR-0003) read as `Blank` until a spreadsheet application recalculates. In a
  journal session the same holds for **pending** strips, which normalized mode masks (R2
  restores them only at save).
- `formula` (with `FormulaRead::Text`) is the cell's **effective** formula text in file form
  (no leading `=`, future-function prefixes as stored), decided **per cell**, never failing
  the whole read (m3):
  - ordinary formula, shared master, array/data-table/dynamic-array anchor: `Text(its text)`;
  - shared member with a verified master (`Worksheet::shared_formula_at` is `Some`): the
    master's text translated to the member's position with
    `Worksheet::translate_shared_formula`; `Unavailable("untranslatable")` if translation
    returns `None`;
  - shared member without a verified master (`shared_formula_at` is `None`: ambiguous group,
    missing master): `Unavailable("no shared master")` — never the member's own empty `f`;
  - array/spill members: `None` (no formula of their own; `role.formula` names the anchor);
  - census blocked (§5.6): ordinary and anchor texts are still read from the cell's `f`;
    shared members are `Unavailable("census incomplete")`.
- `FormulaRead::Omit` skips text lookup and translation (the fast path for value reads);
  `has_formula` is still set from the presence of `f`.

The two fields let the binding offer both of today's Python conventions without a second
read (§12, Q1).

#### 5.4 Merged cells, spills, rich values

- Merge: the anchor has its own value and `MergeRole::Anchor(range)`; the other coordinates
  get `MergeRole::Member { anchor }` and whatever they store (normally `Blank`). Values are
  **not** copied into members; a caller that wants "fill merged" does it from `role.merge`.
- Arrays, data tables, dynamic-array spills: every coordinate of the declared range gets its
  formula role, **including coordinates with no stored cell** (ADR-0021: guard spans as
  ranges). The members' cached values are returned as stored.
- `vm` cells: the cached value as stored (often an error), `rich_value: true`.
- Roles come from `merged_ranges`, the census ranges (`array_formulas`) and
  `shared_formula_at`: the same sources as `non_scalar_ranges` and `formula_result_ranges`.

#### 5.5 Out of range and size

- A range beyond Excel's grid is `Err(OutOfRange)`. A range beyond the stored data is filled
  with blank, unstored, role-less entries: the output is dense, one entry per coordinate.
- An area larger than `max_cells` is `Err(RangeTooLarge { cells, limit })` (new variant),
  before any allocation. Whole-column and whole-row requests in the binding are clipped to
  `used_range(Stored)` before calling Rust (§12), never by Rust.
- Memory (m4): a `RangeCell` is about 100 bytes plus string heap; 1,000,000 coordinates are
  about 100 MB in Rust before Python objects (several times that once converted). Hence the
  default of 1,000,000 (Q9); a caller reading more sets `max_cells` explicitly or reads in
  row bands.

#### 5.6 Incomplete classification

Reads keep working when edits are blocked (ADR-0003 §1). If the census is blocked
(`FormulaScanFailed`, `UnknownCellMetadata`, …), or the merge scan is incomplete (the
`non_scalar_ranges` errors), values are still returned, roles that depend on the missing
information are left `None`, and `roles_incomplete` is `Some(kind)` naming the blocking
error's `kind()` (§8). Plain value reads (the binding's `read_range`) still return values,
because a read of cached values is still correct; the binding exposes the flag. **Every
classifying consumer fails closed on it** (§9): `RangeRead::scalar` and the guards return the
blocking error, as `classify_sheet` does today.

#### 5.7 Performance

- One pass over the stored rows intersecting the range (row index), one pass over each row's
  cells intersecting the columns; absent coordinates cost one default entry.
- Shared strings: resolved through the generation-keyed shared-string item index
  (`shared_string_items`, `pub(crate)`, from the ADR-0021 work) or the loaded table; no
  per-cell table parse, no part re-read (m6).
- `DateKind` is memoised per style index within one call.
- Roles are precomputed per call from the range lists, not looked up per cell in the census.
- Target (measured and published, not a CI gate at first, as ADR-0018 Q10): `read_range` of a
  1,000,000-cell used range with `Omit` and `Typed` costs at most the time of
  `Workbook::open` of the same file, and at most 2× a bare `cells()` + `value()` traversal.
  Benchmarks go into `ooxml-bench`.

### 6. Writes at workbook scope

#### 6.1 Date, time and duration writes

The ADR-0021 work adds `Clear`, `Bool`, `IsoDate`, `Error` and `FormulaWithResult`. This ADR
adds two variants and marks `CellWrite` `#[non_exhaustive]` (m10; `CellWrite` keeps growing):

```rust
/// The serial of `value` in the workbook's date system, with a number format of `kind`:
/// the cell's current format is kept when its `DateKind` equals `kind`; otherwise it
/// becomes the built-in for `kind`: Date → 14, Time → 21 (`h:mm:ss`), DateTime → 22
/// (`m/d/yyyy h:mm`, Q4). `kind = Elapsed` is `InvalidValue` (use `Duration`).
/// Errors: `DateOutOfRange` plus those of `Number`.
DateTime(ExcelDateTime, DateKind),
/// A duration in days (finite, ≥ 0), as a number with an `Elapsed` format: the current
/// format is kept when it is `Elapsed`, otherwise built-in 46 (`[h]:mm:ss`).
Duration(f64),
```

- Style changes go through the existing `StyleRequest` path (a generalised `EnsureDate` that
  takes the target kind); every other part of the style is kept. Same guards, same
  atomicity as the other variants.
- `CellMut::set_datetime` is **unchanged** (an Accepted behaviour: any date/time format is
  kept, otherwise 14). `DateTime(v, Date)` differs from it only when the current format is a
  time or date-time format (then `set_datetime` keeps it, `DateTime(v, Date)` sets 14); the
  doc comments say so.
- `IsoDate` stays for callers that want `t="d"` (ExcelJS/SheetJS `cellDates`). The binding
  writes Python temporal values with `DateTime`/`Duration` (§11.4): what Excel itself
  stores and what Excel 2007 reads.

#### 6.2 Workbook-scoped batches

```rust
impl Workbook {
    pub fn write_cells(&mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)]) -> Result<()>;
    pub fn write_cells_with_styles(&mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)], styles: &[Option<u32>]) -> Result<()>;
    pub fn write_changed_cells(&mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)]) -> Result<usize>;
    pub fn clear_range(&mut self, sheet: SheetRef<'_>, range: CellRange) -> Result<usize>;
}
impl Journal {
    /// Drops every write whose target already reads equal (below), then appends the rest
    /// as one multi-op journal call (§6.3 for shared groups). Returns how many cells were
    /// written.
    pub fn write_changed_cells(&mut self, sheet: SheetRef<'_>, writes: &[(CellIndex, CellWrite<'_>)]) -> Result<usize>;
    /// Clears the content of every stored cell with content in `range` (§6.3).
    pub fn clear_range(&mut self, sheet: SheetRef<'_>, range: CellRange) -> Result<usize>;
}
```

- `write_cells`/`write_cells_with_styles` resolve the sheet and delegate to the sequential
  `Worksheet` batch (ADR-0024 part A); same atomicity (every guard checked before apply),
  same `DuplicateCellWrite`/`SharedFormulaMaster` errors, no extent restriction (ADR-0021's
  "insert within the original range" rule is a SheetJS projection constraint, not a native
  one).
- `write_changed_cells`/`clear_range` exist twice (revision 4): the `Journal` methods
  append one multi-op journal call (ADR-0024 §4.1/§4.5), and the `Workbook` methods are
  their sequential twins (part A) running the same C1 plan without a log. Guards, atomicity,
  poison semantics and `truncate`/`Commit` behaviour come from the journal path; R1 then sees
  only changed cells, and its whole-call skip is a safety net, never the dropping mechanism.
- **"Reads equal"** (`write_changed_cells`, M4) is a **reads-only state-equality** evaluated
  per cell without planning: the §4.4 core (content with type and rich runs, or formula text
  with kind and every `f` attribute; `s`, with missing equal to `0`) extracted into one
  function shared with R1 — R1 calls it on validated plans (unchanged results), the pre-drop
  calls it on read state. Each write is resolved to its op first (§6.1, including
  DateKind-keeping), then compared; dropped when state-same, kept otherwise. This does not
  contradict F13: F13 forbids the generic skip hiding refusals the sequential path would
  raise (a divergence); here the drop is the API's defined semantics and the sequential twin
  drops identically, so journal and sequential agree cell for cell.
- A constant write against a formula cell drops when it equals the cell's **cached value**
  (same serial/value with the write's kind rules; revision 4, M2): dropping keeps formula
  and cache byte-identical, while applying would silently destroy the formula on a no-op
  round-trip. This rule is 0023-specific (R1's report lacks it); the sequential twin applies
  it identically. Note the two-step flow: values read, then an input edited (stripping the
  cache), then the old values written back — the stale cache no longer equals, so the write
  applies and replaces the formula. That is intended (the read is stale, not a no-op);
  callers round-tripping across edits re-read first or use `formulas="formula"` (§11.4). An explicit change still applies and replaces the formula, as the caller's
  edit.
- A formula write drops on **effective-formula equality** (revision 5, M1): the write's text
  against the cell's effective formula — a shared member's translated master text, an
  array/data-table/dynamic anchor's own text, anything else the stored text. Kind and storage
  attributes (`t`, `ref`, `si`) are not compared: writes do not carry them. This rule is
  0023-specific and explicitly **not** shared with R1, which deliberately applies a member's
  own text (ADR-0024 §7.1); the sequential twin applies it identically, so journal and
  sequential agree. A member whose text cannot be verified (ambiguous group, missing master)
  never drops: the write goes to the guards. Otherwise the write is the caller's edit and is
  never dropped. The comparison reads; it writes nothing and invents nothing.
- In a session the predicate reads the **normalized View** (revision 5, m1): pending strips
  read cacheless, exactly as §5 reads them, so the predicate agrees with the sequential twin
  (which strips eagerly). Writing back a stale cache therefore applies in both paths.
- The point of `write_changed_cells`: a read → modify → write-back of a region changes only
  the cells the caller changed; unchanged merge members, table headers and array members are
  dropped before any guard sees them, so they do not refuse the batch (M4). A changed value
  in a guarded cell still refuses the whole call, byte-identical.

#### 6.3 Clearing and overwriting shared formula groups (M3)

`write_cells` refuses two writes into one shared group in one batch
(`SharedFormulaMaster`: "another cell of shared group … is written in the same batch",
ADR-0003 §4.2). Excel saves filled-down formulas as shared groups, so clearing or
overwriting a computed column would always refuse. Decision:

- When the cells of a journal call (`clear_range`, `write_changed_cells`, and through them
  the binding's `clear`, `write_range`, `append_rows`) cover **every** member and the master
  of one shared group, the group is cleared or replaced **as a whole in the same C1 plan**:
  the existing `ClearingFormulaGroup::Shared` mechanism of `clear_shared_formula_row` is
  generalised from one-row groups to any group whose `range` is verified (no
  `ambiguous_group`, every member inside the range, master present), and from a single group
  per plan to a **clearing set holding several groups** (m1; a range call routinely spans
  more than one fill-down column). Replaced-group detection stays in the C1 plan machinery
  the journal append path already runs (`replaced_groups`), shared with the sequential
  implementation rather than reimplemented. No hand-off is planned for such a group; every
  other guard (merges, arrays, headers, protection, census) still applies; dependents'
  caches are stripped as for any write.
- A call that covers **part** of a group still refuses (`SharedFormulaMaster`), as today.
  Writing a partial group cell-by-cell through separate calls is unchanged (hand-off).
- `write_cells` itself keeps today's rule (no group-wide semantics behind a plain batch);
  only the two range-shaped operations opt in.

`clear_range` writes `CellWrite::ClearValue` (m1: on a stored cell identical to `Clear`,
and a journal op already) **only to stored cells with content** (§3) in the
range, in one call, and returns how many it cleared; it never creates blank cells. Styles are
kept. Merge members normally have no content and are skipped; a merge member that does store
content refuses with `MergedCell`. Any other guarded cell with content (array member, rich
value, table header, …) refuses the whole call, byte-identical.

### 7. Defined names

```rust
#[non_exhaustive]
pub struct DefinedName {
    pub name: String,            // as stored, including the `_xlnm.` prefix of built-in names
    pub formula: String,         // the element text, file form
    pub scope: NameScope,
    pub comment: Option<String>,
    pub hidden: bool,
    pub builtin: bool,           // `_xlnm.` prefix, ASCII case-insensitive
}
pub enum NameScope {
    Workbook,
    Sheet(u32),                  // `localSheetId`, as the setters' `Option<u32>` (m10)
    Invalid(String),             // a `localSheetId` that is not a valid sheet position, as stored
}

#[non_exhaustive]
pub enum ResolvedName {
    Range { sheet: usize, range: CellRange },
}

impl Workbook {
    pub fn defined_names(&mut self) -> Result<Vec<DefinedName>>;          // document order, all scopes
    pub fn resolve_defined_name(&mut self, name: &str, scope: Option<SheetRef<'_>>) -> Result<ResolvedName>;
}
```

- `defined_names()` replaces the hand extraction in the Wasm adapter and the private tuple
  `sheet_ops::defined_names`. The ADR-0021 `global_defined_names` stays; `defined_name_nodes`
  is `#[deprecated]` in favour of `defined_names` (Q10, decided 2026-11-30; the Wasm
  adapter stopped using it in U6). The setters (`set_defined_name(s)`) stay sequential-only for native use: there
  is no journal op for name writes (ADR-0024 Part B, P5, needs its own ADR), and a direct
  shadow edit would bypass the log, so the binding exposes reads only until P5 lands. The
  reads run over the shadow, which always holds current names.
- **Resolution (M7)** is a new, small function written for this API. It shares with
  `formula::precedents` only the case fold and the parsed expression of a name (`NameDef`'s
  expression); it does **not** reuse `Env::resolve`, whose conservative rules (a local name
  anywhere hides the global one when `own` is `None`; one invalid scope makes every
  same-folded name unresolvable; "ambiguous" and "absent" both `None`) serve dependency
  analysis, not lookup. The rules:
  1. Candidates are the names that fold equal to `name`.
  2. If any candidate has `NameScope::Invalid`, the lookup is
     `Err(AmbiguousName { name, reason: "invalid localSheetId" })`: Excel would repair the
     file, and which name it would keep is unknown (fail closed).
  3. With `scope: Some(s)`: the candidates local to `s`; if none, the global candidates.
     With `scope: None`: the global candidates only (a name local to some sheet does not
     hide the global one).
  4. Exactly one candidate in the chosen scope resolves; two (folding alike) are
     `Err(AmbiguousName { name, reason: "names fold alike" })`; none is
     `Err(NoSuchName(name))`.
- `ResolvedName::Range` is returned only when the name's text is **one sheet-qualified
  absolute area** (`Sheet1!$A$1:$B$3`, `'My sheet'!$C$5`) on a worksheet. A `$`-less row or
  column in a name is relative to the active cell, which a file-level API has no notion of.
  Everything else is `Err(NameNotARange { name, reason })` with `reason` one of
  `"constant"`, `"formula"`, `"multiple areas"`, `"relative reference"`,
  `"external reference"`, `"#REF!"`, `"3D reference"`, `"not a worksheet"`. No formula is
  evaluated (`OFFSET`/`INDEX` names are `"formula"`).
- Reading and writing a named cell is `resolve_defined_name` + `read_range` /
  `write_cells` (§12).

### 8. Stable error identifiers

`ooxml_core::Error` and each format crate's `Error` get:

```rust
impl Error {
    /// The variant name, e.g. "MergedCell". Stable: renaming a variant is a breaking change
    /// recorded in the owning ADR. In a format crate, `Core(e)` returns `e.kind()`.
    pub fn kind(&self) -> &'static str;
    /// The A1 cell the error is about, for variants that carry one (`cell` fields).
    pub fn cell(&self) -> Option<&str>;
}
```

- `kind()` is a plain `match` with no wildcard arm, so a new variant without a `kind` fails to
  compile inside its crate. A unit test builds one value of every variant constructible in
  tests and checks that the Debug output starts with `kind()`; for `Core(inner)` it checks the
  inner Debug output against `inner.kind()` (m5).
- `kind` strings are **not** unique across crates (`InvalidValue`, `InvalidXmlChar`,
  `MergedCell`, `NoStylesPart`, `NoSuchTable` exist in more than one, and xlsx
  `InvalidValue` is a decoding failure while docx `InvalidValue` is a caller-input error).
  Consumers key on `(crate, kind)`; a `Core` error is `("core", kind)` whatever crate wrapped
  it (M2). The crate is known from the handle type in a binding.
- **Audit (U1, M2):** every place that returns `Malformed` or `InvalidValue` for **caller
  input** rather than file content is listed in the U1 PR (known: `write_cells_with_styles`
  length mismatch, `set_shared_formula` range/result count mismatch, in the ADR-0021 work).
  Each is moved to a new caller-input variant `InvalidArgument { cell: Option<String>,
  message }` in its crate (`Some` for cell-level errors, so `cell()` keeps working; `None`
  for batch-level ones), or kept and listed as an exception in the binding table with the
  reason. `Malformed` then
  means "the file", which the binding maps to `MalformedFileError`.
- ADR-0021/0022 adapters keep their own error-code vocabulary (`INVALID_VALUE`,
  `CELL_EDIT_REFUSED`, `WORKSHEET_READ_REFUSED`, `INVALID_INPUT`, …); if they want the Rust
  kind, each adapter keeps its own mapping table from `(crate, kind)` (m5). Nothing here
  changes those codes.
- New xlsx variants in this ADR: `RangeTooLarge { cells, limit }`, `NoSuchName(String)`,
  `AmbiguousName { name, reason: &'static str }`, `NameNotARange { name, reason: &'static str }`,
  `NonScalarCell { cell, reason: &'static str }` (§9), `InvalidArgument { cell, message }`
  (audit, revision 7: `cell` is `Option<String>`).
  Each gets the `Err ⇒ byte-identical` test where an edit raises it.

### 9. Lifting the classifier (shared by Wasm and Python)

The Wasm-private scalar classifier becomes public in `ooxml-xlsx`, defined over `RangeRead`
so that there is one enumeration and one set of guards, and so that it **fails closed** (M5):

```rust
pub struct ScalarOptions { pub allow_error: bool, pub dates: ScalarDates, pub allow_merge_anchor: bool }

impl RangeRead {
    /// `classify_scalar_value` for the cell at `index`. Err(blocking error) when
    /// `roles_incomplete` is set: no scalar is returned from an incomplete classification.
    pub fn scalar(&self, index: usize, opts: &ScalarOptions) -> Result<Option<CellValue>>;
}
impl Worksheet<'_> {
    pub fn scalar_guards(&self) -> Result<Vec<CellRange>>;   // classify_sheet: fails closed on a blocked census
    pub fn read_scalar(&mut self, at: CellIndex, opts: &ScalarOptions) -> Result<Option<CellValue>>;
}
```

- `RangeRead::scalar` returns `Ok(None)` (not scalar) for a cell whose `has_formula`,
  `cell_metadata`, `rich_value` or `rich_text` is set, that has any `role.formula`, that is a
  merge member, or a merge anchor unless `allow_merge_anchor`; an error value unless
  `allow_error`; a non-finite number; a date-formatted number or a `t="d"` value under
  `ScalarDates::Unsupported`; otherwise `Ok(Some(value))`. The phonetic rule of
  `has_complex_value` is carried by `rich_text` (phonetic runs alone do not set it). These are
  exactly the inputs `classify_scalar_value`/`has_complex_value` read today; the fields exist
  in `RangeCell` whatever `ReadOptions` says, so a read with `FormulaRead::Omit` still
  classifies a formula cell as non-scalar.
- With `roles_incomplete` set, `scalar` returns the blocking error for every index, as
  `classify_sheet` does today via `non_scalar_ranges`. `RangeCell` has no public classifier of
  its own (a lone cell does not know whether its range's roles are complete).
- `allow_merge_anchor` excludes the anchor's merge **by range equality**, not by the position
  of the merge in `non_scalar_ranges` (the Wasm `classify_cell` removes by index, relying on
  `merged_ranges` coming first).
- `scalar_guards`/`read_scalar` keep the Wasm adapter's per-generation cache: the guard ranges
  are cached in the `Workbook` keyed by `(sheet, Package::generation())`, as
  `scalar_read_ranges` does now, so a single-cell probe does not rebuild them (ADR-0022's
  latency gates).
- The "no editable scalar representation" refusal becomes `Error::NonScalarCell { cell,
  reason }` instead of `InvalidValue` with a message, so bindings can branch on `kind()`.
- **Ownership:** U5 (this ADR's implementer) moves the helpers now that PR #170 is on
  `main`, so that the Wasm crate is switched in the same PR and its browser tests prove
  parity. Acceptance includes: with a blocked census, `read_scalar` and `scalar_guards` return
  the same `Err` as the current Wasm path; a merged anchor that is also a shared master is
  non-scalar. Exact names may be adjusted in that PR and recorded in an implementation note
  here.

### 10. Python binding: crate, packaging, CI (M9: decided)

**Location and workspace.** The binding is a **separate Cargo workspace** at
`bindings/python/` (outside the `crates/*` glob), with its own `[workspace]` table and its own
committed `Cargo.lock`. The root `Cargo.toml` also lists it in `exclude = ["bindings/python"]`
so a future glob cannot pick it up. Consequences:

- `cargo test --workspace --all-features`, `cargo clippy --workspace …` and
  `cargo xtask codegen --check` at the root never build PyO3 and never need Python or
  libpython: the AGENTS.md done-definition commands and every existing CI job are unchanged.
- The binding cannot inherit `[workspace.package]`/`[workspace.dependencies]`; it states
  `edition = "2024"`, `rust-version = "1.99"` and its license itself, and depends on the
  format crates by `path = "../../crates/ooxml-…"`. A CI step checks that its
  `rust-version`/`edition` equal the root's.

**Crate.** `bindings/python/Cargo.toml`: package `ooxml-py`, `[lib] name = "_native"`,
`crate-type = ["cdylib"]`, `test = false`, `doctest = false` (no Rust-side tests that would
link libpython; behaviour is tested from Python). Dependencies: `ooxml-core`, `ooxml-xlsx`,
`ooxml-docx`, `ooxml-pptx` (path), `pyo3` (exact version pinned). Feature
`fault-injection = ["ooxml-xlsx/fault-injection"]`, used only by the CI test build (m8).

**Packaging.** `bindings/python/pyproject.toml` (maturin, version pinned): `module-name =
"ooxml_rs._native"`, `python-source = "python"`, `features = ["pyo3/extension-module",
"pyo3/abi3-py310"]` (m8). The pure-Python package `bindings/python/python/ooxml_rs/`
(`__init__.py`, exception hierarchy, `Formula`, `CellError`, `CLEAR`, `py.typed`, `.pyi`
stubs) re-exports `_native`. `extension-module` is enabled only from `pyproject.toml`, never
as a crate feature. Whether `datetime`/`timedelta` conversion is available under the abi3
limited API at the pinned PyO3 version is checked in U7; if not, the binding converts through
Python-level constructors (`datetime.datetime(...)`) and records that in the implementation
note (m8).

**CI layout.** A new job `python` in `.github/workflows/ci.yml`, **no path filter** (runs on
every push and PR, so a Rust change that breaks the binding fails CI):

```yaml
  python:
    name: Python binding (${{ matrix.os }})
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    defaults: { run: { working-directory: bindings/python } }
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@master
        with: { toolchain: "1.99", components: clippy }
      - uses: Swatinem/rust-cache@v2
        with: { workspaces: bindings/python }
      - uses: actions/setup-python@v5
        with: { python-version: "3.10" }          # the abi3 floor
      - run: python -m pip install -r requirements-ci.txt   # maturin, pytest: pinned
      - name: workspace metadata matches the root
        run: python -I ci/check_manifest.py ../../Cargo.toml Cargo.toml
      - run: cargo clippy --locked --all-targets --features fault-injection -- -D warnings
      - name: build wheels (release, and a fault-injection test build)
        run: |
          maturin build --locked --release -o dist
          maturin build --locked --release --features fault-injection -o dist-fi
      - name: test the release wheel in a fresh venv
        run: |
          python -m venv .venv-rel
          .venv-rel/bin/python -m pip install dist/*.whl pytest   # Scripts\ on Windows (shell: bash)
          .venv-rel/bin/python -I -m pytest tests -m "not fault_injection"
      - name: test the fault-injection wheel
        run: |
          python -m venv .venv-fi
          .venv-fi/bin/python -m pip install dist-fi/*.whl pytest
          .venv-fi/bin/python -I -m pytest tests -m fault_injection
```

(The venv paths differ on Windows; U7 writes the steps with `shell: bash` and a per-OS
`bin`/`Scripts` variable. clippy in this job needs Python, which `setup-python` provides.)
U7's acceptance includes the logs of this job passing on both runners, and of the unchanged
root `check` job. AGENTS.md's done-definition gains one line: a PR that touches
`bindings/python/`, or a crate it depends on, also needs the `python` job green (it runs on
every PR anyway; locally optional, as the python-pptx oracle is).

**Release.** Wheel publishing (PyPI name, macOS/aarch64 builds) is decided before the first
release (Q2); nothing is published by this ADR's PRs. Free-threaded CPython builds are not
targeted in the first release; the locking rule of §11.1 does not rely on the GIL, so they
can be added later.

The binding adds no parsing or editing logic of its own; any rule it needs is added in Rust
first.

### 11. Python binding: handles, threads, failures

#### 11.1 Handles and locking

- `Workbook`, `Document` and `Presentation` are `#[pyclass(frozen)]` wrappers around a
  `std::sync::Mutex<Slot<T>>` and a `std::sync::Condvar`, where `Slot<T>` holds the Rust
  value and the transaction state of §11.2. For xlsx, `T` is the `Journal` (revision 3):
  `open`/`from_bytes`/`new` open one, every §12 call appends journal ops, reads go through
  the View, and `save`/`to_bytes` commit. `Document` and `Presentation` have no journal and
  keep sequential values. `Mutex<Slot<T>>` is `Send + Sync` because each `T` is `Send`
  (Context), so the classes need **no `unsendable`** and work under a PyO3 version that
  requires `Sync` pyclasses. `unsendable` is rejected because a handle created on one thread
  would panic when touched from another, which RPA hosts with worker threads do.
- **The mutex is only ever locked, and the condvar only ever waited on, with the GIL
  released.** Every method does:
  1. with the GIL: convert Python arguments into owned Rust values (strings, write sources,
     coordinates); reject unsupported types with `TypeError`;
  2. release the GIL (`Python::allow_threads`, named `detach` in newer PyO3), lock, wait
     while another thread owns an open transaction (§11.2), run the Rust call, produce an
     **owned** result (`RangeRead`, `Vec<DefinedName>`, `Vec<u8>`, …), unlock;
  3. with the GIL: convert the owned result to Python objects.

  Never holding the GIL while blocked rules out the GIL/mutex deadlock. The closure captures
  `&Mutex<…>`/`&Condvar`, which are `Send`. This is why every Rust API in §3–§7 returns owned
  data.
- `open`, `from_bytes`, `save`, `to_bytes`, `read_range`, batch writes and structural edits
  all release the GIL. Calls on one handle are serialised; calls on different handles run in
  parallel.
- No Python object borrows into a handle: there is no `Worksheet`, `Cell` or docx `Match`
  object. Sheets are arguments (§11.4).
- `save(path)` calls `Workbook::save` / `Document::save` / `Presentation::save` directly
  (poison check, then the package's streaming write to a temporary file and rename, with the
  temporary file removed on failure), not `to_bytes` plus a second file write (m9).

#### 11.2 Failures, transactions, recovery

- **Refusals** (validation errors) leave the Rust object unchanged (`Err` ⇒ byte-identical
  across every crate). The binding raises and the handle stays usable. No staging is needed.
- **Poisoning** (`Error::Poisoned`: an apply step failed after validation, i.e. a bug;
  ADR-0003 §3.1) is **not** rollback (ADR-0021). Outside a transaction the handle stays
  poisoned: every later edit and save raises `PoisonedError` (Rust already refuses them), and
  the caller reopens from its last saved file.
- **Transactions (M1; revision 3: journal-based, ADR-0024 §10.3).**
  `with wb.transaction(): …` gives rollback to the state at entry.
  - Entry (GIL released): lock; wait on the condvar until no transaction is open; record
    `owner = std::thread::current().id()` and `entry = journal.current_seq()` — always a
    call boundary, since every call appends whole and entry happens between calls — in the
    slot; unlock. No fork, no snapshot.
  - While it is open, **only the owner thread** may use the handle. Every call from another
    thread waits on the condvar (GIL released) until the transaction ends. So no other
    thread's edit can be inside the transaction's span: a rollback discards only the owner's
    edits, and a commit contains only the owner's edits.
  - Exit without exception: clear the owner, `notify_all`. Exit with an exception:
    `journal.truncate(entry)` (replay- or fast-based per ADR-0024; structural ops truncate
    with `truncate_fast` only where ADR-0024 §10.3 allows), clear the owner, `notify_all`,
    re-raise.
  - `transaction()` on the owner thread while one is open is `RuntimeError` (no nesting). On
    another thread it waits, like any call.
  - The owner is an OS thread, so a transaction must be entered and exited on one thread
    (the context-manager protocol does this). A transaction left open (a generator never
    closed) blocks other threads; the docstring says so, and a handle's `__del__` does not
    try to recover it.
  - **Save inside a transaction is refused** (Q5 (A)): `save`/`to_bytes` return
    `TransactionOpen` while one is open. The caller exits first; there is no "commit on
    save".
  - Cost: no per-transaction copy; rollback replays or fast-truncates the span's ops.
    `Document` and `Presentation` have no poisoning and no transaction in this ADR.
- **Panics**: PyO3 turns a Rust panic into `PanicException`; the `std` mutex is then
  poisoned. Inside a transaction, on the owner thread, the binding recovers the guard
  (`PoisonError::into_inner`), truncates to the entry seq, clears the poison, releases
  ownership and re-raises. Outside a transaction the handle is dead: every later call raises
  `PoisonedError` with kind `("binding", "HandlePoisoned")`.
- The binding never retries, never falls back to a lossy path and never writes a partial
  file.

#### 11.3 Exceptions (M2)

- Hierarchy (pure Python, in `ooxml_rs`): `OoxmlError(Exception)` with attributes `crate`
  (`"core"`, `"xlsx"`, `"docx"`, `"pptx"` or `"binding"`), `kind` (the Rust `kind()` string,
  or a binding kind), `cell` (from `Error::cell()`, A1 or `None`), `sheet` (when the call had
  one) and the Rust `Display` text as the message.
- Category subclasses, chosen by a table in the binding keyed by **`(crate, kind)`**:
  - `RefusedError` — the edit was not made: e.g. xlsx `MergedCell`, `ArrayResultCell`,
    `ArrayAnchor`, `RichValueCell`, `TableHeaderCell`, `Protected`, `FormulaScanFailed`,
    `UnknownCellMetadata`, `IterativeCalculation`, `SharedFormulaMaster`, `NonScalarCell`,
    `StructureBlocked`; docx/pptx refusals likewise per crate.
  - `PoisonedError` — xlsx `Poisoned`, binding `HandlePoisoned`.
  - `NotFoundError(OoxmlError, KeyError)` — e.g. xlsx `NoSuchSheet`, `NoSuchName`,
    `NoSuchStyle`; docx/pptx `NoSuch…`.
  - `InvalidInputError(OoxmlError, ValueError)` — e.g. xlsx `InvalidReference`,
    `OutOfRange`, `InvalidNumber`, `StringTooLong`, `DateOutOfRange`, `DuplicateCellWrite`,
    `RangeTooLarge`, `NameNotARange`, `AmbiguousName`, `InvalidArgument`; docx
    `InvalidValue`.
  - `UnsupportedFileError` — core `EncryptedPackage`, `StrictNotSupported`, `DtdNotAllowed`.
  - `MalformedFileError` — e.g. xlsx `Malformed`, `MissingReference`, xlsx `InvalidValue`;
    core XML and package errors.
  - `OoxmlIOError(OoxmlError, OSError)` — core `Io`, carrying `errno`/`strerror`/`filename`
    from the `std::io::Error`; `OoxmlFileNotFoundError(OoxmlIOError, FileNotFoundError)` for
    `NotFound`, `OoxmlPermissionError(OoxmlIOError, PermissionError)` for
    `PermissionDenied`.
- A test enumerates every `(crate, kind)` (the list the `kind()` tests use, exported by a
  hidden `_native` function) and fails if one is missing from the table, so a new Rust
  variant cannot fall silently into the base class. Variant names are preserved verbatim in
  `kind`; there is **no** class per variant (about 300 variants across four crates would make
  the class list an API of its own).
- Python-side conversion failures raise the built-ins (`TypeError`, `ValueError`) before any
  Rust call.

#### 11.4 Value and coordinate mapping (xlsx)

- **Index conventions (m13), stated once in the module docstring:** rows and columns are
  **1-based** (openpyxl and the RPA tools count from 1) and A1 strings are accepted wherever
  a coordinate or range is; **sheets** are `str` (name, `SheetRef::Name` rules) or `int`
  (**0-based** position in `sheet_names()`, so `wb.sheet_names()[i]` and `sheet=i` agree).
  The mixed convention is deliberate: positions in Python lists are 0-based, spreadsheet
  coordinates 1-based.
- Read (`ReadValue` → Python): `Blank` → `None`; `Number` → `int` when integral and
  `|x| ≤ 2^53`, else `float`; `Text` → `str` (`""` stays `""`); `Bool` → `bool`; `Error` →
  `ooxml_rs.CellError` (a value object with `.code`, not an exception); `DateTime` →
  `datetime.datetime` (naive); `Time` → `datetime.time`; `Duration` → `datetime.timedelta`.
  A column with a `Time` format thus yields `time` for values below one day and `datetime`
  above (the value really has a day part), never `timedelta` (M8).
- Write (Python → `CellWrite`), checked in this order: `None` → **no write at that
  coordinate** (M4); `ooxml_rs.CLEAR` → `ClearValue` (m3: never creates a blank cell);
  `bool` → `Bool` (before `int`);
  `int`/`float` → `Number` (non-finite → `InvalidNumber` from Rust); `str` → `String`,
  **always text**, also when it starts with `=` (Q8); `ooxml_rs.Formula(text)` → `Formula`;
  `ooxml_rs.CellError(code)` → `Error`; `datetime.datetime` → `DateTime(v, DateTime)`;
  `datetime.date` → `DateTime(v, Date)`; `datetime.time` → `DateTime(v, Time)`;
  `datetime.timedelta` (≥ 0) → `Duration(days)`. tz-aware values → `ValueError`;
  microseconds are rounded to milliseconds. Anything else → `TypeError`.
- A value read and written back unchanged is dropped by `write_changed_cells` (§6.2), so
  `read_range` → edit → `write_range` changes only the edited cells, including on regions with
  merges, headers and formulas. Concretely: a constant written back against a formula cell
  with an equal cache is dropped (the formula survives); an identical `Formula` write is
  dropped by effective-formula equality; anything else applies (an explicit change replaces
  the formula). A `formulas="formula"` read returns `ooxml_rs.Formula` objects (below), so it
  round-trips; a `str` starting with `=` stays text and never resurrects a formula (Q8).
  A value-mode read held across an input edit goes stale: writing it back replaces formulas
  whose caches were stripped. Round-trip across edits with `formulas="formula"`, or re-read
  before writing back.

### 12. Python binding: minimal API (first release)

Signatures are indicative; the binding PRs record the final ones in an implementation note
here. A larger surface (formats, colors, widths, tables, images) is a follow-up binding ADR.

**`ooxml_rs.Workbook`**

| Method | Rust |
|---|---|
| `Workbook.open(path)`, `Workbook.from_bytes(b)`, `Workbook.new()` | journal `open`, `from_bytes`, `new` (§11.1) |
| `save(path)`, `to_bytes()` | journal `save`, `to_bytes` (§11.1); refused inside a transaction (Q5 (A)) |
| `sheet_names() -> list[str]`, `date1904` (read-only property) | `sheet_names`, `date1904` |
| `add_sheet(name, position=None)`, `rename_sheet(sheet, new)`, `delete_sheet(sheet)`, `move_sheet(sheet, to)` | structural journal ops (needs J2) |
| `used_range(sheet, mode="values") -> str \| None` | §3 |
| `first_free_row(sheet, column=None, mode="values") -> int \| None` | §4 |
| `read_range(sheet, ref, *, header=False, formulas="value", dates=True) -> list[list]` (or `(header, rows)`) | §5 |
| `read_cell(sheet, ref)`, `read_formula(sheet, ref) -> Formula \| None` | §5 on one cell (a `Formula` round-trips; a `str` would stay text per Q8) |
| `write_cells(sheet, [(ref, value), …])` | one journal call (every non-`None` value written) |
| `write_range(sheet, top_left, rows)` | `write_changed_cells` (§6.2, §6.3) |
| `append_rows(sheet, rows, start_column="A", key_column=None)` | `first_free_row` + `write_changed_cells`, under one lock |
| `clear(sheet, ref) -> int` | `clear_range` (§6.3) |
| `insert_rows` / `delete_rows` / `insert_cols` / `delete_cols(sheet, at, count)` | structural journal ops (needs J2) via `worksheet_ref` (report as a dict) |
| `defined_names() -> list[DefinedName]`, `resolve_name(name, scope=None) -> (sheet_name, ref)` | §7 (reads over the shadow). Name writes await ADR-0024 Part B (P5); `set_defined_name` stays sequential-only for native use. |
| `edit_refusal() -> tuple[str, str] \| None` | `edit_refusal()` → `(crate, kind)` |
| `transaction()` | §11.2 |

- `read_range`: `formulas="value"` returns cached values; `"formula"` returns
  `ooxml_rs.Formula` objects for formula cells with text (round-trippable: writing one back
  is a `Formula` write, dropped when identical), the value elsewhere, and raises
  `RefusedError` kind `("binding", "FormulaUnavailable")` for an `Unavailable` cell (naming
  the cell); `"both"` returns `(value, Formula-or-None)` pairs and never raises for
  `Unavailable` (formula `None`). Default: Q1. `Formula` has `.text` (no `=`) and
  `str()` renders `"=" + text` for display parity with openpyxl.
- `header=True` returns `(header, rows)`: the first row converted with `str()`, `None` → `""`,
  duplicates kept (a list, not a dict). Turning rows into a DataTable is the host's job.
- `ref` may be a whole column or row (`"A:C"`, `"3:5"`); the binding clips it to
  `used_range(sheet, "stored")` before calling Rust (§5.5). An empty sheet returns `[]`.
- `resolve_name(name, scope=None)` looks at **global names only**; pass `scope=sheet` for a
  sheet's local name (which wins over a global one there). Whether the host should search
  local names when no scope is given is the host's decision (Q11).
- Merge fill, empty-row trimming and display text are not options (display text: §13).

**`ooxml_rs.Document`**: `open`, `from_bytes`, `save`, `to_bytes`, `paragraph_texts()`,
`append_paragraph(text)`, and **`replace(needle, replacement, *, on_refused="refuse") -> int`**
(and `replace_many([(needle, replacement), …])`, applied in order under one lock) over
`Document::replace` with default `ReplaceOptions`. With `on_refused="skip"` the skipped
matches are returned as plain dicts. **No `Match` object is exposed**: matches carry
paragraph generations that a later edit invalidates (`StaleMatch`), which a Python caller
cannot manage safely. (`paragraph_texts`, `replace_many` and `slide_texts` are compositions
in the binding over existing Rust APIs.)

**`ooxml_rs.Presentation`**: `open`, `from_bytes`, `save`, `to_bytes`, `slide_texts()`,
`replace_all(pattern, replacement) -> int`, `add_slide(layout_index, at)`, `delete_slide`,
`move_slide`, `duplicate_slide`.

### 13. Out of scope, with pointers

| Item | Where |
|---|---|
| docx replace options (case-insensitive, whole word) and bookmark read/write | ADR-0007/ADR-0011 addendum, later; the binding's `replace` gains keyword options then |
| pptx text box and picture insertion | ADR-0012 §4.5 (deferred there) |
| `copy_sheet` | ADR-0018 G2 (§4, delivery P7d); exposed by the binding once implemented |
| Display text (number-format rendering) | a new ADR; the ADR-0021 SSF work is the starting point |
| Sort, filter application, find-and-replace, copy/paste, autofill, shifting cell deletes | new ADRs; the last one revisits ADR-0018's partial-shift exclusion |
| Formula evaluation, recalculation, macros, PDF, UI state (selection, active cell) | not file-level operations; the host keeps refusing them |

## Prerequisite and sequencing

The ADR-0021 Rust work has landed on `main` (PR #170); the prerequisite of revision 2 is
met. Revision 3 adds the Edit Journal prerequisite (owner decision Q4, ADR-0024 §13.4): the
range batches (§6.2/§6.3), the View reads (§5) and the binding transactions (§11.2) are
journal-based, so the units that implement them wait for the J series. Order:

1. **Now (no journal needed):** U1 (error identifiers), then U6 (defined-name reads and
   resolver; the setters stay sequential-only) and U7 (binding workspace, CI job, exceptions,
   docx/pptx I/O over the sequential APIs). U9 (Python docx/pptx API) after U7.
2. **After J1:** U2 (workbook-scoped writes; the §6.2/§6.3 batches append journal-op calls),
   U3 (extent, sequential plus View-normalized), U4 (range reads, sequential plus
   View-normalized) → U4b (range writes) and U5 (classifier lift plus the Wasm switch;
   needs U4, not the journal).
3. **After J2:** the binding's structural rows (§12) become available as journal ops; U8
   covers them.
4. **After J3 (`truncate`):** U8 (Python xlsx API with `transaction()`).
5. **J1 exit requirement (cross-ADR, for the J owner to confirm):** J1 publishes the
   `Journal` type with `open`/`new`/`from_bytes`, keyed-op append, the View (echo and
   normalized), `Commit`/save, and a `current_seq` accessor for transaction entry. Without
   these, step 2 cannot start.

## Test oracles

1. **No-op round trip.** For every xlsx fixture: open, `used_range` (both modes),
   `first_free_row`, `read_range` of the stored extent (all option combinations),
   `defined_names`, `resolve_defined_name` of every name. The `to_bytes` results before and
   after reading are byte-identical, and the saved archive matches the input by
   ADR-0001's Layer 1 criteria. Apply the same checks through the Python binding
   (`open` → baseline `to_bytes` → reads → `to_bytes`).
2. **Refusals are byte-identical.** Every new refusal and every existing refusal reached
   through the new workbook-scoped writes: a merge member with a changed value, an array
   member, an array anchor, a spill anchor and member, a `vm` cell, a table header, a
   protected sheet, an incomplete census, `DuplicateCellWrite`, **a range covering part of a
   shared group**, `clear_range` over a guarded cell, `DateTime(v, Elapsed)`. Each: `Err` of
   the expected `(crate, kind)` and `to_bytes` equal to the input, natively and through Python.
3. **Edit locality.** A batch through `Workbook::write_cells` gives the same bytes as through
   `Worksheet::write_cells` (T2 inherited). **Read → write-back:** `read_range` of a region
   containing merges, a table header, formulas, a fill-down shared column and blanks, then
   `write_range` of the same values with one cell changed: `Ok`, and the XML diff touches only
   that cell (plus the dependent-cache strips ADR-0003 requires). With `None` in place of
   values: no change at all (M4). A value-mode round-trip over formula cells keeps every
   formula whose cache still equals (M2); a formula-mode round-trip keeps every formula
   (identical `Formula` writes drop); changing one cache value replaces exactly that
   formula. A formula-mode round-trip keeps every formula, including over a fill-down shared
   column (whole and partial coverage: all drop, bytes identical) and an array anchor.
   A stale cache written back with pending strips applies in both paths (m1), twin-identical.
   The pre-drop predicate is the shared §4.4 state-equality — but the pre-drop is
   load-bearing, not an optimization: R1 only skips whole calls, so without it one changed
   cell would drag unchanged guarded cells through the guards and refuse the call.
4. **Dates.** 1900 and 1904 fixtures: serial 0, 1, 59, 60, 61, 2,958,465, a negative serial,
   a fractional serial with milliseconds; formats 14, 18–22, 45–47, `[h]:mm`, `[mm]:ss`,
   `h:mm AM/PM`, `yyyy-mm-dd hh:mm`, a locale-tagged date and an East Asian built-in id;
   `t="d"` dates, date-times and a time-only value; an unparsable `t="d"`. Expected
   `ReadValue`/`DateKind` per §5.2; a 25-hour `[h]:mm` value reads as `Duration`, not a date.
   Writes: Python `date`, `datetime`, `time` and `timedelta` written then read back equal
   (millisecond precision) in both systems, with the format kinds of §6.1 (a `time` is not
   shown as a date: format 21); serial 60 never becomes a date.
5. **Formula caches.** Cells with cached numbers, strings (`t="str"`), booleans, errors,
   dates and no cache; shared masters and members, an ambiguous shared group and a member
   without a master (`Unavailable`), array, data-table and dynamic-array anchors and members.
   Translated member texts are compared with expected values generated once by a spike with a
   pinned LibreOffice version and committed as a fixture (m11). After a formula write and
   after a value write with dependents, the written cell and stripped dependents read as
   `Blank` with `has_formula` as appropriate; no `v` is added anywhere (XML diff).
6. **Merged cells and overlapping roles.** Anchor value and role; members with and without
   stored cells; a merged anchor that is also a shared master, and a merge inside a spill
   range (both roles reported, M6); `first_free_row` with and without a column, with a merge
   whose anchor has content (m2); `clear_range` over a merge.
7. **Shared groups (M3).** `clear_range` and `write_range` over a full multi-row fill-down
   group succeed in one call, leave no orphan `f t="shared"` and strip dependents; over a
   partial group they refuse, byte-identical. A call spanning two full groups clears both
   (the clearing set, m1).
8. **Used range.** Style-only cells, rows without cells, a sheet with only empty `row`
   elements (`Stored` is `None`, m1), empty strings, a formula without a cache, a `dimension`
   of `A1` on a large sheet, a `dimension` larger than the data, data outside `dimension`.
9. **Defined names (M7).** Global and local names with the same text: `scope=None` resolves
   the global one, `scope=s` the local one; two names folding alike (`AmbiguousName`); an
   out-of-range `localSheetId` among same-folded names (`AmbiguousName`, "invalid
   localSheetId"); built-ins, hidden, comments, each `NameNotARange` reason.
10. **Classifier (M5).** With a blocked census, `RangeRead::scalar`, `read_scalar` and
    `scalar_guards` return the same error as the current Wasm path; a formula cell read with
    `FormulaRead::Omit` is non-scalar; a `cm` cell is non-scalar; the Wasm browser tests pass
    unchanged after U5.
11. **Errors (M2).** `kind()` covers every variant (exhaustive match + Debug test, including
    `Core`); the binding's category table covers every `(crate, kind)`; xlsx `InvalidValue`
    maps to `MalformedFileError` and docx `InvalidValue` to `InvalidInputError`; opening a
    missing path raises `FileNotFoundError`.
12. **Python threads and recovery (M1).** Two threads reading one handle while a third writes
    (serialised, no deadlock); `save` on one handle while another handle reads (parallel);
    thread B's `write_cells` issued while thread A's transaction is open completes only after
    A's transaction ends, and survives A's rollback; a second `transaction()` on A raises
    `RuntimeError`; a transaction rolled back after a refusal and after an injected apply
    failure (fault-injection wheel) leaves bytes equal to the state at entry (truncate to the
    entry seq); `save`/`to_bytes` inside a transaction is refused (Q5 (A)); a poisoned
    handle outside a transaction raises `PoisonedError` on edit and save.
13. **Mutation.** A deliberate mutation per unit (e.g. `used_range(Values)` counting
    style-only cells, a shared member returning its own empty `f`, `from_serial` called with
    `date1904 = false` on a 1904 workbook, `[h]` classified as `Time`, `None` mapped to
    `ClearValue`, a transaction that truncates to the wrong seq, `save` allowed inside a
    transaction, the binding locking with the GIL held) is caught by the tests.
14. **Performance.** §5.7's measurements in `ooxml-bench` (1,000,000-cell sheet; shared
    strings; a sheet with 10,000 distinct styles), published in the PR, not gated.

There is no Office in CI. PAD/UiPath behaviour this ADR relies on (used range with
format-only cells, first free row) is flagged *(u)* and checked by the owner manually.

## Delivery

One PR per unit.


- **U1 — error identifiers.** `kind()` and `cell()` on `ooxml_core::Error` and the
  xlsx/docx/pptx `Error`s, with the exhaustiveness tests; the caller-input audit and
  `InvalidArgument` (§8). No other behaviour change.
- **U2 — workbook-scoped writes.** `SheetRef`, `Workbook::worksheet_ref`,
  `Workbook::{write_cells, write_cells_with_styles}`, `CellWrite::{DateTime, Duration}` with
  `#[non_exhaustive]`, the `DateKind` classifier (shared with U4), oracles 2, 3 (first half)
  and the write half of 4. Adds the missing journal payloads (`IsoDate`, `FormulaWithResult`,
  `DateTime` with kind, `Duration`) to `CellCall` with sequential references drawn into
  oracle 1 (m1). After J1 (journal-op batches).
- **U3 — extent.** `UsedRange`, `used_range`, `first_free_row`, the four-way doc table
  (§3, §4), sequential plus View-normalized paths, oracles 6 (part), 8. After J1 (View).
- **U4 — range reads.** `ReadOptions`, `RangeRead`, `RangeCell`, `ReadValue`, `FormulaText`,
  `CellRole`, `read_range`, `RangeTooLarge`, the shared ISO-date parser, the `ooxml-bench`
  cases (§5), oracles 1, 4, 5, 6, 14. After J1 (View).
- **U4b — range writes.** `Journal::write_changed_cells`, `Journal::clear_range`, the C1
  per-target drop predicate shared with R1, the multi-group clearing set (§6.2, §6.3),
  oracles 3 (second half), 7. After U4 and J1.
- **U5 — classifier lift.** `ScalarOptions`, `RangeRead::scalar`,
  `Worksheet::scalar_guards`/`read_scalar` with the per-generation cache, `NonScalarCell`;
  the Wasm crate switched in the same PR (§9), oracle 10. After U4 (transitively after J1,
  but needs no journal API itself).
- **U6 — defined names.** `DefinedName`, `NameScope`, `defined_names`, `ResolvedName`,
  `resolve_defined_name`, `NoSuchName`, `AmbiguousName`, `NameNotARange` (§7), oracle 9.
- **U7 — binding workspace.** `bindings/python/` (Cargo workspace, `pyproject.toml`, Python
  package), root `exclude`, the CI job of §10, the exception hierarchy and `(crate, kind)`
  table, the handle/mutex/condvar/GIL rule, `open`/`from_bytes`/`new`/`save`/`to_bytes` and
  `sheet_names` for docx/pptx (sequential; xlsx sessions move to U8), the abi3 `datetime`
  check (§10, §11.1, §11.3), oracle 11. After U1.
- **U8 — Python xlsx API.** Journal sessions (`open`/`from_bytes`/`new`/`save`/`to_bytes`),
  the `Workbook` table of §12 over U2–U4b and U6, value mapping (§11.4), `transaction()`
  (§11.2), oracles 1–3, 12 through Python. After J3 (for `truncate`), U2–U4b, U6 and U7.
- **U9 — Python docx/pptx API.** `paragraph_texts`, `append_paragraph`, `replace`,
  `replace_many`, `slide_texts`, `replace_all` and the slide operations (§12).
- **U6b — Q10 deprecation** (revision 8). `#[deprecated(note = "use defined_names")]` on
  `Workbook::defined_name_nodes`, its doc pointing at `defined_names`; the `phase3_smoke.rs`
  callers move to `defined_names` or carry `#[expect(deprecated)]`. No behaviour change. Any
  time (no journal).

Order: U1 → (U6, U7, U9) any time after; U6b any time; (U2, U3, U4) after J1 → (U4b, U5); U8 after J3
(and J2 for its structural rows), U2–U4b, U6, U7.

## Alternatives considered

- **Bind `Worksheet` as a Python object** (holding `Py<Workbook>` and a sheet index).
  Rejected: every call re-borrows the workbook anyway, `Worksheet<'wb>` cannot be held across
  calls, and a second handle type doubles the locking cases. Workbook-scoped methods with a
  sheet argument are what the Wasm `XlsxDocument` already does.
- **Compose reads in Python from per-cell calls.** Rejected: one GIL round trip and one lock
  per cell; RPA workloads read whole sheets.
- **Return `CellValue` from `read_range`.** Rejected: no date typing (its `Date` is the raw
  `t="d"` text), no formula information and no roles; widening it would change an existing
  public type that the ADR-0021 adapters already project.
- **A single-valued `CellRole` with a priority order.** Rejected (M6): merges and formula
  groups are independent mechanisms; any priority drops information a consumer needs.
- **Python `None` → `Clear`** (openpyxl's assignment semantics). Rejected (M4): a read →
  write-back would refuse on every merge member and table header, and would create a blank
  `c` for every `None` coordinate. Clearing is explicit (`CLEAR`, `clear()`).
- **Reject batches touching a shared group** (keep today's rule for range operations).
  Rejected (M3): filled-down columns are the common case; the whole-group plan already exists
  for one-row groups.
- **Reuse `Env::resolve` for name lookup.** Rejected (M7): its rules are conservative for
  dependency analysis, not lookup.
- **`#[pyclass(unsendable)]`.** Rejected: panics when a handle crosses threads; `Workbook` is
  `Send`, so it is not needed.
- **Make `Workbook: Sync`** (replace the `OnceCell` with `OnceLock`) **and rely on PyO3's
  borrow flags.** Not needed: concurrent use would raise "already borrowed" instead of
  waiting, and transactions need an owner anyway.
- **A transaction that holds the mutex for its whole duration.** Rejected: the guard would
  have to live across Python code that re-enters the handle on the same thread (deadlock) and
  is not `Send`; the owner + condvar scheme gives the same isolation.
- **Per-call fork or byte-snapshot staging** (ADR-0021's ExcelJS path). Rejected as the
  default: refusals are already byte-identical without it; poisoning is a bug path; forking
  copies every parsed part and a byte snapshot re-serialises and reloads on each call, which
  RPA loops of single-cell writes cannot afford. Transactions use `truncate(seq)` instead
  (revision 3).
- **Workbook-hosted range batches and `fork()` transactions** (this ADR's revision 2
  design). Rejected by owner decision Q4 (ADR-0024 §13.4): it duplicates the journal's batch
  validation, no-op skipping and rollback. Revision 3 builds the batches on journal ops, the
  skipping on the C1 report shared with R1, and transactions on `truncate(seq)`.
- **One Python exception class per Rust variant.** Rejected: about 300 classes to keep stable;
  `(crate, kind)` keeps every name, categories give useful `except` clauses.
- **Evaluate formulas or synthesise caches on read.** Rejected: ADR-0003 and ADR-0021 forbid
  inventing results; formula evaluation is a roadmap non-goal.
- **Use `dimension/@ref` as the used range.** Rejected: writer-dependent and often `A1`.
- **The binding as a member of the root workspace** (`crates/ooxml-py`). Rejected (M9):
  `cargo test --workspace --all-features` would build PyO3 test binaries that link libpython,
  which the root CI job (no `setup-python`) and contributors' and agents' sandboxes may lack;
  the AGENTS.md done-definition would silently gain a Python requirement. A separate
  workspace with a dedicated, unfiltered CI job keeps the root commands unchanged and still
  tests the binding on every change.
- **A separate repository for the binding.** Rejected: version skew with the Rust crates, and
  a Rust change could break it unnoticed.

## Consequences

- Rust gains a small owned read/write layer used by both the Wasm adapters and the Python
  binding; the Wasm-private classifier stops being private, fails closed in its public form,
  and its refusal gets a kind.
- `DateKind` makes date typing explicit; elapsed formats stop reading as dates in this API
  (the older `is_date`/`is_date_format` keep their rule for existing callers).
- Every format crate's error variant names become a stable public contract, consumed as
  `(crate, kind)`; caller-input errors get `InvalidArgument` where they used `Malformed`.
- The xlsx range units wait for the J series (revision 3): U2–U5 need J1's public `Journal`
  and View, U8 needs J2/J3; until then only U1, U6, U7 and U9 can land.
- Range-shaped writes can clear or replace whole shared groups; partial groups still refuse.
- The root workspace and its CI job are unchanged; a second Cargo workspace and a two-OS
  Python CI job are added, with a second `Cargo.lock` to keep current.
- Python callers get lossless editing with explicit, documented read semantics that differ
  from openpyxl's in known places: cached values instead of formula text (unless asked),
  dates typed by number-format kind, `None` meaning "unchanged", refusals raised instead of
  silent writes. Migrated flows have to handle `RefusedError`; the refusal rate on real files
  is the main operational risk, measured by oracle 1–2 runs over the corpus.
- A refused or poisoned edit never produces a file; rollback is available per block at the
  cost of one fork, and blocks other threads on that handle while open.

## Open questions for the project owner

Decided by the owner on 2026-11-30 (revision 8). Each question keeps its original text;
the decision follows it. (Revision 1's Q3, workspace layout,
is decided in §10; its Q7, who implements, belongs in the implementation PRs, not here.)

- **Q1. Default formula read mode in Python.** Proposed: `formulas="value"` (cached values,
  as PAD/UiPath "read range" return values). openpyxl hosts today get formula text
  (`data_only=False`); they pass `formulas="formula"`.
  **Decided: as proposed** (`formulas="value"`).
- **Q2. Python versions, platforms, distribution.** Proposed: abi3, CPython ≥ 3.10; CI wheels
  for Linux x86_64 and Windows x86_64; PyPI name and publishing (and macOS/aarch64) decided
  before the first release, not in these PRs.
  **Decided: as proposed** (U7 already builds abi3-py310 wheels on ubuntu and windows).
  **PyPI name and publishing (owner 2026-12-29):** the distribution is `ooxml-rs` (import name
  `ooxml_rs`, as `bindings/python/pyproject.toml` already declares); the first release goes to
  TestPyPI and is checked with `pip install` before PyPI, both by Trusted Publishing from CI (the
  owner sets up the PyPI side). Publishing waits for openpyxl-compat M2's style reads (ADR-0039).
- **Q4. Format for date-times with a time part.** Proposed: built-in 22 (`m/d/yyyy h:mm`) for
  `DateKind::DateTime`, 21 (`h:mm:ss`) for `Time`, 14 for `Date`, 46 for durations (§6.1).
  Alternative: a custom `yyyy-mm-dd hh:mm:ss` (openpyxl's default), which is locale-neutral
  but adds a `numFmt`.
  **Decided: as proposed** (built-in 22/21/14/46).
- **Q5.** Closed by M8: time-only values are decided by the format kind (§5.2), not by the
  serial range alone.
- **Q6. Default used-range mode.** Proposed: `"values"` for `used_range`, `first_free_row` and
  `append_rows`; `"stored"` is available. To be checked against PAD on a file with
  format-only rows *(u)*.
  **Decided: as proposed** (`"values"`; the PAD check *(u)* stays open as a doc item).
- **Q8. Strings starting with `=`.** Proposed: always text; formulas only through
  `ooxml_rs.Formula`. The host translates its own convention.
  **Decided: as proposed** (always text).
- **Q9. `max_cells` default.** Proposed: 1,000,000 coordinates per `read_range` (≈100 MB in
  Rust, more once converted to Python objects; §5.5).
  **Decided: as proposed** (1,000,000).
- **Q10.** Keep `Workbook::defined_name_nodes` public next to `defined_names`, or deprecate
  it? Proposed: keep until the Wasm adapter no longer uses it (to confirm with the adapter
  owner in U5).
  **Decided: deprecate now.** `#[deprecated(note = "use defined_names")]` on
  `Workbook::defined_name_nodes`; its in-repo callers (tests only, `phase3_smoke.rs`) use
  `#[expect(deprecated)]` or move to `defined_names`. Removal is a later breaking change,
  not scheduled here.
- **Q11. Named cells without a scope.** PAD's "named cell" may refer to a sheet-local name.
  Proposed: the binding keeps `scope=None` = global only, and the host, which knows the
  flow's active sheet, passes `scope`. Alternative: with `scope=None`, fall back to a local
  name when exactly one sheet has one.
  **Decided: as proposed** (`scope=None` = global only).
- **Q12. `write_cells` and unchanged values.** Proposed: `write_cells` always writes (an
  explicit single-cell write of a formula cell's cached value replaces the formula, as the
  caller asked); only `write_range`/`append_rows` skip unchanged values.
  **Decided: as proposed** (`write_cells` always writes).

## Post-acceptance notes

Units U1, U6, U7 and U9 landed before acceptance (the journal-free units, step 1 of
"Prerequisite and sequencing"). Where they settled something the text above left open, or
read it beyond its letter, the decision is recorded here; the PR bodies and
`docs/reviews/pr171-*`–`pr174-*` hold the detail.

### U1 — error identifiers (#171)

- `InvalidArgument { cell: Option<String>, message }` as in revision 7. Display prefixes
  `cell {at}: ` when `cell` is `Some`, keeping the old `InvalidValue` text.
- Kept as `InvalidValue`/`Malformed` (exceptions to the §8 audit): file decoding
  (`cell_state`, `Cell::value`); internal exhaustion (shared-formula index, shared-string
  count, `sheetId`, custom-property count); `build_xf` format limits; the Wasm
  `unsupported()` path (U5 owns it); the private journal module (J1 owns its audit); all of
  docx (pinned by oracle 11).
- `NameInUse.cell()` is `None` (its field is `Sheet!A1` / `defined name X`, not an A1
  reference).

### U2 — workbook-scoped writes

- `Workbook::worksheet_ref` resolves `SheetRef` with the existing
  worksheet name and index rules. `Workbook::write_cells` and
  `Workbook::write_cells_with_styles` resolve the target once, then use the
  corresponding worksheet batch.
- `DateKind` is exposed for typed writes. `CellWrite` is non-exhaustive.
  `DateTime` and `Duration` preserve a matching number format and otherwise replace only that format. The
  style base follows ADR-0024's note on s-less cells. An explicit style
  slot in `write_cells_with_styles` supplies the requested style index.
- If the required built-in is redefined, typed writes reuse or register a
  matching custom format. The fallbacks for IDs 14, 21, 22 and 46 are
  `yyyy-mm-dd`, `h:mm:ss`, `m/d/yyyy h:mm` and `[h]:mm:ss`, respectively.
- `DateTime(_, Elapsed)` and non-finite or negative durations return
  `InvalidArgument` with the cell address. Unrepresentable dates return
  `DateOutOfRange`. Workbook sheet resolution returns `NoSuchSheet` for a
  missing or ambiguous reference and `NotAWorksheet` for other sheet kinds.
- Journal single-cell calls support `IsoDate`, kind-specific `DateTime`,
  and `Duration`. Caller-supplied formula caches remain `Unsupported`
  per ADR-0024's J1a owner decision.

Issue #209 open-question decisions:

- Test the last representable day in each date system: serial 2,958,465
  in 1900 and 2,957,003 in 1904. The civil date corresponding to serial
  2,958,465 in the 1904 system is refused with `DateOutOfRange`.
- Keep `is_date_format`. AM/PM and A/P modify time tokens in a custom
  format. On their own, both give `DateKind` of `None`. The legacy
  classifier recognizes the M in AM/PM, so a format with AM/PM as its
  sole temporal evidence is an exception to the §5.2 equivalence.
- Issue #209's protected-sheet refusal case was withdrawn. Workbook batches
  delegate to the existing worksheet batch, which allows value writes on
  protected sheets. Oracle 2's protected-sheet case applies to paths with an
  existing protection guard.
- For locale-dependent built-ins, use the ja-JP column of ECMA-376 Part 1
  §18.8.30. IDs 34, 35, 52, 53, 55, and 56 are Date in this column.
  In zh-TW and zh-CN, IDs 34, 35, 55, and 56 are Time. In zh-TW,
  IDs 52 and 53 are also Time.

### U3 — extent (#223)

`Worksheet::used_range(UsedRange)` and
`Worksheet::first_free_row(Option<u32>, UsedRange)` read the stored grid.
`Values` checks cell content without cloning shared strings and includes
merges with a content-bearing anchor. `Stored` uses the existing stored
extent for the whole sheet without merge expansion. The selected-column
append calculation counts stored cells in that column and content-bearing
merges that span it.
Invalid values encountered during a content check return `InvalidValue`,
including an invalid merge anchor checked by the selected-column
`first_free_row` in Stored mode. The Journal's internal reads use the settled shadow.
`Workbook::used_range` and `Workbook::first_free_row` resolve the sheet once
with U2's `worksheet_ref` and delegate to the corresponding worksheet method.

### U4a — sequential dense reads (#286)

`Worksheet::read_range` and `Workbook::read_range` return the dense
`RangeRead` projection described in §5. The size guard reports
`RangeTooLarge { cells, limit }` before allocating the result. The effective
limit also accounts for the platform's maximum vector size.
The workbook entry point resolves the sheet through `worksheet_ref`.

Reads clip the row and cell indexes to the rectangle. They classify formats
from a read-only style snapshot, share the existing verified-master rule and
date classifier, and populate merge and formula ranges independently.
Date-only ISO text uses midnight. Seconds without a fraction and fractional
seconds with one or two digits are normalized to the writer's millisecond
ISO parser. The reader accepts these stored forms with UTC or no offset.

The shared read implementation accepts a cache-mask predicate for the
normalized Journal path in U4c. It asks the fallible predicate once per cached
formula or array result after releasing worksheet views. Sequential reads
pass no mask and stage no deferred projections.

On 2026-12-03 the owner approved comparing complete saves before and after
reading byte for byte, and comparing the saved archive with the input by
ADR-0001's Layer 1 criteria. Saving without edits already changes ZIP
container metadata in some archives.

When the formula census is blocked, a shared cell with a `ref` and an empty
formula body reports `Unavailable("census incomplete")`.

A numeric time below one day is rounded to milliseconds and remains time
only, so rounding across midnight yields 00:00. An ISO date outside the
selected workbook serial system can still be read as a typed date. Serial
mode refuses it with `InvalidValue`. Both modes refuse unsupported offsets
and fractional precision finer than milliseconds.

U4c must check mask candidates against the Journal strip rules independently
of the displayed array roles. The twin oracle should cover `#SPILL!` anchors
with a result rectangle and ordinary cached values inside it, including when
sheet-wide array roles are incomplete. The sequential path passes no mask.

### U4c — normalized Journal reads (#281)

The crate-private `Journal::read_range` checks for `Broken`, settles the
shadow, refreshes the calc inputs once, and calls the same reader as
`Worksheet::read_range`. Range validation errors (`RangeTooLarge`,
`OutOfRange`) propagate through `JournalError::Op`.

With content, style or structural seeds, a range read collects the
cached candidates before choosing a strip plan. A range with no candidates
makes no strip query. With a single candidate, the reader uses
`would_strip` once. A lone candidate with a deep dependency cone can
take longer than a bulk plan (about 1.7 times as long for the last cell
in the 4,000-formula chain benchmark). Reads with two or more candidates
build the R3 `pending_strips` set once and test
membership for each candidate. Chart cache reads keep their existing
whole-workbook plan. If a whole-workbook plan fails, the reader falls
back to `would_strip` for each candidate so a strip error
elsewhere does not prevent a valid local read. The fallback asks at most
once per requested coordinate (bounded by `max_cells`), but each call can
revisit a workbook-sized dependency cone or scan an entire result rectangle
even outside the requested range. In that error path, reading N cached
cells in a long dependency chain or the same N-cell result rectangle can
still take quadratic time in N. `max_cells` bounds the number of queries,
while each query is bounded by its cone, seed walks and result rectangles.

Strip candidates come from cached formula cells and the result rectangles
the calculation graph uses for R3. These include recorded `#SPILL!`
rectangles even when the display role is absent or array classification is
incomplete. A positive mask leaves the cell stored and suppresses
its cached value and rich-text flag. Formula text, roles and style come
from the shadow. A cache restored by R2 remains readable unless R3 would
strip it again. The generated twin oracle uses first writes that change
Base content, since sequential invalidation takes effect on each write
and Journal invalidation uses net changes. The fixed R2 oracle compares
the restored cache with the equivalent unchanged sequential Base.

The style index in this internal projection is the shadow's session index.
U8 must decide how to represent styles at its public boundary under
ADR-0024 §6.1.

### U4b-1 — sequential range writes (#501)

`Workbook::write_changed_cells(sheet, writes) -> Result<usize>` and
`Workbook::clear_range(sheet, range) -> Result<usize>` land for the sequential
side; the Journal twins and the `WriteValue` extension are U4b-2. Both resolve
the sheet through `worksheet_ref`; the `Worksheet` methods are crate-private.

- **Shared predicate.** The §4.4 core of R1 is `edit::content_style_same(op,
  planned_s, state, node)`. `report_write` calls it on the plan, the pre-drop
  calls it on the state read from the cell; R1's results are unchanged.
- **Pre-drop** (reads only). Every write is validated first through
  `plan_write_value` (an invalid value is an `Err` even if the cell would
  drop; `DuplicateCellWrite` is judged on the input). That function only plans:
  the shared-string slot is reserved later, by the batch plan, so dropped
  strings reserve nothing. A string is compared as R1 compares it (the
  prospective index of `StringPlan`). A write that sets no `s` is equal on
  style; `DateTime`/`Duration` are equal only when the cell's current
  `DateKind` equals the write's (`Elapsed` for `Duration`). A constant on a
  formula cell drops when it equals the cache (number by value; `str`, `b`,
  `e` by type and value; none when the cache is stripped). A `Formula` write
  drops on the effective formula (shared member: master text translated by
  `translate_shared_formula`; master and every other kind: the stored text);
  an ambiguous group or a member without a master never drops.
  `FormulaWithResult` never drops. `RemoveFormula` on a cell without a formula
  drops (the plan skips it as well). `Clear`/`ClearValue` on an empty or absent
  cell drop. Numbers compare as f64 with `==` (`-0` and `0` drop each other; `NaN` never drops). A string compares with the text `read_range` returns (`text_of`: outer whitespace of a `t` without `xml:space="preserve"`, `_xHHHH_` decoded per `t`). A constant `t="str"` (Excel's array result cells) compares the same way. Known behavior: a formula whose cache is `t="d"` loses the formula on a value-mode round trip, because `read_range` returns `date_kind: None` for it and a date write then changes the style; Excel does not write `t="d"`, so it is not handled.
- **Clearing set.** `plan_cell_writes` takes a slice of
  `ClearingFormulaGroup`. A shared group joins it when the writes **left after
  the drop** cover its master and every member, it has exactly one master with
  a `ref`, no `ambiguous_group`, and every member lies inside that `ref`. A
  group in the set gets no hand-off. A call covering part of a group refuses
  with `SharedFormulaMaster` when it holds two or more of its cells, as
  `write_cells` does; a single cell of a group still takes the ordinary
  hand-off (also after a drop left only one).
- **`clear_range`** writes `ClearValue` to the stored cells with content in the
  normalized range (`has_extent_content`, the test of `used_range(Values)`).
  A range outside the sheet is `OutOfRange`, as in `read_range`. Merge members
  without content are skipped; with content they are `MergedCell`. Array
  members and anchors, table headers and `vm` cells refuse the whole call.
- **Round 1 (#509): the pre-drop compares by value and plain text.** A
  non-formula cell's number is compared by the parsed `f64` of its stored `v`
  against the written value (`t` absent or `n`; an unreadable `v` never drops),
  so Excel's 17-digit and `E` spellings (`0.33333333333333331`, `2E-3`) read
  equal; `DateTime`/`Duration` compare the serial the same way and still need
  the current `DateKind` to match. A string write drops when it equals the
  plain text the cell reads (shared or inline, run texts concatenated,
  `rPh`/`phoneticPr` left out), whatever the item's runs, phonetics or `sst`
  duplicates: not writing loses no data. R1 is unchanged and keeps the literal
  §4.4 spelling rule. An equal `Formula` write drops without the formula-text
  validation (`MissingFunctionPrefix` etc.): a stored `XLOOKUP(...)` without
  `_xlfn.` round-trips as `Ok(0)`, while `write_cells` would refuse it; a
  changed formula is validated as before.
- A text write to a table header renames the column, as in `write_cells`; any
  other write to a header is `TableHeaderCell`. A protected sheet is not a
  refusal of cell writes in this crate, so the range writes do not refuse it
  either.

### U4b-2 — Journal range writes (#512)

`Journal::write_changed_cells(sheet, writes)` and `Journal::clear_range(sheet,
range)` (both `pub(crate)`, like the rest of the Journal until U8/J3) are the
twins of the U4b-1 methods. Decisions (#179 items 3 and 5):

- **`WriteValue` mirrors `CellWrite`** (owned), without
  `FormulaWithResult`: `Number`, `String`, `IsoDate`, `DateTime(ExcelDateTime,
  DateKind)`, `Duration`, `Error`, `Bool`, `Clear`, `Formula`, `RemoveFormula`,
  `ClearValue`. `WriteCells` stays a list of `(cell, WriteValue)`, not of
  `CellCall`s. `cell_write` is the one translation (`apply_seq`, the plan
  input). Existing `write_cells` behaviour is unchanged.
- **`CellWrite::FormulaWithResult` is `Unsupported` in the Journal** (ADR-0024
  J1a (a): the Journal has no call that supplies a cache; `finish_calc`'s
  `cached` stays empty). `Journal::write_changed_cells` takes `CellWrite`s and
  refuses one with `JournalError::Unsupported { op: "with_result" }` before
  anything is read or dropped (the Journal is unchanged); a `WriteValue` cannot
  carry one, so a `groups: false` `WriteCells` cannot either. The sequential
  `Workbook::write_changed_cells` still takes it: a known part B difference
  between the two.
- **`groups: bool`** on `OpKind::WriteCells` and `Op::WriteCells` (`false` for
  every earlier call and for a splice's writes). With `groups`, the shadow
  (`accept_inner`) and `apply_seq` judge the clearing set on the op's own cells
  with `Worksheet::covered_shared_groups` and plan with `plan_with_headers_clearing`
  / `write_with_headers_clearing`: the same functions as the sequential tail of
  U4b-1. Replay, truncate and `op_of` carry the flag. `truncate_fast` still
  takes only a one-cell call with `groups: false`.
- **Pre-drop on the View.** `Worksheet::plan_changed` is the shared validation
  and drop (`write_changed_cells` passes no mask). The Journal passes a strip
  mask built from the U4c `PendingCacheMask`: a formula cell whose cache is
  pending a strip reads as having none (§6.2 m1), so a constant never equals
  it, as in the sequential twin where the strip already happened. The rule of
  `reads_equal` is not copied. Validation and `DuplicateCellWrite` come before
  the drop. The rest is **one** `append(WriteCells { groups: true })` whose
  cells are the post-drop list, so the echo's cell order is the raw input's.
- **No-op.** When every write is dropped (or `clear_range` finds no cell with
  content) nothing is appended: no `seq`, no generation, no log entry; a string
  registry the plan activated is forgotten, as the sequential call does.
  `clear_range` collects the targets from the shadow with the sequential
  `clear_targets` and logs them as `ClearValue` with `groups: true`.
- A Journal save is compared with the sequential save through oracle 1's
  projection, not by raw bytes: the commit restores cells from snapshots and may
  spell an empty cell `<c r="B1"/>` where the sequential edit leaves `<c r="B1"></c>`.
- A pre-drop `clear_range` reads a formula cell with a pending cache strip as
  having content (the strip mask, round 1 M2), as the sequential twin does
  after its strip.

### U6 — defined names (#172)

- `SheetRef` (§2) landed here, ahead of U2, for the `scope` argument; `worksheet_ref` did
  not. U2 adds `worksheet_ref` with its own `NotAWorksheet` check and does not reuse the
  private `sheet_position` (which accepts any sheet kind, as scopes must).
- Scope resolution follows §2 (exact, then unique case fold). Sheet references inside the
  name text follow the precedents rule (unique fold, no exact preference).
- `NameNotARange` buckets beyond §7's letter (review m1/m2/n1/n2):
  - an absolute whole column or row (`Sheet1!$A:$A`, `Sheet1!$1:$1`) resolves to a `Range`
    over the full span (option (a)); size is left to `RangeTooLarge`;
  - `#REF!` and text starting with `#REF!` get reason `"#REF!"`;
  - an intersection gets `"formula"`; a non-absolute whole span gets `"relative reference"`;
  - an out-of-grid row and `Sheet1!$A$1:Sheet1!$B$2` are `"formula"`.
- `localSheetId` is valid when below the sheet count (as the precedents `Env`); an
  unparsable value is refused at open (existing behaviour, pinned).

### U7 — binding workspace (#173)

- Native classes: `Workbook` with `open`/`from_bytes`/`new`/`save`/`to_bytes`/`sheet_names`
  over the **sequential** `Workbook`; `Document` and `Presentation` with
  `open`/`from_bytes`/`save`/`to_bytes` (no `new`: docx/pptx have no Rust constructor for an
  empty file). U8 moves `Workbook` to journal sessions behind the same Python signatures.
- §11.3 category rule, as reviewed (rounds 1–2): an operation that cannot proceed on a valid
  file → `RefusedError` (unsupported features, exhaustion, missing optional parts such as
  xlsx `NoStylesPart`, docx `NoSettingsPart`, pptx `NoTextBody` and `NoNotesSlide`, and the
  `Ambiguous*` kinds); a broken format invariant → `MalformedFileError` (`OutOfOrder`); a caller's choice
  → `InvalidInputError` (`NotA*`, index-out-of-range kinds, `Image*`, `NameInUse`). The
  judgement-call kinds are pinned in `test_named_mappings`; every Rust variant needs a sample,
  enforced by a sample-count test, so none falls into the base class.
- The U6 kinds are in the table: `NoSuchName` → `NotFoundError`, `AmbiguousName` and
  `NameNotARange` → `InvalidInputError`. U2, U4 and U5 add `RangeTooLarge` and
  `NonScalarCell` the same way (the coverage test forces it).
- On Windows `OSError.errno` comes from the `io::ErrorKind`, with the Win32 code in
  `winerror`, both set on the Rust side.
- m8: PyO3 0.30.1 under abi3 builds `datetime` through Python-level calls; U8 uses
  `PyDateTime::new` and friends directly.

### U8a — public Journal API (#517)

`ooxml_xlsx::Journal` is the public window onto the ADR-0024 Journal, a thin wrapper
(`journal/public.rs`) that only calls the `pub(crate)` methods. **Deviation from the task text:**
it is a new struct that holds the internal journal, not the internal `Journal` made `pub`:
the internal type already has `open(base)`, `save() -> Vec<u8>`, `truncate`, `used_range`, ...
under the names §11.1 gives the public ones, and an inherent method name can be defined once.
The wrapper also carries the `Api` mark (`set_api_python`) without a new field in the journal.

Public API (all return `ooxml_xlsx::Result`, owned values; `Send`, checked at compile time):

- Constructors and commit: `open(path)`, `from_bytes(impl Into<Arc<[u8]>>)`, `new()`,
  `to_bytes(&mut self)` (the commit), `save(&mut self, path)` (commit, then the commit's bytes written as is by
  `ooxml_core::write_atomic`: temporary file + rename; round 1 M1).
- Transactions: `current_seq(&self) -> u64`, `truncate(&mut self, seq)`.
- Reads: `sheet_names`, `date1904`, `used_range`, `first_free_row`, `read_range`,
  `defined_names`, `resolve_defined_name`, `edit_refusal`.
- Writes: `write_cells` (one op, `groups: false`), `write_changed_cells`, `clear_range`,
  `add_sheet`, `rename_sheet`, `delete_sheet` (lenient), `move_sheet`, `insert_rows`,
  `delete_rows`, `insert_cols`, `delete_cols`.
- `#[doc(hidden)] set_api_python`: later ops, the two range writes included, are logged `Api::Python` (round 1 M3).

Error mapping (one function, `journal::public::lift`; the new kinds are in the U1 samples):

| `JournalError` | `Error` | `kind()` |
| --- | --- | --- |
| `Op(e)` | `e` | its own |
| `Unsupported { op, reason }` | `JournalUnsupported { op, reason }` | `JournalUnsupported` |
| `Internal { seq, source }` | `JournalInternal { seq, source: Box<Error> }` (the call was undone by replay; the Journal is usable; a replay that failed too is reported as `JournalBroken`, round 1 m1) | `JournalInternal` |
| `StaleHandle` | `StaleHandle` | `StaleHandle` |
| `Broken { at }` | `JournalBroken { at }` | `JournalBroken` |
| `TruncateBeforeCommit` / `TruncateInsideCall` / `TruncatePastEnd` | `TruncateRefused { seq, reason: TruncateRefusal }` (`#[non_exhaustive]`: `BeforeCommit { committed }`, `InsideCall { call_end }`, `PastEnd { last }`) | `TruncateRefused` |

`current_seq()` is the `seq` of the last op taken, or the commit mark when none is live since
(0 for a fresh Journal): the largest value `truncate` accepts, and the next op's `seq` is greater.
So `let e = j.current_seq()` at a transaction's entry and `j.truncate(e)` on failure restore the
entry state, unless `to_bytes` committed in between (then `TruncateRefused`, nothing changed). A
sheet call the sequential API takes as a no-op is not logged and leaves it unchanged.

`sheet_names(&mut self) -> Result<Vec<String>>` and `edit_refusal(&mut self)` settle a shadow left
stale by a panicked call first (round 1 M4); `Err` only for a broken Journal.

Python exception categories (`bindings/python/src/errors.rs`, §11.2/§11.3; PoisonedError means
the handle is dead):

| kind | exception |
| --- | --- |
| `JournalUnsupported`, `StaleHandle`, `TruncateRefused` | `RefusedError` |
| `JournalInternal` (the call was undone, the handle stays usable) | `RefusedError` ("the edit was not made") |
| `JournalBroken` | `PoisonedError` |

### U8b-1 — Python xlsx API on the Journal (#519)

`ooxml_rs.Workbook` is now a `Handle<ooxml_xlsx::Journal>` (`set_api_python()` after every
open); `save`/`to_bytes` commit. No transaction state in the `Slot` yet (U8b-2). Final
signatures (rows and columns 1-based, A1 strings accepted, sheets `str` or 0-based `int`; a
cell is an A1 string or `(row, col)`, a range an A1 string or a pair of cells; columns are
letters or a 1-based int):

- `sheet_names()`, `date1904` (read-only property), `add_sheet(name, position=None)` (0-based
  `position`, end by default), `rename_sheet(sheet, new)`, `delete_sheet(sheet)`,
  `move_sheet(sheet, to)` (0-based `to`).
- `used_range(sheet, mode="values") -> str | None`; `first_free_row(sheet, column=None,
  mode="values") -> int | None` (**1-based** row).
- `read_range(sheet, ref, *, header=False, formulas="value", dates=True)`; `read_cell(sheet,
  ref)`; `read_formula(sheet, ref) -> Formula | None` (raises `FormulaUnavailable` like
  `"formula"` mode). `dates=False` maps to `DateRead::Serial`.
- `write_cells(sheet, [(ref, value), ...]) -> None`; `write_range(sheet, top_left, rows) ->
  int` (cells written); `append_rows(sheet, rows, start_column="A", key_column=None) -> int`
  (the 1-based first appended row; `key_column` is the `column` of `first_free_row`;
  `first_free_row` and the write run under one lock; a full sheet raises `OutOfRange`);
  `clear(sheet, ref) -> int`.
- `insert_rows`/`delete_rows(sheet, at, count=1)` (1-based row), `insert_cols`/`delete_cols(
  sheet, at, count=1)` (letters or 1-based int).
- `defined_names() -> list[DefinedName]` (frozen dataclass: `name, formula, scope, comment,
  hidden, builtin, invalid_scope`; `scope` is the sheet's name or `None`),
  `resolve_name(name, scope=None) -> (sheet_name, ref)`, `edit_refusal() -> (crate, kind) | None`.

Differences from §12: the structural edits return `None`, not a report dict (the public
Journal returns none); whole-column/row references (`"A:C"`, `"3:5"`) are clipped to
`used_range(sheet, "stored")` on the **open axis only** (rows for columns, columns for rows), so
the width of `"A:C"` stays 3; `FormulaUnavailable` is a `RefusedError` with `cell` set;
`__inject_fault` is gone from `Workbook` (the Journal has no public fault hook; the
fault-injection wheel test only checks that the feature build edits and saves).

Round 1 fixes (#520): an elapsed-time cell whose value does not fit a `timedelta` (beyond
999,999,999 days) reads as a `float` of days instead of failing the whole read. Ints that do not
fit 64 bits (coordinates, sheet position) and a negative or oversized `count` raise `ValueError`
before any Rust call (not `OverflowError`); a non-int `count` is `TypeError`. An error on a sheet
given by position carries the sheet's name in `sheet` (resolved under the lock; `None` if the
position resolves to nothing). Times round to milliseconds, so `time(23, 59, 59, 999500)` wraps to
`00:00` (a `datetime` rolls over to the next day instead).

### U8b-2 — Python transactions and threads (#523)

- `Slot<T>` gains `owner: Option<ThreadId>`, `entry: u64` and `recovered: Option<ThreadId>`.
  `handles::run` (so every method) first locks and, while another thread's transaction is open,
  waits on the condvar with the GIL released. `save`/`to_bytes` use `run_commit`, which raises
  `RefusedError` `("binding", "TransactionOpen")` while a transaction is open (a call from
  another thread waits first, then is not refused). Binding kinds are not in the `(crate, kind)`
  category table (like `HandlePoisoned`); they are raised by `convert_binding`.
- `Workbook.transaction()` returns a `Transaction` context manager. `__enter__`: wait for other
  threads' transactions, record `owner` and `entry = journal.current_seq()`; a second
  `transaction()` on the owner thread is `RuntimeError`. `__exit__`: no exception, clear the
  owner and `notify_all`; exception, `journal.truncate(entry)` first. A failed truncate raises its
  mapped error with the original exception as `__cause__`; the owner is cleared either way.
  `__exit__` on another thread is `RuntimeError` and changes nothing.
- Panics: a panic inside a transaction poisons the mutex. The owner's next lock (a call or
  `__exit__`) recovers the guard (`PoisonError::into_inner`), truncates to `entry`, clears the
  owner and, if the rollback succeeded, the poison (`Mutex::clear_poison`), notifies waiters, and
  raises `PanicException` (from `__exit__` with an exception, the block's own panic propagates and
  the exit stays silent; after an in-block recovery the exit is a no-op). Other threads treat a
  poisoned mutex with an owner as "wait", so they resume after recovery. A panic outside a
  transaction (or a rollback that failed) leaves `HandlePoisoned`.
- `ooxml_xlsx::Journal::inject_fault(step, panic) -> bool` (`fault-injection` feature,
  `#[doc(hidden)]`) arms the shadow's fault; the binding's `Workbook.__inject_fault` is back in
  the fault-injection wheel only.
- Docstring caveats (§11.2): enter and exit on one thread; an open transaction blocks other
  threads; `__del__` does not recover it.
- Round 1 (#524): the rollback in the normal `__exit__` path runs under `catch_unwind` like
  `recover`: a panic still clears the owner and notifies, then re-panics with the guard held, so
  the mutex is poisoned and every later call is `HandlePoisoned` (no thread waits forever).
  A rollback `Err` clears the owner and chains onto the block's exception. Both are tested
  through `Workbook.__inject_rollback_fault(panic)` (fault-injection wheel only, binding-side).
  The owner is the OS thread: other asyncio tasks on it are not excluded, so do not `await`
  inside the block (docstring). A foreign `__exit__` no longer clears another thread's
  `recovered` mark.

### U9 — Python docx/pptx API (#174)

Final §12 signatures:

- `Document.paragraph_texts() -> list[str]`; `append_paragraph(text) -> int` (the new
  paragraph's index).
- `Document.replace(needle, replacement, *, on_refused="refuse")` and
  `replace_many(pairs, *, on_refused="refuse")`: `"refuse"` returns `int` and raises on a
  refusal; `"skip"` returns `(int, list[dict])`, each dict
  `{story, paragraph, start, end, reason}` with `reason` = `RefusalReason::kind()`.
- `replace_many` with several pairs is atomic: the binding snapshots the bytes and restores
  on failure. This is valid only while the binding exposes no non-byte `Document` state
  (field opt-in, gates, high-water marks); a binding PR that exposes such state needs a
  Rust-side `Document::replace_many` that plans every pair first (review m3).
- `Presentation.slide_texts() -> list[str]`: per slide, shapes in document order (group
  members included), table cells row-major, joined by `\n`.
- `Presentation.replace_all(pattern, replacement) -> int`: any refusal aborts the call
  unchanged and raises kind `("binding", "ReplaceAborted")` (a binding kind next to
  `HandlePoisoned`, §11.3).
- `add_slide(layout_index, at=None) -> int` (append when `at` is omitted; a bad layout index
  raises the built-in `IndexError`); `delete_slide(index)`, `move_slide(from_index, to)` →
  `None`; `duplicate_slide(index, at=None) -> int` (default `index + 1`).

### §11.1 amended by ADR-0039 (2026-12-27)

[ADR-0039](0039-openpyxl-compatible-api.md) § 2 allows pure-Python proxy objects (`Worksheet`,
`Cell`) in `ooxml_rs.openpyxl` that hold only the handle and owned identifiers, each access being
one ordinary binding call; § 2.1 adds the thread rules for their Python-side state. The rule that
no Python object holds a Rust borrow or index is unchanged.

## Review response (round 1)

| Finding | Response |
|---|---|
| M1 | Fixed: transaction owner thread + condvar; other threads wait with the GIL released; no nesting; oracle 12 (§11.1, §11.2). |
| M2 | Fixed: `(crate, kind)` keys, core `Io` → `OSError` subclasses, U1 audit and `InvalidArgument`, oracle 11 (§8, §11.3). |
| M3 | Fixed with option (a): whole verified shared groups cleared/replaced in one plan by `clear_range` and `write_changed_cells`; partial groups still refuse; oracle 7 (§6.3). |
| M4 | Fixed: `None` = unchanged, `CLEAR` sentinel, `write_changed_cells` drops writes that read equal (never across a formula, never inventing caches); oracle 3 (§6.2, §11.4). |
| M5 | Fixed: `stored`, `has_formula` (always), `cell_metadata`, `rich_value` in `RangeCell`; classification on `RangeRead` returns the blocking error; merge-anchor exclusion by range equality; per-generation guard cache; oracle 10 (§5.1, §9). |
| M6 | Fixed: `CellRole { merge, formula }`, both reported; oracle 6 (§5.1). |
| M7 | Fixed: new resolver, shares only fold and parsed expression; scope rules restated; `AmbiguousName`; invalid scope fails closed; oracle 9 (§7). |
| M8 | Fixed: `DateKind` (date/time/date-time/elapsed); `ReadValue::{Time, Duration}`; write kinds pick 14/21/22/46; oracle 4 (§5.2, §6.1, §11.4). |
| M9 | Fixed: decided a separate workspace at `bindings/python/` + root `exclude`; CI job spelled out; root commands unchanged (§10). |
| m1 | Fixed: `Stored` restated to match `stored_extent` (rows from `row` elements, columns from cells, `None` without cells); oracle 8. |
| m2 | Fixed: `Values` includes merges whose anchor has content; `first_free_row(None)` inherits it (§3, §4). |
| m3 | Fixed: `FormulaText` per cell; `Unavailable` reasons; census-blocked behaviour (§5.3). |
| m4 | Fixed: memory estimate, default `max_cells` 1,000,000, Q9 (§5.5). |
| m5 | Fixed: adapter codes stay separate (mapping tables in adapters); `Core` handled in the Debug test (§8). |
| m6 | Fixed: no `Workbook::shared_strings` claim; content check via `pub(crate)` item index without cloning (§3, §5.7). |
| m7 | Fixed: `Workbook::worksheet_ref(SheetRef)` in U2 (§2). |
| m8 | Fixed: `module-name = "ooxml_rs._native"`, abi3 `datetime` check in U7, `fault-injection` feature and a separate test wheel (§10). |
| m9 | Fixed: `save` calls the crates' `save` (§11.1). |
| m10 | Fixed: `NameScope::Sheet(u32)`, `CellWrite` `#[non_exhaustive]`, `roles_incomplete: Option<&'static str>`. |
| m11 | Fixed: LibreOffice expectations generated once by a pinned spike and committed (oracle 5). |
| m12 | Fixed: "gap analysis" reference removed; "the ADR-0021 implementer" throughout; Q7 removed. |
| m13 | Fixed: index conventions stated (§11.4); scope-less named cells → Q11 (§12). |

No finding is rebutted.

## Sources

- `main` at `f88d02c`: `crates/ooxml-xlsx/src/{worksheet.rs, workbook.rs, setters.rs,
  edit.rs, error.rs, graph.rs, registry/dates.rs, registry/format.rs, sheet_ops/mod.rs,
  sheet_ops/grid.rs, formula/precedents.rs}`, `crates/ooxml-core/src/package.rs`,
  `crates/ooxml-docx/src/{replace.rs, error.rs}`, `crates/ooxml-pptx/src/{presentation.rs,
  replace.rs}`, `.github/workflows/ci.yml`, `Cargo.toml`.
- `main` at `213e27a` (post-#170): the Context table, ADR-0021, ADR-0022,
  `crates/ooxml-xlsx-wasm/src/lib.rs` (classifier, batch functions, error codes).
- ADR-0024 (Accepted) and the journal implementation: `crates/ooxml-xlsx/src/journal/op.rs`
  (`CellCall`), `edit.rs` (`CellWritePlan::report`, the C1 per-target report).
- Thread-safety: a compile-time `Send`/`Sync` assertion on `Workbook`, `Document`,
  `Presentation` and `ooxml_xlsx::Error`, run against both trees (Context), repeated by review
  round 1.
- ECMA-376 Part 1 §18.8.30 (built-in number formats), for `DateKind`'s built-in table.
- PyO3 user guide (pyclass thread-safety, `unsendable`, releasing the GIL, abi3) and maturin
  documentation (`module-name`, `python-source`, `features`), at the versions pinned by U7.

## Review response (round 2)

| Finding | Response |
|---|---|
| M1 | Fixed: rebuilt on the Edit Journal per owner decision Q4 (ADR-0024 §13.4). §6.2/§6.3 batches are journal-op batches (multi-op calls); unchanged-cell dropping shares C1's per-target report with R1; session reads go through the View in normalized mode (§5); transactions are `truncate(entry)` with Q5 (A) (§11.2); Delivery re-sequenced after the J series with a J1 exit requirement. |
| m1 | Fixed: the clearing set holds several groups per call; replaced-group detection stays in the shared C1 plan machinery; oracle 7 covers two groups (§6.3). |
| m2 | Fixed: `ReadCell` renamed to `RangeCell` (§5.1). |
| m3 | Fixed: `CLEAR` and `clear()` map to `ClearValue`, which never creates blank cells (§11.4). |
| m4 | Fixed: baseline is current main; sequencing rewritten (ADR-0021 landed, J order, U5 owner); `write_cells`/`insert` location fixed (transient note removed). |

## Review response (round 3)

| Finding | Response |
|---|---|
| M1 | Fixed: the drop predicate is a reads-only §4.4 state-equality extracted for sharing with R1 (not C1's post-validation report, which cannot see past the guards); the F13 relation is stated (no divergence: the new sequential twin drops identically); `write_changed_cells`/`clear_range` exist on both `Workbook` and `Journal` (§6.2, §6.3). |
| M2 | Fixed: `formulas="formula"` returns `ooxml_rs.Formula` objects (round-trippable; Q8 keeps `str` as text); value-mode writes back against formula cells drop on cache equality (a 0023-specific rule, sequential twin identical); identical `Formula` writes drop via the shared report (revision 5: replaced by effective-formula equality); oracle 3 pins formula preservation (§6.2, §11.4, §12). |
| m1 | Fixed: `clear_range` uses `ClearValue`; U2 adds the missing `CellCall` payloads with sequential references into oracle 1 (§6.3, Delivery). |
| m2 | Fixed: cross-reference is ADR-0024 §10.3 (§11.2). |
| m3 | Fixed: Sources are current main plus ADR-0024 and the journal files. |

## Review response (round 4)

| Finding | Response |
|---|---|
| M1 | Fixed with option (a): identical-`Formula` dropping uses a 0023-specific effective-formula equality (translated master text for shared members, own text for array anchors; kind and storage attributes not compared), explicitly not shared with R1 (which deliberately applies member text); unverifiable members never drop (§6.2). Oracle 3 pins partial/whole shared and array-anchor formula-mode round-trips. |
| m1 | Fixed: the predicate reads the normalized View in a session (pending strips cacheless); oracle 3 pins the stale-cache twin-agreement case (§6.2). |

## Review response (round 5)

| Finding | Response |
|---|---|
| m1 | Fixed: stale-cache write-back replacing the formula is documented with workarounds (re-read or `formulas="formula"`) in §6.2 and §11.4. |
| n1 | Fixed: superseded "shared report" wordings annotated. |

### U5 implementation note

- `ScalarDates::Serial` returns the original numeric serial, including when a
  typed range read projects it as a date, time, or duration. ISO date cells
  (`t="d"`) are always non-scalar under both date options, preserving Wasm behavior
  (owner decision, 2026-12-03).
- `Worksheet::scalar_guards` takes `&mut self` to populate the Workbook's
  per-sheet, per-package-generation cache. Worksheet scalar reads validate cell
  coordinates across the whole sheet. Range scalar reads validate cell contents
  within the requested rectangle and propagate incomplete role scans.
- The Wasm adapter uses the same classifier for reads and edit preflight. Its
  batch validation can keep a guard snapshot, and its error boundary adds the
  sheet name to `NonScalarCell` to preserve the existing JavaScript message.
- The hidden `ScalarGuards` type and `Worksheet::{scalar_guard_snapshot,
  scalar_guard_contains, read_guarded_scalar, check_scalar_edit}` methods are
  for the Wasm adapter and carry no compatibility guarantee. Snapshot consumers
  require the originating workbook, sheet and package generation. A stopped
  census returns its original error before a snapshot can be used.
- A range containing an unprojectable value fails during `read_range`; a
  single-cell scalar read can return `Ok(None)` for that cell.
- Successful in-place cell edits that keep coordinate indexes valid and
  preserve merges and formula result ranges carry the validated guard ranges
  forward internally. They issue snapshots for the new package generation.
  Snapshots already held by an adapter still expire when the package changes.

### Oracle 5 implementation note (#292)

- `reference/fixtures/xlsx/shared-formula/` holds the synthetic shared-formula workbook and the
  LibreOffice 25.2.7.2 observations from run 47557468965 (commit `9ae7aad7`); the README there
  records the checksums. `tests/read_range_oracle.rs` checks that `read_range` with
  `FormulaRead::Text` returns the same four formulas LibreOffice translated, that the stored
  caches read as zero while the recalculated values differ, and that saving keeps every
  archive entry identical (L1; the ZIP container metadata is rewritten on save, as for every
  fixture).
- The fixture stays in the ordinary corpus scan: the exact completed-read count in
  `read_range.rs` rose by four (one worksheet, four option combinations).

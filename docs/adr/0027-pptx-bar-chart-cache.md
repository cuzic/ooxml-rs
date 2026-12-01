# ADR-0027 — Read saved PowerPoint bar-chart data

- Status: **Proposed**
- Date: 2026-12-01
- Tracking: #234
- Context: [PowerPoint roadmap Phase 4](../roadmap/pptx.md#phase-4--rich-objects), [ADR-0001](0001-lossless-round-trip-architecture.md), [ADR-0017 §7](0017-xlsx-phase5-objects.md)

## Context

PowerPoint chart graphic frames are currently exposed as opaque shapes. OOXML stores the series data used by readers in the chart part, potentially alongside a reference to data in an embedded or external workbook. A reader needs to distinguish cached data, source formula and missing data. Chart cache inspection leaves the saved package byte-identical and is independent of changing slide advance triggers.

The first slice covers Transitional slide frames and standard two-dimensional `c:barChart`, including both `barDir="bar"` and `barDir="col"`. A native 3D bar group, ChartEx, layouts and masters, embedded workbook access, link following, formula evaluation, cache freshness, mutations and Python bindings are outside the slice.

## Corpus evidence

A relationship-following, SHA-256-deduplicated `python3 -I` sweep of ADR-0019 pinned inputs and committed fixtures read 841 of 853 presentations. It considered direct slide graphic frames, skipped DTDs and entity declarations, and resolved 185 standard chart references. Across deduplicated chart targets within each package there were 78 parts with a single `barChart` group and no other plot group, and six parts with a 2D bar group in a combination chart. Of 236 series in the standalone groups, 220 had string-reference names, string-reference categories and numeric-reference values with caches. Eight had numeric categories, seven had multi-level categories (one lacked a title), and one had string categories with no title. All 236 used numeric references with caches for values.

The POI fixture `bar-chart.pptx` links a standard chart part and an embedded XLSX. The saved name, category and value references are `Sheet1!$B$1`, `Sheet1!$A$2:$A$5` and `Sheet1!$B$2:$B$5`. The cache has 1, 4 and 4 declared points respectively. The fixture includes a numeric lexical value `8.200000000000001`.

The independent Opus probe found both bar directions, one empty bar group, sparse values (11 caches), categories (7) and titles (2), per-point formats, exponent notation and formulas with external-book indices. Its 153 chart-level AlternateContent wrappers all decorated chartSpace-level style. The probe found no duplicate or out-of-range cache indices and no non-finite caches.

## Proposed contract

### Lookup and chart scope

Expose an explicit, owned result via a method on `Presentation` taking a logical slide and graphic-frame ID. Follow the package relation/type checks used by SmartArt. Deck has shared package access and only sees preloaded parts. Keep `ShapeKind` and deck loading unchanged.

Find a unique direct graphic frame, reject a frame within AlternateContent, require the standard chart graphic-data URI and one direct chart reference with a bound relationship ID. Resolve an internal standard chart relationship with a present part and a Transitional chartSpace root. Distinguish missing or ambiguous frame, unsupported chart content, unavailable chart part and malformed chart/cache. Do not select a fallback chart or follow external targets. Existing error variants should be reused where their contract fits.

Return the supported groups in document order. Include direction and grouping, using the schema defaults only where the presence and lexical rules permit them. An empty valid group returns an empty series list. Return each series in XML order with its `idx` and `order` values. Neither value determines cache point positions. Validate singular data paths and refuse AlternateContent that may alter the data being exposed. Ignore unrelated style wrappers and extensions, including hidden/filtered series stored in extensions, under the documented result scope.

### Data sources and cache points

Preserve absent roles, present reference without a cache, and present empty cache as distinct states. Preserve a reference formula as its decoded XML string without trimming, parsing or following it. Return series name, category and value sources separately with their schema-permitted variants. The proposal covers string and numeric references and their caches. Represent a multi-level string reference as an unsupported source with its formula, leaving the category levels intact. See the open question on literals.

A cache exposes the optional declared `ptCount`, cache-level number format where allowed, and explicit point records with their unsigned indices. Keep per-point number formats where present. Holes have no record. Cache absence, an explicitly reported count of zero, and a cache with point count omitted remain separately observable. Do not infer an allocation size from the count or maximum index. Use storage proportional to explicit points, in XML order. Refuse duplicate indices, invalid unsigned values, indices outside a declared count, duplicate mandatory data fields, and points with missing values. Refusal applies to the complete read.

The proposed numeric contract preserves the decoded value string and a finite f64 parsed only after validating a decimal/exponent lexical grammar. Accept an optional sign, decimal point with digits on at least one side, and an optional exponent with signed integer exponent digits. Reject whitespace, non-finite keywords and overflow. Do not interpret formats as dates. Revisit the numeric projection before acceptance.

## Open owner choices

| Question | Recommendation |
| --- | --- |
| Q1. Multiple bar groups and combination charts | Return each 2D bar group and list the other plot group names. Return unsupported when no 2D bar group exists. |
| Q2. Literal sources | Include schema-valid `c:strLit` and `c:numLit`, plus literal series `c:v`. Keep absent roles explicit and retain the source formula for unsupported multi-level categories. |
| Q3. Numeric result | Include both the saved string and a strictly parsed finite f64, with raw format codes. If raw-only is preferred, specify the malformed-number behavior independently of conversion. |
| Q4. External-data metadata | Defer it. Return source formulas without resolving them. |

The sparse representation is a deliberate change from Opus's proposed dense Vec indexed by declared count. Either `ptCount` or an index can be an untrusted u32. Returning the explicit points bounds allocation by the data actually available to read.

## Verification before implementation and release

Review the resolved chart and role variant tables against vendored dml-chart.xsd. Compare decoded point strings, formats and explicit indices with a standalone isolated XML oracle. Compare supported ordinary values with the pinned python-pptx chart reader once its gap behavior is verified. Use the committed POI fixture and synthetic inputs for cache absent versus empty, large declared counts with few points, non-contiguous indices, values out of XML order, duplicate indices, bad numbers, both directions, empty groups, each selected plot/literal variant, alternate data paths and invalid relationship cases. Check that read success, unsupported cases and malformed inputs all leave saved bytes identical. Mutations should catch gap-to-zero conversion, sorting by series order, omitting a relationship-kind check, dropping point formats and bypassing the numeric grammar.

## Review provenance

Claude Opus completed a read-only herdr-cocla review of the #234 intake on 2026-12-01 (0 Blocker, 4 Major, 4 Minor). This proposal incorporates its scoping, relationship, lexical and fixture findings. The [issue review summary](https://github.com/cuzic/ooxml-rs/issues/234#issuecomment-7303956568) records dispositions and the remaining decisions. Review this revision after owner disposition and before setting Accepted.

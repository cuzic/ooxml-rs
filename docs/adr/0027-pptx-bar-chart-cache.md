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

The proposed API is `Presentation::bar_chart(&mut self, slide: usize, frame_id: u32) -> Result<BarChart>`. `BarChart` owns the bar groups and other plot group names in plot order. Each bar group contains its direction, optional grouping and series. Each series contains `idx`, `order`, name, categories and values. A source is `Absent`, `Ref { formula, cache }`, `Literal`, or `Unsupported { element, formula }`. Caches contain optional declared point count, optional numeric format and explicit indexed point records.

| Lookup gate | Proposed outcome |
| --- | --- |
| Shape ID in the existing slide shape traversal, including group members | Reuse `ShapeNotFound` and `AmbiguousShapeId`. Reuse `InsideAlternateContent` for a shape inside MC. |
| Graphic frame with standard chart graphic-data URI and exactly one direct chart child | Require `http://schemas.openxmlformats.org/drawingml/2006/chart` as the URI value and namespace of `chart`. Require a nonempty `id` attribute in `http://schemas.openxmlformats.org/officeDocument/2006/relationships`. Otherwise return proposed `NotAChart`. |
| Internal slide relation with that ID | Require the relationship type `http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart` and a resolvable present target. Follow SmartArt's precedent of relying on the relationship type and root rather than checking the content type separately. Use proposed `ChartPartUnavailable` for a missing, ambiguous, wrong-type or external relationship, a missing target, or a target XML parse failure. |
| Root and plot type | Require Transitional `c:chartSpace`. Return `UnsupportedContent` for a non-Transitional or wrong root and when there is no 2D bar group. |
| Data shape or lexical violation | Use proposed `ChartCacheMalformed` with group, series and role context where available. |

Return groups and series in XML order. Each bar group needs one `c:barDir`; a missing `val` defaults to `col`. An absent `c:grouping` stays absent; a present grouping with omitted `val` defaults to `clustered`. Report unknown enum lexemes explicitly. A valid group may have no series.

Require one direct `c:chart` and one direct `c:plotArea`. Missing or duplicated direct nodes are `ChartCacheMalformed`, except that a chartSpace-level AlternateContent with any Transitional `c:chart` descendant is `UnsupportedContent` before cardinality validation. Each bar series requires one `c:idx` and one `c:order`; `c:tx`, `c:cat` and `c:val` each occur at most once. A present role must have exactly one variant allowed for that role by the vendored chart XSD. References require one `c:f` and at most one matching cache. In each cache require at most one `c:ptCount` and at most one cache-level `c:formatCode` (numeric only). Each point requires one unqualified `idx` and one direct `c:v`. Match by expanded name. Require `c:v`, `c:f` and `c:formatCode` to have no element child. Comments and processing instructions are ignored.

Refuse AlternateContent directly on the lookup/data path (chart/plotArea/group/series/role/source/cache and text positions) and foreign children at those positions. Ignore unrelated chartSpace style wrappers, title/style subtrees and `c:extLst` contents. Document that filtered series in chart extensions are outside the visible result.

### Data sources and cache points

Preserve absent roles, present reference without a cache, and present empty cache as distinct states. Preserve a reference formula as its decoded XML string without trimming, parsing or following it. Decode XML entities, character references and CDATA through the parser. Keep Office `_xHHHH_` sequences as written for all strings in this slice. Return series name, category and value sources separately with their schema-permitted variants. The proposal covers string and numeric references and their caches. Represent a multi-level string reference as an unsupported source with its formula, leaving the category levels intact. See the open question on literals.

A cache exposes the optional declared `ptCount`, cache-level number format where allowed, and explicit point records with their unsigned indices. Keep per-point number formats where present. Holes have no record. Cache absence, an explicitly reported count of zero, and a cache with point count omitted remain separately observable. Do not infer an allocation size from the count or maximum index. Use storage proportional to explicit points, in XML order. Refuse duplicate indices, invalid unsigned values, indices outside a declared count, duplicate mandatory data fields, and points with missing values. Unsigned values require one or more ASCII digits fitting u32 and allow leading zeros. Category and value cache points are aligned by their index, independent of XML position. Refusal applies to the complete read.

The proposed numeric contract preserves the decoded value string and a finite f64 parsed only after validating a decimal/exponent lexical grammar. Use the full-string ASCII grammar `[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?`. Refuse whitespace, non-finite keywords and overflow to infinity. Accept finite rounding, underflow and signed zero. Do not interpret formats as dates. Revisit the numeric projection before acceptance.

The proposed `kind()` strings are `NotAChart`, `ChartPartUnavailable`, `ChartCacheMalformed` and `UnsupportedContent`; each has `cell() = None`. The error projection would map `NotAChart` to `InvalidInput` and the other three to `Refused`. This projection does not expose a Python chart API.

## Open owner choices

| Question | Recommendation |
| --- | --- |
| Q1. Multiple bar groups and combination charts | Return each 2D bar group and list the other plot group names. Return unsupported when no 2D bar group exists. |
| Q2. Literal sources | Include schema-valid `c:strLit` and `c:numLit`, plus literal series `c:v`. Keep absent roles explicit and retain the source formula for unsupported multi-level categories. |
| Q3. Numeric result | Include both the saved string and a strictly parsed finite f64, with raw format codes. If raw-only is preferred, specify the malformed-number behavior independently of conversion. |
| Q4. External-data metadata | Defer it. Return source formulas without resolving them. |
| Q5. Error projection | Approve the proposed variants, stable kinds, empty cell and InvalidInput/Refused mapping. |

The sparse representation is a deliberate change from Opus's proposed dense Vec indexed by declared count. Either `ptCount` or an index can be an untrusted u32. Returning the explicit points bounds allocation by the data actually available to read.

## Verification before implementation and release

Review the resolved chart and role variant tables against vendored dml-chart.xsd. Compare decoded point strings, formats and explicit indices with a standalone isolated XML oracle. Compare supported ordinary values with the pinned python-pptx chart reader for valid ordinary inputs. A synthetic POI fixture with numeric index 1 removed preserved the gap as `None` in python-pptx 1.0.2. Do not ask python-pptx to materialize oversized declared counts. Use the committed POI fixture and synthetic inputs for cache absent versus empty, large declared counts with few points, non-contiguous indices, values out of XML order, duplicate indices, integer and signed exponent numbers, invalid and non-finite numbers, both directions, empty groups, each selected plot/literal variant, alternate data paths and invalid relationship cases. Check that read success, unsupported cases and malformed inputs all leave saved bytes identical. Mutations should catch gap-to-zero conversion, sorting by series order, omitting a relationship-kind check, dropping point formats and bypassing the numeric grammar.

## Review provenance

Claude Opus completed a read-only herdr-cocla review of the #234 intake on 2026-12-01 (0 Blocker, 4 Major, 4 Minor). This proposal incorporates its scoping, relationship, lexical and fixture findings. The [issue review summary](https://github.com/cuzic/ooxml-rs/issues/234#issuecomment-7303956568) records dispositions and the remaining decisions. Review this revision after owner disposition and before setting Accepted.

The exact draft review of `fd1ddfe` found 0 Blocker, 3 Major, 3 Minor and 1 nit. Revision 2 specifies the numeric grammar (M1), API and lookup gates (M2), supported data-path cardinalities (M3), XML decoding and unsigned integers (m1), bar defaults (m2), and sparse point alignment (m3). The independent census explicitly selected direct frames. The reviewer also searched group frames and found the same 185 chart references. Opus withdrew the dense allocation recommendation.

[Round 2](../reviews/pr236-round2.md) reviewed `e5cb056` and found 0 Blocker, 0 Major, 2 Minor and 1 nit. Revision 3 resolves the root and chartSpace wrapper outcomes, records the proposed error projection and makes comment/PI treatment explicit. [Round 1](../reviews/pr236-round1.md) records the original findings.

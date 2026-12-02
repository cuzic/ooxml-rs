# PR #236 — Opus design review, round 1

Claude Opus, read-only via herdr-cocla. Recorded by Codex.
Reviewed commit: fd1ddfe3440b88fde6113a337de94148763d327b.

ADR-0027 at fd1ddfe: 0 Blocker, 3 Major, 3 Minor, 1 nit. The sparse point model is correct and I withdraw my earlier dense Vec-by-ptCount recommendation (a forged ptCount of u32::MAX would force a ~4G allocation). (M1) The numeric grammar as worded requires a decimal point, so the 377 of 1,091 cached bar values written as plain integers would refuse the whole read. (M2) Frame and relationship gates and the error contract are prose: 'direct' frame conflicts with the cited SmartArt lookup, which reaches group members; there are no exact QNames, URIs or content-type rule; error variants are left as 'reuse where they fit'; there is no type sketch. (M3) The data-path rules ('singular data paths', 'duplicate mandatory data fields', AlternateContent that 'may alter' data) are not decidable, and Core's RawNode::text() silently concatenates around child elements. Minors: _xHHHH_/ST_Xstring decoding and unsigned lexical forms are unpinned; absent c:grouping semantics; idx-based alignment across roles is not stated.

## S0 — Sparse explicit-point representation is correct; the earlier dense recommendation is withdrawn

My #234 review proposed Vec<Option<Point>> of length ptCount. Both ptCount and idx are untrusted u32, so that design lets an 80-byte part force a multi-GB allocation. Storage proportional to explicit points, with idx kept and refusal of idx ≥ declared ptCount, duplicates and missing v, is the right contract. Keep L49's rationale. See m3 for the one statement still missing.

- docs/adr/0027-pptx-bar-chart-cache.md@fd1ddfe L36, L49
- dml-chart.xsd CT_NumData/CT_StrData ptCount minOccurs=0, CT_NumVal/CT_StrVal idx xsd:unsignedInt

## M1 — The numeric grammar as worded rejects integer lexicals, and the whole read fails

Read literally, L38 requires a '.', and L36 makes any refusal apply to the complete read, so most real charts would fail. The exponent clause ('signed integer exponent digits') also leaves the sign's optionality ambiguous. The fixture's '8.200000000000001' hides the problem.

Pin the grammar as a regex over the XML-decoded text: ^[+-]?(\d+(\.\d*)?|\.\d+)([eE][+-]?\d+)?$ (no whitespace, no INF/NaN), then parse with f64::from_str. Refuse a result that is ±inf (overflow). State that underflow to 0/subnormal is accepted and that '-0' yields -0.0. Add integer, '.5', '5.', '1E3' and '1e+3' cases to the acceptance tests.

- docs/adr/0027-pptx-bar-chart-cache.md@fd1ddfe L38 ('decimal point with digits on at least one side')
- probe over pinned corpus bar groups (84): 1,091 numCache values, 377 in integer form (e.g. '3'), 0 rejected by the regex below

## M2 — Lookup, relationship gates and the error contract are not exact

'Direct' frame contradicts 'follow SmartArt', whose lookup reaches frames inside groups, so implementers will diverge on grouped charts. 'Bound relationship ID' does not say how the attribute is identified (by namespace URI, not prefix). The gates name no relationship-type URI or root namespace, and do not say whether the content type is checked. Without decided variants, ADR-0023's kind()/cell() and Python category mapping cannot be reviewed. There is no method name or result type sketch, unlike every accepted pptx ADR.

Add a gate table, each row with its error:

- frame: shapes_of + find_by_id over cNvPr@id, group members included (SmartArt parity) → ShapeNotFound / AmbiguousShapeId; frame inside a shape-tree mc:AlternateContent → InsideAlternateContent
- graphicData@uri == 'http://schemas.openxmlformats.org/drawingml/2006/chart' and exactly one child {http://schemas.openxmlformats.org/drawingml/2006/chart}chart carrying {http://schemas.openxmlformats.org/officeDocument/2006/relationships}id → otherwise NotAChart (new, like NotSmartArt); a ChartEx URI also → NotAChart
- slide relationship with that Id, Type == 'http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart', TargetMode not External, resolved target present → otherwise ChartPartUnavailable (new); state whether the [Content_Types] override must be the chart content type (recommendation: not checked, as for SmartArt)
- chart part parses, root {…/drawingml/2006/chart}chartSpace (Transitional URI; the Strict URI → UnsupportedContent) → otherwise ChartPartUnavailable / UnsupportedContent
- no c:barChart in c:chart/c:plotArea → UnsupportedContent (lists the plot-group local names)
- cache or data-path violation → ChartCacheMalformed { series, role, reason } (new)
- a ~10-line Rust sketch: Presentation::bar_chart(&mut self, slide: usize, frame_id: u32) -> Result<BarChart>; BarChart { groups, other_plot_groups }; BarGroup { bar_dir, grouping, series }; Series { idx, order, name, categories, values }; Source; Cache; Point

- docs/adr/0027-pptx-bar-chart-cache.md@fd1ddfe L26-L28 ('unique direct graphic frame', 'bound relationship ID', 'Existing error variants should be reused where their contract fits')
- crates/ooxml-pptx/src/read.rs:493-522 (shapes_of walks group members depth-first; find_by_id returns AmbiguousShapeId)
- crates/ooxml-pptx/src/write/smartart.rs:210-240 (precedent: find_by_id, InsideAlternateContent, uri, rel type, resolve, contains, root QName)
- crates/ooxml-pptx/src/error.rs (no chart variants today; UnsupportedContent(String) is Refused in bindings/python/src/errors.rs)

## M3 — Data-path and role rules are not decidable as written

'May alter' needs a positional rule. 'Singular' and 'duplicate mandatory' need per-element cardinalities. Unknown-namespace elements (mc:Ignorable vendors) directly inside c:ser or a cache are not classified. Because text() drops element children, '<c:v>1<x/>2</c:v>' would read as '12' unless forbidden.

A cardinality table per element (from the XSD rows above), matched by expanded name in the chart namespace: more than the maximum, or a missing required child, → ChartCacheMalformed. Any mc:AlternateContent that is a descendant of c:chart (plotArea, groups, series, sources, caches) → UnsupportedContent; other wrappers (chartSpace style) are ignored. Elements in other namespaces: ignored only inside c:extLst, otherwise UnsupportedContent. c:v, c:f and c:formatCode must have no element children (comments and PIs ignored) → ChartCacheMalformed.

- docs/adr/0027-pptx-bar-chart-cache.md@fd1ddfe L30 ('Validate singular data paths', 'refuse AlternateContent that may alter the data'), L34, L36 ('duplicate mandatory data fields')
- dml-chart.xsd EG_SerShared (idx 1, order 1, tx 0..1), CT_BarSer (cat/val 0..1), CT_SerTx / CT_AxDataSource / CT_NumDataSource (exactly one choice child), CT_NumRef/CT_StrRef (f 1, cache 0..1), CT_NumData (formatCode 0..1, ptCount 0..1, pt*), CT_NumVal (v 1)
- crates/ooxml-core/src/xml/node.rs:422 RawNode::text() concatenates text children and skips element children
- corpus: all 153 chart-level wrappers sit directly under chartSpace and hold only style; 0 element children inside c:v/c:f

## m1 — Decoding and unsigned lexical forms are unpinned

'Decoded' could mean XML entity decoding only, or also ST_Xstring _xHHHH_ decoding. c:f is xsd:string and must never be _x-decoded. For unsigned values, the XSD admits whitespace and '+' (as in ADR-0026).

State: strings = XML-decoded text (entities, character references, CDATA; parser end-of-line normalisation) with no _xHHHH_ decoding in slice 1 (owner O2). Unsigned attributes (ptCount/idx/order/pt@idx) = 1+ ASCII digits ≤ u32::MAX, leading zeros allowed, nothing else.

- docs/adr/0027-pptx-bar-chart-cache.md@fd1ddfe L34 ('decoded XML string'), L36 ('invalid unsigned values')
- shared-commonSimpleTypes.xsd ST_Xstring (Office uses _xHHHH_ escapes; repo decoder crates/ooxml-xlsx/src/escape.rs:1-30, xlsx-only)
- CT_UnsignedInt val xsd:unsignedInt required; corpus: 0 _xHHHH_ in chart c:v/c:f/formatCode, 0 non-digit uint lexicals

## m2 — Bar direction and grouping defaults are underspecified



A missing c:barDir element → ChartCacheMalformed; c:barDir without val → col. c:grouping absent → reported as absent (Option::None, no default invented); grouping without val → clustered. Report unknown enum text raw (EnumValue::Unknown, as elsewhere).

- docs/adr/0027-pptx-bar-chart-cache.md@fd1ddfe L30
- dml-chart.xsd EG_BarChartShared barDir minOccurs=1, grouping minOccurs=0; CT_BarDir@val default 'col'; CT_BarGrouping@val default 'clustered'
- corpus: c:grouping present in 84/84 bar groups (clustered 73, stacked 6, percentStacked 5)

## m3 — Cross-role alignment of sparse points is not stated



State that pt@idx is the category position shared by the cat and val caches of a series. Consumers join on idx, never on XML position. Points are returned in XML order, not sorted, and the length is ptCount when declared.

- docs/adr/0027-pptx-bar-chart-cache.md@fd1ddfe L30 ('Neither value determines cache point positions'), L36
- corpus: sparse value caches 11, category 7, name 2

## n1 — Corpus method wording

My probe walked every slide graphicData at any depth (groups included) and also found 185, so the counts agree, but the method sentence should match the lookup rule chosen in M2.

- docs/adr/0027-pptx-bar-chart-cache.md@fd1ddfe L16 ('considered direct slide graphic frames')

## Owner questions

**O1** Numeric projection (ADR Q3)?

Raw decoded text plus a finite f64 under M1's regex. Overflow is refused; underflow is accepted.

**O2** Decode ST_Xstring _xHHHH_ escapes in cached strings and formatCodes?

No in slice 1: return XML-decoded text verbatim and document it (0 corpus hits). Decoding later requires moving escape::decode to core; never decode c:f.

**O3** Should frames inside groups be addressable?

Yes, SmartArt parity (shapes_of/find_by_id); frames inside AlternateContent stay refused.

**O4** Error variants?

New NotAChart, ChartPartUnavailable and ChartCacheMalformed{series, role, reason}; reuse ShapeNotFound, AmbiguousShapeId, InsideAlternateContent and UnsupportedContent (non-bar plot, Strict root, AlternateContent on the data path). Record the Python categories (InvalidInput vs Refused) per ADR-0023.

**O5** Absent c:grouping: absent or clustered?

Report as absent (Option); default only an attribute-less c:grouping to clustered.

**O6** ADR Q1, Q2 and Q4 as written?

Accept: bar groups plus other plot names; include strLit/numLit and literal tx c:v; defer externalData.

//! The delete's table/pivot prefilter (`scan::part_lacks_markers`): a part
//! without any marker `check_tables_and_pivots` looks for is not parsed. The
//! skip must never hide a refusal, so every case runs with the prefilter on
//! and off and the two must agree (the output bytes, or the refusal and an
//! unchanged package).

use super::scan::prefilter_mode::MARKERS_OFF;
use super::scan::part_lacks_markers;
use super::scan_prefilter_tests::{book, hex};
use crate::Workbook;

const RELS_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PIVOT_CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
const CUSTOM_CT: &str = "application/vnd.ms-excel.custom+xml";

/// Where the spelling `f` is placed (outside the deleted sheet's closed set).
#[derive(Clone, Copy, Debug)]
enum At {
    /// a well-formed custom part `<root>f</root>`
    Custom,
    /// a custom part that is not well-formed
    Broken,
    /// a pivot cache definition
    Pivot,
    /// a pivot cache definition that is not well-formed
    BrokenPivot,
    /// the host worksheet, after its `sheetData`
    HostSheet,
    /// the text of a defined name in the workbook part (`<f>` dropped) (#599 m1)
    Name,
    /// a relationships part (of the custom part) (#599 m1)
    Rels,
    /// a custom part that is not UTF-8 (a 0xFF byte before the spelling): the parse fails and
    /// the fall-back reads the lossy text (#599 m1)
    BadUtf8,
}

const PLACES: [At; 8] = [At::Custom, At::Broken, At::Pivot, At::BrokenPivot, At::HostSheet, At::Name, At::Rels, At::BadUtf8];

/// The placeholder `case` turns into a 0xFF byte (`book` takes text).
const FF: &str = "@@FF@@";

/// Spellings: structured references (hidden or not), slicers, pivot and
/// consolidation sources, and noise.
fn spellings() -> Vec<String> {
    let mut v: Vec<String> = [
        // structured references to T1 (the deleted sheet's table) and look-alikes
        "<f>T1[Col]</f>",
        "<f>SUM(t1[#All])</f>",
        "<f>T10[Col]</f>",
        "<f>T1 [Col]</f>",
        "<f>&#84;1[Col]</f>",
        "<f>T1&#91;Col]</f>",
        "<f>T1<!--c-->[Col]</f>",
        "<f><![CDATA[T1[Col]]]></f>",
        "<f>T1<b/>[Col]</f>",
        "<f>T1<b>zz</b>[Col]</f>",
        "<f>_x0054_1[Col]</f>",
        r#"<a v="T1[Col]"/>"#,
        r#"<a v="T1&#91;Col]"/>"#,
        r#"<a v="t1&amp;[Col]"/>"#,
        r#"<a v="Sales[Col]"/>"#,
        // slicers
        r#"<x15:tableSlicerCache xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main" tableId="1"/>"#,
        r#"<tableSlicerCache tableId="2"/>"#,
        r#"<tableSlicerCache tableId="&#49;"/>"#,
        // pivot sources
        r#"<worksheetSource sheet="Data" ref="A1:B3"/>"#,
        r#"<worksheetSource sheet="DATA" ref="A1:B3"/>"#,
        r#"<worksheetSource sheet="Other" ref="A1:B3"/>"#,
        r#"<worksheetSource sheet="D&#97;ta" ref="A1:B3"/>"#,
        r#"<worksheetSource sheet="_x0044_ata" ref="A1:B3"/>"#,
        r#"<worksheetSource name="T1"/>"#,
        r#"<worksheetSource name="N1"/>"#,
        r#"<worksheetSource name="N2"/>"#,
        r#"<worksheetSource name="N3"/>"#,
        r#"<p:worksheetSource xmlns:p="urn:x" sheet="Data"/>"#,
        // consolidation sources
        r#"<rangeSet sheet="Data" ref="A1:B2"/>"#,
        r#"<rangeSet sheet="Other" ref="A1:B2"/>"#,
        r#"<dataRef sheet="Data" ref="A1:B2"/>"#,
        r#"<dataRef sheet="data" ref="A1:B2"/>"#,
        // noise
        "<t>Data</t>",
        "<t>hello</t>",
        "<?pi worksheetSource?><t>x</t>",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    v.push(format!(r#"<worksheetSource xmlns:r="{RELS_NS}" r:id="rId9" sheet="Data"/>"#));
    v
}

fn case(at: At, f: &str, with_table: bool) -> Vec<u8> {
    let table_tail = format!(r#"<tableParts xmlns:r="{RELS_NS}" count="1"><tablePart r:id="rId1"/></tableParts>"#);
    let data_rows = r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Col</t></is></c><c r="B1" t="inlineStr"><is><t>B</t></is></c></row>"#;
    let host_tail = match at {
        At::HostSheet => format!("<extLst><ext uri=\"urn:probe\">{f}</ext></extLst>"),
        _ => String::new(),
    };
    let mut extra: Vec<(String, String, String)> = Vec::new();
    if with_table {
        extra.push((
            "xl/worksheets/_rels/sheet2.xml.rels".into(),
            "application/vnd.openxmlformats-package.relationships+xml".into(),
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#.into(),
        ));
        extra.push((
            "xl/tables/table1.xml".into(),
            "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml".into(),
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><table xmlns="{}" id="1" name="T1" displayName="T1" ref="A1:B3"><tableColumns count="2"><tableColumn id="1" name="Col"/><tableColumn id="2" name="B"/></tableColumns></table>"#, crate::SML_NS),
        ));
    }
    match at {
        At::Custom => extra.push(("xl/extra/probe.xml".into(), CUSTOM_CT.into(), format!("<root>{f}</root>"))),
        At::Broken => extra.push(("xl/extra/probe.xml".into(), CUSTOM_CT.into(), format!("<root><unclosed>{f}"))),
        At::Pivot => extra.push(("xl/pivotCache/pivotCacheDefinition1.xml".into(), PIVOT_CT.into(), format!("<pivotCacheDefinition><cacheSource>{f}</cacheSource></pivotCacheDefinition>"))),
        At::BrokenPivot => extra.push(("xl/pivotCache/pivotCacheDefinition1.xml".into(), PIVOT_CT.into(), format!("<pivotCacheDefinition><unclosed>{f}"))),
        At::HostSheet | At::Name => {}
        At::Rels => extra.push((
            "xl/extra/_rels/probe.xml.rels".into(),
            "application/vnd.openxmlformats-package.relationships+xml".into(),
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{f}</Relationships>"#),
        )),
        At::BadUtf8 => extra.push(("xl/extra/probe.xml".into(), CUSTOM_CT.into(), format!("<root>{FF}{f}</root>"))),
    }
    let data_tail = if with_table { table_tail.as_str() } else { "" };
    let sheets = [("Host", "", host_tail.as_str()), ("Data", data_rows, data_tail), ("Other", "", "")];
    let mut names = r#"<definedName name="N1">Data!$A$1</definedName><definedName name="N2">N1+1</definedName><definedName name="N3">Other!$A$1</definedName>"#.to_owned();
    if let At::Name = at {
        let text = f.strip_circumfix("<f>", "</f>").unwrap_or(f);
        names.push_str(&format!(r#"<definedName name="P">{text}</definedName>"#));
    }
    let extra: Vec<(&str, &str, &str)> = extra.iter().map(|(p, c, b)| (p.as_str(), c.as_str(), b.as_str())).collect();
    let bytes = book(&sheets, &names, &extra);
    if let At::BadUtf8 = at { with_ff(&bytes) } else { bytes }
}

/// `bytes` with every `FF` placeholder of `xl/extra/probe.xml` replaced by the byte 0xFF.
fn with_ff(bytes: &[u8]) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let name = e.name().unwrap().into_owned();
        let mut body = Vec::new();
        e.read_to_end(&mut body).unwrap();
        if name == "xl/extra/probe.xml" {
            let at = body.windows(FF.len()).position(|w| w == FF.as_bytes()).unwrap();
            body.splice(at..at + FF.len(), [0xff]);
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&body).unwrap();
    }
    out.finish().unwrap().into_inner()
}

fn outcome(input: &[u8]) -> String {
    let Ok(mut wb) = Workbook::from_bytes(input.to_vec()) else { return "open refused".to_owned() };
    let before = Workbook::from_bytes(input.to_vec()).unwrap().to_bytes().unwrap();
    match wb.delete_sheet("Data") {
        Ok(rewritten) => format!("ok {} {:?}", rewritten.len(), hex(&wb.to_bytes().unwrap())),
        Err(e) => {
            // Err => byte-identical
            assert_eq!(wb.to_bytes().unwrap(), before, "a refused delete changed the package: {e}");
            format!("err {e}")
        }
    }
}

fn run_corpus(off: bool) -> Vec<(String, String)> {
    MARKERS_OFF.with(|m| m.set(off));
    let mut out = Vec::new();
    for with_table in [true, false] {
        for f in spellings() {
            for at in PLACES {
                out.push((format!("table {with_table} {at:?} {f:?}"), outcome(&case(at, &f, with_table))));
            }
        }
    }
    MARKERS_OFF.with(|m| m.set(false));
    out
}

#[test]
fn delete_prefilter_agrees_with_the_full_check_on_the_fixed_corpus() {
    let reference = run_corpus(true);
    let refused = reference.iter().filter(|(_, o)| o.starts_with("err")).count();
    let deleted = reference.iter().filter(|(_, o)| o.starts_with("ok")).count();
    let opened = reference.iter().filter(|(_, o)| *o != "open refused").count();
    assert!(refused > 50 && deleted > 50 && opened == reference.len(), "the corpus has teeth: {refused} refusals, {deleted} deletes, {opened} opened of {}", reference.len());
    // every refusal kind of `check_tables_and_pivots` occurs
    for kind in ["is used elsewhere", "is the source of a pivot cache", "<rangeSet> attribute sheet", "<dataRef> attribute sheet"] {
        assert!(reference.iter().any(|(_, o)| o.starts_with("err") && o.contains(kind)), "no refusal mentioning {kind:?}");
    }
    // #599 m1: the refusal stays for a defined name, a relationships part and a part that is not UTF-8
    for at in ["Name", "Rels", "BadUtf8"] {
        let key = format!("table true {at} \"<f>T1[Col]</f>\"");
        let o = reference.iter().find(|(k, _)| *k == key).map(|(_, o)| o.as_str());
        assert!(o.is_some_and(|o| o.starts_with("err") && o.contains("is used elsewhere")), "{key}: {o:?}");
    }
    let on = run_corpus(false);
    let diffs: Vec<String> = on.iter().zip(&reference).filter(|(a, b)| a.1 != b.1).map(|(a, b)| format!("{}: on {} / off {}", a.0, a.1, b.1)).collect();
    assert!(diffs.is_empty(), "prefilter changed the outcome of: {diffs:#?}");
}

#[test]
fn the_delete_prefilter_is_not_vacuous() {
    let m = ["worksheetSource", "rangeSet", "dataRef"];
    let t = ["worksheetSource", "rangeSet", "dataRef", "[", "tableSlicerCache"];
    assert!(part_lacks_markers(b"<worksheet><sheetData><row><c><v>1</v></c></row></sheetData></worksheet>", &t));
    assert!(part_lacks_markers(b"<a><f>T1[x]</f></a>", &m));
    assert!(!part_lacks_markers(b"<a><f>T1[x]</f></a>", &t));
    assert!(!part_lacks_markers(b"<a><worksheetSource sheet=\"x\"/></a>", &m));
    assert!(!part_lacks_markers(b"<a><f>T1&#91;x]</f></a>", &t));
    assert!(!part_lacks_markers(b"<a><!-- --></a>", &m));
    assert!(!part_lacks_markers(b"\xff\xfe<\0a\0/\0>\0", &m));
    assert!(!part_lacks_markers(b"<a>\xff</a>", &m));
}

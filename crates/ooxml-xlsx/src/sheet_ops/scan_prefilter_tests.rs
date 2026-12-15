//! The closed-world scan's prefilter (`scan::cannot_mention`): a part whose
//! raw text cannot spell the sheet in prefix form is not scanned. The skip must
//! never hide a refusal, so every case runs with the prefilter on and off and
//! the two must agree on the outcome (the output bytes, or the refusal and an
//! unchanged package).
//!
//! `OOXML_RENAME_DUMP=<dir>` writes every input and its output (or refusal) to
//! files, so another tree can run the same renames and compare the bytes.

use std::io::{Cursor, Write};

use super::scan::prefilter_mode::{MODE, Mode};
use super::scan::cannot_mention;
use crate::Workbook;

const SML: &str = crate::SML_NS;

fn xml_attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// A hand-built workbook: sheets with the XML that follows their `sheetData`
/// (a host sheet's validations, say), defined names, and extra parts.
pub(super) fn book(sheets: &[(&str, &str, &str)], defined_names: &str, extra: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    let mut ct = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#);
    let mut rels = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    let mut sh = String::new();
    let mut parts: Vec<(String, String)> = Vec::new();
    for (i, (name, data, tail)) in sheets.iter().enumerate() {
        let n = i + 1;
        parts.push((format!("xl/worksheets/sheet{n}.xml"), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{SML}"><sheetData>{data}</sheetData>{tail}</worksheet>"#)));
        ct.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        rels.push_str(&format!(r#"<Relationship Id="rId{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{n}.xml"/>"#));
        sh.push_str(&format!(r#"<sheet name="{}" sheetId="{n}" r:id="rId{n}"/>"#, xml_attr(name)));
    }
    for (part, content_type, body) in extra {
        ct.push_str(&format!(r#"<Override PartName="/{part}" ContentType="{content_type}"/>"#));
        parts.push((part.to_string(), body.to_string()));
    }
    ct.push_str("</Types>");
    rels.push_str("</Relationships>");
    let dn = if defined_names.is_empty() { String::new() } else { format!("<definedNames>{defined_names}</definedNames>") };
    let wb = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{SML}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{sh}</sheets>{dn}</workbook>"#);
    let top = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    let mut all = vec![
        ("[Content_Types].xml".to_string(), ct),
        ("_rels/.rels".to_string(), top.to_string()),
        ("xl/workbook.xml".to_string(), wb),
        ("xl/_rels/workbook.xml.rels".to_string(), rels),
    ];
    all.extend(parts);
    for (n, b) in all {
        zw.start_file(n, o).unwrap();
        zw.write_all(b.as_bytes()).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

/// Where the spelling `f` is placed in the host sheet or beside it.
#[derive(Clone, Copy, Debug)]
enum At {
    Validation,
    ConditionalFormat,
    /// a drawing part with a reference-shaped attribute
    DrawingAttribute,
    /// a part that is not well-formed XML
    BrokenPart,
    /// a cell formula (rewritten, not refused)
    CellFormula,
    DefinedName,
    /// text of a cached value (neither a rewrite nor a refusal)
    CachedValue,
    /// `hyperlink/@location` (rewritten)
    Hyperlink,
    /// a chart series formula (rewritten)
    Chart,
    /// the same chart after a leading PI with an unclosed quote (PR #581 M2)
    ChartAfterPi,
}

const PLACES: [At; 10] = [At::Validation, At::ConditionalFormat, At::DrawingAttribute, At::BrokenPart, At::CellFormula, At::DefinedName, At::CachedValue, At::Hyperlink, At::Chart, At::ChartAfterPi];

fn case(at: At, sheets: &[&str], f: &str) -> Vec<u8> {
    // sheet 0 is the host; `f` is XML text, spelled as the part holds it
    let (mut data, mut tail, mut names) = (String::new(), String::new(), String::new());
    let mut extra: Vec<(&str, &str, String)> = Vec::new();
    match at {
        At::Validation => tail = format!(r#"<dataValidations count="1"><dataValidation type="list" sqref="A1"><formula1>{f}</formula1></dataValidation></dataValidations>"#),
        At::ConditionalFormat => tail = format!(r#"<conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"><formula>{f}</formula></cfRule></conditionalFormatting>"#),
        At::DrawingAttribute => extra.push(("xl/drawings/drawing1.xml", "application/vnd.openxmlformats-officedocument.drawing+xml", format!(r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"><xdr:clientData fmlaLink="{}"/></xdr:wsDr>"#, f.replace('"', "&quot;")))),
        At::BrokenPart => extra.push(("xl/extra/broken.xml", "application/vnd.ms-excel.custom+xml", format!("<root><unclosed>{f}"))),
        At::CellFormula => data = format!(r#"<row r="1"><c r="A1"><f>{f}</f></c></row>"#),
        At::DefinedName => names = format!(r#"<definedName name="N1">{f}</definedName>"#),
        At::Hyperlink => tail = format!(r#"<hyperlinks><hyperlink ref="A1" location="{f}"/></hyperlinks>"#),
        At::Chart | At::ChartAfterPi => extra.push(("xl/charts/chart1.xml", "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", format!(r#"{}<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:ser><c:val><c:numRef><c:f>{f}</c:f></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#, if matches!(at, At::ChartAfterPi) { "<?foo '?>" } else { "" }))),
        At::CachedValue => data = format!(r#"<row r="1"><c r="A1" t="str"><v>{f}</v></c></row>"#),
    }
    let rest: Vec<(&str, String, String)> = sheets.iter().map(|n| (*n, String::new(), String::new())).collect();
    let mut all: Vec<(&str, &str, &str)> = Vec::new();
    for (i, (n, _, _)) in rest.iter().enumerate() {
        if i == 0 {
            all.push((n, &data, &tail));
        } else {
            all.push((n, "", ""));
        }
    }
    let extra: Vec<(&str, &str, &str)> = extra.iter().map(|(p, c, b)| (*p, *c, b.as_str())).collect();
    book(&all, &names, &extra)
}

fn outcome(input: &[u8], old: &str, new: &str) -> String {
    let Ok(mut wb) = Workbook::from_bytes(input.to_vec()) else { return "open refused".to_owned() };
    let before = Workbook::from_bytes(input.to_vec()).unwrap().to_bytes().unwrap();
    match wb.rename_sheet(old, new) {
        Ok(rewritten) => format!("ok {} {:?}", rewritten.len(), hex(&wb.to_bytes().unwrap())),
        Err(e) => {
            // Err => byte-identical
            assert_eq!(wb.to_bytes().unwrap(), before, "a refused rename changed the package: {e}");
            format!("err {e}")
        }
    }
}

pub(super) fn hex(bytes: &[u8]) -> String {
    // a digest is enough to compare two outcomes
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}/{}", bytes.len())
}

/// `(sheet to rename, other sheets, spellings of references to it)`.
fn corpus() -> Vec<(&'static str, Vec<&'static str>, Vec<String>)> {
    let q = |n: &str| format!("'{}'", n.replace('\'', "''"));
    let mut out = Vec::new();
    // (name, XML-escaped name as a formula spells it, `other` sheets that
    // contain it as a prefix, suffix or 3-D partner)
    // `Qux` is in no tag name, so a part holding only a split spelling of it has no raw hit
    let names: [(&str, &str, Vec<&str>); 9] = [
        ("Data", "Data", vec!["Data2", "xData", "Zed"]),
        ("It's", "It&apos;s", vec!["It", "Its", "Zed"]),
        ("My Sheet", "My Sheet", vec!["My", "Sheet", "My Sheet 2", "Zed"]),
        ("Sheet1", "Sheet1", vec!["Sheet10", "Sheet2", "Sheet3", "Zed"]),
        ("R&D", "R&amp;D", vec!["R", "D", "Zed"]),
        ("Dätä", "Dätä", vec!["Zed"]),
        ("Kb", "Kb", vec!["Zed"]),
        ("a", "a", vec!["ab", "ba", "Zed"]),
        ("Qux", "Qux", vec!["Zed"]),
    ];
    for (name, spelled, others) in names {
        let plain = if spelled.contains(' ') || spelled.contains("&apos;") { q(spelled) } else { spelled.to_owned() };
        let quoted_form = |inner: &str| format!("&apos;{}&apos;", inner.replace("&apos;", "&apos;&apos;"));
        let mut fs = vec![
            format!("{plain}!A1"),
            format!("{}!A1", plain.to_uppercase()),
            format!("{}!A1", plain.to_lowercase()),
            format!("{}!$A$1:$B$2", quoted_form(spelled)),
            format!("SUM({}!A1:A3,1)", quoted_form(spelled)),
            format!("{}!A1:B2+{}!C3", quoted_form(spelled), quoted_form(spelled)),
            // 3-D, the sheet an endpoint
            format!("SUM({plain}:Zed!A1)"),
            format!("SUM(Zed:{plain}!A1)"),
            format!("SUM({}!A1)", quoted_form(&format!("{spelled}:Zed"))),
            format!("SUM({}!A1)", quoted_form(&format!("Zed:{spelled}"))),
            // not references to it
            spelled.to_owned(),
            format!("x{spelled}!A1"),
            format!("{spelled}x!A1"),
            format!("{spelled}.x!A1"),
            format!("[1]{plain}!A1"),
            format!("[0]{plain}!A1"),
            format!("{}[[#This Row],[{spelled}]]", "Table1"),
            format!("Table1[{spelled}]"),
            format!("\"{plain}!A1\""),
            // spellings that only the decoded text shows
            format!("{}!A1", spelled.chars().map(|c| if c.is_ascii_alphabetic() { format!("&#{};", c as u32) } else { c.to_string() }).collect::<String>()),
            format!("{}!A1", spelled.chars().map(|c| if c.is_ascii_alphabetic() { format!("_x{:04X}_", c as u32) } else { c.to_string() }).collect::<String>()),
            format!("{}<!---->!A1", spelled),
            format!("<![CDATA[{plain}]]>!A1"),
            format!("{plain}&#33;A1"),
            format!("{plain}&#x21;A1"),
            format!("{}!A1", spelled.replace('a', "&#97;")),
            format!("{}!A1", spelled.replace('\'', "&#39;")),
            format!("{plain}\n!A1"),
            // an element's text runs on across a child element (PR #581 M1)
            split(spelled, "<x/>"),
            split(spelled, "<x a=\"1\"/>"),
            split(spelled, "<x>zz</x>"),
            split(spelled, "<x a=\"1\">zz</x>"),
            // not a split: the first half is the child's text, the element's own text is only the rest
            {
                let (a, b) = spelled.split_at(spelled.chars().next().map_or(0, char::len_utf8));
                format!("<x>{a}</x>{b}!A1")
            },
            // a longer name that contains this one after a prefix or before a suffix
        ];
        if spelled == "Kb" {
            fs.push("\u{212A}b!A1".to_owned());
            fs.push("'\u{212A}b'!A1".to_owned());
        }
        for other in &others {
            fs.push(format!("{}!A1", if other.contains(' ') { q(other) } else { (*other).to_owned() }));
            fs.push(format!("SUM({plain}:{}!A1)", if other.contains(' ') { q(other) } else { (*other).to_owned() }).replace(&format!("{plain}:'"), &format!("'{spelled}:")));
        }
        let mut sheets = vec![name];
        sheets.extend(others.iter().copied());
        out.push((name, sheets, fs));
    }
    out
}

/// `{first character}{child}{rest}!A1`
fn split(spelled: &str, child: &str) -> String {
    let (a, b) = spelled.split_at(spelled.chars().next().map_or(0, char::len_utf8));
    format!("{a}{child}{b}!A1")
}

fn run_corpus() -> Vec<(String, String)> {
    let mut results = Vec::new();
    for (name, sheets, fs) in corpus() {
        // the host (sheet 0) holds the references, sheets: renamed one first
        let mut order: Vec<&str> = vec!["Host"];
        order.extend(sheets.iter().copied());
        for f in &fs {
            for at in PLACES {
                let input = case(at, &order, f);
                let label = format!("{name:?} {at:?} {f:?}");
                results.push((label, outcome(&input, name, "Renamed")));
            }
        }
    }
    results
}

fn with_mode(mode: Mode) -> Vec<(String, String)> {
    MODE.with(|m| m.set(mode));
    let r = run_corpus();
    MODE.with(|m| m.set(Mode::On));
    r
}

fn differences(mode: Mode, reference: &[(String, String)]) -> Vec<String> {
    with_mode(mode).iter().zip(reference).filter(|(a, b)| a.1 != b.1).map(|(a, _)| a.0.clone()).collect()
}

#[test]
fn prefilter_agrees_with_the_full_scan_on_the_fixed_corpus() {
    let reference = with_mode(Mode::Off);
    let refused = reference.iter().filter(|(_, o)| o.starts_with("err")).count();
    let renamed = reference.iter().filter(|(_, o)| o.starts_with("ok")).count();
    assert!(refused > 100 && renamed > 100, "the corpus has teeth: {refused} refusals, {renamed} renames");
    let diffs = differences(Mode::On, &reference);
    assert!(diffs.is_empty(), "prefilter changed the outcome of: {diffs:#?}");
    if let Some(dir) = std::env::var_os("OOXML_RENAME_DUMP") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        // what this tree does (prefilter on): each input, and the output bytes or the refusal,
        // so another tree can run the same renames and compare the files
        let mut index = String::new();
        let mut k = 0;
        for (name, sheets, fs) in corpus() {
            let mut order: Vec<&str> = vec!["Host"];
            order.extend(sheets.iter().copied());
            for f in &fs {
                for at in PLACES {
                    let input = case(at, &order, f);
                    std::fs::write(dir.join(format!("{k:05}.in.xlsx")), &input).unwrap();
                    let Ok(mut wb) = Workbook::from_bytes(input) else {
                        std::fs::write(dir.join(format!("{k:05}.err")), "open refused").unwrap();
                        index.push_str(&format!("{k:05}\t{name}\n"));
                        k += 1;
                        continue;
                    };
                    match wb.rename_sheet(name, "Renamed") {
                        Ok(_) => std::fs::write(dir.join(format!("{k:05}.out.xlsx")), wb.to_bytes().unwrap()).unwrap(),
                        Err(e) => std::fs::write(dir.join(format!("{k:05}.err")), e.to_string()).unwrap(),
                    }
                    index.push_str(&format!("{k:05}\t{name}\n"));
                    k += 1;
                }
            }
        }
        std::fs::write(dir.join("cases.tsv"), index).unwrap();
    }
}

#[test]
fn the_prefilter_is_not_vacuous() {
    // a part that does not mention the name is skipped, one that might is not
    assert!(cannot_mention(b"<a><b>nothing here</b></a>", "Data"));
    assert!(!cannot_mention(b"<a><f>data!A1</f></a>", "Data"));
    assert!(!cannot_mention(b"<a><f>'my sheet'!A1</f></a>", "My Sheet"));
    assert!(!cannot_mention(b"<a><f>Zed:Sheet1!A1</f></a>", "Sheet1"));
    assert!(!cannot_mention(b"<a><f>'It''s'!A1</f></a>", "It's"));
}

#[test]
fn spellings_that_hide_the_name_from_a_raw_search_are_not_skipped() {
    for part in [
        "<f>D&#97;ta!A1</f>",
        "<f>_x0044_ata!A1</f>",
        "<f>Da<!---->ta!A1</f>",
        "<f><![CDATA[Da]]>ta!A1</f>",
        "<?xml version=\"1.0\"?><f>x</f><?pi?>",
        "<!DOCTYPE x [<!ENTITY e \"Data\">]><f>&e;!A1</f>",
    ] {
        assert!(!cannot_mention(part.as_bytes(), "Data"), "{part}");
    }
    // UTF-16 and bytes that are not UTF-8 are scanned
    assert!(!cannot_mention(&[0xff, 0xfe, b'x', 0], "Data"));
    assert!(!cannot_mention(&[b'<', 0xc3, b'>'], "Data"));
    // `_xlfn.` is not an escape
    assert!(cannot_mention(b"<f>_xlfn.XLOOKUP(1,A:A,B:B)</f>", "Data"));
}

#[test]
fn the_needle_skips_what_a_value_can_spell_differently() {
    // whitespace in an attribute is normalized, so only a run without it is searched
    assert!(!cannot_mention(b"<a ref=\"'My\n Sheet'!A1\"/>", "My Sheet"));
    // an apostrophe is spelled `&apos;`: the runs on each side are searched
    assert!(!cannot_mention(b"<a>&apos;It&apos;&apos;s&apos;!A1</a>", "It's"));
    // Kelvin sign and long s fold to ASCII letters
    assert!(!cannot_mention("<a>\u{212A}b!A1</a>".as_bytes(), "Kb"));
    assert!(!cannot_mention("<a>\u{17F}heet1!A1</a>".as_bytes(), "Sheet1"));
    assert!(cannot_mention("<a>\u{212A}c!A1</a>".as_bytes(), "Kb"));
    // a name with nothing searchable is never skipped
    // capital sharp s lowercases to `ß` but `ß` upper-cases to `SS`
    assert!(!cannot_mention("<a>\u{1e9e}!A1</a>".as_bytes(), "\u{1e9e}"));
    assert!(!cannot_mention("<a>\u{3a3}!A1</a>".as_bytes(), "\u{3c2}"));
    assert!(!cannot_mention(b"<a/>", "'"));
    assert!(!cannot_mention(b"<a/>", ""));
}

#[test]
fn per_character_fold_is_the_string_fold_up_to_final_sigma() {
    use crate::formula::precedents::fold;
    let perchar = |s: &str| -> String { s.chars().flat_map(|c| c.to_uppercase().flat_map(char::to_lowercase)).collect() };
    for c in (0..=char::MAX as u32).filter_map(char::from_u32) {
        let s = c.to_string();
        assert_eq!(fold(&s).replace('\u{3c2}', "\u{3c3}"), perchar(&s), "{c:?}");
    }
    // the one context rule of the string fold (final sigma), in a few shapes
    for s in ["\u{3a3}", "\u{391}\u{3a3}", "\u{391}\u{3a3}\u{392}", "a\u{3a3}!", "\u{3c2}", "\u{3c3}"] {
        assert_eq!(fold(s).replace('\u{3c2}', "\u{3c3}"), perchar(s), "{s:?}");
    }
    assert!(!perchar("\u{3a3}\u{3c2}").contains('\u{3c2}'));
}

#[test]
fn mutant_prefilter_missing_quoted_names_is_killed() {
    let reference = with_mode(Mode::Off);
    let diffs = differences(Mode::MissesQuoted, &reference);
    assert!(!diffs.is_empty(), "the corpus does not see a prefilter that misses quoted names");
    assert!(diffs.iter().any(|d| d.contains("My Sheet") && d.contains("&apos;My Sheet&apos;")), "{diffs:#?}");
}

#[test]
fn mutant_prefilter_missing_3d_endpoints_is_killed() {
    let reference = with_mode(Mode::Off);
    let diffs = differences(Mode::MissesEndpoints, &reference);
    assert!(!diffs.is_empty(), "the corpus does not see a prefilter that misses 3-D endpoints");
    assert!(diffs.iter().any(|d| d.contains("SUM(Sheet1:Zed!A1)")), "{diffs:#?}");
}

#[test]
fn mutant_prefilter_ignoring_entities_and_escapes_is_killed() {
    let reference = with_mode(Mode::Off);
    let diffs = differences(Mode::IgnoresHazards, &reference);
    assert!(diffs.iter().any(|d| d.contains("&#")), "{diffs:#?}");
    assert!(diffs.iter().any(|d| d.contains("_x0044_")), "{diffs:#?}");
}

#[test]
fn mutant_prefilter_ignoring_split_text_is_killed() {
    let reference = with_mode(Mode::Off);
    let diffs = differences(Mode::IgnoresSplitText, &reference);
    for at in ["CellFormula", "Validation", "ConditionalFormat", "Chart", "ChartAfterPi"] {
        for f in ["Q<x/>ux!A1", "Q<x>zz</x>ux!A1", "Q<x a=\\\"1\\\">zz</x>ux!A1"] {
            assert!(diffs.iter().any(|d| d.starts_with(&format!("\"Qux\" {at} ")) && d.contains(f)), "{at} {f}: {diffs:#?}");
        }
    }
}

#[test]
fn a_start_tag_after_text_is_a_hazard_and_markup_alone_is_not() {
    for part in ["<f>Q<x/>ux!A1</f>", "<f>Q<x>zz</x>ux!A1</f>", "<f>Q<x a=\"1\"/>ux!A1</f>", "<?foo '?><f>Q<x/>ux!A1</f>"] {
        assert!(!cannot_mention(part.as_bytes(), "Qux"), "{part}");
    }
    // m1 (round 3): a non-ASCII name character before the child tag
    assert!(!cannot_mention("<f>Dä<x/>tä!A1</f>".as_bytes(), "Dätä"));
    // tags after `>` or whitespace, end tags and the declaration do not count
    assert!(cannot_mention(b"<?xml version=\"1.0\"?>\n<a>\n  <c r=\"A1\"><f>Zed!A1</f><v>1</v></c>\n</a>", "Qux"));
    assert!(cannot_mention("\u{feff}<?foo '?><a><f>Q</f><f>ux</f></a>".as_bytes(), "Qux"));
}

/// PR #581 m1: a pivot cache that does not parse refuses the rename even when
/// its text cannot name the sheet (the prefilter must not make it quiet).
#[test]
fn an_unparsable_pivot_cache_refuses_even_when_quiet() {
    let pivot = format!(r#"<pivotCacheDefinition xmlns="{SML}"><cacheSource type="worksheet"><worksheetSource ref="A1:B2" sheet="Zed"/></cacheSource>"#);
    let input = book(
        &[("Qux", "", ""), ("Zed", "", "")],
        "",
        &[("xl/pivotCache/pivotCacheDefinition1.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml", &pivot)],
    );
    assert!(cannot_mention(pivot.as_bytes(), "Qux"), "the part is quiet");
    let got = outcome(&input, "Qux", "Renamed");
    assert!(got.starts_with("err") && got.contains("pivot cache this version cannot parse"), "{got}");
}

//! ADR-0033 spike: what a row op costs now, and what renumbering while
//! serializing would cost instead. `cargo run --release -- [rows] [runs]`
//! (defaults 100000 and 3). Prints medians in ms.
//!
//! A. `Worksheet::insert_rows(5, 1)` / `delete_rows(5, 1)` on a `Workbook`
//!    (ADR-0024 §7.3's sheet: `A`..`J` numbers, `K{r}` = `A{r}*2`), the
//!    `to_bytes` after it, and ten inserts in a row.
//! B. The edited sheet alone, in `ooxml-core`: (1) the eager renumber (every
//!    moved `row/@r` and `c/@r` through a lens, as `GridPlan::renumber`),
//!    then `serialize`; (2) `serialize` of the clean tree plus one pass over
//!    the text that rewrites the moved `r` values (the stand-in for a
//!    serializer that renumbers). The two texts are compared.
//! C. Shifting the derived state in place: 1.1 M cell positions and 100 k
//!    row entries, `+1` where `>= at`.
//! D. (round 1 M4) The writer's own cost and the attribute spelling, on the
//!    canonical sheet and on one whose `r` spellings vary (`r='…'`,
//!    ` r = "…"`): (1) eager, as B1: `set_attr` with preserved spelling, then
//!    `serialize`, whose start tags go through `render_preserved_tag`;
//!    (2) a splice of the new value into every moved tag, keeping its
//!    spelling; (3) the splice only where the spelling is ` r="…"`, the
//!    others rendered as `render_preserved_tag` renders a changed value
//!    (` r="…"` after the previous attribute). (2) and (3) are passes over
//!    the clean `serialize`. Texts compared with (1).
//! E. (round 2 M3, revision 3) Today's eager renumber split into its plan
//!    (the read walk that collects every moved row and cell with its new
//!    value, as `GridPlan::validate` does) and its apply (`lens_mut_at` +
//!    `set_attr` per planned node, as `GridPlan::renumber`), against one
//!    direct walk that reads each moved node's `r` and writes the new value
//!    at once (`lens_mut_at` by path, `format_into`, one reused buffer; no
//!    plan vectors, no per-cell `String`). Public `ooxml-core` API only (no
//!    core change). Texts after `serialize` compared on both fixtures of D.
//! F. (round 4 M2, revision 5) R1's census update from the plan: the edited
//!    sheet's slice (one formula per row, `K{r} = A{r}*2`, as A's sheet) is
//!    moved by the band, the planned text of every formula at or after the
//!    band is moved into its entry (the plan's `FormulaEdits`, keyed by old
//!    position, built before the clock), every entry takes `has_cache`
//!    false where the strip plan says (first op, default policy) or keeps it
//!    (second op), and `by_pos` is built again. Plain std types in the
//!    census's shape; no tree is read.
//!
//! `cargo run --release -- [rows] [runs] [sections]`; `sections` is any of
//! `ABCDEF` (default all).

use std::io::Write as _;
use std::time::Instant;

use ooxml_core::{QName, XmlDocument};
use ooxml_schema::sml;

const DECL: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn sheet_xml(rows: u32) -> String {
    let mut sd = String::with_capacity(rows as usize * 300);
    for r in 1..=rows {
        sd.push_str(&format!(r#"<row r="{r}" spans="1:11">"#));
        for (i, c) in "ABCDEFGHIJ".chars().enumerate() {
            sd.push_str(&format!(
                r#"<c r="{c}{r}"><v>{}</v></c>"#,
                r as usize * 10 + i
            ));
        }
        sd.push_str(&format!(
            r#"<c r="K{r}"><f>A{r}*2</f><v>{}</v></c></row>"#,
            r * 20
        ));
    }
    format!(
        r#"{DECL}<worksheet {NS}><dimension ref="A1:K{rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData>{sd}</sheetData></worksheet>"#
    )
}

/// `sheet_xml` with row `r` and its cells spelled `r='…'` when `r % 4 == 1`
/// and ` r = "…"` when `r % 4 == 2`.
fn sheet_xml_spelled(rows: u32) -> String {
    let spell = |r: u32, v: &str| match r % 4 {
        1 => format!("r='{v}'"),
        2 => format!("r = \"{v}\""),
        _ => format!("r=\"{v}\""),
    };
    let mut sd = String::with_capacity(rows as usize * 300);
    for r in 1..=rows {
        sd.push_str(&format!(
            r#"<row {} spans="1:11">"#,
            spell(r, &r.to_string())
        ));
        for (i, c) in "ABCDEFGHIJ".chars().enumerate() {
            sd.push_str(&format!(
                r#"<c {}><v>{}</v></c>"#,
                spell(r, &format!("{c}{r}")),
                r as usize * 10 + i
            ));
        }
        sd.push_str(&format!(
            r#"<c {}><f>A{r}*2</f><v>{}</v></c></row>"#,
            spell(r, &format!("K{r}")),
            r * 20
        ));
    }
    format!(
        r#"{DECL}<worksheet {NS}><dimension ref="A1:K{rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData>{sd}</sheetData></worksheet>"#
    )
}

fn package(sheet: &str) -> Vec<u8> {
    let parts: [(&str, String); 5] = [
        (
            "[Content_Types].xml",
            format!(
                r#"{DECL}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels",
            format!(
                r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"{DECL}<workbook {NS}><bookViews><workbookView/></bookViews><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="191029"/></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/styles.xml",
            format!(
                r#"{DECL}<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
            ),
        ),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (n, b) in parts
        .iter()
        .map(|(n, b)| (*n, b.as_str()))
        .chain([("xl/worksheets/sheet1.xml", sheet)])
    {
        z.start_file(n, o).unwrap();
        z.write_all(b.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The column letters and the 1-based row of a cell reference.
fn split_ref(r: &str) -> (&str, u32) {
    let i = r.find(|c: char| c.is_ascii_digit()).unwrap();
    (&r[..i], r[i..].parse().unwrap())
}

/// B1: every row at or after 0-based `at` gets `r + 1`, and its cells too.
fn renumber_eager(doc: &mut XmlDocument, at: u32) {
    let r = QName::new("", "r");
    let di = doc
        .root()
        .indexed_elements()
        .find(|(_, n)| n.name().local() == "sheetData")
        .unwrap()
        .0;
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    for (ri, row) in doc.root().children()[di]
        .as_element()
        .unwrap()
        .indexed_elements()
    {
        let n: u32 = row.attr(r).unwrap().parse().unwrap();
        if n > at {
            rows.push((ri, n + 1));
            for (ci, c) in row.indexed_elements() {
                let (col, _) = split_ref(c.attr(r).unwrap());
                cells.push((ri, ci, format!("{col}{}", n + 1)));
            }
        }
    }
    for (ri, v) in rows {
        let mut l = doc.lens_mut_at::<sml::Row>(&[di, ri]).unwrap();
        l.preserve_attribute_spelling();
        l.set_attr(r, &v.to_string()).unwrap();
    }
    for (ri, ci, v) in cells {
        let mut l = doc.lens_mut_at::<sml::Cell>(&[di, ri, ci]).unwrap();
        l.preserve_attribute_spelling();
        l.set_attr(r, &v).unwrap();
    }
}

/// E: today's plan alone (the read walk that collects the moved rows and cells
/// with their new values), then its apply; returns the two times.
fn renumber_plan_apply(doc: &mut XmlDocument, at: u32) -> (f64, f64) {
    let r = QName::new("", "r");
    let t = Instant::now();
    let di = doc
        .root()
        .indexed_elements()
        .find(|(_, n)| n.name().local() == "sheetData")
        .unwrap()
        .0;
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    for (ri, row) in doc.root().children()[di]
        .as_element()
        .unwrap()
        .indexed_elements()
    {
        let n: u32 = row.attr(r).unwrap().parse().unwrap();
        if n > at {
            rows.push((ri, n + 1));
            for (ci, c) in row.indexed_elements() {
                let (col, _) = split_ref(c.attr(r).unwrap());
                cells.push((ri, ci, format!("{col}{}", n + 1)));
            }
        }
    }
    let plan = ms(t);
    let t = Instant::now();
    for (ri, v) in rows {
        let mut l = doc.lens_mut_at::<sml::Row>(&[di, ri]).unwrap();
        l.preserve_attribute_spelling();
        l.set_attr(r, v.format_into(&mut core::fmt::NumBuffer::new()))
            .unwrap();
    }
    for (ri, ci, v) in cells {
        let mut l = doc.lens_mut_at::<sml::Cell>(&[di, ri, ci]).unwrap();
        l.preserve_attribute_spelling();
        l.set_attr(r, &v).unwrap();
    }
    (plan, ms(t))
}

/// E: one direct walk: each moved row and cell is read and rewritten in place,
/// in document order, with no plan vectors and no per-cell `String`.
fn renumber_walk(doc: &mut XmlDocument, at: u32) {
    let r = QName::new("", "r");
    let di = doc
        .root()
        .indexed_elements()
        .find(|(_, n)| n.name().local() == "sheetData")
        .unwrap()
        .0;
    let n_rows = doc.root().children()[di]
        .as_element()
        .unwrap()
        .children()
        .len();
    let mut buf = String::new();
    for ri in 0..n_rows {
        let (n, n_items) = {
            let Some(row) =
                doc.root().children()[di].as_element().unwrap().children()[ri].as_element()
            else {
                continue;
            };
            let n: u32 = row.attr(r).unwrap().parse().unwrap();
            (n, row.children().len())
        };
        if n <= at {
            continue;
        }
        let mut num = core::fmt::NumBuffer::new();
        let new = (n + 1).format_into(&mut num);
        {
            let mut l = doc.lens_mut_at::<sml::Row>(&[di, ri]).unwrap();
            l.preserve_attribute_spelling();
            l.set_attr(r, new).unwrap();
        }
        for ci in 0..n_items {
            let is_cell = doc.root().children()[di].as_element().unwrap().children()[ri]
                .as_element()
                .unwrap()
                .children()[ci]
                .as_element()
                .is_some();
            if !is_cell {
                continue;
            }
            let mut l = doc.lens_mut_at::<sml::Cell>(&[di, ri, ci]).unwrap();
            buf.clear();
            buf.push_str(split_ref(l.node().attr(r).unwrap()).0);
            buf.push_str(new);
            l.preserve_attribute_spelling();
            l.set_attr(r, &buf).unwrap();
        }
    }
}

/// B2: the moved `r` values rewritten in one pass over the text.
fn renumber_text(text: &str, at: u32) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 50);
    let mut rest = text;
    while let Some(i) = rest.find(" r=\"") {
        let tag = rest[..i].rfind('<').map(|j| &rest[j + 1..i]);
        out.push_str(&rest[..i + 4]);
        rest = &rest[i + 4..];
        let end = rest.find('"').unwrap();
        let value = &rest[..end];
        match tag {
            Some("row") => {
                let n: u32 = value.parse().unwrap();
                out.push_str(&(if n > at { n + 1 } else { n }).to_string());
            }
            Some("c") => {
                let (col, n) = split_ref(value);
                out.push_str(col);
                out.push_str(&(if n > at { n + 1 } else { n }).to_string());
            }
            _ => out.push_str(value),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// D2/D3: a pass over the clean text that rewrites the `r` of every `row`
/// and `c` start tag whose row is after `at`. With `fallback`, a spelling
/// other than ` r="…"` is rendered as `render_preserved_tag` renders a
/// changed value: ` r="…"` from the end of the previous token. Returns the
/// text and the number of tags that took the fallback.
fn renumber_tags(text: &str, at: u32, fallback: bool) -> (String, usize) {
    let mut out = String::with_capacity(text.len() + text.len() / 50);
    let mut rest = text;
    let mut fell_back = 0;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let name_end = rest[1..]
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .map_or(rest.len(), |e| e + 1);
        let name = &rest[1..name_end];
        let tag_end = rest.find('>').unwrap() + 1;
        if name != "row" && name != "c" {
            out.push_str(&rest[..tag_end]);
            rest = &rest[tag_end..];
            continue;
        }
        let tag = &rest[..tag_end];
        // The `r` attribute: whitespace, `r`, optional whitespace, `=`.
        let bytes = tag.as_bytes();
        let mut k = name_end;
        let (ws_start, eq) = loop {
            let ws = k;
            while bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            let key_start = k;
            while bytes[k] != b'=' && !bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            let key = &tag[key_start..k];
            while bytes[k] != b'=' {
                k += 1;
            }
            let eq = k;
            k += 1;
            while bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            let q = bytes[k];
            let close = k + 1 + tag[k + 1..].find(q as char).unwrap();
            if key == "r" {
                break (ws, eq);
            }
            k = close + 1;
        };
        let mut v = eq + 1;
        while bytes[v].is_ascii_whitespace() {
            v += 1;
        }
        let quote = bytes[v] as char;
        let value_start = v + 1;
        let value_end = value_start + tag[value_start..].find(quote).unwrap();
        let value = &tag[value_start..value_end];
        let (col, n) = if name == "row" {
            ("", value.parse().unwrap())
        } else {
            split_ref(value)
        };
        if n <= at {
            out.push_str(tag);
        } else if fallback && &tag[ws_start..value_start] != " r=\"" {
            fell_back += 1;
            out.push_str(&tag[..ws_start]);
            out.push_str(&format!(" r=\"{col}{}\"", n + 1));
            out.push_str(&tag[value_end + 1..]);
        } else {
            out.push_str(&tag[..value_start]);
            out.push_str(col);
            out.push_str(&(n + 1).to_string());
            out.push_str(&tag[value_end..]);
        }
        rest = &rest[tag_end..];
    }
    out.push_str(rest);
    (out, fell_back)
}

fn main() {
    let args: Vec<u32> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let rows = args.first().copied().unwrap_or(100_000);
    let runs = args.get(1).copied().unwrap_or(3) as usize;
    let sections = std::env::args().nth(3).unwrap_or_else(|| "ABCDEF".into());
    let sheet = sheet_xml(rows);
    let bytes = package(&sheet);
    println!(
        "rows {rows}, runs {runs}, sheet {:.1} MiB",
        sheet.len() as f64 / (1 << 20) as f64
    );

    if sections.contains('A') {
        for (name, del) in [("insert_rows(5, 1)", false), ("delete_rows(5, 1)", true)] {
            let (mut op, mut save) = (Vec::new(), Vec::new());
            for _ in 0..runs {
                let mut wb = ooxml_xlsx::Workbook::from_bytes(bytes.clone()).unwrap();
                let t = Instant::now();
                {
                    let mut ws = wb.worksheet_by_index(0).unwrap();
                    if del {
                        drop(ws.delete_rows(5, 1).unwrap())
                    } else {
                        drop(ws.insert_rows(5, 1).unwrap())
                    }
                }
                op.push(ms(t));
                let t = Instant::now();
                drop(wb.to_bytes().unwrap());
                save.push(ms(t));
            }
            println!(
                "A {name:<18} op {:8.1}   to_bytes after {:8.1}",
                median(op),
                median(save)
            );
        }
        let mut ten = Vec::new();
        for _ in 0..runs {
            let mut wb = ooxml_xlsx::Workbook::from_bytes(bytes.clone()).unwrap();
            let t = Instant::now();
            for _ in 0..10 {
                drop(wb.worksheet_by_index(0).unwrap().insert_rows(5, 1).unwrap());
            }
            ten.push(ms(t));
        }
        println!("A 10 x insert_rows(5, 1)  {:8.1}", median(ten));
    }

    if sections.contains('B') {
        let parsed = XmlDocument::parse(sheet.as_bytes()).unwrap();
        let (mut ren, mut ser_dirty, mut ser_clean, mut pass) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut eager_text, mut lazy_text) = (String::new(), String::new());
        for _ in 0..runs {
            let mut doc = parsed.clone();
            let t = Instant::now();
            renumber_eager(&mut doc, 5);
            ren.push(ms(t));
            let t = Instant::now();
            eager_text = doc.serialize();
            ser_dirty.push(ms(t));
            let doc = parsed.clone();
            let t = Instant::now();
            let clean = doc.serialize();
            ser_clean.push(ms(t));
            let t = Instant::now();
            lazy_text = renumber_text(&clean, 5);
            pass.push(ms(t));
        }
        println!(
            "B1 eager renumber {:8.1}   serialize (dirty) {:8.1}   sum {:8.1}",
            median(ren.clone()),
            median(ser_dirty.clone()),
            median(ren) + median(ser_dirty)
        );
        println!(
            "B2 serialize (clean) {:8.1}   renumber pass {:8.1}   sum {:8.1}",
            median(ser_clean.clone()),
            median(pass.clone()),
            median(ser_clean) + median(pass)
        );
        println!("B  texts equal: {}", eager_text == lazy_text);
    }

    if sections.contains('C') {
        let mut cells: Vec<(u32, u32)> = (0..rows)
            .flat_map(|r| (0..11).map(move |c| (r, c)))
            .collect();
        let mut index: Vec<u32> = (1..=rows).collect();
        let mut c = Vec::new();
        for _ in 0..runs {
            let t = Instant::now();
            for p in &mut cells {
                if p.0 >= 5 {
                    p.0 += 1
                }
            }
            for r in &mut index {
                if *r > 5 {
                    *r += 1
                }
            }
            c.push(ms(t));
        }
        println!(
            "C  shift {} positions + {} row entries in place {:8.3}",
            cells.len(),
            index.len(),
            median(c)
        );
    }

    if sections.contains('D') {
        for (fixture, text) in [("canonical", sheet), ("spelled", sheet_xml_spelled(rows))] {
            let parsed = XmlDocument::parse(text.as_bytes()).unwrap();
            let (mut ren, mut ser_dirty, mut ser_clean, mut naive, mut fast) =
                (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let (mut eager_text, mut naive_text, mut fast_text, mut fell_back) =
                (String::new(), String::new(), String::new(), 0);
            for _ in 0..runs {
                let mut doc = parsed.clone();
                let t = Instant::now();
                renumber_eager(&mut doc, 5);
                ren.push(ms(t));
                let t = Instant::now();
                eager_text = doc.serialize();
                ser_dirty.push(ms(t));
                let t = Instant::now();
                let clean = parsed.serialize();
                ser_clean.push(ms(t));
                let t = Instant::now();
                naive_text = renumber_tags(&clean, 5, false).0;
                naive.push(ms(t));
                let t = Instant::now();
                (fast_text, fell_back) = renumber_tags(&clean, 5, true);
                fast.push(ms(t));
            }
            let differing = eager_text
                .split('<')
                .zip(naive_text.split('<'))
                .filter(|(a, b)| a != b)
                .count();
            println!(
                "D {fixture:<9} eager renumber {:7.1}  serialize (render_preserved_tag) {:7.1} | clean serialize {:6.1}  splice pass {:7.1}  splice+fallback pass {:7.1} ({fell_back} tags fell back)",
                median(ren),
                median(ser_dirty),
                median(ser_clean),
                median(naive),
                median(fast)
            );
            println!(
                "D {fixture:<9} splice == eager: {} ({differing} tags differ); splice+fallback == eager: {}",
                naive_text == eager_text,
                fast_text == eager_text
            );
        }
    }

    if sections.contains('E') {
        for (fixture, text) in [
            ("canonical", sheet_xml(rows)),
            ("spelled", sheet_xml_spelled(rows)),
        ] {
            let parsed = XmlDocument::parse(text.as_bytes()).unwrap();
            let (mut plan, mut apply, mut sum, mut walk) =
                (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let (mut eager_text, mut walk_text) = (String::new(), String::new());
            for _ in 0..runs {
                let mut doc = parsed.clone();
                let (p, a) = renumber_plan_apply(&mut doc, 5);
                plan.push(p);
                apply.push(a);
                sum.push(p + a);
                eager_text = doc.serialize();
                let mut doc = parsed.clone();
                let t = Instant::now();
                renumber_walk(&mut doc, 5);
                walk.push(ms(t));
                walk_text = doc.serialize();
            }
            println!(
                "E {fixture:<9} eager plan {:7.1}  apply {:7.1}  plan+apply {:7.1} | direct walk {:7.1} | bytes equal: {}",
                median(plan),
                median(apply),
                median(sum),
                median(walk),
                eager_text == walk_text
            );
        }
    }

    if sections.contains('F') {
        for strip in [true, false] {
            let mut f = Vec::new();
            for _ in 0..runs {
                let (mut cells, mut edits, strips) = census_fixture(rows, strip);
                let t = Instant::now();
                let by_pos = census_update(&mut cells, &mut edits, &strips, 4);
                f.push(ms(t));
                assert_eq!(by_pos.len(), cells.len());
                assert!(cells.iter().all(|c| c.has_cache != strip));
                assert_eq!(cells[rows as usize - 1].text, format!("A{}*2", rows + 1));
            }
            println!(
                "F  census update from the plan, {} entries, {} edits, strip {strip}: {:8.3}",
                rows,
                rows.saturating_sub(4),
                median(f)
            );
        }
    }
}

/// F: one census entry, in the shape of `census::FCell`.
#[expect(dead_code)]
struct FEntry {
    sheet: usize,
    at: (u32, u32), // (row0, col0)
    range: Option<((u32, u32), (u32, u32))>,
    shared: Option<(u32, bool)>,
    spill_error: bool,
    has_cache: bool,
    results_stripped: bool,
    ambiguous_group: bool,
    text: String,
}

struct FEdit {
    text: Option<String>,
    reference: Option<Option<((u32, u32), (u32, u32))>>,
    detach_shared: bool,
}

type Key = (usize, (u32, u32));

fn census_fixture(
    rows: u32,
    strip: bool,
) -> (Vec<FEntry>, std::collections::HashMap<Key, FEdit>, Vec<Key>) {
    let cells: Vec<FEntry> = (0..rows)
        .map(|r| FEntry {
            sheet: 0,
            at: (r, 10),
            range: None,
            shared: None,
            spill_error: false,
            has_cache: true,
            results_stripped: false,
            ambiguous_group: false,
            text: format!("A{}*2", r + 1),
        })
        .collect();
    // insert_rows(5, 1): every formula at or after 0-based row 4 reads a moved row.
    let edits = (4..rows)
        .map(|r| {
            let e = FEdit {
                text: Some(format!("A{}*2", r + 2)),
                reference: None,
                detach_shared: false,
            };
            ((0, (r, 10)), e)
        })
        .collect();
    let strips = if strip {
        (0..rows).map(|r| (0, (if r >= 4 { r + 1 } else { r }, 10))).collect()
    } else {
        Vec::new()
    };
    (cells, edits, strips)
}

/// F: move by the band, take the planned edits (keyed by old position), lower
/// the stripped caches (keyed by new position), rebuild `by_pos`.
fn census_update(
    cells: &mut [FEntry],
    edits: &mut std::collections::HashMap<Key, FEdit>,
    strips: &[Key],
    band: u32,
) -> std::collections::HashMap<Key, usize> {
    for c in cells.iter_mut() {
        if let Some(e) = edits.get_mut(&(c.sheet, c.at)) {
            if let Some(t) = e.text.take() {
                c.text = t;
            }
            if let Some(r) = e.reference.take() {
                c.range = r;
            }
            if e.detach_shared {
                c.shared = None;
            }
        }
        if c.at.0 >= band {
            c.at.0 += 1;
        }
        c.results_stripped = false;
    }
    let mut by_pos = std::collections::HashMap::with_capacity(cells.len());
    for (i, c) in cells.iter().enumerate() {
        by_pos.insert((c.sheet, c.at), i);
    }
    for k in strips {
        if let Some(&i) = by_pos.get(k) {
            cells[i].has_cache = false;
            cells[i].spill_error = false;
        }
    }
    by_pos
}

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
            sd.push_str(&format!(r#"<c r="{c}{r}"><v>{}</v></c>"#, r as usize * 10 + i));
        }
        sd.push_str(&format!(r#"<c r="K{r}"><f>A{r}*2</f><v>{}</v></c></row>"#, r * 20));
    }
    format!(
        r#"{DECL}<worksheet {NS}><dimension ref="A1:K{rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData>{sd}</sheetData></worksheet>"#
    )
}

fn package(sheet: &str) -> Vec<u8> {
    let parts: [(&str, String); 5] = [
        ("[Content_Types].xml", format!(r#"{DECL}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#)),
        ("_rels/.rels", format!(r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)),
        ("xl/workbook.xml", format!(r#"{DECL}<workbook {NS}><bookViews><workbookView/></bookViews><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="191029"/></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", format!(r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#)),
        ("xl/styles.xml", format!(r#"{DECL}<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#)),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (n, b) in parts.iter().map(|(n, b)| (*n, b.as_str())).chain([("xl/worksheets/sheet1.xml", sheet)]) {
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
    let di = doc.root().indexed_elements().find(|(_, n)| n.name().local() == "sheetData").unwrap().0;
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    for (ri, row) in doc.root().children()[di].as_element().unwrap().indexed_elements() {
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

fn main() {
    let args: Vec<u32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let rows = args.first().copied().unwrap_or(100_000);
    let runs = args.get(1).copied().unwrap_or(3) as usize;
    let sheet = sheet_xml(rows);
    let bytes = package(&sheet);
    println!("rows {rows}, runs {runs}, sheet {:.1} MiB", sheet.len() as f64 / (1 << 20) as f64);

    // A
    for (name, del) in [("insert_rows(5, 1)", false), ("delete_rows(5, 1)", true)] {
        let (mut op, mut save) = (Vec::new(), Vec::new());
        for _ in 0..runs {
            let mut wb = ooxml_xlsx::Workbook::from_bytes(bytes.clone()).unwrap();
            let t = Instant::now();
            {
                let mut ws = wb.worksheet_by_index(0).unwrap();
                if del { drop(ws.delete_rows(5, 1).unwrap()) } else { drop(ws.insert_rows(5, 1).unwrap()) }
            }
            op.push(ms(t));
            let t = Instant::now();
            drop(wb.to_bytes().unwrap());
            save.push(ms(t));
        }
        println!("A {name:<18} op {:8.1}   to_bytes after {:8.1}", median(op), median(save));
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

    // B
    let parsed = XmlDocument::parse(sheet.as_bytes()).unwrap();
    let (mut ren, mut ser_dirty, mut ser_clean, mut pass) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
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
    println!("B1 eager renumber {:8.1}   serialize (dirty) {:8.1}   sum {:8.1}", median(ren.clone()), median(ser_dirty.clone()), median(ren) + median(ser_dirty));
    println!("B2 serialize (clean) {:8.1}   renumber pass {:8.1}   sum {:8.1}", median(ser_clean.clone()), median(pass.clone()), median(ser_clean) + median(pass));
    println!("B  texts equal: {}", eager_text == lazy_text);

    // C
    let mut cells: Vec<(u32, u32)> = (0..rows).flat_map(|r| (0..11).map(move |c| (r, c))).collect();
    let mut index: Vec<u32> = (1..=rows).collect();
    let mut c = Vec::new();
    for _ in 0..runs {
        let t = Instant::now();
        for p in &mut cells {
            if p.0 >= 5 { p.0 += 1 }
        }
        for r in &mut index {
            if *r > 5 { *r += 1 }
        }
        c.push(ms(t));
    }
    println!("C  shift {} positions + {} row entries in place {:8.3}", cells.len(), index.len(), median(c));
}

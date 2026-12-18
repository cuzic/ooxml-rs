//! Writes a workbook whose edited worksheet is saved as a chunked DEFLATE
//! stream (ADR-0030 D1), for the reader checks (Excel, LibreOffice, SheetJS,
//! ExcelJS, openpyxl).
//!
//! ```sh
//! cargo run --release -p ooxml-xlsx --example chunked_sheet -- OUT_DIR [ROWS]
//! ```
//!
//! Writes `OUT_DIR/chunked-ROWS.xlsx` (ROWS defaults to 100,000) and its base
//! `OUT_DIR/base-ROWS.xlsx`. `Sheet1` has `ROWS` rows of numbers in `A:J`,
//! cell `(r, c)` = `r * 10 + c` (1-based row, 0-based column), except `B2`,
//! which the edit sets to `0.5`. The base is written as one stream (as Excel
//! does); the edit makes the sheet fresh, so the save chunks it.
//! `crates/ooxml-xlsx/tests/oracle/chunked.py` and `chunked.cjs` check the values.

use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use ooxml_core::Package;
use ooxml_xlsx::Workbook;

const SHEET: &str = "xl/worksheets/sheet1.xml";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().ok_or("usage: chunked_sheet OUT_DIR [ROWS]")?);
    let rows: u32 = args.next().map_or(Ok(100_000), |s| s.parse())?;
    std::fs::create_dir_all(&out)?;

    let mut text = String::with_capacity(rows as usize * 200);
    text.push_str(&format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:J{rows}"/><sheetData>"#
    ));
    for r in 1..=rows {
        text.push_str(&format!(r#"<row r="{r}">"#));
        for (c, col) in ('A'..='J').enumerate() {
            text.push_str(&format!(r#"<c r="{col}{r}"><v>{}</v></c>"#, u64::from(r) * 10 + c as u64));
        }
        text.push_str("</row>");
    }
    text.push_str("</sheetData></worksheet>");

    // The base: the template with the big sheet, through a bare `Package` (one stream).
    let template = Workbook::new_at(UNIX_EPOCH + Duration::from_secs(1_700_000_000))?.to_bytes()?;
    let mut pkg = Package::from_bytes(template)?;
    pkg.set_part(SHEET, text.into_bytes())?;
    let base = pkg.to_bytes()?;

    let mut wb = Workbook::from_bytes(base.clone())?;
    wb.worksheet_by_index(0)?.cell_mut(1, 1)?.set_number(0.5)?;
    let bytes = wb.to_bytes()?;
    let path = out.join(format!("chunked-{rows}.xlsx"));
    std::fs::write(&path, &bytes)?;
    std::fs::write(out.join(format!("base-{rows}.xlsx")), &base)?;

    let compressed = |zip: &[u8]| -> Result<(u64, u64, bool), Box<dyn std::error::Error>> {
        let mut a = zip::ZipArchive::new(Cursor::new(zip))?;
        let i = a.index_for_name(SHEET).ok_or("no sheet")?;
        let mut f = a.by_index_raw(i)?;
        let size = f.size();
        let mut raw = Vec::new();
        f.read_to_end(&mut raw)?;
        let chunked = raw.ends_with(&[0x03, 0x00]) && raw.windows(4).any(|w| w == [0, 0, 0xff, 0xff]);
        Ok((size, raw.len() as u64, chunked))
    };
    let (size, one_stream, _) = compressed(&base)?;
    let (_, chunked_len, chunked) = compressed(&bytes)?;
    println!("wrote {}", path.display());
    println!(
        "{SHEET}: text {size} bytes; one stream {one_stream} bytes (the base); chunked {chunked_len} bytes ({:+.2}%), chunked = {chunked}",
        (chunked_len as f64 / one_stream as f64 - 1.0) * 100.0
    );
    Ok(())
}

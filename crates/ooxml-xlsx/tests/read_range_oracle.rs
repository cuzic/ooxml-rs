//! ADR-0023 oracle 5: `read_range` against LibreOffice's own shared-formula expansion.
//!
//! `reference/fixtures/xlsx/shared-formula/` is a synthetic workbook whose shared group `D1:E2`
//! has stale cached values of 0. `observed.json` holds what the pinned LibreOffice translated
//! (ODF syntax) and recalculated. See that directory's README for the run and checksums.

mod common;

use ooxml_xlsx::{
    CellIndex, CellRange, FormulaRead, FormulaText, ReadOptions, ReadValue, SheetRef, Workbook,
};

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../reference/fixtures/xlsx/shared-formula"
);

/// (cell address, ODF formula if any, recalculated value) from `observed.json`.
fn observed() -> Vec<(String, Option<String>, f64)> {
    let text = std::fs::read_to_string(format!("{DIR}/observed.json")).unwrap();
    let field = |line: &str, key: &str| -> Option<String> {
        let rest = line.trim().strip_prefix(&format!("\"{key}\": "))?;
        Some(rest.trim_end_matches(',').to_string())
    };
    let string = |raw: &str| raw.strip_prefix('"').unwrap().strip_suffix('"').unwrap().to_string();
    let rows = text.split_once("\"rows\"").unwrap().1;
    let (mut out, mut cell, mut formula) = (Vec::new(), None, None);
    for line in rows.lines() {
        if let Some(v) = field(line, "cell") {
            cell = Some(string(&v).strip_prefix("Sheet1!").unwrap().to_string());
        } else if let Some(v) = field(line, "formula") {
            formula = (v != "null").then(|| string(&v));
        } else if let Some(v) = field(line, "value") {
            out.push((cell.take().unwrap(), formula.take(), string(&v).parse().unwrap()));
        }
    }
    out
}

/// ODF `of:=[.A1]+[.$C1]*100+[.B$4]` to the A1 text `read_range` returns.
fn odf_to_a1(odf: &str) -> String {
    odf.strip_prefix("of:=")
        .unwrap()
        .replace("[.", "")
        .replace(']', "")
}

#[test]
fn read_range_matches_libreoffice_translation_and_stale_cache() {
    let input = std::fs::read(format!("{DIR}/input.xlsx")).unwrap();
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let opts = ReadOptions {
        formulas: FormulaRead::Text,
        ..ReadOptions::default()
    };
    let read = book
        .read_range(SheetRef::Index(0), CellRange::parse("A1:E4").unwrap(), &opts)
        .unwrap();
    let cell = |address: &str| {
        let pos = CellIndex::parse(address).unwrap();
        &read.cells[(pos.row * read.width + pos.col) as usize]
    };
    let observed = observed();
    let mut formulas = 0;
    for (address, odf, native) in &observed {
        let got = cell(address);
        match odf {
            Some(odf) => {
                formulas += 1;
                assert_eq!(
                    got.formula,
                    FormulaText::Text(odf_to_a1(odf)),
                    "{address}: translation differs from LibreOffice"
                );
                // The stored cache is the intentionally stale zero, and the native
                // reevaluation must differ, so an unchanged cache cannot pass.
                assert_eq!(got.value, ReadValue::Number(0.0), "{address}: stale cache");
                assert_ne!(*native, 0.0, "{address}: native value equals the stale cache");
            }
            None => {
                assert_eq!(got.formula, FormulaText::None, "{address}");
                assert_eq!(got.value, ReadValue::Number(*native), "{address}: constant");
            }
        }
    }
    assert_eq!(formulas, 4, "D1, E1, D2, E2");
    assert_eq!(observed.len(), 12, "observation row count");
    // Reading and saving leaves the synthetic input untouched.
    // Entry level (ADR-0001 L1): saving rewrites only archive metadata, never an entry.
    common::assert_l1_except(&input, &book.to_bytes().unwrap(), &[]);
}

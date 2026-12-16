//! The open reads each census sheet once for both registries (ADR-0024): `Workbook::base_counts`
//! takes the `t="s"` count of each census sheet from the style activation's scan of the same
//! text instead of reading and scanning it again in `base_sst_counts`. In tests every call
//! compares that with a scan of every sheet (`VERIFY_OPEN_COUNTS`); the tests below turn the
//! comparison off and compare with the two old calls directly.

use super::fixtures::{custom_styles, package, plain, without_styles};
use super::*;
use crate::journal::SavePolicy;
use crate::registry::strings::{SHARED_HITS, VERIFY_OPEN_COUNTS};

/// Two worksheets with different `t="s"` counts and styles, a sheet whose largest `s` is on a
/// row, a foreign `c` with `t="s"` (the scan counts SML `c` only), and a prefixed SML sheet.
fn bases() -> Vec<Vec<u8>> {
    let s1 = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" s="1" t="s"><v>1</v></c><c r="C1" t="s"><v>0</v></c></row><row r="2" s="3" customFormat="1"><c r="A2" t=" s "><v>1</v></c></row></sheetData>"#;
    let s2 = r#"<sheetData><row r="1"><c r="A1" t="s"><v>1</v></c><c r="B1"><v>2</v></c><c r="C1" t="str"><f>"a"</f><v>a</v></c></row><row r="2"><c r="A2" t="s" s="2"><v>0</v></c></row></sheetData><extLst><ext uri="x" xmlns:y="urn:y"><y:c t="s"/></ext></extLst>"#;
    let s3 = r#"<sheetData/>"#;
    vec![
        package(&[("Sheet1", s1.into()), ("Sheet2", s2.into()), ("Sheet3", s3.into())], &[plain("x"), plain("y")], None, &custom_styles(false)),
        package(&[("Sheet1", s3.into())], &[], None, &custom_styles(true)),
        super::fixtures::large_workbook_with(50, true),
    ]
}

fn old_counts(wb: &mut Workbook) -> crate::error::Result<(crate::registry::styles::BaseStyleCounts, Option<crate::registry::strings::BaseSstCounts>)> {
    let styles = wb.base_style_counts()?;
    Ok((styles, wb.base_sst_counts()?))
}

/// The counts and the activated style registry equal the two calls of before, and the `t="s"`
/// count of every census sheet was taken from the style scan.
#[test]
fn base_counts_equal_the_two_scans() {
    VERIFY_OPEN_COUNTS.set(false);
    for base in bases() {
        let mut new = Workbook::from_bytes(base.clone()).unwrap();
        let mut old = Workbook::from_bytes(base).unwrap();
        let hits = SHARED_HITS.get();
        let got = new.base_counts().unwrap();
        let census = crate::registry::census_sheet_parts(&new).len() as u64;
        assert_eq!(SHARED_HITS.get() - hits, census, "every census sheet takes its count from the style scan");
        assert_eq!(got, old_counts(&mut old).unwrap());
        assert_eq!(new.registries.styles.as_ref().map(|s| s.dump()), old.registries.styles.as_ref().map(|s| s.dump()));
    }
    VERIFY_OPEN_COUNTS.set(true);
}

/// An active style registry is not activated again; the sheets are scanned as before.
#[test]
fn base_counts_with_an_active_registry_scans_as_before() {
    VERIFY_OPEN_COUNTS.set(false);
    let base = bases().swap_remove(0);
    let mut new = Workbook::from_bytes(base.clone()).unwrap();
    let mut old = Workbook::from_bytes(base).unwrap();
    new.styles().unwrap();
    let hits = SHARED_HITS.get();
    assert_eq!(new.base_counts().unwrap(), old_counts(&mut old).unwrap());
    assert_eq!(SHARED_HITS.get(), hits);
    VERIFY_OPEN_COUNTS.set(true);
}

/// The error of a failing open is the error of the first failing old call: a census sheet the
/// scan cannot read (the style activation's error, before the sst scan), no styles part, and a
/// poisoned workbook. `Journal::open` returns the same error.
#[test]
fn base_counts_fail_as_the_two_calls() {
    // a duplicate attribute: the census marks the sheet, the registry scan refuses it
    let bad = r#"<sheetData><row r="1"><c r="A1" t="s" t="s"><v>0</v></c></row></sheetData>"#;
    let good = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#;
    let cases = [
        package(&[("Sheet1", good.into()), ("Sheet2", bad.into())], &[plain("x")], None, &custom_styles(false)),
        package(&[("Sheet1", good.into()), ("Sheet2", bad.into()), ("Sheet3", bad.into())], &[plain("x")], None, &custom_styles(false)),
        without_styles(&package(&[("Sheet1", good.into())], &[plain("x")], None, &custom_styles(false))),
    ];
    for base in cases {
        let mut new = Workbook::from_bytes(base.clone()).unwrap();
        let mut old = Workbook::from_bytes(base.clone()).unwrap();
        let want = format!("{:?}", old_counts(&mut old).unwrap_err());
        assert_eq!(format!("{:?}", new.base_counts().unwrap_err()), want);
        assert_eq!(Journal::open(base).err().map(|e| format!("{e:?}")), Some(want));
    }
    let base = bases().swap_remove(0);
    let mut new = Workbook::from_bytes(base.clone()).unwrap();
    let mut old = Workbook::from_bytes(base).unwrap();
    new.poisoned = Some("p".into());
    old.poisoned = Some("p".into());
    assert_eq!(format!("{:?}", new.base_counts().unwrap_err()), format!("{:?}", old_counts(&mut old).unwrap_err()));
}

/// Journal sessions in both save policies (the `Reopen` save calls `base_counts` on the reopened
/// shadow) with the verification on: string writes and deletes change the `t="s"` counts.
#[test]
fn journal_sessions_take_the_counts_from_the_style_scan() {
    let on = |sheet: usize, row: u32, col: u32, call: CellCall| OpInput { sheet, kind: OpKind::Cell { at: CellIndex { row, col }, call } };
    for policy in [SavePolicy::Rebase, SavePolicy::Reopen] {
        let hits = SHARED_HITS.get();
        let mut j = Journal::open(bases().swap_remove(0)).unwrap();
        j.set_save_policy(policy);
        j.append(Api::Native, on(0, 0, 0, CellCall::String("new".into()))).unwrap();
        j.append(Api::Native, on(1, 0, 0, CellCall::Number(3.0))).unwrap();
        let first = j.save().unwrap();
        j.append(Api::Native, on(1, 4, 4, CellCall::String("x".into()))).unwrap();
        let second = j.save().unwrap();
        assert!(SHARED_HITS.get() > hits);
        assert!(first != second);
        drop(Journal::open(second).unwrap());
    }
}

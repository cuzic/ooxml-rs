//! A worksheet that `select_tab` alone staged (ADR-0024 C6f follow-up 6 (b), the delete that
//! moves the active tab) is detached, but its tree is its original entry's parse with
//! `tabSelected` changed: the `Rebase` save takes it as an edited sheet (its census slice is
//! copied, its largest `s` comes from the style delta) instead of a replaced one (a scan of the
//! whole sheet, twice). Every such rebase compares the copied census with a scan
//! (`VERIFY_VIEWS_ONLY`), and every activation that used the memo with a whole scan
//! (`VERIFY_SCAN_MEMO`); the mutants below turn the guard of `Workbook::views_only` off.

use super::bisim::compare;
use super::commit::{open, run_ops};
use super::fixtures::{custom_styles, package, plain};
use super::rebase::check_shadow;
use super::sheets::del;
use super::*;
use crate::journal::SavePolicy;
use crate::mutant_hooks::{Guard, Hook};
use crate::rebase::VIEWS_REBASED;
use crate::registry::styles::{SCAN_DELTA_HITS, Styles, VERIFY_SCAN_MEMO};

const SHEET1: &str = "xl/worksheets/sheet1.xml";

/// `Sheet1` (a formula, `s` up to 1, a view without `tabSelected`) and `Extra`; deleting `Extra`
/// makes `Sheet1` the active tab.
fn base() -> Vec<u8> {
    let s1 = r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><v>2</v></c><c r="C1"><f>A1*2</f><v>2</v></c></row><row r="2"><c r="A2"><v>3</v></c></row></sheetData>"#;
    let extra = r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData><row r="1"><c r="A1"><v>5</v></c></row></sheetData>"#;
    package(&[("Sheet1", s1.into()), ("Extra", extra.into())], &[plain("x")], None, &custom_styles(false))
}

/// A Journal session around a delete of `Extra`, saved twice; each save rebases (under
/// `Rebase`), equals a fresh open (the strict white box) and took `Sheet1` as edited.
fn session(p: SavePolicy) -> Vec<Vec<u8>> {
    let mut j = open(&base(), None);
    j.set_save_policy(p);
    let mut outs = Vec::new();
    let mut step = |j: &mut Journal, ops: &[OpInput], when: &str, views: u32| {
        run_ops(j, ops);
        let (rebased, taken) = (super::rebase::outcomes().0, VIEWS_REBASED.get());
        let out = j.save().unwrap_or_else(|e| panic!("{when}: {e:?}"));
        if p == SavePolicy::Rebase {
            assert_eq!(super::rebase::outcomes().0, rebased + 1, "{when}: the save fell back to a reopen");
            assert_eq!(VIEWS_REBASED.get() - taken, views, "{when}: views-only sheets the rebase took as edited");
        }
        let mut fresh = open(&out, None);
        check_shadow(j, &mut fresh, when).unwrap();
        compare(j, &mut fresh, when).unwrap();
        outs.push(out);
    };
    let ws = |a1: &str, s: &str| c1(a1, CellCall::String(s.into()));
    // a first save; then the delete stages `Sheet1` for `tabSelected` alone
    step(&mut j, &[ws("A5", "kept")], "a write", 0);
    step(&mut j, &[num("A1", 4.0), del("Extra"), ws("A6", "after"), c1("B2", CellCall::Fill(red()))], "the delete between writes", 1);
    // the rebase cleared the set: nothing is taken
    step(&mut j, &[ws("A7", "y"), formula("D1", "A1+1")], "writes after the rebase", 0);
    outs
}

#[test]
fn a_tab_only_staged_sheet_saves_as_an_edited_sheet_under_both_policies() {
    let rebase = session(SavePolicy::Rebase);
    let reopen = session(SavePolicy::Reopen);
    assert!(rebase == reopen, "Rebase writes what Reopen writes");
    let sheet1 = String::from_utf8(ooxml_core::Package::from_bytes(rebase[1].clone()).unwrap().read_part(SHEET1).unwrap()).unwrap();
    assert!(sheet1.contains(r#"tabSelected="1""#), "the case does not stage Sheet1 through select_tab");
}

/// A delete of `Extra` with a formula written to `Sheet1` after it in the same session: the
/// census slice is scanned (the sheet is `disturbed`), the style delta is still taken.
#[test]
fn a_formula_after_the_delete_rescans_the_sheet() {
    let mut j = open(&base(), None);
    j.set_save_policy(SavePolicy::Rebase);
    run_ops(&mut j, &[num("A1", 4.0)]);
    j.save().unwrap();
    run_ops(&mut j, &[del("Extra"), formula("D2", "A1+C1")]);
    assert!(j.shadow.views_only.contains(SHEET1));
    let hits = SCAN_DELTA_HITS.get();
    let out = j.save().unwrap();
    assert!(SCAN_DELTA_HITS.get() > hits, "the style delta was not taken");
    assert!(j.shadow.views_only.is_empty(), "the rebase keeps the set");
    let mut fresh = open(&out, None);
    check_shadow(&mut j, &mut fresh, "a formula after the delete").unwrap();
    compare(&mut j, &mut fresh, "a formula after the delete").unwrap();
}

/// `Sheet1` restaged by a registry plan with a tree parsed from new text (a larger `s`), not its
/// original's parse.
fn restage(wb: &mut crate::Workbook) {
    restage_with(wb, "A1*2");
}

/// [`restage`] with `C1`'s formula `f`. The registry edit does not rebuild the census.
fn restage_with(wb: &mut crate::Workbook, f: &str) {
    let text = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="3"><v>2</v></c><c r="C1"><f>{f}</f><v>2</v></c></row><row r="2"><c r="A2"><v>3</v></c></row></sheetData></worksheet>"#
    );
    let doc = ooxml_core::XmlDocument::parse(text.as_bytes()).unwrap();
    let mut plan = ooxml_core::RegistryPlan::new(&wb.pkg);
    plan.stage_part(&wb.pkg, SHEET1, doc).unwrap();
    wb.apply_registry_edit(plan, |_| Ok(())).unwrap();
}

/// Verification off: the memo of the Base, `before` (on the workbook), the delete of `Extra`,
/// `after`, an activation with the memo; whether it equals a whole scan, and how often the delta
/// was taken.
fn delete_scan_is_whole(before: fn(&mut crate::Workbook), after: fn(&mut crate::Workbook)) -> (bool, usize) {
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let mut wb = crate::Workbook::from_bytes(base()).unwrap();
    let (_, memo) = Styles::activate_with(&mut wb, None).unwrap();
    before(&mut wb);
    wb.delete_sheet("Extra").unwrap();
    assert!(wb.pkg.is_detached(SHEET1), "the delete does not stage Sheet1");
    after(&mut wb);
    let hits = SCAN_DELTA_HITS.get();
    let (with, with_scan) = Styles::activate_with(&mut wb, Some(&memo)).unwrap();
    let hits = SCAN_DELTA_HITS.get() - hits;
    let (whole, whole_scan) = Styles::activate_with(&mut wb, None).unwrap();
    VERIFY_SCAN_MEMO.set(verify);
    (with.dump() == whole.dump() && with_scan == whole_scan, hits)
}

/// The tab-only staging takes the delta; a registry edit after it, or a sheet already detached
/// before it, reads the whole sheet.
#[test]
fn the_views_only_sheet_takes_the_style_delta_until_a_registry_edit() {
    assert_eq!(delete_scan_is_whole(|_| {}, |_| {}), (true, 1));
    assert_eq!(delete_scan_is_whole(|_| {}, restage), (true, 0));
    assert_eq!(delete_scan_is_whole(restage, |_| {}), (true, 0));
}

/// Mutant: a registry edit leaves the set alone, so the restaged sheet passes for its original's
/// parse (clean, so the memo's entry is taken as it is) and the scan keeps the Base's maximum (1)
/// where the output has 3.
#[test]
fn mutant_views_only_kept_on_a_registry_edit_is_killed() {
    let _g = Guard::set(Hook::ViewsOnlyKeptOnRegistryEdit);
    assert!(!delete_scan_is_whole(|_| {}, restage).0);
}

/// Mutant: a sheet that was already detached (restaged from new text) is recorded too.
#[test]
fn mutant_views_only_takes_a_detached_sheet_is_killed() {
    let _g = Guard::set(Hook::ViewsOnlyTakesDetached);
    assert_eq!(delete_scan_is_whole(restage, |_| {}), (false, 1));
}

/// A structural op after the delete rebuilds the workbook (`rebuild_narrow`), which clears the set:
/// the rebuild's census is the tree's, not the original's (PR #614 m1).
#[test]
fn a_structural_op_after_the_delete_clears_the_set() {
    type Op = (&'static str, fn(&mut crate::Workbook));
    let ops: [Op; 4] = [
        ("insert rows", |wb| drop(wb.worksheet_by_index(0).unwrap().insert_rows(0, 1).unwrap())),
        ("add a sheet", |wb| wb.add_sheet("New", 1).unwrap()),
        ("rename", |wb| drop(wb.rename_sheet("Sheet1", "S1").unwrap())),
        ("rebuild", |wb| wb.rebuild().unwrap()),
    ];
    for (what, op) in ops {
        let mut wb = crate::Workbook::from_bytes(base()).unwrap();
        wb.delete_sheet("Extra").unwrap();
        assert!(wb.views_only.contains(SHEET1), "{what}: the delete does not record Sheet1");
        op(&mut wb);
        assert!(wb.views_only.is_empty(), "{what}: the rebuild keeps the set");
    }
}

/// A detached `Sheet1` that is not views-only (restaged by a registry plan from text with another
/// formula in `C1`) is scanned by the rebase: its census slice is the original's, not the tree's
/// (PR #614 n1; a rebase that copies every detached `Parsed` sheet's census fails here).
#[test]
fn a_detached_sheet_with_a_new_formula_is_scanned_by_the_rebase() {
    let mut j = open(&base(), None);
    j.set_save_policy(SavePolicy::Rebase);
    run_ops(&mut j, &[num("A1", 4.0)]);
    j.save().unwrap();
    restage_with(&mut j.shadow, "A1*5+A2");
    assert!(j.shadow.pkg.is_detached(SHEET1) && !j.shadow.views_only_original(SHEET1));
    run_ops(&mut j, &[num("A2", 6.0)]);
    let rebased = super::rebase::outcomes().0;
    let out = j.save().unwrap();
    assert_eq!(super::rebase::outcomes().0, rebased + 1, "the save fell back to a reopen");
    let mut fresh = open(&out, None);
    check_shadow(&mut j, &mut fresh, "a restaged formula").unwrap();
    compare(&mut j, &mut fresh, "a restaged formula").unwrap();
}

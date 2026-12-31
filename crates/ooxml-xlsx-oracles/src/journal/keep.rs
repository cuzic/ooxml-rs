//! ADR-0024 C6f follow-up: structural ops keep the string and style registries
//! across `Workbook::rebuild` when a fresh activation of the new package would give
//! the same registries, and drop them when it could not.
//!
//! Three properties, per op and per calc policy:
//! 1. what is kept equals a fresh activation (the string registry's lookup and
//!    `refs`, the style registry's whole state, `max_ref` included);
//! 2. the next writes' bytes equal those of a reopen of the op's output with the
//!    same writes (with the registries activated by a bare activation and by writes);
//! 3. the ops that add nothing the registries count keep them; the ones that stripped
//!    `t="s"` cells keep them too, the string registry's `refs` lowered by the stripped cells
//!    (ADR-0024 C6f follow-up 4); the deleting ones keep the string registry (its `refs`
//!    lowered by the deleted and the stripped `t="s"` cells, follow-up 3) and, when what they
//!    delete cannot change what a scan finds, the style registry (follow-up 4).

use super::fixtures::{custom_styles, package, plain};
use super::*;
use crate::registry::strings::SharedStrings;
use crate::registry::styles::Styles;
use crate::workbook::CalcPolicy;
use crate::{CellRange, SheetState, Table};

type Run = fn(&mut Workbook) -> crate::Result<()>;

/// `Sheet1` (`A1` "x"; `C1` = `A4`, `D1` = `C1&"!"`, `E1` = `CELL(..)` and `A2` =
/// `INDEX(Sheet2:Sheet3!A1,1)`, all four with a shared-string cache `t="s"`),
/// `Sheet2` (`B1` "only2", `C1` gray, `s=2`), `Sheet3` (headers "h1", "h2" of the table
/// `Tbl`), `Sheet4` (`A1` "only4", `B1` `s=3`: what a deleted `Sheet4` orphans).
pub(super) fn keep_base() -> Vec<u8> {
    let s1 = r#"<dimension ref="A1:E4"/><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" s="1"><v>5</v></c><c r="C1"><f>A4</f><v>3</v></c><c r="D1" t="s"><f>C1&amp;"!"</f><v>0</v></c><c r="E1" t="s"><f>CELL("filename",A1)</f><v>0</v></c></row><row r="2"><c r="A2" t="s"><f>INDEX(Sheet2:Sheet3!A1,1)</f><v>0</v></c></row><row r="3"><c r="A3" s="2"><v>1</v></c></row><row r="4"><c r="A4"><v>3</v></c></row></sheetData>"#;
    let s2 = r#"<dimension ref="A1:C1"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" s="2"><v>2</v></c></row></sheetData>"#;
    let s3 = r#"<dimension ref="A1:B2"/><sheetData><row r="1"><c r="A1" t="s"><v>3</v></c><c r="B1" t="s"><v>4</v></c></row><row r="2"><c r="A2"><v>7</v></c><c r="B2"><v>8</v></c></row></sheetData>"#;
    let s4 = r#"<dimension ref="A1:B1"/><sheetData><row r="1"><c r="A1" t="s"><v>2</v></c><c r="B1" s="3"><v>9</v></c></row></sheetData>"#;
    let bytes = package(
        &[("Sheet1", s1.into()), ("Sheet2", s2.into()), ("Sheet3", s3.into()), ("Sheet4", s4.into())],
        &[plain("x"), plain("only2"), plain("only4"), plain("h1"), plain("h2")],
        None,
        &custom_styles(false),
    );
    let mut wb = Workbook::from_bytes(bytes).unwrap();
    wb.set_calc_policy(CalcPolicy::Deferred);
    wb.worksheet_by_name("Sheet3").unwrap().add_table(Table::new(CellRange::parse("A1:B2").unwrap()).name("Tbl")).unwrap();
    wb.to_bytes().unwrap()
}

struct Case {
    name: &'static str,
    run: Run,
    /// The op strips `t="s"` caches under the default policy in `keep_base`.
    strips: bool,
    /// Both registries are dropped: the op ends in a shifted write (`rename_table_column`
    /// writes the header cell through the table-row path).
    drops: bool,
    /// The op deletes cells or a sheet: the string registry is kept with its `t="s"` count
    /// lowered by the deleted and the stripped cells, the style registry when nothing the op
    /// removes reaches a maximum it holds (`drops_styles` says it does).
    deletes: bool,
    /// What the delete removes reaches a maximum the style registry holds (here the largest `s`,
    /// held only by what is deleted): the style registry is dropped.
    drops_styles: bool,
}

fn sheet<'a>(wb: &'a mut Workbook, name: &str) -> crate::Result<crate::Worksheet<'a>> {
    wb.worksheet_by_name(name)
}

const CASES: &[Case] = &[
    Case { name: "add_sheet front", run: |wb| wb.add_sheet("New", 0), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "add_sheet inside the 3D range", run: |wb| wb.add_sheet("New", 2), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "add_sheet at the end", run: |wb| wb.add_sheet("New", 4), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "add_chart_sheet", run: |wb| {
        let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
        wb.add_chart_sheet("Plot", &chart, 1)
    }, strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "move_sheet", run: |wb| wb.move_sheet(0, 3), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "rename_sheet", run: |wb| wb.rename_sheet("Sheet4", "Four").map(drop), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "rename_sheet in a 3D range", run: |wb| wb.rename_sheet("Sheet2", "Two").map(drop), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "delete_sheet", run: |wb| wb.delete_sheet("Sheet4").map(drop), strips: false, drops: false, deletes: true, drops_styles: true },
    Case { name: "set_sheet_state", run: |wb| wb.set_sheet_state("Sheet4", SheetState::Hidden), strips: false, drops: false, deletes: false, drops_styles: false },
    Case { name: "set_tab_color", run: |wb| wb.set_tab_color("Sheet2", Some(0x00FF00)), strips: false, drops: false, deletes: false, drops_styles: false },
    Case { name: "set_defined_name", run: |wb| wb.set_defined_name("Kept", "Sheet1!$A$1:$A$3", None, None), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "set_print_references", run: |wb| {
        sheet(wb, "Sheet2")?.set_print_references(false, &["Sheet2!$A$1:$B$2".to_owned()])
    }, strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "insert_rows", run: |wb| sheet(wb, "Sheet1")?.insert_rows(2, 1).map(drop), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "insert_cols", run: |wb| sheet(wb, "Sheet1")?.insert_cols(0, 1).map(drop), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "delete_rows of a string and a style", run: |wb| sheet(wb, "Sheet4")?.delete_rows(0, 1).map(drop), strips: false, drops: false, deletes: true, drops_styles: true },
    Case { name: "delete_cols of a string", run: |wb| sheet(wb, "Sheet4")?.delete_cols(0, 1).map(drop), strips: false, drops: false, deletes: true, drops_styles: false },
    Case { name: "delete_sheet in the 3D range", run: |wb| wb.delete_sheet("Sheet2").map(drop), strips: true, drops: false, deletes: true, drops_styles: false },
    Case { name: "delete_sheet with the table", run: |wb| wb.delete_sheet("Sheet3").map(drop), strips: true, drops: false, deletes: true, drops_styles: false },
    Case { name: "delete_sheet with the formulas", run: |wb| wb.delete_sheet("Sheet1").map(drop), strips: false, drops: false, deletes: true, drops_styles: false },
    Case { name: "delete_rows under a dependent", run: |wb| sheet(wb, "Sheet1")?.delete_rows(3, 1).map(drop), strips: true, drops: false, deletes: true, drops_styles: false },
    Case { name: "delete_rows of cached formulas", run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 2).map(drop), strips: true, drops: false, deletes: true, drops_styles: false },
    Case { name: "delete_cols of a precedent", run: |wb| sheet(wb, "Sheet1")?.delete_cols(0, 1).map(drop), strips: true, drops: false, deletes: true, drops_styles: false },
    Case { name: "rename_table", run: |wb| wb.rename_table("Tbl", "Orders").map(drop), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "rename_table_column", run: |wb| wb.rename_table_column("Tbl", "h1", "h9").map(drop), strips: true, drops: true, deletes: false, drops_styles: false },
    // #656 U3: a copy adds `t="s"` cells, no `si`, no `xf` (the copies of `Sheet1` and `Sheet4` strip more than they add)
    Case { name: "copy_sheet of the formulas", run: |wb| wb.copy_sheet(crate::SheetRef::Name("Sheet1"), "Copy", 1).map(drop), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "copy_sheet of a style", run: |wb| wb.copy_sheet(crate::SheetRef::Name("Sheet4"), "Copy", 4).map(drop), strips: true, drops: false, deletes: false, drops_styles: false },
    Case { name: "copy_sheet with the table", run: |wb| wb.copy_sheet(crate::SheetRef::Name("Sheet3"), "Copy", 2).map(drop), strips: false, drops: false, deletes: false, drops_styles: false },
];

const POLICIES: [CalcPolicy; 3] = [CalcPolicy::StripDependentCaches, CalcPolicy::KeepStaleCaches, CalcPolicy::Deferred];

fn writes(wb: &mut Workbook) {
    let at = wb.ts_sheets().iter().position(|s| s.ts_name() == "Sheet1").unwrap_or(0);
    for (a1, call) in [
        ("B20", CellCall::String("x".into())),
        ("B21", CellCall::String("fresh".into())),
        ("C20", CellCall::Fill(red())),
        ("C21", CellCall::Fill(blue())),
        ("D20", CellCall::Number(4.0)),
        ("D21", CellCall::Font(bold())),
        ("B22", CellCall::String("only4".into())),
    ] {
        crate::lib_journal::op::apply_seq(wb, &cell(at, a1, call)).unwrap_or_else(|e| panic!("{a1}: {e:?}"));
    }
}

/// The registries the workbook holds equal a fresh activation of its package; `None` for
/// an inactive one. Returns which are active.
fn scan_equal(wb: &mut Workbook, when: &str) -> Result<(bool, bool), String> {
    scan_equal_with(wb, when, true)
}

/// [`scan_equal`], the style registry's whole state compared only when `styles` (a registry that
/// writes used holds a memo of `max_ref`, so only a bare activation equals a scan in full).
fn scan_equal_with(wb: &mut Workbook, when: &str, styles_too: bool) -> Result<(bool, bool), String> {
    let strings = wb.ts_registries_mut().ts_strings_mut().take();
    if let Some(kept) = &strings {
        let fresh = SharedStrings::activate(wb).map_err(|e| format!("{when}: {e:?}"))?;
        if Some(kept.lookup_dump()) != fresh.as_ref().map(SharedStrings::lookup_dump) {
            *wb.ts_registries_mut().ts_strings_mut() = strings;
            return Err(format!("{when}: the string registry differs from a scan"));
        }
    }
    let had_strings = strings.is_some();
    *wb.ts_registries_mut().ts_strings_mut() = strings;
    let styles = wb.ts_registries_mut().ts_styles_mut().take();
    if let Some(kept) = styles.as_ref().filter(|_| styles_too) {
        let fresh = Styles::activate(wb).map_err(|e| format!("{when}: {e:?}"))?;
        if kept.dump() != fresh.dump() {
            *wb.ts_registries_mut().ts_styles_mut() = styles;
            return Err(format!("{when}: the style registry differs from a scan"));
        }
    }
    let had_styles = styles.is_some();
    *wb.ts_registries_mut().ts_styles_mut() = styles;
    Ok((had_strings, had_styles))
}

fn open_with(bytes: &[u8], policy: CalcPolicy) -> Workbook {
    let mut wb = Workbook::from_bytes(bytes.to_vec()).unwrap();
    wb.set_calc_policy(policy);
    wb
}

/// Property 1 and 3 for one op, one policy and one way of activating.
fn check_scan(case: &Case, policy: CalcPolicy, by_writes: bool) -> Result<(), String> {
    let when = format!("{} ({policy:?}, {})", case.name, if by_writes { "activated by writes" } else { "bare activation" });
    let mut wb = open_with(&keep_base(), policy);
    if by_writes {
        writes(&mut wb);
    } else {
        wb.shared_strings_active().map_err(|e| format!("{when}: {e:?}"))?;
        wb.styles().map_err(|e| format!("{when}: {e:?}"))?;
    }
    if wb.ts_registries().ts_strings().is_none() || wb.ts_registries().ts_styles().is_none() {
        return Err(format!("{when}: not active before the op"));
    }
    let before = wb.count_shared_cells().map_err(|e| format!("{when}: {e:?}"))?;
    (case.run)(&mut wb).map_err(|e| format!("{when}: the op: {e:?}"))?;
    let after = wb.count_shared_cells().map_err(|e| format!("{when}: {e:?}"))?;
    let stripped = before > after && !case.drops && !case.deletes;
    // (writes before the op strip the volatile `CELL` formula's cache themselves, so the
    // expectation is only exact for a bare activation)
    if !by_writes && !case.drops && !case.deletes && (policy == CalcPolicy::StripDependentCaches && case.strips) != stripped {
        return Err(format!("{when}: expected strips = {} (t=\"s\" cells {before} -> {after})", case.strips));
    }
    // `max_ref` of a registry that writes used is a memo (writes do not raise it), so the whole
    // state is compared only for a bare activation
    let (had_strings, had_styles) = if by_writes {
        let (strings, styles) = (wb.ts_registries().ts_strings().is_some(), wb.ts_registries().ts_styles().is_some());
        let kept = wb.ts_registries_mut().ts_strings_mut().take();
        if let Some(kept) = &kept {
            let fresh = SharedStrings::activate(&mut wb).map_err(|e| format!("{when}: {e:?}"))?;
            if Some(kept.lookup_dump()) != fresh.as_ref().map(SharedStrings::lookup_dump) {
                return Err(format!("{when}: the string registry differs from a scan"));
            }
        }
        *wb.ts_registries_mut().ts_strings_mut() = kept;
        (strings, styles)
    } else {
        scan_equal(&mut wb, &when)?
    };
    let want_strings = !case.drops;
    if had_strings != want_strings {
        return Err(format!("{when}: string registry kept = {had_strings}, expected {want_strings}"));
    }
    let want_styles = !case.drops && !case.drops_styles;
    // (the session's own writes put new `s` values on the cells of a sheet or rows the op may
    // delete, above the maximum the registry memoised: dropping is right then, so only a bare
    // activation pins what a delete keeps)
    if had_styles != want_styles && !(by_writes && case.deletes) {
        return Err(format!("{when}: style registry kept = {had_styles}, expected {want_styles}"));
    }
    Ok(())
}

#[test]
fn what_a_structural_op_keeps_equals_a_scan() {
    for case in CASES {
        for policy in POLICIES {
            for by_writes in [false, true] {
                check_scan(case, policy, by_writes).unwrap();
            }
        }
    }
}

/// Property 2: the next writes after the op give the bytes of a reopen of the op's output.
fn check_bytes(case: &Case, policy: CalcPolicy, by_writes: bool) -> Result<(), String> {
    let when = format!("{} ({policy:?}, {})", case.name, if by_writes { "activated by writes" } else { "bare activation" });
    let mut wb = open_with(&keep_base(), policy);
    if by_writes {
        writes(&mut wb);
    } else {
        wb.shared_strings_active().map_err(|e| format!("{when}: {e:?}"))?;
        wb.styles().map_err(|e| format!("{when}: {e:?}"))?;
    }
    (case.run)(&mut wb).map_err(|e| format!("{when}: the op: {e:?}"))?;
    let after_op = wb.to_bytes().map_err(|e| format!("{when}: {e:?}"))?;
    let mut reopened = open_with(&after_op, policy);
    // the second round of writes (the first ran before the op when `by_writes`)
    let more = |wb: &mut Workbook| {
        let at = wb.ts_sheets().iter().position(|s| s.ts_name() == "Sheet1").unwrap_or(0);
        for (a1, call) in [
            ("F30", CellCall::String("fresh".into())),
            ("F31", CellCall::String("later".into())),
            ("G30", CellCall::Fill(blue())),
            ("G31", CellCall::Fill(red())),
            ("H30", CellCall::String("only4".into())),
            ("H31", CellCall::String("x".into())),
        ] {
            crate::lib_journal::op::apply_seq(wb, &cell(at, a1, call)).unwrap_or_else(|e| panic!("{a1}: {e:?}"));
        }
    };
    more(&mut wb);
    more(&mut reopened);
    if wb.to_bytes().unwrap() != reopened.to_bytes().unwrap() {
        return Err(format!("{when}: the writes after the op differ from a reopen's"));
    }
    Ok(())
}

#[test]
fn the_writes_after_a_structural_op_equal_a_reopens() {
    for case in CASES {
        for policy in POLICIES {
            for by_writes in [false, true] {
                check_bytes(case, policy, by_writes).unwrap();
            }
        }
    }
}

/// Text the style scan reads (`numFmtId`, `dxfId`, `DxfId` followed by `='N'`) that an op adds
/// to or removes from a part changes what a scan finds: the style registry is dropped, the
/// string registry is not, and the next writes equal a reopen's.
#[test]
fn a_name_the_style_scan_reads_drops_the_style_registry() {
    let name = "a dxfId='9' b";
    let ops: [(&str, Run); 6] = [
        ("add_sheet", |wb| wb.add_sheet("a dxfId='9' b", 1)),
        ("copy_sheet", |wb| wb.copy_sheet(crate::SheetRef::Name("Sheet2"), "a dxfId='9' b", 1).map(drop)),
        ("rename_sheet", |wb| wb.rename_sheet("Sheet4", "a dxfId='9' b").map(drop)),
        ("set_defined_name", |wb| wb.set_defined_name("N", "\"a dxfId='9'\"", None, None)),
        ("set_print_references", |wb| sheet(wb, "Sheet2")?.set_print_references(false, &["\"a numFmtId='9'\"".to_owned()])),
        ("set_tab_color", |wb| wb.set_tab_color_attributes("Sheet2", &[("rgb", "a DxfId='9' b".to_owned())])),
    ];
    for (op, run) in ops {
        for policy in POLICIES {
            let mut wb = open_with(&keep_base(), policy);
            wb.shared_strings_active().unwrap();
            wb.styles().unwrap();
            if let Err(e) = run(&mut wb) {
                // a name the op refuses (a table name with a quote, say) changes nothing
                assert!(wb.ts_registries().ts_styles().is_some(), "{op}: refused ({e:?}), still active");
                continue;
            }
            assert!(wb.ts_registries().ts_styles().is_none(), "{op} ({name}): the style registry is dropped");
            assert!(wb.ts_registries().ts_strings().is_some() || policy == CalcPolicy::StripDependentCaches, "{op}: the string registry stays");
            scan_equal(&mut wb, op).unwrap();
            let bytes = wb.to_bytes().unwrap();
            let mut reopened = open_with(&bytes, policy);
            writes(&mut wb);
            writes(&mut reopened);
            assert!(wb.to_bytes().unwrap() == reopened.to_bytes().unwrap(), "{op}: writes after equal a reopen's");
        }
    }
}

fn custom_book(sheets: &[(&str, String)]) -> Vec<u8> {
    package(sheets, &[plain("x")], None, &custom_styles(false))
}

/// Property 1 and 2 for one hand-made package and op: the kept registries equal a scan and the
/// next writes equal a reopen's. Returns whether the style registry stayed active.
fn kept_equals_scan_and_reopen(bytes: &[u8], run: Run) -> bool {
    for policy in POLICIES {
        let mut wb = open_with(bytes, policy);
        wb.shared_strings_active().unwrap();
        wb.styles().unwrap();
        run(&mut wb).unwrap();
        scan_equal(&mut wb, "hand-made").unwrap();
        let out = wb.to_bytes().unwrap();
        let mut reopened = open_with(&out, policy);
        writes(&mut wb);
        writes(&mut reopened);
        assert!(wb.to_bytes().unwrap() == reopened.to_bytes().unwrap(), "writes after equal a reopen's ({policy:?})");
    }
    let mut wb = open_with(bytes, CalcPolicy::KeepStaleCaches);
    wb.styles().unwrap();
    run(&mut wb).unwrap();
    wb.ts_registries().ts_styles().is_some()
}

/// m1 (PR #554 round 1): the formulas a rename rewrites are text the style scan reads too.
/// `numFmtId='900'!A1` names the sheet `900`; renaming it to `950` moves the scan's maximum.
fn rename_900() -> (Vec<u8>, Run) {
    let s1 = r#"<dimension ref="A1:A1"/><sheetData><row r="1"><c r="A1"><f>numFmtId='900'!A1</f><v>0</v></c></row></sheetData>"#;
    let s2 = r#"<dimension ref="A1:A1"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#;
    (custom_book(&[("Sheet1", s1.into()), ("900", s2.into())]), |wb| wb.rename_sheet("900", "950").map(drop))
}

#[test]
fn a_rewritten_formula_with_a_scan_name_drops_the_style_registry() {
    let (bytes, run) = rename_900();
    assert!(!kept_equals_scan_and_reopen(&bytes, run), "the style registry is dropped");
}

/// #656 U3: a copy of the sheet `900` repoints its local name `numFmtId='900'!$A$1` at the copy
/// `950`, which moves the scan's maximum.
#[test]
fn a_copy_rewriting_a_scan_name_drops_the_style_registry() {
    let s = r#"<dimension ref="A1:A1"/><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#;
    let mut wb = Workbook::from_bytes(custom_book(&[("Sheet1", s.into()), ("900", s.into())])).unwrap();
    wb.set_defined_name("N", "numFmtId='900'!$A$1", Some(1), None).unwrap();
    let bytes = wb.to_bytes().unwrap();
    assert!(!kept_equals_scan_and_reopen(&bytes, |wb| wb.copy_sheet(crate::SheetRef::Name("900"), "950", 2).map(drop)), "dropped");
}

/// Mutant: only the old and new names are checked (the PR's first version). Killed by the case above.
#[test]
fn mutant_checking_only_the_names_is_killed() {
    crate::sheet_ops::STYLE_SCAN_TEXT_IGNORED.with(|c| c.set(true));
    let r = std::panic::catch_unwind(a_rewritten_formula_with_a_scan_name_drops_the_style_registry);
    crate::sheet_ops::STYLE_SCAN_TEXT_IGNORED.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

/// m2 (PR #554 round 1): `insert_cols` deletes a `<col>` pushed past XFD with its `style`.
#[test]
fn an_insert_that_deletes_a_col_drops_the_style_registry() {
    let s1 = |cols: &str| format!(r#"<dimension ref="A1:A1"/>{cols}<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#);
    let past = custom_book(&[("Sheet1", s1(r#"<cols><col min="16384" max="16384" width="9" style="9"/></cols>"#))]);
    assert!(!kept_equals_scan_and_reopen(&past, |wb| sheet(wb, "Sheet1")?.insert_cols(0, 1).map(drop)), "dropped");
    // a column that survives the insert keeps the registry
    let inside = custom_book(&[("Sheet1", s1(r#"<cols><col min="3" max="3" width="9" style="2"/></cols>"#))]);
    assert!(kept_equals_scan_and_reopen(&inside, |wb| sheet(wb, "Sheet1")?.insert_cols(0, 1).map(drop)), "kept");
}

/// #923 M2: a column delete drops a row it empties; text the style scan read in that row's
/// namespace declaration or `x14ac:dyDescent` value goes with it, so the registry is not kept.
#[test]
fn a_dropped_row_with_a_scan_name_in_an_attribute_drops_the_style_registry() {
    let ac = r#"xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac""#;
    for row in [
        format!(r#"<row r="1" {ac} xmlns:q="numFmtId='900'"><c r="A1"><v>1</v></c></row>"#),
        format!(r#"<row r="1" {ac} x14ac:dyDescent="numFmtId='900'"><c r="A1"><v>1</v></c></row>"#),
    ] {
        let s = format!(r#"<dimension ref="A1:B2"/><sheetData>{row}<row r="2"><c r="A2"><v>1</v></c><c r="B2"><v>2</v></c></row></sheetData>"#);
        let bytes = custom_book(&[("Sheet1", s)]);
        assert!(!kept_equals_scan_and_reopen(&bytes, |wb| sheet(wb, "Sheet1")?.delete_cols(0, 1).map(drop)), "{row}");
    }
}

/// n2 (PR #554 round 1): `rename_table_column` when the header cell already reads the new name
/// writes no cell: both registries are kept and equal a scan.
#[test]
fn rename_table_column_with_the_header_unchanged_keeps_the_registries() {
    // the header cell's shared string reads `h9`, the table part still says `h1`
    let bytes = {
        use std::io::Read;
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(keep_base())).unwrap();
        let mut parts: Vec<(String, String)> = Vec::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            let mut body = String::new();
            f.read_to_string(&mut body).unwrap();
            if name == "xl/sharedStrings.xml" {
                assert!(body.contains(">h1<"));
                body = body.replace(">h1<", ">h9<");
            }
            parts.push((name, body));
        }
        let parts: Vec<(&str, String)> = parts.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        super::fixtures::zip(&parts)
    };
    assert!(kept_equals_scan_and_reopen(&bytes, |wb| wb.rename_table_column("Tbl", "h1", "h9").map(drop)), "kept");
    let mut wb = open_with(&bytes, CalcPolicy::KeepStaleCaches);
    wb.shared_strings_active().unwrap();
    wb.rename_table_column("Tbl", "h1", "h9").unwrap();
    assert!(wb.ts_registries().ts_strings().is_some(), "strings kept");
}

/// Err => byte-identical, and the registries stay as they were.
#[test]
fn refused_structural_calls_change_nothing() {
    let base = keep_base();
    let calls: [(&str, Run); 8] = [
        ("add_sheet, a name in use", |wb| wb.add_sheet("Sheet1", 1)),
        ("add_sheet, outside", |wb| wb.add_sheet("New", 9)),
        ("move_sheet, outside", |wb| wb.move_sheet(0, 9)),
        ("rename_sheet, a name in use", |wb| wb.rename_sheet("Sheet1", "Sheet2").map(drop)),
        ("rename_table, unknown", |wb| wb.rename_table("Nope", "Other").map(drop)),
        ("insert_rows, zero rows", |wb| sheet(wb, "Sheet1")?.insert_rows(0, 0).map(drop)),
        ("delete_sheet, unknown", |wb| wb.delete_sheet("Nope").map(drop)),
        ("set_sheet_state, unknown", |wb| wb.set_sheet_state("Nope", SheetState::Hidden)),
    ];
    for (name, call) in calls {
        let mut wb = open_with(&base, CalcPolicy::StripDependentCaches);
        wb.shared_strings_active().unwrap();
        wb.styles().unwrap();
        assert!(call(&mut wb).is_err(), "{name}: refused");
        assert!(wb.ts_registries().ts_strings().is_some() && wb.ts_registries().ts_styles().is_some(), "{name}: registries untouched");
        assert!(wb.to_bytes().unwrap() == base, "{name}: byte-identical");
    }
}

// ---- mutants ----

fn run_all(by_writes: bool) -> Result<(), String> {
    for case in CASES {
        for policy in POLICIES {
            check_scan(case, policy, by_writes)?;
            check_bytes(case, policy, by_writes)?;
        }
    }
    Ok(())
}

/// Mutant: a deleting op (`delete_sheet`, `delete_rows`, `delete_cols`) restores both registries
/// unconditionally. Killed by `what_a_structural_op_keeps_equals_a_scan` (the deleted cells are
/// still counted, the orphaned style is still counted).
#[test]
fn mutant_deleting_ops_keep_the_registries_is_killed() {
    crate::sheet_ops::DELETING_OPS_KEEP.with(|c| c.set(true));
    let r = (|| {
        for case in CASES.iter().filter(|c| c.name.starts_with("delete")) {
            for policy in POLICIES {
                check_scan(case, policy, false)?;
            }
        }
        Ok::<(), String>(())
    })();
    crate::sheet_ops::DELETING_OPS_KEEP.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen: {r:?}");
}

/// Mutant: the string registry is kept after a strip of `t="s"` caches without taking the stripped
/// cells off its `refs`. Killed by the same test, on the 3D-reference and dependent-cache cases
/// under the default policy (the sheet ops, the inserts and the table renames).
#[test]
fn mutant_keeping_strings_after_a_strip_without_subtracting_is_killed() {
    crate::sheet_ops::STRUCTURAL_KEEPS_STRIPPED_STRINGS.with(|c| c.set(true));
    let r = (|| {
        for case in CASES.iter().filter(|c| c.strips && !c.name.starts_with("delete")) {
            check_scan(case, CalcPolicy::StripDependentCaches, false)?;
        }
        Ok::<(), String>(())
    })();
    crate::sheet_ops::STRUCTURAL_KEEPS_STRIPPED_STRINGS.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen: {r:?}");
}

/// Mutant: no op keeps anything (the old behaviour). Killed by the "kept" expectation.
#[test]
fn mutant_dropping_everything_is_killed() {
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(true));
    let r = check_scan(&CASES[0], CalcPolicy::Deferred, false);
    crate::sheet_ops::STRUCTURAL_DROPS_REGISTRIES.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen: {r:?}");
}

/// Mutant: the style registry is kept although the op's text carries a name the style scan reads.
#[test]
fn mutant_ignoring_the_style_scan_text_is_killed() {
    crate::sheet_ops::STYLE_SCAN_TEXT_IGNORED.with(|c| c.set(true));
    let r = std::panic::catch_unwind(a_name_the_style_scan_reads_drops_the_style_registry);
    crate::sheet_ops::STYLE_SCAN_TEXT_IGNORED.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

#[test]
fn the_cases_run_under_all_policies_in_one_go() {
    run_all(false).unwrap();
    run_all(true).unwrap();
}

// ---- deletes keep the string registry: exact counts (ADR-0024 C6f follow-up 3) ----

/// `Sheet1`: row 1 holds `t="s"` cells in three spellings (`t=" s "`, `t="&#115;"`, `t="s&#10;"`)
/// and a `t="str"` cell (not a shared string); row 2 a shared formula whose master (`B2`) and
/// children (`B3`, `B4`) cache a shared string; `A3` is the precedent of the cached `C5`; `A5`
/// is a plain string. `Sheet2` reads `Sheet1!A3` (cache `t="s"`) and a 3D range over both.
fn exact_base(three_d: bool) -> Vec<u8> {
    let s1 = concat!(
        r#"<dimension ref="A1:D5"/><sheetData>"#,
        r#"<row r="1"><c r="A1" t=" s "><v>0</v></c><c r="B1" t="&#115;"><v>1</v></c><c r="C1" t="s&#10;"><v>2</v></c><c r="D1" t="str"><f>"q"</f><v>q</v></c></row>"#,
        r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2" t="s"><f t="shared" ref="B2:B4" si="0">A2</f><v>0</v></c></row>"#,
        r#"<row r="3"><c r="A3" t="s"><v>3</v></c><c r="B3" t="s"><f t="shared" si="0"/><v>0</v></c></row>"#,
        r#"<row r="4"><c r="A4"><v>2</v></c><c r="B4" t="s"><f t="shared" si="0"/><v>0</v></c></row>"#,
        r#"<row r="5"><c r="A5" t="s"><v>4</v></c><c r="C5" t="s"><f>A3</f><v>3</v></c></row>"#,
        r#"</sheetData><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells>"#,
    );
    // (a row or column delete refuses a formula with a 3D reference, so only the sheet deletes get one)
    let three = if three_d { r#"<row r="2"><c r="A2" t="s"><f>INDEX(Sheet1:Sheet2!A1,1)</f><v>3</v></c></row>"# } else { "" };
    let s2 = format!(r#"<dimension ref="A1:B2"/><sheetData><row r="1"><c r="A1" t="s"><f>Sheet1!A3</f><v>3</v></c><c r="B1" t="s"><v>5</v></c></row>{three}</sheetData>"#);
    custom_book_with(&[("Sheet1", s1.into()), ("Sheet2", s2)], &["a", "b", "c", "d", "e", "f"])
}

fn custom_book_with(sheets: &[(&str, String)], items: &[&str]) -> Vec<u8> {
    let sst: Vec<String> = items.iter().map(|i| plain(i)).collect();
    package(sheets, &sst, None, &custom_styles(false))
}

type ExactOp = (&'static str, Run, bool);
const EXACT_OPS: &[ExactOp] = &[
    ("delete_rows(0,1): three spellings of t=s", |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop), false),
    ("delete_rows(1,1): a shared formula's master", |wb| sheet(wb, "Sheet1")?.delete_rows(1, 1).map(drop), false),
    ("delete_rows(2,1): a precedent of two caches", |wb| sheet(wb, "Sheet1")?.delete_rows(2, 1).map(drop), false),
    ("delete_rows(0,5): every row", |wb| sheet(wb, "Sheet1")?.delete_rows(0, 5).map(drop), false),
    ("delete_cols(0,1)", |wb| sheet(wb, "Sheet1")?.delete_cols(0, 1).map(drop), false),
    ("delete_cols(1,2)", |wb| sheet(wb, "Sheet1")?.delete_cols(1, 2).map(drop), false),
    ("delete_sheet(Sheet1)", |wb| wb.delete_sheet("Sheet1").map(drop), true),
    ("delete_sheet(Sheet2)", |wb| wb.delete_sheet("Sheet2").map(drop), true),
];

/// The `t="s"` cells the sheets hold, as the registry counts them (its `refs`), `None` if inactive.
fn refs_of(wb: &Workbook) -> Option<i64> {
    wb.ts_registries().ts_strings().as_ref().map(|s| s.ts_refs())
}

/// For every op and policy: the registry is kept and equals a scan (`refs` included), its count is
/// the number of `t="s"` cells the sheets hold, and what is written next, and saved, equals a
/// reopen's. Returns, per op and policy, how many `t="s"` cells the op took in all.
fn exact_drops() -> Vec<(String, i64)> {
    let mut drops = Vec::new();
    for (name, run, three_d) in EXACT_OPS {
        for policy in POLICIES {
            for by_writes in [false, true] {
                let when = format!("{name} ({policy:?}, by_writes = {by_writes})");
                let mut wb = open_with(&exact_base(*three_d), policy);
                if by_writes {
                    writes(&mut wb);
                } else {
                    wb.shared_strings_active().unwrap();
                }
                let before = refs_of(&wb).unwrap_or_else(|| panic!("{when}: active"));
                assert_eq!(before, wb.count_shared_cells().unwrap(), "{when}: the count before");
                run(&mut wb).unwrap_or_else(|e| panic!("{when}: {e:?}"));
                let after = refs_of(&wb).unwrap_or_else(|| panic!("{when}: the registry is kept"));
                assert_eq!(after, wb.count_shared_cells().unwrap(), "{when}: refs equals the cells left");
                scan_equal_with(&mut wb, &when, !by_writes).unwrap_or_else(|e| panic!("{e}"));
                let out = wb.to_bytes().unwrap();
                let mut reopened = open_with(&out, policy);
                for w in [&mut wb, &mut reopened] {
                    let at = w.ts_sheets().iter().position(|s| s.ts_name() == "Sheet2").unwrap_or(0);
                    for (a1, call) in [
                        ("F30", CellCall::String("a".into())),
                        ("F31", CellCall::String("new".into())),
                        ("F32", CellCall::String("e".into())),
                        ("F31", CellCall::Number(1.0)),
                    ] {
                        crate::lib_journal::op::apply_seq(w, &cell(at, a1, call)).unwrap_or_else(|e| panic!("{when} {a1}: {e:?}"));
                    }
                }
                assert!(wb.to_bytes().unwrap() == reopened.to_bytes().unwrap(), "{when}: the writes after equal a reopen's");
                if !by_writes {
                    drops.push((format!("{name} {policy:?}"), before - after));
                }
            }
        }
    }
    drops
}

/// The `t="s"` cells each op takes (deleted and stripped), per policy (default, `KeepStaleCaches`,
/// `Deferred`): the strip adds the dependents' caches under the default policy only.
const EXACT_DROPS: &[(&str, [i64; 3])] = &[
    ("delete_rows(0,1): three spellings of t=s", [8, 3, 3]),
    ("delete_rows(1,1): a shared formula's master", [5, 1, 1]),
    ("delete_rows(2,1): a precedent of two caches", [6, 2, 2]),
    ("delete_rows(0,5): every row", [10, 9, 9]),
    ("delete_cols(0,1)", [8, 3, 3]),
    ("delete_cols(1,2)", [7, 6, 6]),
    ("delete_sheet(Sheet1)", [11, 9, 9]),
    ("delete_sheet(Sheet2)", [3, 3, 3]),
];

#[test]
fn deletes_lower_the_kept_string_count_exactly() {
    let drops = exact_drops();
    for (name, want) in EXACT_DROPS {
        let got: Vec<i64> = POLICIES.iter().map(|p| drops.iter().find(|(k, _)| *k == format!("{name} {p:?}")).unwrap().1).collect();
        assert_eq!(got, want, "{name}: the t=\"s\" cells taken, per policy");
    }
}

/// An item whose last use is deleted, and a sheet that holds the only uses of several items: the
/// item stays in the table (a base item is never dropped), is reused by the next write, and the
/// saved bytes equal a reopen's after the same writes.
#[test]
fn an_item_whose_last_use_is_deleted_is_reused_and_saved_as_after_a_reopen() {
    // Sheet2 holds the only uses of items 3, 4 and 5; Sheet1 the only use of item 0
    let s1 = r#"<dimension ref="A1:A2"/><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row><row r="2"><c r="A2"><v>1</v></c></row></sheetData>"#;
    let s2 = r#"<dimension ref="A1:C1"/><sheetData><row r="1"><c r="A1" t="s"><v>3</v></c><c r="B1" t="s"><v>4</v></c><c r="C1" t="s"><v>5</v></c></row></sheetData>"#;
    let bytes = custom_book_with(&[("Sheet1", s1.into()), ("Sheet2", s2.into())], &["last", "unused1", "unused2", "d", "e", "f"]);
    let ops: [(&str, Run); 3] = [
        ("the last use of an item", |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop)),
        ("a sheet with the only uses of three items", |wb| wb.delete_sheet("Sheet2").map(drop)),
        ("a column with the only uses of two items", |wb| sheet(wb, "Sheet2")?.delete_cols(1, 2).map(drop)),
    ];
    for (name, run) in ops {
        for policy in POLICIES {
            let mut wb = open_with(&bytes, policy);
            wb.shared_strings_active().unwrap();
            run(&mut wb).unwrap();
            scan_equal(&mut wb, name).unwrap();
            assert!(wb.ts_registries().ts_strings().is_some(), "{name}: kept");
            let out = wb.to_bytes().unwrap();
            let mut reopened = open_with(&out, policy);
            let first = wb.ts_sheets().iter().position(|s| s.ts_name() == "Sheet1").unwrap_or(0);
            // reuse of an item nothing uses now, a new item, an orphan (written, then overwritten)
            let writes = [
                ("B5", CellCall::String("last".into())),
                ("B6", CellCall::String("d".into())),
                ("B7", CellCall::String("brand new".into())),
                ("B8", CellCall::String("orphan".into())),
                ("B8", CellCall::Number(3.0)),
                ("B9", CellCall::String("brand new".into())),
            ];
            for w in [&mut wb, &mut reopened] {
                for (a1, call) in &writes {
                    crate::lib_journal::op::apply_seq(w, &cell(first, a1, call.clone())).unwrap_or_else(|e| panic!("{name} {a1}: {e:?}"));
                }
            }
            let (a, b) = (wb.to_bytes().unwrap(), reopened.to_bytes().unwrap());
            assert!(a == b, "{name} ({policy:?}): the writes after equal a reopen's");
        }
    }
}

/// A delete under the default policy that strips the `t="s"` caches of 3D-reference formulas and
/// of the formulas that read the deleted cells: the kept count is that of a fresh scan, so the
/// strips are counted (killed by `DELETE_FORGETS_STRIPPED_USES`).
#[test]
fn the_caches_a_delete_strips_are_counted() {
    for (name, run) in [
        ("delete_sheet in a 3D range", (|wb| wb.delete_sheet("Sheet2").map(drop)) as Run),
        ("delete_rows under a dependent", |wb| sheet(wb, "Sheet1")?.delete_rows(3, 1).map(drop)),
        ("delete_cols of a precedent", |wb| sheet(wb, "Sheet1")?.delete_cols(0, 1).map(drop)),
    ] {
        let mut wb = open_with(&keep_base(), CalcPolicy::StripDependentCaches);
        wb.shared_strings_active().unwrap();
        let before = wb.count_shared_cells().unwrap();
        run(&mut wb).unwrap();
        let after = wb.count_shared_cells().unwrap();
        assert!(before > after, "{name}: cells left");
        scan_equal(&mut wb, name).unwrap();
        assert_eq!(refs_of(&wb), Some(after), "{name}: the count");
    }
}

fn exact_run() -> Result<(), String> {
    std::panic::catch_unwind(|| {
        deletes_lower_the_kept_string_count_exactly();
        the_caches_a_delete_strips_are_counted();
    })
    .map_err(|_| "a test fails".to_owned())
}

/// Mutant: a delete lowers the kept count by the deleted cells only. Killed by
/// `the_caches_a_delete_strips_are_counted` (and the exact table).
#[test]
fn mutant_forgetting_the_stripped_uses_is_killed() {
    crate::sheet_ops::DELETE_FORGETS_STRIPPED_USES.with(|c| c.set(true));
    let r = std::panic::catch_unwind(the_caches_a_delete_strips_are_counted);
    let r2 = std::panic::catch_unwind(deletes_lower_the_kept_string_count_exactly);
    crate::sheet_ops::DELETE_FORGETS_STRIPPED_USES.with(|c| c.set(false));
    assert!(r.is_err() && r2.is_err(), "the mutant is seen by both: {} {}", r.is_err(), r2.is_err());
    assert!(exact_run().is_ok());
}

/// Mutant: a delete lowers the kept count twice. Killed by the scan equality of any delete that
/// takes a `t="s"` cell.
#[test]
fn mutant_subtracting_twice_is_killed() {
    crate::sheet_ops::DELETE_SUBTRACTS_TWICE.with(|c| c.set(true));
    let r = std::panic::catch_unwind(the_caches_a_delete_strips_are_counted);
    let r2 = std::panic::catch_unwind(an_item_whose_last_use_is_deleted_is_reused_and_saved_as_after_a_reopen);
    crate::sheet_ops::DELETE_SUBTRACTS_TWICE.with(|c| c.set(false));
    assert!(r.is_err() && r2.is_err(), "the mutant is seen: {} {}", r.is_err(), r2.is_err());
}

/// M1 (PR #555 round 1): a cell can be both deleted and stripped. An array formula whose anchor
/// lies outside its own `ref` reads the deleted band; the strip clears the `t="s"` caches of the
/// whole `ref` rectangle, which the delete removes. Counting both would take them off twice
/// (`refs` below zero), so the string registry is dropped then (default policy) and kept, still
/// equal to a scan, under the others.
fn overlap_cases() -> Vec<(&'static str, Vec<u8>, Run)> {
    // rows: A1:A3 cache t=s, B1:B3 numbers, anchor A5 outside ref A1:A3 reads B1:B3
    let rows = concat!(
        r#"<dimension ref="A1:B5"/><sheetData>"#,
        r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>1</v></c></row>"#,
        r#"<row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2"><v>2</v></c></row>"#,
        r#"<row r="3"><c r="A3" t="s"><v>2</v></c><c r="B3"><v>3</v></c></row>"#,
        r#"<row r="5"><c r="A5" t="s"><f t="array" ref="A1:A3">B1:B3&amp;""</f><v>0</v></c></row>"#,
        r#"</sheetData>"#,
    );
    // columns: A1:C1 cache t=s, A2:C2 numbers, anchor E1 outside ref A1:C1 reads A2:C2
    let cols = concat!(
        r#"<dimension ref="A1:E2"/><sheetData>"#,
        r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c>"#,
        r#"<c r="E1" t="s"><f t="array" ref="A1:C1">A2:C2&amp;""</f><v>0</v></c></row>"#,
        r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2"><v>2</v></c><c r="C2"><v>3</v></c></row>"#,
        r#"</sheetData>"#,
    );
    // a shared formula whose master (B1) is deleted and whose child (B5, outside the band)
    // reads the band: the child is re-mastered and stripped, but the deleted master is not a
    // dependent, so no cell is both (probed: the registry stays kept; a neighbouring shape)
    let shared = concat!(
        r#"<dimension ref="A1:B5"/><sheetData>"#,
        r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1" t="s"><f t="shared" ref="B1:B5" si="0">$A$1</f><v>0</v></c></row>"#,
        r#"<row r="2"><c r="A2"><v>2</v></c></row>"#,
        r#"<row r="5"><c r="A5"><v>5</v></c><c r="B5" t="s"><f t="shared" si="0"/><v>1</v></c></row>"#,
        r#"</sheetData>"#,
    );
    let items = ["a", "b", "c"];
    let book = |s: &str| custom_book_with(&[("Sheet1", s.into())], &items);
    vec![
        ("array anchor outside ref, delete_rows", book(rows), (|wb| sheet(wb, "Sheet1")?.delete_rows(0, 3).map(drop)) as Run),
        ("array anchor outside ref, delete_cols", book(cols), |wb| sheet(wb, "Sheet1")?.delete_cols(0, 3).map(drop)),
        ("shared master deleted, child stripped, delete_rows", book(shared), |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop)),
    ]
}

#[test]
fn a_cell_both_deleted_and_stripped_is_not_counted_twice() {
    for (name, bytes, run) in overlap_cases() {
        for policy in POLICIES {
            let mut wb = open_with(&bytes, policy);
            wb.shared_strings_active().unwrap();
            run(&mut wb).unwrap();
            let when = format!("{name} ({policy:?})");
            let (had_strings, _) = scan_equal(&mut wb, &when).unwrap();
            if let Some(refs) = refs_of(&wb) {
                assert!(refs >= 0, "{when}: refs {refs}");
            }
            let _ = had_strings;
            let out = wb.to_bytes().unwrap();
            let mut reopened = open_with(&out, policy);
            let writes = [("C7", CellCall::String("a".into())), ("C8", CellCall::String("new".into())), ("C9", CellCall::String("new".into()))];
            for w in [&mut wb, &mut reopened] {
                for (a1, call) in &writes {
                    crate::lib_journal::op::apply_seq(w, &cell(0, a1, call.clone())).unwrap_or_else(|e| panic!("{when} {a1}: {e:?}"));
                }
            }
            assert!(wb.to_bytes().unwrap() == reopened.to_bytes().unwrap(), "{when}: the writes after equal a reopen's");
        }
    }
}

/// The overlap exists: under the default policy the array cases drop the string registry (the
/// guard fires), under the others it is kept.
#[test]
fn the_overlap_guard_fires_under_the_default_policy_only() {
    for (name, bytes, run) in overlap_cases().into_iter().take(2) {
        for policy in POLICIES {
            let mut wb = open_with(&bytes, policy);
            wb.shared_strings_active().unwrap();
            run(&mut wb).unwrap();
            assert_eq!(wb.ts_registries().ts_strings().is_some(), policy != CalcPolicy::StripDependentCaches, "{name} ({policy:?})");
        }
    }
}

/// Mutant: the overlap guard removed. Killed by the two tests above (and by nothing before).
#[test]
fn mutant_ignoring_the_overlap_is_killed() {
    crate::sheet_ops::DELETE_IGNORES_OVERLAP.with(|c| c.set(true));
    let r = std::panic::catch_unwind(a_cell_both_deleted_and_stripped_is_not_counted_twice);
    let r2 = std::panic::catch_unwind(the_overlap_guard_fires_under_the_default_policy_only);
    crate::sheet_ops::DELETE_IGNORES_OVERLAP.with(|c| c.set(false));
    assert!(r.is_err() && r2.is_err(), "the mutant is seen: {} {}", r.is_err(), r2.is_err());
}

// ---- PR #551 round-1 m1: a sheet's add lowers `sst/@count` with the strips it causes ----

/// The `count` attribute of the shared-string part of `bytes` and the number of `t="s"`
/// cells a fresh open of it finds.
fn sst_count_and_cells(bytes: &[u8]) -> (i64, i64) {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    let xml = String::from_utf8(pkg.read_part("xl/sharedStrings.xml").unwrap()).unwrap();
    let head = &xml[xml.find("<sst").unwrap()..];
    let head = &head[..head.find('>').unwrap()];
    let at = head.find(" count=\"").expect("the part has a count") + 8;
    let count = head[at..].split('"').next().unwrap().parse().unwrap();
    (count, Workbook::from_bytes(bytes.to_vec()).unwrap().count_shared_cells().unwrap())
}

/// The add of a worksheet or a chart sheet strips the `t="s"` caches of the 3D-reference
/// formulas (default policy); the saved `sst/@count` is a fresh scan's straight away, not
/// only after a later write. The bytes after one more write equal a reopen's, and a Journal
/// that adds the sheet writes the same count.
#[test]
fn adding_a_sheet_lowers_the_shared_string_count_with_its_strips() {
    let ops: [(&str, Run); 4] = [
        ("add_sheet front", |wb| wb.add_sheet("New", 0)),
        ("add_sheet inside the 3D range", |wb| wb.add_sheet("New", 2)),
        ("add_sheet at the end", |wb| wb.add_sheet("New", 4)),
        ("add_chart_sheet", |wb| {
            let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
            wb.add_chart_sheet("Plot", &chart, 1)
        }),
    ];
    // `keep_base` writes its own count by hand; one string write makes it a scan's
    let base = {
        let mut wb = open_with(&keep_base(), CalcPolicy::Deferred);
        crate::lib_journal::op::apply_seq(&mut wb, &cell(0, "Z99", CellCall::String("z".into()))).unwrap();
        wb.to_bytes().unwrap()
    };
    let (before, before_cells) = sst_count_and_cells(&base);
    assert_eq!(before, before_cells, "the base's count is a scan's");
    for (name, run) in ops {
        for policy in POLICIES {
            let mut wb = open_with(&base, policy);
            run(&mut wb).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let out = wb.to_bytes().unwrap();
            let (count, cells) = sst_count_and_cells(&out);
            assert_eq!(count, cells, "{name} ({policy:?}): the saved count is a fresh scan's");
            assert_eq!(count < before, policy == CalcPolicy::StripDependentCaches, "{name} ({policy:?}): the strips lower it");
            // the bytes after one more write: this workbook's and a reopen's
            let mut reopened = open_with(&out, policy);
            for w in [&mut wb, &mut reopened] {
                let at = w.ts_sheets().iter().position(|s| s.ts_name() == "Sheet1").unwrap();
                crate::lib_journal::op::apply_seq(w, &cell(at, "H30", CellCall::String("fresh".into()))).unwrap();
            }
            assert!(wb.to_bytes().unwrap() == reopened.to_bytes().unwrap(), "{name} ({policy:?}): the next write equals a reopen's");
        }
    }
    // the Journal: the add is a sheet op whose strips the save applies (its shadow runs
    // under `Deferred`, so R4 and the save's strip set, not the shadow's add, lower the
    // count). PR #562 review n1: every op above, both save policies, the bytes of the two
    // policies equal, and the shared-string part equal to the sequential `Strip` output's.
    use crate::lib_journal::op::SheetCall;
    let chart = || Box::new(crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3")));
    let calls = [
        SheetCall::Add { name: "New".into(), position: 0, id: None },
        SheetCall::Add { name: "New".into(), position: 2, id: None },
        SheetCall::Add { name: "New".into(), position: 4, id: None },
        SheetCall::AddChart { name: "Plot".into(), chart: chart(), position: 1 },
    ];
    let sst = |bytes: &[u8]| ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap().read_part("xl/sharedStrings.xml").unwrap();
    for ((name, run), call) in ops.into_iter().zip(calls) {
        let mut seq = open_with(&base, CalcPolicy::StripDependentCaches);
        run(&mut seq).unwrap();
        let seq_out = seq.to_bytes().unwrap();
        let mut j = Journal::open(base.clone()).unwrap();
        j.append(Api::Native, OpInput::ts_new(0, OpKind::Sheet(call))).unwrap();
        let out = j.save().unwrap();
        let (count, cells) = sst_count_and_cells(&out);
        assert_eq!(count, cells, "{name}, Journal: the saved count is a fresh scan's");
        assert!(count < before, "{name}, Journal: the 3D-reference strips lower the count");
        assert!(sst(&out) == sst(&seq_out), "{name}, Journal: the shared strings are the sequential Strip output's");
    }
}

// ---- strips keep the string registry: exact counts (ADR-0024 C6f follow-up 4) ----

/// Three sheets whose 3D-reference formulas cache a shared string in four spellings of `t="s"`
/// (`s`, ` s `, `&#115;`, `s&#10;`); `Sheet1` also holds a table-free plain string and `Sheet2`
/// the items the caches point at.
fn strip_spellings_base() -> Vec<u8> {
    let s1 = concat!(
        r#"<dimension ref="A1:C3"/><sheetData>"#,
        r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s&#10;"><f>INDEX(Sheet2:Sheet3!A1,1)</f><v>0</v></c><c r="C1" t="s"><f>CELL("filename",A1)</f><v>0</v></c></row>"#,
        r#"<row r="2"><c r="A2" t=" s "><f>INDEX(Sheet2:Sheet3!A1,1)</f><v>0</v></c></row>"#,
        r#"<row r="3"><c r="A3" t="&#115;"><f>INDEX(Sheet2:Sheet3!A1,2)</f><v>1</v></c></row>"#,
        r#"</sheetData>"#,
    );
    let s2 = r#"<dimension ref="A1:A1"/><sheetData><row r="1"><c r="A1" t="s"><v>1</v></c></row></sheetData>"#;
    let s3 = r#"<dimension ref="A1:A1"/><sheetData><row r="1"><c r="A1" t="s"><f>INDEX(Sheet2:Sheet3!A1,1)</f><v>0</v></c></row></sheetData>"#;
    custom_book_with(&[("Sheet1", s1.into()), ("Sheet2", s2.into()), ("Sheet3", s3.into())], &["a", "b"])
}

const STRIP_OPS: &[(&str, Run)] = &[
    ("add_sheet", |wb| wb.add_sheet("New", 2)),
    ("add_chart_sheet", |wb| {
        let chart = crate::Chart::new(crate::ChartType::Column).series(crate::Series::values("Sheet1!$A$1:$A$3"));
        wb.add_chart_sheet("Plot", &chart, 2)
    }),
    ("move_sheet", |wb| wb.move_sheet(0, 1)),
    ("rename_sheet", |wb| wb.rename_sheet("Sheet2", "Two").map(drop)),
    ("insert_rows", |wb| sheet(wb, "Sheet1")?.insert_rows(0, 2).map(drop)),
    ("insert_cols", |wb| sheet(wb, "Sheet1")?.insert_cols(0, 1).map(drop)),
];

/// For every strip op and policy: the string registry is kept, its `refs` is the number of `t="s"`
/// cells the sheets hold (the strip took the cached ones off, whatever their spelling), it equals a
/// scan, and the writes after equal a reopen's. Returns the cells each op stripped, per policy.
fn strip_counts() -> Vec<(String, i64)> {
    let mut out = Vec::new();
    for (name, run) in STRIP_OPS {
        for policy in POLICIES {
            for by_writes in [false, true] {
                let when = format!("{name} ({policy:?}, by_writes = {by_writes})");
                let mut wb = open_with(&strip_spellings_base(), policy);
                if by_writes {
                    let at = wb.ts_sheets().iter().position(|s| s.ts_name() == "Sheet2").unwrap();
                    crate::lib_journal::op::apply_seq(&mut wb, &cell(at, "C9", CellCall::String("a".into()))).unwrap();
                } else {
                    wb.shared_strings_active().unwrap();
                }
                let before = wb.count_shared_cells().unwrap();
                run(&mut wb).unwrap_or_else(|e| panic!("{when}: {e:?}"));
                let after = wb.count_shared_cells().unwrap();
                let kept = refs_of(&wb).unwrap_or_else(|| panic!("{when}: the registry is kept"));
                assert_eq!(kept, after, "{when}: refs equals the cells left");
                scan_equal_with(&mut wb, &when, !by_writes).unwrap_or_else(|e| panic!("{e}"));
                let bytes = wb.to_bytes().unwrap();
                let mut reopened = open_with(&bytes, policy);
                for w in [&mut wb, &mut reopened] {
                    let at = w.ts_sheets().iter().position(|s| s.ts_name() == "Sheet2" || s.ts_name() == "Two").unwrap();
                    for (a1, call) in [("F30", CellCall::String("a".into())), ("F31", CellCall::String("new".into())), ("F32", CellCall::String("b".into()))] {
                        crate::lib_journal::op::apply_seq(w, &cell(at, a1, call)).unwrap_or_else(|e| panic!("{when} {a1}: {e:?}"));
                    }
                }
                assert!(wb.to_bytes().unwrap() == reopened.to_bytes().unwrap(), "{when}: the writes after equal a reopen's");
                if !by_writes {
                    out.push((format!("{name} {policy:?}"), before - after));
                }
            }
        }
    }
    out
}

#[test]
fn strips_lower_the_kept_string_count_exactly() {
    let counts = strip_counts();
    for (name, _) in STRIP_OPS {
        let got: Vec<i64> = POLICIES.iter().map(|p| counts.iter().find(|(k, _)| *k == format!("{name} {p:?}")).unwrap().1).collect();
        assert!(got[0] > 0, "{name}: the default policy strips");
        assert_eq!(&got[1..], &[0, 0], "{name}: the other policies keep the caches");
    }
}

/// Mutant: a stripping op keeps the string registry without taking the stripped cells off.
#[test]
fn mutant_keeping_strings_after_a_strip_is_killed_by_the_spellings() {
    crate::sheet_ops::STRUCTURAL_KEEPS_STRIPPED_STRINGS.with(|c| c.set(true));
    let r = std::panic::catch_unwind(strips_lower_the_kept_string_count_exactly);
    crate::sheet_ops::STRUCTURAL_KEEPS_STRIPPED_STRINGS.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen");
}

// ---- deletes keep the style registry: nothing removed reaches a maximum (ADR-0024 C6f follow-up 4) ----

/// One hand-made package and delete: whether the style registry stays active (`kept`), by what
/// the delete removes against the maxima the registry holds (the largest `s`, `dxfId` and
/// `numFmtId` text of the package).
struct StyleCase {
    name: &'static str,
    sheets: Vec<(&'static str, String)>,
    run: Run,
    kept: bool,
}

fn rows_body(rows: &str, after: &str) -> String {
    format!(r#"<dimension ref="A1:C5"/><sheetData>{rows}</sheetData>{after}"#)
}

fn style_cases() -> Vec<StyleCase> {
    let cell = |r: u32, s: u32| format!(r#"<c r="A{r}" s="{s}"><v>{r}</v></c>"#);
    // A1 s=1, A2 s=2, A3 s=3: the largest `s` (3) is held by A3 alone
    let plain = rows_body(&format!("<row r=\"1\">{}</row><row r=\"2\">{}</row><row r=\"3\">{}</row>", cell(1, 1), cell(2, 2), cell(3, 3)), "");
    // the same, the largest `s` also held by a cell of Sheet2
    let other = rows_body(r#"<row r="1"><c r="A1" s="3"><v>1</v></c></row>"#, "");
    // the largest `s` (3) held by a row's `s` only, and a column's `style` only
    let row_s = rows_body(r#"<row r="1"><c r="A1" s="1"><v>1</v></c></row><row r="2" s="3" customFormat="1"><c r="A2"><v>2</v></c></row>"#, "");
    let col_style = |style: u32| format!(r#"<cols><col min="2" max="2" width="9" customWidth="1" style="{style}"/></cols>{}"#, "");
    let with_cols = |style: u32| {
        format!(r#"<dimension ref="A1:C2"/>{}<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="C1" s="2"><v>2</v></c></row></sheetData>"#, col_style(style))
    };
    let cf = |dxf: u32| format!(r#"<conditionalFormatting sqref="A1:A2"><cfRule type="cellIs" dxfId="{dxf}" priority="1" operator="equal"><formula>1</formula></cfRule></conditionalFormatting>"#);
    let with_cf = |dxf: u32| rows_body(r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row>"#, &cf(dxf));
    let formula_in = |name: &str| rows_body(&format!("<row r=\"1\"><c r=\"A1\"><f>numFmtId='{name}'!A1</f><v>0</v></c></row><row r=\"2\"><c r=\"A2\"><v>2</v></c></row>"), "");
    let one = rows_body(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#, "");
    const EXT: &str = r#"<extLst><ext uri="{X}"><c xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" s="3"/></ext></extLst>"#;
    let nested_row = rows_body(&format!(r#"<row r="1"><c r="A1" s="1"><v>1</v></c>{EXT}</row><row r="2"><c r="A2" s="2"><v>2</v></c></row>"#), "");
    let nested_cell = rows_body(
        r#"<row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1"><v>1</v><extLst><ext uri="{X}"><row xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" s="3"/></ext></extLst></c></row><row r="2"><c r="A2" s="2"><v>2</v></c></row>"#,
        "",
    );
    let joined = rows_body(r#"numFmtId='<row r="1"><c r="A1"><v>1</v></c></row>9000'<row r="2"><c r="A2"><v>2</v></c></row>"#, "");
    // PR #594 round 1 m2: the same join inside a row (a deleted cell) and inside `mergeCells`
    let joined_row = rows_body(r#"<row r="1"><c r="A1"><v>1</v></c>numFmtId='<c r="B1"><v>1</v></c>9000'<c r="C1"><v>1</v></c></row>"#, "");
    let joined_merges = rows_body(
        r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="3"><c r="A3"><v>3</v></c></row>"#,
        r#"<mergeCells count="2">numFmtId='<mergeCell ref="A1:B1"/>9000'<mergeCell ref="A3:B3"/></mergeCells>"#,
    );
    vec![
        StyleCase { name: "rows below the maximum", sheets: vec![("Sheet1", plain.clone())], run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 2).map(drop), kept: true },
        StyleCase { name: "the row with the maximum", sheets: vec![("Sheet1", plain.clone())], run: |wb| sheet(wb, "Sheet1")?.delete_rows(2, 1).map(drop), kept: false },
        StyleCase { name: "cols below the maximum", sheets: vec![("Sheet1", plain.clone())], run: |wb| sheet(wb, "Sheet1")?.delete_cols(0, 1).map(drop), kept: false },
        // (another cell holds the maximum too, but the registry keeps no count: not provable, dropped)
        StyleCase { name: "the maximum held elsewhere too", sheets: vec![("Sheet1", plain.clone()), ("Sheet2", other)], run: |wb| sheet(wb, "Sheet1")?.delete_rows(2, 1).map(drop), kept: false },
        StyleCase { name: "a row's s is the maximum", sheets: vec![("Sheet1", row_s.clone())], run: |wb| sheet(wb, "Sheet1")?.delete_rows(1, 1).map(drop), kept: false },
        StyleCase { name: "a row's s below the maximum", sheets: vec![("Sheet1", row_s)], run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop), kept: true },
        StyleCase { name: "a col's style is the maximum", sheets: vec![("Sheet1", with_cols(3))], run: |wb| sheet(wb, "Sheet1")?.delete_cols(1, 1).map(drop), kept: false },
        StyleCase { name: "a col's style below the maximum", sheets: vec![("Sheet1", with_cols(1))], run: |wb| sheet(wb, "Sheet1")?.delete_cols(1, 1).map(drop), kept: true },
        StyleCase { name: "a rule with the largest dxfId", sheets: vec![("Sheet1", with_cf(2))], run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 2).map(drop), kept: false },
        StyleCase {
            name: "a rule below the largest dxfId",
            sheets: vec![("Sheet1", with_cf(0)), ("Sheet2", with_cf(2))],
            run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 2).map(drop),
            kept: true,
        },
        StyleCase { name: "a deleted formula with the largest numFmtId text", sheets: vec![("Sheet1", formula_in("900")), ("900", one.clone())], run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop), kept: false },
        StyleCase { name: "a deleted formula with a small numFmtId text", sheets: vec![("Sheet1", formula_in("100")), ("100", one.clone())], run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop), kept: true },
        // the formula survives, its text is rewritten (`#REF!`): the old text had the number
        StyleCase { name: "a rewritten formula with the largest numFmtId text", sheets: vec![("Sheet1", formula_in("900")), ("900", one.clone())], run: |wb| sheet(wb, "900")?.delete_rows(0, 1).map(drop), kept: false },
        StyleCase { name: "delete_sheet below the maximum", sheets: vec![("Sheet1", plain.clone()), ("Sheet2", rows_body(r#"<row r="1"><c r="A1" s="2"><v>1</v></c></row>"#, ""))], run: |wb| wb.delete_sheet("Sheet2").map(drop), kept: true },
        StyleCase { name: "delete_sheet with the maximum", sheets: vec![("Sheet1", plain.clone()), ("Sheet2", rows_body(r#"<row r="1"><c r="A1" s="3"><v>1</v></c></row>"#, ""))], run: |wb| wb.delete_sheet("Sheet2").map(drop), kept: false },
        StyleCase { name: "delete_sheet whose sheet has the largest dxfId", sheets: vec![("Sheet1", with_cf(0)), ("Sheet2", with_cf(2))], run: |wb| wb.delete_sheet("Sheet2").map(drop), kept: false },
        StyleCase { name: "delete_sheet whose rule is below the largest dxfId", sheets: vec![("Sheet1", with_cf(2)), ("Sheet2", with_cf(1))], run: |wb| wb.delete_sheet("Sheet2").map(drop), kept: true },
        StyleCase { name: "delete_sheet named with the largest numFmtId", sheets: vec![("Sheet1", plain), ("a numFmtId='900' b", one)], run: |wb| wb.delete_sheet("a numFmtId='900' b").map(drop), kept: false },
        // PR #574 round 1 m2: a scan counts a `c`/`row` nested in an `extLst` (the largest `s`, 3)
        StyleCase { name: "a c nested in a deleted row's extLst", sheets: vec![("Sheet1", nested_row)], run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop), kept: false },
        StyleCase { name: "a row nested in a deleted cell's extLst", sheets: vec![("Sheet1", nested_cell)], run: |wb| sheet(wb, "Sheet1")?.delete_cols(1, 1).map(drop), kept: false },
        // PR #574 round 1 m3: the delete joins `numFmtId='` and `9000'` into text a scan reads
        StyleCase { name: "a deleted row joins sheetData text", sheets: vec![("Sheet1", joined)], run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop), kept: false },
        StyleCase { name: "a deleted cell joins row text", sheets: vec![("Sheet1", joined_row)], run: |wb| sheet(wb, "Sheet1")?.delete_cols(1, 1).map(drop), kept: false },
        StyleCase { name: "a deleted merge joins mergeCells text", sheets: vec![("Sheet1", joined_merges)], run: |wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop), kept: false },
    ]
}

/// The style writes after the op: a number format (a new id), the same again (reuse), a fill
/// the table has, a new one, and one written and replaced (an orphan).
fn style_writes(wb: &mut Workbook) {
    let at = wb.ts_sheets().iter().position(|s| s.ts_name() == "Sheet1").unwrap_or(0);
    for (a1, call) in [
        ("E10", CellCall::NumFormat("0.000".into())),
        ("E11", CellCall::NumFormat("0.000".into())),
        ("F10", CellCall::Fill(red())),
        ("F11", CellCall::Fill(blue())),
        ("F12", CellCall::Fill(blue())),
        ("F12", CellCall::StyleIndex(0)),
        ("G10", CellCall::Font(bold())),
        ("G11", CellCall::String("fresh".into())),
    ] {
        crate::lib_journal::op::apply_seq(wb, &cell(at, a1, call)).unwrap_or_else(|e| panic!("{a1}: {e:?}"));
    }
}

/// The registry equals a scan after the op, the expected `kept` holds, and the style (and string)
/// writes after the op give the bytes of a reopen's.
fn check_style_case(case: &StyleCase, policy: CalcPolicy) -> Result<(), String> {
    check_style_bytes(case, &custom_book(&case.sheets), policy)
}

/// [`check_style_case`] over a given package (`case.sheets` unused).
fn check_style_bytes(case: &StyleCase, bytes: &[u8], policy: CalcPolicy) -> Result<(), String> {
    let when = format!("{} ({policy:?})", case.name);
    let mut wb = open_with(bytes, policy);
    wb.shared_strings_active().map_err(|e| format!("{when}: {e:?}"))?;
    wb.styles().map_err(|e| format!("{when}: {e:?}"))?;
    (case.run)(&mut wb).map_err(|e| format!("{when}: the op: {e:?}"))?;
    let (_, had_styles) = scan_equal(&mut wb, &when)?;
    if had_styles != case.kept {
        return Err(format!("{when}: style registry kept = {had_styles}, expected {}", case.kept));
    }
    let out = wb.to_bytes().map_err(|e| format!("{when}: {e:?}"))?;
    let mut reopened = open_with(&out, policy);
    style_writes(&mut wb);
    style_writes(&mut reopened);
    writes(&mut wb);
    writes(&mut reopened);
    if wb.to_bytes().unwrap() != reopened.to_bytes().unwrap() {
        return Err(format!("{when}: the writes after the op differ from a reopen's"));
    }
    Ok(())
}

fn check_all_style_cases() -> Result<(), String> {
    for case in style_cases() {
        for policy in POLICIES {
            check_style_case(&case, policy)?;
        }
    }
    Ok(())
}

#[test]
fn a_delete_keeps_the_style_registry_when_nothing_removed_reaches_a_maximum() {
    check_all_style_cases().unwrap();
}

/// Mutant: a delete keeps the style registry without looking at what it removes. Killed by the
/// "the row with the maximum" family (the stale maximum differs from a scan).
#[test]
fn mutant_keeping_styles_after_a_delete_without_subtracting_is_killed() {
    crate::sheet_ops::DELETING_OPS_KEEP.with(|c| c.set(true));
    let r = check_all_style_cases();
    crate::sheet_ops::DELETING_OPS_KEEP.with(|c| c.set(false));
    assert!(r.is_err(), "the mutant is seen: {r:?}");
}

/// Mutant: a removed `<row s>` and `<col style>` are not counted. Killed by the two cases whose
/// maximum is held by a row's `s` and by a column's `style` alone.
#[test]
fn mutant_forgetting_a_removed_row_or_col_style_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleUsesIgnoreRowCol);
    for name in ["a row's s is the maximum", "a col's style is the maximum"] {
        let case = style_cases().into_iter().find(|c| c.name == name).unwrap();
        let r = POLICIES.iter().try_for_each(|p| check_style_case(&case, *p));
        assert!(r.is_err(), "{name}: the mutant is seen: {r:?}");
    }
}

/// Mutant: the `numFmtId`/`dxfId` text of what a delete removes is not counted. Killed by the
/// rule, the formula, the rewritten formula and the sheet-name cases.
#[test]
fn mutant_forgetting_removed_scan_text_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleUsesIgnoreText);
    for name in [
        "a rule with the largest dxfId",
        "a deleted formula with the largest numFmtId text",
        "a rewritten formula with the largest numFmtId text",
        "delete_sheet whose sheet has the largest dxfId",
        "delete_sheet named with the largest numFmtId",
    ] {
        let case = style_cases().into_iter().find(|c| c.name == name).unwrap();
        let r = POLICIES.iter().try_for_each(|p| check_style_case(&case, *p));
        assert!(r.is_err(), "{name}: the mutant is seen: {r:?}");
    }
}

/// A strip clears the cached value of a formula; text in it that the style scan reads
/// (`numFmtId='900'`) leaves the package with it. Under the default policy the style registry is
/// dropped then (the largest `numFmtId` was that text), under the others nothing is cleared.
fn stripped_text_cases() -> Vec<(&'static str, Vec<u8>, Run)> {
    let cell_only = rows_body(r#"<row r="1"><c r="A1" t="str"><f>CELL("filename",A1)</f><v>numFmtId='900'</v></c></row>"#, "");
    let three_d = rows_body(r#"<row r="1"><c r="A1" t="str"><f>INDEX(Sheet2:Sheet3!A1,1)</f><v>numFmtId='900'</v></c></row>"#, "");
    let one = rows_body(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#, "");
    let book = |first: &str| custom_book(&[("Sheet1", first.into()), ("Sheet2", one.clone()), ("Sheet3", one.clone())]);
    vec![
        ("insert_rows", book(&cell_only), (|wb| sheet(wb, "Sheet1")?.insert_rows(5, 1).map(drop)) as Run),
        ("delete_rows", book(&cell_only), |wb| sheet(wb, "Sheet1")?.delete_rows(5, 1).map(drop)),
        ("insert_cols", book(&cell_only), |wb| sheet(wb, "Sheet1")?.insert_cols(5, 1).map(drop)),
        ("add_sheet", book(&three_d), |wb| wb.add_sheet("New", 2)),
        ("rename_sheet", book(&cell_only), |wb| wb.rename_sheet("Sheet2", "Two").map(drop)),
        ("delete_sheet", book(&three_d), |wb| wb.delete_sheet("Sheet2").map(drop)),
    ]
}

fn check_stripped_text() -> Result<(), String> {
    for (name, bytes, run) in stripped_text_cases() {
        for policy in POLICIES {
            let when = format!("{name} ({policy:?})");
            let mut wb = open_with(&bytes, policy);
            wb.shared_strings_active().map_err(|e| format!("{when}: {e:?}"))?;
            wb.styles().map_err(|e| format!("{when}: {e:?}"))?;
            run(&mut wb).map_err(|e| format!("{when}: the op: {e:?}"))?;
            let (_, had_styles) = scan_equal(&mut wb, &when)?;
            let stripped = policy == CalcPolicy::StripDependentCaches;
            if had_styles == stripped {
                return Err(format!("{when}: style registry kept = {had_styles}"));
            }
            let out = wb.to_bytes().map_err(|e| format!("{when}: {e:?}"))?;
            let mut reopened = open_with(&out, policy);
            style_writes(&mut wb);
            style_writes(&mut reopened);
            if wb.to_bytes().unwrap() != reopened.to_bytes().unwrap() {
                return Err(format!("{when}: the writes after the op differ from a reopen's"));
            }
        }
    }
    Ok(())
}

#[test]
fn a_strip_that_clears_scan_text_drops_the_style_registry() {
    check_stripped_text().unwrap();
}

/// PR #574 round 1 m1: the calcChain a delete removes (not under `Deferred`) is text the style
/// scan reads (`numFmtId="900"`, the largest); under `Deferred` it stays and the registry is kept.
#[test]
fn a_removed_calc_chain_is_read_as_removed_text() {
    let s1 = rows_body(r#"<row r="1"><c r="A1"><f>1+1</f><v>2</v></c></row><row r="2"><c r="A2"><v>2</v></c></row>"#, "");
    let s2 = rows_body(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#, "");
    let bytes = package(&[("Sheet1", s1), ("Sheet2", s2)], &[plain("x")], Some(r#"<c r="A1" i="1" numFmtId="900"/>"#), &custom_styles(false));
    for (name, run) in [("delete_rows", (|wb| sheet(wb, "Sheet1")?.delete_rows(0, 1).map(drop)) as Run), ("delete_sheet", |wb| wb.delete_sheet("Sheet2").map(drop))] {
        for policy in POLICIES {
            let case = StyleCase { name, sheets: Vec::new(), run, kept: policy == CalcPolicy::Deferred };
            check_style_bytes(&case, &bytes, policy).unwrap();
        }
    }
}

/// Mutant: the cached values a strip clears are not read as removed text. Killed by the test above.
#[test]
fn mutant_forgetting_the_stripped_values_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleUsesIgnoreText);
    assert!(check_stripped_text().is_err(), "the mutant is seen");
}

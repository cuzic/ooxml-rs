//! ADR-0031 §8 (unit C2): `copy_sheet`'s fast paths against the old ones, and their mutants.

use crate::mutant_hooks::{Guard, Hook};
use crate::sheet_ops::copy_sheet::{FULL_WALK, REUSE_TREE_OFF, REUSED_TREES, VERIFY_COPY_INDEX, VERIFY_FAST_WALK, unedited_tree};
use crate::workbook::{CENSUS_FROM_ORIGINAL, CENSUS_FROM_TREE, CENSUS_TREE_OFF};
use crate::{CellRange, SheetRef, Table, Workbook};

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../reference/fixtures/xlsx/{rel}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// `Sheet1`: a table `Sales` (`A1:A3`), a cell formula naming it, a shared string, a padded and
/// an entity-spelled `t="s"`; `Sheet2` reads `Sheet1`.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.add_sheet("Sheet2", 1).unwrap();
    {
        let mut ws = wb.worksheet_by_name("Sheet1").unwrap();
        ws.cell_mut(0, 0).unwrap().set_string("h1").unwrap();
        ws.cell_mut(1, 0).unwrap().set_number(1.0).unwrap();
        ws.cell_mut(2, 0).unwrap().set_number(2.0).unwrap();
        ws.add_table(Table::new(CellRange::parse("A1:A3").unwrap()).name("Sales")).unwrap();
        ws.cell_mut(0, 1).unwrap().set_formula("SUM(Sales[h1])").unwrap();
        ws.cell_mut(1, 1).unwrap().set_formula("A2*2").unwrap();
        ws.cell_mut(4, 0).unwrap().set_string("x").unwrap();
    }
    wb.worksheet_by_name("Sheet2").unwrap().cell_mut(0, 0).unwrap().set_formula("Sheet1!A2+1").unwrap();
    let bytes = wb.to_bytes().unwrap();
    // a padded and an entity-spelled `t="s"` (a scan normalizes both)
    let mut pkg = ooxml_core::Package::from_bytes(bytes).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let text = String::from_utf8(pkg.read_part(part).unwrap()).unwrap();
    let index = text.find("t=\"s\"").expect("a shared string cell");
    let text = format!("{}t=\" s \"{}", &text[..index], &text[index + 5..]);
    let index = text.rfind("t=\"s\"").expect("a second shared string cell");
    let text = format!("{}t=\"&#115;\"{}", &text[..index], &text[index + 5..]);
    pkg.set_part(part, text.into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

/// The review's probe (PR #651 round 1, m2): `My 'Sheet` (first) with a table `Tab`, cell formulas
/// naming it and the quoted sheet, a shared formula (master and child), an array formula, an
/// `x:`-prefixed row and cells, an inline string, `t="str"`, an entity-spelled `t`, a data
/// validation's `formula1` and an x14 conditional format's `xm:f`; `Other` reads it.
fn rev_book() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.add_sheet("My 'Sheet", 0).unwrap();
    wb.add_sheet("Other", 2).unwrap();
    {
        let mut ws = wb.worksheet_by_name("My 'Sheet").unwrap();
        ws.cell_mut(0, 0).unwrap().set_string("a").unwrap();
        ws.cell_mut(1, 0).unwrap().set_number(1.0).unwrap();
        ws.cell_mut(2, 0).unwrap().set_number(2.0).unwrap();
        ws.add_table(Table::new(CellRange::parse("A1:A3").unwrap()).name("Tab")).unwrap();
        ws.cell_mut(0, 1).unwrap().set_formula("SUM(Tab[a])").unwrap();
        ws.cell_mut(1, 1).unwrap().set_formula("'My ''Sheet'!A2+Other!A1").unwrap();
        ws.cell_mut(2, 1).unwrap().set_formula("Tab[[#This Row],[a]]").unwrap();
    }
    {
        let mut ws = wb.worksheet_by_name("Other").unwrap();
        ws.cell_mut(0, 0).unwrap().set_formula("'My ''Sheet'!A2+1").unwrap();
        ws.cell_mut(1, 0).unwrap().set_formula("SUM(Tab[a])").unwrap();
    }
    let part = wb.worksheet_part().to_owned();
    let bytes = wb.to_bytes().unwrap();
    let mut pkg = ooxml_core::Package::from_bytes(bytes).unwrap();
    let text = String::from_utf8(pkg.read_part(&part).unwrap()).unwrap();
    let rows = concat!(
        r#"<row r="5"><c r="A5"><f t="shared" ref="A5:A6" si="0">A2+1</f></c><c r="B5"><f t="array" ref="B5">SUM(Tab[a]*2)</f></c>"#,
        r#"<c r="C5" t="inlineStr"><is><t>in</t></is></c><c r="D5" t="str"><f>"s"</f><v>s</v></c><c r="E5" t="&#x73;"><v>0</v></c></row>"#,
        r#"<row r="6"><c r="A6"><f t="shared" si="0"/></c></row>"#,
        r#"<x:row r="7" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:c r="A7" t="s"><x:v>0</x:v></x:c>"#,
        r#"<x:c r="B7"><x:f>Tab[[#Headers],[a]]&amp;"&gt;'"</x:f></x:c></x:row></sheetData>"#,
        r#"<dataValidations count="1"><dataValidation type="list" sqref="F1"><formula1>Other!$A$1:$A$2</formula1></dataValidation></dataValidations>"#,
    );
    let ext = concat!(
        r#"<extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main">"#,
        r#"<x14:conditionalFormattings><x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">"#,
        r#"<x14:cfRule type="expression" priority="1" id="{00000000-0000-0000-0000-000000000001}"><xm:f>'My ''Sheet'!$A$1&gt;Other!$A$1</xm:f><x14:dxf/></x14:cfRule>"#,
        r#"<xm:sqref>A1</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst></worksheet>"#,
    );
    assert!(text.contains("</sheetData>") && !text.contains("<extLst") && !text.contains("<dataValidations"), "{text}");
    let text = text.replace("</sheetData>", rows).replace("</worksheet>", ext);
    pkg.set_part(&part, text.into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

/// The bytes of a copy of `source` to `position`, on the fast paths or on the old ones, with the
/// GUIDs drawn from the workbook's state (the same on both).
fn copied(input: &[u8], source: usize, position: usize, old: bool) -> crate::Result<Vec<u8>> {
    // #655: the census scans text from the open to the save
    CENSUS_TREE_OFF.set(old);
    let out = copied_with(input, source, position, old);
    CENSUS_TREE_OFF.set(false);
    out
}

fn copied_with(input: &[u8], source: usize, position: usize, old: bool) -> crate::Result<Vec<u8>> {
    let mut wb = Workbook::from_bytes(input.to_vec())?;
    FULL_WALK.set(old);
    REUSE_TREE_OFF.set(old);
    crate::registry::TREE_COUNT_OFF.set(old);
    crate::workbook::NARROW_OFF.with(|c| c.set(old));
    let _guids = crate::comments::threads::StateGuids::on();
    wb.guid_source = crate::workbook::GuidSource::Record(Vec::new());
    let r = wb.copy_sheet(SheetRef::Index(source), "Copied", position);
    FULL_WALK.set(false);
    REUSE_TREE_OFF.set(false);
    crate::registry::TREE_COUNT_OFF.set(false);
    crate::workbook::NARROW_OFF.with(|c| c.set(false));
    r?;
    wb.guid_source = crate::workbook::GuidSource::Draw;
    wb.to_bytes()
}

/// ADR-0031 §8: no output byte changes. Every fixture and position, the fast paths against the
/// old ones (the walk, the counts, the whole rebuilds), with the verification switches on.
#[test]
fn the_fast_paths_write_the_old_bytes() {
    let mut inputs = vec![("book".to_owned(), book())];
    for rel in ["synthetic/o1_arrays.xlsx", "synthetic/o1_everything_structured.xlsx", "synthetic/o1_name_scope.xlsx", "poi/shared_formulas.xlsx", "poi/TwoSheetsOneHidden.xlsx", "poi/NewStyleConditionalFormattings.xlsx"] {
        inputs.push((rel.to_owned(), fixture(rel)));
    }
    inputs.push(("rev_book".to_owned(), rev_book()));
    let (mut compared, reused) = (0, REUSED_TREES.get());
    for (name, input) in &inputs {
        let n = Workbook::from_bytes(input.clone()).unwrap().sheet_names().count();
        // the probe book at every position, the others at the ends
        let positions: Vec<_> = if name == "rev_book" { (0..=n).collect() } else { vec![0, n] };
        for source in 0..n {
            for &position in &positions {
                let (fast, old) = (copied(input, source, position, false), copied(input, source, position, true));
                match (fast, old) {
                    (Ok(f), Ok(o)) => {
                        assert!(f == o, "{name}: copy of {source} to {position}: the bytes differ");
                        compared += 1;
                    }
                    (Err(f), Err(o)) => {
                        assert_ne!(name, "rev_book", "{source} to {position}: {f}");
                        assert_eq!(f.to_string(), o.to_string(), "{name}: {source} to {position}");
                    }
                    (f, o) => panic!("{name}: {source} to {position}: {:?} against {:?}", f.map(drop), o.map(drop)),
                }
            }
        }
    }
    assert!(compared >= 24, "{compared}");
    // item 2 (#654): the first visible sheet is parsed at open, so its copies read its tree
    assert!(REUSED_TREES.get() > reused, "no copy read an unedited tree");
}

/// Item 2 (#654): the first visible sheet, unedited, is read from its tree; once the session
/// edits it, or once it is a copy (detached), it is parsed from its current text.
#[test]
fn only_an_unedited_tree_is_reused() {
    let mut wb = Workbook::from_bytes(book()).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    assert!(unedited_tree(&wb.pkg, part).is_some(), "the first visible sheet is parsed at open");
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).unwrap();
    let copy = wb.sheets.iter().find(|s| s.name == "Copy").and_then(|s| s.part.clone()).unwrap();
    let tree = wb.pkg.parsed_part(&copy).expect("the copy is staged as a tree");
    assert!(!tree.is_dirty() && wb.pkg.is_detached(&copy), "a clean, detached tree");
    assert!(unedited_tree(&wb.pkg, &copy).is_none(), "a detached tree is not reused");
    wb.worksheet_by_name("Sheet1").unwrap().cell_mut(5, 0).unwrap().set_number(42.0).unwrap();
    assert!(wb.pkg.parsed_part(part).is_some_and(|d| d.is_dirty()));
    assert!(unedited_tree(&wb.pkg, part).is_none(), "a dirty tree is not reused");
}

/// A copy of an edited source carries the edit (its tree is dirty, its source is the old text).
fn copy_of_edited_source() -> Option<crate::CellValue> {
    let mut wb = Workbook::from_bytes(book()).unwrap();
    wb.worksheet_by_name("Sheet1").unwrap().cell_mut(5, 0).unwrap().set_number(42.0).unwrap();
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).unwrap();
    let mut out = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    out.worksheet_by_name("Copy").unwrap().cell(5, 0).unwrap().and_then(|c| c.value().ok())
}

#[test]
fn a_copy_of_an_edited_source_carries_the_edit() {
    assert_eq!(copy_of_edited_source(), Some(crate::CellValue::Number(42.0)));
}

/// `CopyReusesEditedTree` (the dirty check dropped): the copy is the source's old text.
#[test]
fn mutant_copy_reusing_an_edited_tree_is_killed() {
    let _m = Guard::set(Hook::CopyReusesEditedTree);
    // the old text's tree also differs from the source's row index: off, so the value kills it
    VERIFY_COPY_INDEX.set(false);
    let value = copy_of_edited_source();
    VERIFY_COPY_INDEX.set(true);
    assert_ne!(value, Some(crate::CellValue::Number(42.0)));
}

/// `CopyReusesCleanTree` (only the dirty check): a detached tree passes.
#[test]
fn mutant_copy_reusing_a_detached_tree_is_killed() {
    let _m = Guard::set(Hook::CopyReusesCleanTree);
    let result = std::panic::catch_unwind(only_an_unedited_tree_is_reused);
    assert!(result.is_err());
}

/// Item 1: a copied table's cell formula is rewritten through the visit of the cells' `f`.
#[test]
fn the_fast_walk_rewrites_a_copied_tables_formulas() {
    let mut wb = Workbook::from_bytes(book()).unwrap();
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).unwrap();
    let ws = wb.worksheet_by_name("Copy").unwrap();
    assert_eq!(ws.cell(0, 1).unwrap().unwrap().formula().as_deref(), Some("SUM(Sales2[h1])"));
}

/// `CopyWalkSkipsTables` (the fast walk skips `sheetData` although a table is copied): the copied
/// formula keeps the source's table, so the test above fails (and the verification panics).
#[test]
fn mutant_copy_walk_skipping_tables_is_killed() {
    let _m = Guard::set(Hook::CopyWalkSkipsTables);
    let verify = std::panic::catch_unwind(|| Workbook::from_bytes(book()).unwrap().copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).map(drop));
    let mut wb = Workbook::from_bytes(book()).unwrap();
    assert!(verify.is_err(), "the verification compares the fast walk with the whole one");
    VERIFY_FAST_WALK.set(false);
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).unwrap();
    VERIFY_FAST_WALK.set(true);
    let ws = wb.worksheet_by_name("Copy").unwrap();
    assert_eq!(ws.cell(0, 1).unwrap().unwrap().formula().as_deref(), Some("SUM(Sales[h1])"));
}

/// Item 3: the tree's `t="s"` count is the text scan's (padded and entity-spelled `t` included),
/// and the copy's `sst/@count` is the fresh count.
#[test]
fn the_tree_count_is_the_scan_and_the_count_follows_the_copy() {
    let input = book();
    let wb = Workbook::from_bytes(input.clone()).unwrap();
    let doc = ooxml_core::XmlDocument::parse(&wb.pkg.read_part("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    let n = crate::registry::shared_in_tree(&doc).unwrap();
    assert_eq!(n, crate::registry::scan_sheet(doc.source().as_bytes()).unwrap().shared);
    assert_eq!(n, 2, "the padded (`h1`) and the entity-spelled (`x`) cell");
    assert_eq!(sst_count(&input), 2);
    assert_eq!(sst_count(&copied(&input, 0, 2, false).unwrap()), 4);
}

/// m1 (PR #651 round 1): `stage_shared_string_count` counts a dirty tree's current text. The
/// session adds `t="s"` cells to `Sheet2` (not the copy's source) and leaves its tree dirty; after
/// the copy and after a table rename, `sst/@count` is a scan of every sheet of the output.
#[test]
fn the_count_reads_a_dirty_trees_edits() {
    let mut wb = Workbook::from_bytes(book()).unwrap();
    {
        let mut ws = wb.worksheet_by_name("Sheet2").unwrap();
        ws.cell_mut(3, 0).unwrap().set_string("d1").unwrap();
        ws.cell_mut(4, 0).unwrap().set_string("d2").unwrap();
        ws.cell_mut(5, 0).unwrap().set_number(3.0).unwrap();
    }
    let sheet2 = wb.sheets.iter().find(|s| s.name == "Sheet2").and_then(|s| s.part.clone()).unwrap();
    assert!(wb.pkg.parsed_part(&sheet2).is_some_and(|d| d.is_dirty()), "the session leaves Sheet2's tree dirty");
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).unwrap();
    let out = wb.to_bytes().unwrap();
    assert_eq!(sst_count(&out), scanned_refs(&out));
    assert_eq!(sst_count(&out), 6, "two in Sheet1, two in the copy, two added to Sheet2");
    wb.rename_table("Sales", "Revenue").unwrap();
    let out = wb.to_bytes().unwrap();
    assert_eq!(sst_count(&out), scanned_refs(&out));
}

/// The `t="s"` cells of every worksheet of a workbook, by a text scan.
fn scanned_refs(bytes: &[u8]) -> u64 {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    let parts: Vec<_> = pkg.part_names().filter(|p| p.starts_with("xl/worksheets/sheet")).map(str::to_owned).collect();
    parts.iter().map(|p| crate::registry::scan_sheet(&pkg.read_part(p).unwrap()).unwrap().shared).sum()
}

/// `sst/@count` of a workbook.
fn sst_count(bytes: &[u8]) -> u64 {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    let doc = ooxml_core::XmlDocument::parse(&pkg.read_part("xl/sharedStrings.xml").unwrap()).unwrap();
    doc.root().attr(ooxml_core::QName::new("", "count")).unwrap().parse().unwrap()
}

/// `TreeCountRowsOnly` (the tree count stops at the rows): the copy's count misses its cells.
#[test]
fn mutant_tree_count_rows_only_is_killed() {
    let _m = Guard::set(Hook::TreeCountRowsOnly);
    crate::registry::VERIFY_TREE_COUNT.set(false);
    let out = copied(&book(), 0, 2, false);
    crate::registry::VERIFY_TREE_COUNT.set(true);
    assert_ne!(sst_count(&out.unwrap()), 4);
}

/// The narrowed rebuilds a copy to `position` took: `(narrowed, fell back to a whole one)`.
fn narrowed(position: usize) -> (u32, u32) {
    let mut wb = Workbook::from_bytes(book()).unwrap();
    let before = crate::workbook::NARROWED.with(std::cell::Cell::get);
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", position).unwrap();
    let after = crate::workbook::NARROWED.with(std::cell::Cell::get);
    (after.0 - before.0, after.1 - before.1)
}

/// Item 4: the copy takes the narrowed rebuild on the fork and on the live workbook, and the old
/// sheets' state equals a whole rebuild's (`verify_narrow`, on in every test).
#[test]
fn the_copy_takes_the_narrowed_rebuild() {
    for position in [0, 1, 2] {
        assert_eq!(narrowed(position), (2, 0), "position {position}");
    }
}

/// `CopyNarrowUnshifted` (the sheets past the copy keep their old index): the census refuses the
/// map (`maps_sheets`), so both rebuilds fall back to whole ones; the test above fails.
#[test]
fn mutant_copy_narrow_unshifted_is_killed() {
    let _m = Guard::set(Hook::CopyNarrowUnshifted);
    assert_ne!(narrowed(0), (2, 0));
}

/// Review m1: a Journal session writes to Sheet1, saves (the rebase makes its tree clean, not
/// detached and of the new archive), then copies it. The copy reads the tree again and writes
/// the old path's parts (`docProps/core.xml` carries the save time, so it is left out).
fn journal_copy_after_save(old: bool) -> (u32, Vec<(String, Vec<u8>)>) {
    use crate::{CellIndex, CellWrite, Journal};
    let mut j = Journal::from_bytes(book()).unwrap();
    let writes = [(CellIndex { row: 5, col: 0 }, CellWrite::Number(42.0)), (CellIndex { row: 6, col: 1 }, CellWrite::Number(7.0))];
    j.write_cells(SheetRef::Name("Sheet1"), &writes).unwrap();
    j.to_bytes().unwrap();
    REUSE_TREE_OFF.set(old);
    let before = REUSED_TREES.get();
    let r = j.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2);
    REUSE_TREE_OFF.set(false);
    r.unwrap();
    let reused = REUSED_TREES.get() - before;
    let pkg = ooxml_core::Package::from_bytes(j.to_bytes().unwrap()).unwrap();
    let mut parts: Vec<_> = pkg.part_names().filter(|p| *p != "docProps/core.xml").map(str::to_owned).collect();
    parts.sort();
    (reused, parts.into_iter().map(|p| { let b = pkg.read_part(&p).unwrap().to_vec(); (p, b) }).collect())
}

#[test]
fn a_saved_tree_is_reused_again() {
    let ((reused, fast), (none, old)) = (journal_copy_after_save(false), journal_copy_after_save(true));
    assert!(reused > 0, "the saved source tree was not reused");
    assert_eq!(none, 0);
    assert!(fast == old, "the parts differ from the old path's");
}

/// #655: a Journal session writes, copies, saves, writes and copies again; returns the census
/// sheets walked from a tree, those of them walked by the saves that were clean trees of the
/// archive's entry (the rebased trees, `PartRev::Original`), and the output's parts
/// (`docProps/core.xml` left out).
fn journal_census(off: bool) -> (u32, u32, Vec<(String, Vec<u8>)>) {
    use crate::{CellIndex, CellWrite, Journal};
    CENSUS_TREE_OFF.set(off);
    let before = CENSUS_FROM_TREE.get();
    let mut j = Journal::from_bytes(book()).unwrap();
    j.write_cells(SheetRef::Name("Sheet1"), &[(CellIndex { row: 5, col: 0 }, CellWrite::Number(42.0))]).unwrap();
    j.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).unwrap();
    let original = CENSUS_FROM_ORIGINAL.get();
    j.to_bytes().unwrap();
    let mut saved = CENSUS_FROM_ORIGINAL.get() - original;
    j.write_cells(SheetRef::Name("Sheet2"), &[(CellIndex { row: 6, col: 1 }, CellWrite::Number(7.0))]).unwrap();
    j.copy_sheet(SheetRef::Name("Copy"), "Copy2", 0).unwrap();
    let original = CENSUS_FROM_ORIGINAL.get();
    let pkg = ooxml_core::Package::from_bytes(j.to_bytes().unwrap()).unwrap();
    saved += CENSUS_FROM_ORIGINAL.get() - original;
    CENSUS_TREE_OFF.set(false);
    let walked = CENSUS_FROM_TREE.get() - before;
    let mut parts: Vec<_> = pkg.part_names().filter(|p| *p != "docProps/core.xml").map(str::to_owned).collect();
    parts.sort();
    (walked, saved, parts.into_iter().map(|p| { let b = pkg.read_part(&p).unwrap().to_vec(); (p, b) }).collect())
}

/// #655: the census of a clean tree is its walk, not a scan of its text (the copies: clean and
/// detached; after a save, the rebased trees: clean, the new archive's source id), and the output
/// is the text scan's. `VERIFY_CENSUS_TREE` (on in tests) compares each walk with the text scan.
#[test]
fn the_census_walks_clean_trees() {
    let mut wb = Workbook::from_bytes(book()).unwrap();
    let before = CENSUS_FROM_TREE.get();
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).unwrap();
    assert!(CENSUS_FROM_TREE.get() > before, "the copy's census is walked");
    let copy = wb.sheets.iter().position(|s| s.name == "Copy").unwrap();
    assert!(wb.census.at(copy, crate::reference::CellIndex::parse("B2").unwrap()).is_some(), "the copy's formula");
    let ((walked, saved, fast), (none, saved_off, old)) = (journal_census(false), journal_census(true));
    assert!(walked > 0);
    // review m1: the saves' rebases walk the rebased trees (clean, `Original`), not only detached copies
    assert!(saved > 0, "no save walked a rebased tree");
    assert_eq!((none, saved_off), (0, 0));
    assert!(fast == old, "the parts differ from the text scan's");
}

/// Perf (Phase6 read): an open walks the first visible sheet's tree for the census (it is parsed for
/// `load_context` anyway) instead of scanning its text again; the census and the block are the text
/// scan's (`OOXML_CENSUS_TREE_OFF`), on a book with formulas and on one whose sheet does not parse.
#[test]
fn open_walks_the_first_sheets_tree() {
    let dump = |off: bool, input: Vec<u8>| {
        CENSUS_TREE_OFF.set(off);
        let (tree, original) = (CENSUS_FROM_TREE.get(), CENSUS_FROM_ORIGINAL.get());
        let r = Workbook::from_bytes(input).map(|wb| crate::workbook::census_dump(&wb.census));
        let walked = (CENSUS_FROM_TREE.get() - tree, CENSUS_FROM_ORIGINAL.get() - original);
        CENSUS_TREE_OFF.set(false);
        (r.map_err(|e| e.to_string()), walked)
    };
    let (fast, (tree, original)) = dump(false, book());
    let (old, none) = dump(true, book());
    assert!(tree == 1 && original == 1, "the open did not walk the sheet's tree ({tree}, {original})");
    assert_eq!(none, (0, 0));
    assert!(fast.as_ref().is_ok_and(|d| d.contains("->")), "the census has the formulas: {fast:?}");
    assert_eq!(fast, old);
    // a sheet that does not parse: the same error, and no walk
    let mut pkg = ooxml_core::Package::from_bytes(book()).unwrap();
    pkg.set_part("xl/worksheets/sheet1.xml", b"<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row>".to_vec()).unwrap();
    let broken = pkg.to_bytes().unwrap();
    let (fast, (tree, _)) = dump(false, broken.clone());
    let (old, _) = dump(true, broken);
    assert!(fast.is_err() && tree == 0, "{fast:?} {tree}");
    assert_eq!(fast, old);
}

/// The tree parsed and walked at open is the first visible sheet's, not `sheets[0]`'s (PR #1006 m1).
#[test]
fn open_walks_the_first_visible_sheet_not_the_first() {
    let mut pkg = ooxml_core::Package::from_bytes(book()).unwrap();
    let text = String::from_utf8(pkg.read_part("xl/workbook.xml").unwrap().to_vec()).unwrap();
    let hidden = text.replacen("<sheet ", "<sheet state=\"hidden\" ", 1);
    assert!(hidden != text);
    pkg.set_part("xl/workbook.xml", hidden.into_bytes()).unwrap();
    let before = CENSUS_FROM_TREE.get();
    let wb = Workbook::from_bytes(pkg.to_bytes().unwrap()).unwrap();
    assert_eq!(wb.first_visible, Some(1));
    assert_eq!(CENSUS_FROM_TREE.get() - before, 1);
    assert!(wb.pkg.parsed_part("xl/worksheets/sheet1.xml").is_none(), "the hidden first sheet was parsed");
    assert!(wb.pkg.parsed_part("xl/worksheets/sheet2.xml").is_some());
}

/// `CensusTreeDropsText` (the walk drops the cells' `f` text): the verification panics.
#[test]
fn mutant_census_tree_dropping_text_is_killed() {
    let _m = Guard::set(Hook::CensusTreeDropsText);
    let r = std::panic::catch_unwind(|| Workbook::from_bytes(book()).unwrap().copy_sheet(SheetRef::Name("Sheet1"), "Copy", 2).map(drop));
    assert!(r.is_err(), "the walk without text is not the text scan");
}

/// #656 U6a: `Sheet1` with indented rows, an empty `A1` between whitespace, a formula and a cache;
/// `Sheet2` reads it.
fn indented_book() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.add_sheet("Sheet2", 1).unwrap();
    wb.worksheet_by_name("Sheet2").unwrap().cell_mut(0, 0).unwrap().set_formula("Sheet1!C1+1").unwrap();
    let mut pkg = ooxml_core::Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let text = String::from_utf8(pkg.read_part(part).unwrap()).unwrap();
    let (start, end) = (text.find("<sheetData").unwrap(), text.find("</sheetData>").map(|i| i + 12).or_else(|| text.find("<sheetData/>").map(|i| i + 12)).unwrap());
    let rows = concat!(
        "<sheetData>\n  <row r=\"1\">\n    <c r=\"A1\"/>\n    <c r=\"B1\"><v>1</v></c>\n    <c r=\"C1\"><f>B1*2</f><v>2</v></c>\n  </row>\n",
        "  <row r=\"2\">\n    <c r=\"A2\"><v>3</v></c>\n  </row>\n</sheetData>",
    );
    pkg.set_part(part, format!("{}{rows}{}", &text[..start], &text[end..]).into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

/// The row indexes built while an edited `Sheet1` is copied; `prune` removes `A1` first, which
/// leaves two adjacent text items in its row (a reparse merges them).
fn index_builds_of_a_copy(prune: bool) -> u32 {
    use crate::read_counts::{Read, get};
    let mut wb = Workbook::from_bytes(indented_book()).unwrap();
    let mut ws = wb.worksheet_by_name("Sheet1").unwrap();
    // a cell no formula reads (a write to `B1` would strip `C1`'s cache, the copy's only strip)
    ws.cell_mut(1, 0).unwrap().set_number(4.0).unwrap();
    if prune {
        ws.prune_empty_cells(&[crate::CellIndex { row: 0, col: 0 }]).unwrap();
    }
    let before = get()[Read::Index as usize];
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 1).unwrap();
    let builds = get()[Read::Index as usize] - before;
    let mut out = Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap();
    let copy = out.worksheet_by_name("Copy").unwrap();
    assert_eq!(copy.cell(1, 0).unwrap().and_then(|c| c.value().ok()), Some(crate::CellValue::Number(4.0)));
    builds
}

/// #656 U6a: the copy's row index is the source's (compared with a fresh build, `VERIFY_COPY_INDEX`),
/// and built when the source's tree would not reparse alike.
#[test]
fn the_copy_takes_the_sources_row_index() {
    index_builds_of_a_copy(false);
    index_builds_of_a_copy(true);
    // the comparisons build indexes of their own
    let verify = |on: bool| {
        VERIFY_COPY_INDEX.set(on);
        crate::workbook::VERIFY_NARROW.with(|c| c.set(on));
    };
    verify(false);
    let (taken, built) = (index_builds_of_a_copy(false), index_builds_of_a_copy(true));
    verify(true);
    assert_eq!(built, taken + 1, "the copy's index is taken, not built");
}

/// #729 (PR #728 m1): `Sheet1` owns two tables, so the copies' part numbers depend on the order
/// the preview and the live plan stage them in. The copy's relationships and the table each new
/// part holds are pinned (a live plan in another order than the preview's swaps them).
#[test]
fn a_copy_of_two_tables_numbers_them_in_staging_order() {
    let mut wb = Workbook::new().unwrap();
    {
        let mut ws = wb.worksheet_by_name("Sheet1").unwrap();
        for (col, head) in [(0, "a"), (2, "b")] {
            ws.cell_mut(0, col).unwrap().set_string(head).unwrap();
            ws.cell_mut(1, col).unwrap().set_number(1.0).unwrap();
        }
        ws.add_table(Table::new(CellRange::parse("A1:A2").unwrap()).name("First")).unwrap();
        ws.add_table(Table::new(CellRange::parse("C1:C2").unwrap()).name("Second")).unwrap();
    }
    let out = copied(&wb.to_bytes().unwrap(), 0, 1, false).unwrap();
    let pkg = ooxml_core::Package::from_bytes(out).unwrap();
    let rels = pkg.relationships("xl/worksheets/sheet2.xml").unwrap();
    let mut got: Vec<_> = rels
        .iter()
        .map(|r| {
            let part = rels.resolve(r).unwrap();
            let doc = ooxml_core::XmlDocument::parse(&pkg.read_part(&part).unwrap()).unwrap();
            let name = doc.root().attr(ooxml_core::QName::new("", "name")).unwrap().to_owned();
            (r.id.clone(), part, name)
        })
        .collect();
    got.sort();
    let want = [("rId1", "xl/tables/table3.xml", "First2"), ("rId2", "xl/tables/table4.xml", "Second2")];
    assert_eq!(got, want.map(|(a, b, c)| (a.to_owned(), b.to_owned(), c.to_owned())));
}

/// `Sheet1` whose only style is `s="3"` (past `cellXfs`, a dangling reference) on its row.
const ROW_S: &str = r#"<sheetData><row r="1" s="3" customFormat="1"><c r="A1"><v>1</v></c></row></sheetData>"#;

/// `Sheet1` with `body` as its `worksheet` content, and an empty `Other`.
fn row_styled_book(body: &str) -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.add_sheet("Other", 1).unwrap();
    let mut pkg = ooxml_core::Package::from_bytes(wb.to_bytes().unwrap()).unwrap();
    let sheet = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{body}</worksheet>"#);
    pkg.set_part("xl/worksheets/sheet1.xml", sheet.into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

/// A new cell format in `Other` after a copy of [`row_styled_book`]'s `Sheet1`: the style
/// registry's activation walks the copy's tree (#656 U2). (A write to a sheet with an unknown
/// `extLst` content is refused for its own reason, `UnresolvedSibling`.)
fn style_the_copy(body: &str) -> crate::Result<()> {
    let mut wb = Workbook::from_bytes(row_styled_book(body)).unwrap();
    wb.copy_sheet(SheetRef::Name("Sheet1"), "Copy", 1).unwrap();
    let mut ws = wb.worksheet_by_name("Other").unwrap();
    ws.cell_mut(1, 0).unwrap().set_number_with_format(1.0, &crate::Format::new().set_bold())
}

/// #729 (PR #720 m2, PR #756 m1): the walk's `s="3"` reaches the registry: the append is refused,
/// for a row's `s`, a padded `c/@s` and a `c/@s` off the `sheetData/row` path (an `extLst`;
/// the copy refuses `mc:AlternateContent`).
#[test]
fn a_copied_row_style_refuses_appends() {
    let padded = r#"<sheetData><row r="1"><c r="A1" s=" 3 "><v>1</v></c></row></sheetData>"#;
    let off_path = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><extLst><ext uri="{00000000-0000-0000-0000-000000000729}"><c s="3"/></ext></extLst>"#;
    for body in [ROW_S, padded, off_path] {
        let r = style_the_copy(body);
        assert!(matches!(r, Err(crate::Error::DanglingReference { ref table, index: 3 }) if table == "cellXfs"), "{body}: {r:?}");
    }
}

/// `TreeScanIgnoresRowS` (the walk misses `row/@s`) with the comparison with the text scan off:
/// the registry misses the dangling reference and the append goes through.
#[test]
fn mutant_tree_scan_ignoring_row_s_is_killed() {
    let _m = Guard::set(Hook::TreeScanIgnoresRowS);
    crate::registry::VERIFY_TREE_COUNT.set(false);
    let r = style_the_copy(ROW_S);
    crate::registry::VERIFY_TREE_COUNT.set(true);
    assert!(r.is_ok(), "{r:?}");
}

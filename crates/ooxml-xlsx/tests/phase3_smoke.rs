//! Phase3 smoke tests (WIP): each operation on a template workbook, saved,
//! reopened, and checked against the reopened state.

mod common;

use ooxml_xlsx::{Error, SheetState, Workbook};

fn reopen(wb: &Workbook) -> Workbook {
    Workbook::from_bytes(wb.to_bytes().unwrap()).unwrap()
}

#[test]
fn add_move_hide_rename_delete() {
    let mut wb = Workbook::new().unwrap();
    wb.add_sheet("Data", 1).unwrap();
    wb.add_sheet("My Sheet", 0).unwrap();
    assert_eq!(wb.sheet_names().collect::<Vec<_>>(), ["My Sheet", "Sheet1", "Data"]);
    wb.worksheet_by_name("Sheet1").unwrap().cell_mut(0, 0).unwrap().set_formula("Data!A1*2+'My Sheet'!B2").unwrap();
    let again = reopen(&wb);
    assert_eq!(again.sheet_names().collect::<Vec<_>>(), ["My Sheet", "Sheet1", "Data"], "rebuilt state == reopen");

    wb.move_sheet(2, 0).unwrap();
    assert_eq!(wb.sheet_names().collect::<Vec<_>>(), ["Data", "My Sheet", "Sheet1"]);
    wb.set_sheet_state("Data", SheetState::Hidden).unwrap();
    wb.set_tab_color("Sheet1", Some(0xFF0000)).unwrap();

    let rw = wb.rename_sheet("Data", "Input 2026").unwrap();
    assert_eq!(rw.len(), 1, "{rw:?}");
    let f = wb.worksheet_by_name("Sheet1").unwrap().cell(0, 0).unwrap().unwrap().formula();
    assert_eq!(f.as_deref(), Some("'Input 2026'!A1*2+'My Sheet'!B2"));

    let rw = wb.delete_sheet("My Sheet").unwrap();
    assert_eq!(rw.len(), 1, "{rw:?}");
    let f = wb.worksheet_by_name("Sheet1").unwrap().cell(0, 0).unwrap().unwrap().formula();
    assert_eq!(f.as_deref(), Some("'Input 2026'!A1*2+#REF!"));
    let again = reopen(&wb);
    assert_eq!(again.sheet_names().collect::<Vec<_>>(), wb.sheet_names().collect::<Vec<_>>());
    assert!(wb.delete_sheet("Sheet1").is_err(), "the last visible sheet");
}

#[test]
fn refusals_change_nothing() {
    let mut wb = Workbook::new().unwrap();
    let before = wb.to_bytes().unwrap();
    assert!(wb.add_sheet("Sheet1", 0).is_err());
    assert!(wb.add_sheet("a/b", 0).is_err());
    assert!(wb.set_sheet_state("Sheet1", SheetState::Hidden).is_err());
    assert!(wb.rename_sheet("Sheet1", "History").is_err());
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn invalid_defined_name_comment_leaves_workbook_unchanged() {
    let mut workbook = Workbook::new().unwrap();
    workbook.set_defined_name("Input", "$A$1", Some(0), Some("original")).unwrap();
    let before = workbook.to_bytes().unwrap();
    assert!(workbook.set_defined_name("Input", "$B$1", Some(0), Some("bad\u{0}comment")).is_err());
    assert_eq!(workbook.to_bytes().unwrap(), before);
    workbook.set_defined_name("Input", "$B$1", Some(0), Some("corrected")).unwrap();
    let names = workbook.defined_names().unwrap();
    assert_eq!(names[0].formula, "$B$1");
}

#[test]
fn defined_name_batch_is_ordered_and_atomic() {
    let mut workbook = Workbook::new().unwrap();
    workbook.set_global_defined_name("Input", "$A$1").unwrap();
    let before = workbook.to_bytes().unwrap();
    assert!(workbook.set_global_defined_names([
        ("Input", "$B$1"), ("bad\u{0}name", "$A$1"),
    ]).is_err());
    assert_eq!(workbook.to_bytes().unwrap(), before);

    assert!(workbook.set_defined_names([
        ("Input", "$B$1", None, None), ("Outside", "$A$1", Some(1), None),
    ]).is_err());
    assert_eq!(workbook.to_bytes().unwrap(), before);

    workbook.set_global_defined_names([
        ("Input", "$B$1"), ("input", ""), ("Next", "$C$1"), ("next", "$D$1"),
    ]).unwrap();
    assert_eq!(workbook.global_defined_names().unwrap(), [("Next".into(), "$D$1".into())]);
    assert_eq!(workbook.global_defined_name_formulas("Next").unwrap(), ["$D$1"]);
    assert!(workbook.global_defined_name_formulas("next").unwrap().is_empty());
    assert!(workbook.global_defined_name_formulas("Old").unwrap().is_empty());

    // The local definition precedes the global one in the XML.
    workbook.set_defined_names([
        ("Same", "$A$2", Some(0), None), ("Same", "$B$2", None, None),
        ("same", "$C$2", None, None),
    ]).unwrap();
    // Pins the deprecated path until removal: this ordering check stays on defined_name_nodes.
    #[expect(deprecated)]
    let names = workbook.defined_name_nodes().unwrap();
    assert_eq!(names[1].text(), "$A$2");
    assert_eq!(names[2].text(), "$C$2");
}

#[test]
fn new_defined_name_lexical_validation_is_atomic() {
    let mut book = Workbook::new().unwrap();
    let longest = "a".repeat(255);
    let names = [("Input", None), ("入力名", Some(0)), (r"\A.b_2\?", None), (&longest, None)];
    book.set_defined_names(names.map(|(name, scope)| (name, "$A$1", scope, None))).unwrap();
    let mut book = reopen(&book);
    let stored = book.defined_names().unwrap();
    assert_eq!(stored.len(), names.len());
    for (stored, (name, _)) in stored.into_iter().zip(names) {
        assert_eq!(stored.name, name);
        assert_eq!(stored.formula, "$A$1");
    }
    let before = book.to_bytes().unwrap();
    let too_long = "a".repeat(256);
    let too_many_units = "𐐀".repeat(128);
    for bad in [
        "", "1Start", "?Start", "Middle Space", "A+B",
        "\u{3000}A", "\u{80}A", "A\u{a0}B", "A\u{80}B",
        &too_long, &too_many_units,
    ] {
        let err = book.set_defined_name(bad, "$B$1", Some(0), None).unwrap_err();
        assert_eq!(err.kind(), "InvalidName");
        assert_eq!(err.cell(), None);
        std::assert_matches!(err, Error::InvalidName { name, .. } if name == bad);
        assert_eq!(book.to_bytes().unwrap(), before);
    }

    let err = book.set_global_defined_names([("Input", "$B$1"), ("NewName", "$C$1"), ("Bad Name", "$D$1")]).unwrap_err();
    std::assert_matches!(err, Error::InvalidName { name, .. } if name == "Bad Name");
    assert_eq!(book.to_bytes().unwrap(), before);
}

#[test]
fn existing_malformed_defined_name_can_still_be_edited_and_removed() {
    let mut book = Workbook::new().unwrap();
    book.set_global_defined_name("ValidName", "$A$1").unwrap();
    let mut package = ooxml_core::Package::from_bytes(book.to_bytes().unwrap()).unwrap();
    let part = "xl/workbook.xml";
    let xml = String::from_utf8(package.read_part(part).unwrap()).unwrap();
    package.set_part(part, xml.replace(r#"name="ValidName""#, r#"name="Bad Name""#).into_bytes()).unwrap();
    let input = package.to_bytes().unwrap();
    let mut book = Workbook::from_bytes(input.clone()).unwrap();

    book.set_global_defined_name("Bad Name", "$A$1").unwrap();
    assert_eq!(book.to_bytes().unwrap(), input);
    book.set_global_defined_name("Bad Name", "$B$1").unwrap();
    let mut book = reopen(&book);
    assert_eq!(book.global_defined_name_formulas("Bad Name").unwrap(), ["$B$1"]);

    let before = book.to_bytes().unwrap();
    let err = book.set_global_defined_names([("Bad Name", ""), ("Bad Name", "$C$1")]).unwrap_err();
    std::assert_matches!(err, Error::InvalidName { .. });
    assert_eq!(book.to_bytes().unwrap(), before);

    book.set_global_defined_name("Bad Name", "").unwrap();
    assert!(reopen(&book).defined_names().unwrap().is_empty());
}

#[test]
fn invalid_print_reference_preserves_bytes_and_allows_retry() {
    let mut workbook = Workbook::new().unwrap();
    let original = ["Sheet1!$A$1:$B$2".into()];
    workbook.worksheet().unwrap().set_print_references(false, &original).unwrap();
    let before = workbook.to_bytes().unwrap();

    let mut sheet = workbook.worksheet().unwrap();
    let err = sheet.set_print_references(false, &["Sheet1!$C$1:$D$2".into(), "Sheet1!\u{0}".into()]).unwrap_err();
    std::assert_matches!(err, Error::Core(ooxml_core::Error::InvalidXmlChar { ch: '\0', .. }));
    assert_eq!(sheet.print_references(false), original);
    assert_eq!(workbook.to_bytes().unwrap(), before);

    let replacement = ["Sheet1!$E$1:$F$2".into()];
    workbook.worksheet().unwrap().set_print_references(false, &replacement).unwrap();
    let mut reopened = reopen(&workbook);
    assert_eq!(reopened.worksheet().unwrap().print_references(false), replacement);
    reopened.worksheet().unwrap().set_print_references(false, &[]).unwrap();
    assert!(!common::text(&reopened.to_bytes().unwrap(), "xl/workbook.xml").contains("<definedNames"));
}

#[cfg(feature = "fault-injection")]
#[test]
fn poisoned_workbook_refuses_print_reference_edits_and_no_ops() {
    use ooxml_xlsx::ApplyStep;
    let mut workbook = Workbook::new().unwrap();
    let original = ["Sheet1!$A$1:$B$2".into()];
    workbook.worksheet().unwrap().set_print_references(false, &original).unwrap();
    workbook.__inject_fault(ApplyStep::StructuralRebuild, false);
    std::assert_matches!(
        workbook.set_global_defined_name("Probe", "1"),
        Err(Error::Poisoned(_))
    );
    let replacement = ["Sheet1!$C$1:$D$2".into()];
    for requested in [&original, &replacement] {
        let result = workbook.worksheet().unwrap().set_print_references(false, requested);
        std::assert_matches!(result, Err(Error::Poisoned(_)));
        std::assert_matches!(workbook.to_bytes(), Err(Error::Poisoned(_)));
    }
}

#[cfg(feature = "fault-injection")]
#[test]
fn interrupted_print_reference_commit_stays_poisoned() {
    use ooxml_xlsx::ApplyStep;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    for step in [ApplyStep::StructuralApply, ApplyStep::StructuralRebuild] {
        for panic in [false, true] {
            let mut workbook = Workbook::new().unwrap();
            workbook.__inject_fault(step, panic);
            let interrupted = catch_unwind(AssertUnwindSafe(|| {
                workbook.worksheet().unwrap().set_print_references(true, &["Sheet1!$1:$2".into()])
            }));
            if panic {
                assert!(interrupted.is_err());
            } else {
                std::assert_matches!(interrupted.unwrap(), Err(Error::Poisoned(_)));
            }
            std::assert_matches!(workbook.to_bytes(), Err(Error::Poisoned(_)));
        }
    }
}

#[test]
fn print_reference_scoped_replacement_round_trips() {
    use common::{assert_l1_except, p1::book, text};
    const PART: &str = "xl/workbook.xml";
    let others = concat!(
        r#"<definedName name="Other">1</definedName>"#,
        r#"<definedName name="_xlnm.Print_Area" localSheetId="1">B!$B$2</definedName>"#,
        r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">A!$1:$1</definedName>"#,
    );
    let original_area = r#"<definedName name="_xlnm.Print_Area" localSheetId="0">A!$A$1</definedName>"#;
    let input = book(&[("A", ""), ("B", "")], &format!("{original_area}{others}"), "");
    let mut workbook = Workbook::from_bytes(input.clone()).unwrap();
    let areas = ["A!$C$1:$D$4".into(), "A!$F$2:$G$5".into()];
    workbook.worksheet().unwrap().set_print_references(false, &areas).unwrap();
    let output = workbook.to_bytes().unwrap();
    let replacement = concat!(
        r#"<definedName name="_xlnm.Print_Area" localSheetId="0">A!$C$1:$D$4</definedName>"#,
        r#"<definedName name="_xlnm.Print_Area" localSheetId="0">A!$F$2:$G$5</definedName>"#,
    );
    let expected = text(&input, PART).replace(&format!("{original_area}{others}"), &format!("{others}{replacement}"));
    assert_eq!(text(&output, PART), expected);
    assert_l1_except(&input, &output, &[PART]);
    let mut reopened = reopen(&workbook);
    assert_eq!(workbook.__index_fingerprint(), reopened.__index_fingerprint());
    let mut sheet = reopened.worksheet().unwrap();
    assert_eq!(sheet.print_references(false), areas);
    assert_eq!(sheet.print_references(true), ["A!$1:$1"]);
    sheet.set_print_references(false, &areas).unwrap();
    assert_eq!(reopened.to_bytes().unwrap(), output);
    reopened.worksheet().unwrap().set_print_references(false, &[]).unwrap();
    let cleared = reopened.to_bytes().unwrap();
    assert_eq!(text(&cleared, PART), expected.replace(replacement, ""));
    assert_l1_except(&input, &cleared, &[PART]);
}

#[test]
fn print_references_refuse_incomplete_formula_census_without_changes() {
    use common::p1::book;
    let unrelated_sheet = r#"<row r="2"><c r="A1"><f>1+1</f><v>2</v></c></row>"#;
    let input = book(&[("S", ""), ("Other", unrelated_sheet)], "", "");
    let mut workbook = Workbook::from_bytes(input.clone()).unwrap();
    std::assert_matches!(workbook.edit_refusal(), Some(Error::InvalidReference(_)));
    let result = workbook.worksheet().unwrap().set_print_references(false, &["S!$A$1".into()]);
    std::assert_matches!(result, Err(Error::InvalidReference(_)));
    assert_eq!(workbook.to_bytes().unwrap(), input);
}

#[test]
fn print_references_refuse_compatibility_wrapped_names_without_changes() {
    use common::p1::book;
    let name = r#"<definedName name="_xlnm.Print_Area" localSheetId="0">S!$A$1</definedName>"#;
    let wrap = |inner: &str| format!("<mc:AlternateContent><mc:Choice Requires=\"r\">{inner}</mc:Choice><mc:Fallback/></mc:AlternateContent>");
    for input in [
        book(&[("S", "")], &wrap(name), ""),
        book(&[("S", "")], "", &wrap(&format!("<definedNames>{name}</definedNames>"))),
    ] {
        let mut workbook = Workbook::from_bytes(input.clone()).unwrap();
        let result = workbook.worksheet().unwrap().set_print_references(false, &["S!$C$1".into()]);
        std::assert_matches!(result, Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_))));
        assert_eq!(workbook.to_bytes().unwrap(), input);
    }
}

#[test]
fn print_references_edit_the_opc_equivalent_workbook_part() {
    use common::{assert_l1_except, p1::{book, with_part}, text};
    const PART: &str = "xl/workbook.xml";
    let base = book(&[("S", "")], "", "");
    let relationships = text(&base, "_rels/.rels");
    let target = relationships.replacen(PART, "XL/WORKBOOK.XML", 1);
    assert_ne!(target, relationships);
    let input = with_part(&base, "_rels/.rels", &target);
    let mut workbook = Workbook::from_bytes(input.clone()).unwrap();
    assert_eq!(workbook.workbook_part(), PART);
    let areas = ["S!$B$2:$D$7".into()];
    workbook.worksheet().unwrap().set_print_references(false, &areas).unwrap();
    let output = workbook.to_bytes().unwrap();
    assert_l1_except(&input, &output, &[PART]);
    let expected = text(&input, PART).replacen(
        "</sheets>",
        r#"</sheets><definedNames><definedName name="_xlnm.Print_Area" localSheetId="0">S!$B$2:$D$7</definedName></definedNames>"#,
        1,
    );
    assert_eq!(text(&output, PART), expected);
    let mut reopened = Workbook::from_bytes(output).unwrap();
    assert_eq!(reopened.worksheet().unwrap().print_references(false), areas);
}

#[test]
fn exact_global_defined_name_lookup_ignores_local_and_builtin_names() {
    let mut workbook = Workbook::new().unwrap();
    workbook.set_defined_names([
        ("Same", "Sheet1!$A$1", Some(0), None),
        ("Same", "Sheet1!$B$1", None, None),
        ("LocalOnly", "Sheet1!$C$1", Some(0), None),
        ("_xlnm.Print_Area", "Sheet1!$A$1:$B$1", None, None),
    ]).unwrap();

    let bytes = workbook.to_bytes().unwrap();
    let mut reopened = Workbook::from_bytes(bytes.clone()).unwrap();
    assert_eq!(reopened.global_defined_names().unwrap(), [("Same".into(), "Sheet1!$B$1".into())]);
    assert_eq!(reopened.global_defined_name_formulas("Same").unwrap(), ["Sheet1!$B$1"]);
    for name in ["same", "LocalOnly", "_xlnm.Print_Area"] {
        assert!(reopened.global_defined_name_formulas(name).unwrap().is_empty(), "{name}");
    }
    assert_eq!(reopened.to_bytes().unwrap(), bytes);
}

#[test]
fn empty_template_export_has_no_worksheet_and_preserves_source() {
    let mut workbook = ooxml_xlsx::Workbook::new().unwrap();
    let empty = ooxml_xlsx::Workbook::new_empty_at(std::time::UNIX_EPOCH).unwrap();
    let bytes = empty.to_bytes().unwrap();
    let mut package = ooxml_core::Package::from_bytes(bytes.clone()).unwrap();
    assert!(!package.part_names().any(|part| part.starts_with("xl/worksheets/")));
    let part = package.main_document_part().unwrap();
    let document = package.xml_part(&part).unwrap();
    let sheets = document.root().elements().find(|node| node.name().local() == "sheets").unwrap();
    assert_eq!(sheets.elements().count(), 0);
    assert!(matches!(ooxml_xlsx::Workbook::from_bytes(bytes.clone()), Err(ooxml_xlsx::Error::NoVisibleWorksheet)));
    let mut reopened = ooxml_xlsx::Workbook::from_bytes_allow_empty(bytes).unwrap();
    assert_eq!(reopened.sheet_names().count(), 0);
    assert!(matches!(reopened.worksheet(), Err(ooxml_xlsx::Error::NoVisibleWorksheet)));
    reopened.add_sheet("First", 0).unwrap();
    assert_eq!(reopened.sheet_name(), "First");
    let remove_sheet_list = |package: &mut ooxml_core::Package| {
        let part = package.main_document_part().unwrap();
        let document = package.xml_part_mut(&part).unwrap();
        let index = document.root().indexed_elements()
            .find(|(_, node)| node.name().local() == "sheets").unwrap().0;
        document.lens_mut::<ooxml_schema::sml::Workbook>().unwrap().remove_at(index);
    };
    remove_sheet_list(&mut package);
    let mut without_sheets_node =
        ooxml_xlsx::Workbook::from_bytes_allow_empty(package.to_bytes().unwrap()).unwrap();
    without_sheets_node.add_sheet("First", 0).unwrap();
    assert_eq!(without_sheets_node.sheet_name(), "First");

    let mut orphaned = ooxml_core::Package::from_bytes(workbook.to_bytes().unwrap()).unwrap();
    remove_sheet_list(&mut orphaned);
    assert!(matches!(
        ooxml_xlsx::Workbook::from_bytes_allow_empty(orphaned.to_bytes().unwrap()),
        Err(ooxml_xlsx::Error::Malformed(_)),
    ));
    assert!(matches!(
        ooxml_xlsx::streaming::read_workbook_manifest(|name| Ok(orphaned.read_part(name)?)),
        Err(ooxml_xlsx::Error::Malformed(_)),
    ));
    let document = orphaned.xml_part_mut(&part).unwrap();
    document.lens_mut::<ooxml_schema::sml::Workbook>().unwrap()
        .insert::<ooxml_schema::sml::Sheets>().unwrap();
    assert!(matches!(
        ooxml_xlsx::Workbook::from_bytes_allow_empty(orphaned.to_bytes().unwrap()),
        Err(ooxml_xlsx::Error::Malformed(_)),
    ));
    assert!(matches!(
        ooxml_xlsx::streaming::read_workbook_manifest(|name| Ok(orphaned.read_part(name)?)),
        Err(ooxml_xlsx::Error::Malformed(_)),
    ));
    assert!(matches!(workbook.delete_sheet("Sheet1"), Err(ooxml_xlsx::Error::LastVisibleSheet)));
    workbook.delete_sheet_allow_empty("Sheet1").unwrap();
    assert_eq!(workbook.sheet_names().count(), 0);
    assert!(ooxml_xlsx::Workbook::from_bytes_allow_empty(workbook.to_bytes().unwrap()).is_ok());
    workbook.add_sheet("Replacement", 0).unwrap();
    assert_eq!(workbook.sheet_name(), "Replacement");
}

#[test]
fn caller_scope_and_id_rejections_change_nothing() {
    let mut wb = Workbook::new().unwrap();
    let before = wb.to_bytes().unwrap();
    // A defined-name scope outside the workbook.
    let e = wb.set_defined_name("X", "$A$1", Some(5), None).unwrap_err();
    assert!(matches!(e, Error::InvalidArgument { .. }), "{e:?}");
    assert_eq!(e.cell(), None);
    assert_eq!(wb.to_bytes().unwrap(), before);
    // A reserved sheet id (0, or one already taken).
    for id in [Some(0), Some(1)] {
        let e = wb.add_sheet_with_id("S", 0, id).unwrap_err();
        assert!(matches!(e, Error::InvalidArgument { .. }), "{id:?}: {e:?}");
        assert_eq!(e.cell(), None);
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
    wb.add_sheet_with_id("S", 0, Some(7)).unwrap();
    assert_eq!(wb.sheet_names().count(), 2);
}

#[test]
fn template_workbook_type_rejections_change_nothing() {
    // A workbook opened from bytes is not a template: changing its type is
    // a caller error (InvalidArgument, no cell) and changes no bytes.
    let bytes = Workbook::new().unwrap().to_bytes().unwrap();
    let mut opened = Workbook::from_bytes(bytes.clone()).unwrap();
    let e = opened.set_template_workbook_type("xlsm").unwrap_err();
    assert!(matches!(e, Error::InvalidArgument { .. }), "{e:?}");
    assert_eq!(e.cell(), None);
    assert_eq!(opened.to_bytes().unwrap(), bytes);
    // An unknown type name is rejected on a template workbook too.
    let mut template = Workbook::new().unwrap();
    let before = template.to_bytes().unwrap();
    let e = template.set_template_workbook_type("xlst").unwrap_err();
    assert!(matches!(e, Error::InvalidArgument { .. }), "{e:?}");
    assert_eq!(e.cell(), None);
    assert_eq!(template.to_bytes().unwrap(), before);
    // A known type applies: the content type changes and round-trips.
    template.set_template_workbook_type("xlsm").unwrap();
    assert_eq!(template.xml_workbook_type(), Some("xlsm"));
    let again = Workbook::from_bytes(template.to_bytes().unwrap()).unwrap();
    assert_eq!(again.xml_workbook_type(), Some("xlsm"));
}

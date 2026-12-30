// Imports of the library module these tests used to sit in (unused ones are removed by cargo fix).
use std::collections::{BTreeMap, HashMap};
use ooxml_core::opc::Relationships;
use ooxml_core::{Package, QName, RawNode};
use crate::lib_journal::state::{Tree, tree};
use crate::cell_state::FormulaState;
use crate::census::SheetKind;
use crate::formula::translate::translate;
use crate::reference::{CellIndex, MAX_COLS};
use crate::workbook::{REL_CALC_CHAIN, REL_METADATA, REL_SHARED_STRINGS, Workbook};

use crate::lib_journal::project::*;
use crate::journal::fixtures::{
    CT_METADATA, Extra, REL_METADATA_TYPE, custom_styles, dapr_block, meta_workbook,
    meta_workbook_named, metadata_with, package, package_ext, plain, rich, without_styles,
};

const SHEET_HEAD: &str = r#"<dimension ref="A1:C3"/><sheetData>"#;

fn book(sheet_data: &str) -> Vec<u8> {
    package(
        &[("Sheet1", format!("{SHEET_HEAD}{sheet_data}</sheetData>"))],
        &[plain("x"), rich()],
        None,
        &custom_styles(false),
    )
}

fn eq(a: &[u8], b: &[u8]) {
    assert_eq!(first_diff(&project(a), &project(b)), None);
}

fn ne(a: &[u8], b: &[u8]) {
    assert!(first_diff(&project(a), &project(b)).is_some());
}

#[test]
fn equal_content_under_two_xf_indices() {
    let a = package(
        &[(
            "Sheet1",
            format!(r#"{SHEET_HEAD}<row r="1"><c r="A1" s="1"><v>1</v></c></row></sheetData>"#),
        )],
        &[],
        None,
        &custom_styles(true),
    );
    let b = package(
        &[(
            "Sheet1",
            format!(r#"{SHEET_HEAD}<row r="1"><c r="A1" s="4"><v>1</v></c></row></sheetData>"#),
        )],
        &[],
        None,
        &custom_styles(true),
    );
    eq(&a, &b);
    let c = package(
        &[(
            "Sheet1",
            format!(r#"{SHEET_HEAD}<row r="1"><c r="A1" s="2"><v>1</v></c></row></sheetData>"#),
        )],
        &[],
        None,
        &custom_styles(true),
    );
    ne(&a, &c);
}

#[test]
fn shared_and_inline_storage_of_one_text_are_equal() {
    eq(
        &book(r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#),
        &book(r#"<row r="1"><c r="A1" t="inlineStr"><is><t>x</t></is></c></row>"#),
    );
    eq(
        &book(r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#),
        &book(r#"<row r="1"><c r="A1" t="str"><v>x</v></c></row>"#),
    );
}

#[test]
fn a_shared_member_equals_its_expanded_normal_formula() {
    let shared = book(
        r#"<row r="1"><c r="D1"><f t="shared" ref="D1:D2" si="0">A1+1</f><v>2</v></c></row><row r="2"><c r="D2"><f t="shared" si="0"/><v>3</v></c></row>"#,
    );
    let normal = book(
        r#"<row r="1"><c r="D1"><f>A1+1</f><v>2</v></c></row><row r="2"><c r="D2"><f>A2+1</f><v>3</v></c></row>"#,
    );
    eq(&shared, &normal);
    let other = book(
        r#"<row r="1"><c r="D1"><f>A1+1</f><v>2</v></c></row><row r="2"><c r="D2"><f>A3+1</f><v>3</v></c></row>"#,
    );
    ne(&shared, &other);
}

#[test]
fn a_missing_cell_differs_from_an_empty_one_with_the_same_style() {
    ne(
        &book(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#),
        &book(r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"/></row>"#),
    );
    ne(
        &book(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#),
        &book(r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"/></row>"#),
    );
}

#[test]
fn a_rich_string_differs_from_a_plain_one_with_the_same_text() {
    // si #1 is "ab" (bold) + "c"; si #2 is "abc" plain
    let a = package(
        &[(
            "Sheet1",
            format!(r#"{SHEET_HEAD}<row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#),
        )],
        &[rich()],
        None,
        &custom_styles(false),
    );
    let b = package(
        &[(
            "Sheet1",
            format!(r#"{SHEET_HEAD}<row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#),
        )],
        &[plain("abc")],
        None,
        &custom_styles(false),
    );
    ne(&a, &b);
}

#[test]
fn an_unknown_attribute_on_c_is_visible() {
    ne(
        &book(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#),
        &book(r#"<row r="1"><c r="A1" zz="1"><v>1</v></c></row>"#),
    );
}

#[test]
fn a_formula_cache_is_excluded_and_a_constant_is_not() {
    let f = |v: u32| {
        book(&format!(
            r#"<row r="1"><c r="A1"><f>1+1</f><v>{v}</v></c></row>"#
        ))
    };
    eq(&f(2), &f(3));
    let c = |v: u32| book(&format!(r#"<row r="1"><c r="A1"><v>{v}</v></c></row>"#));
    ne(&c(2), &c(3));
}

#[test]
fn rows_with_only_r_and_spans_are_omitted() {
    eq(
        &book(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#),
        &book(r#"<row r="1" spans="1:1"><c r="A1"><v>1</v></c></row><row r="2"/>"#),
    );
    ne(
        &book(r#"<row r="1"><c r="A1"><v>1</v></c></row>"#),
        &book(r#"<row r="1" ht="20" customHeight="1"><c r="A1"><v>1</v></c></row>"#),
    );
}

fn sheet_with(cols: &str, cell: &str) -> String {
    format!(
        r#"<dimension ref="A1:C3"/><cols>{cols}</cols><sheetData><row r="1">{cell}</row></sheetData>"#
    )
}

fn cols_book(cols: &str) -> Vec<u8> {
    package(
        &[("Sheet1", sheet_with(cols, r#"<c r="A1"><v>1</v></c>"#))],
        &[],
        None,
        &custom_styles(false),
    )
}

/// A book with a metadata part of the given blocks and one cell.
fn md_book(future: &str, cell_md: &str, value_md: &str, cell: &str) -> Vec<u8> {
    package_ext(
        &[("Sheet1", sheet_with("", cell))],
        &[],
        None,
        &custom_styles(false),
        &[Extra {
            name: "xl/metadata.xml",
            body: metadata_with(future, cell_md, value_md),
            content_type: CT_METADATA,
            rel_type: REL_METADATA_TYPE,
        }],
    )
}

const BK_CELL: &str = r#"<bk><rc t="1" v="0"/></bk>"#;
const BK_VALUE: &str = r#"<bk><rc t="2" v="0"/></bk>"#;

#[test]
fn h_one_block_content_under_two_cm_indices_is_equal() {
    // blocks 1 and 2 name different future blocks with the same content
    let two = format!("{}{}", dapr_block(0), dapr_block(0));
    let cm2 = r#"<bk><rc t="1" v="0"/></bk><bk><rc t="1" v="1"/></bk>"#;
    let a = md_book(&two, cm2, BK_VALUE, r#"<c r="A1" cm="1"><v>1</v></c>"#);
    let b = md_book(&two, cm2, BK_VALUE, r#"<c r="A1" cm="2"><v>1</v></c>"#);
    eq(&a, &b);
}

#[test]
fn i_different_block_content_is_different() {
    let two = format!("{}{}", dapr_block(0), dapr_block(1));
    let cm2 = r#"<bk><rc t="1" v="0"/></bk><bk><rc t="1" v="1"/></bk>"#;
    let a = md_book(&two, cm2, BK_VALUE, r#"<c r="A1" cm="1"><v>1</v></c>"#);
    let b = md_book(&two, cm2, BK_VALUE, r#"<c r="A1" cm="2"><v>1</v></c>"#);
    ne(&a, &b);
    // and a cell with `cm` differs from one without
    ne(
        &a,
        &md_book(&two, cm2, BK_VALUE, r#"<c r="A1"><v>1</v></c>"#),
    );
}

#[test]
fn j_vm_resolves_like_cm() {
    // `XLRICHVALUE` has no future block: `v` stays raw
    let vm2 =
        r#"<bk><rc t="2" v="0"/></bk><bk><rc t="2" v="0"/></bk><bk><rc t="2" v="5"/></bk>"#;
    let at = |vm: u32| {
        md_book(
            &dapr_block(0),
            BK_CELL,
            vm2,
            &format!(r#"<c r="A1" vm="{vm}"><v>1</v></c>"#),
        )
    };
    eq(&at(1), &at(2));
    ne(&at(1), &at(3));
    ne(
        &at(1),
        &md_book(&dapr_block(0), BK_CELL, vm2, r#"<c r="A1"><v>1</v></c>"#),
    );
}

#[test]
#[should_panic(expected = "out of range")]
fn a_cm_out_of_range_panics() {
    project(&md_book(
        &dapr_block(0),
        BK_CELL,
        BK_VALUE,
        r#"<c r="A1" cm="2"><v>1</v></c>"#,
    ));
}

#[test]
fn k_formula_attributes_are_values() {
    let f = |attrs: &str| {
        book(&format!(
            r#"<row r="1"><c r="A1"><f{attrs}>1+1</f><v>2</v></c></row>"#
        ))
    };
    ne(&f(r#" ca="1""#), &f(""));
    eq(&f(r#" ca="true""#), &f(r#" ca="1""#));
    eq(&f(r#" ca="0""#), &f(""));
    ne(&f(r#" aca="1""#), &f(""));
    ne(&f(r#" zz="1""#), &f(""));
}

#[test]
fn l_columns_equal_however_the_ranges_were_split() {
    let attrs = r#"width="10" customWidth="1""#;
    let one = cols_book(&format!(r#"<col min="2" max="4" {attrs}/>"#));
    let two = cols_book(&format!(
        r#"<col min="2" max="2" {attrs}/><col min="3" max="4" {attrs}/>"#
    ));
    eq(&one, &two);
    // another `cols` element, and an empty `col`, are no difference either
    let three = cols_book(&format!(
        r#"<col min="2" max="3" {attrs}/><col min="4" max="4" {attrs}/><col min="6" max="6"/>"#
    ));
    eq(&one, &three);
}

#[test]
fn m_one_columns_width_is_visible() {
    let a = cols_book(r#"<col min="2" max="4" width="10" customWidth="1"/>"#);
    let b = cols_book(
        r#"<col min="2" max="3" width="10" customWidth="1"/><col min="4" max="4" width="11" customWidth="1"/>"#,
    );
    ne(&a, &b);
    ne(&a, &cols_book(""));
    // a column style is resolved, not compared by index
    let styled = |s: u32| cols_book(&format!(r#"<col min="2" max="2" style="{s}"/>"#));
    ne(&styled(1), &styled(2));
    // ... and two indices of equal content are equal (m1): a P that compared
    // the raw index would call these different
    let dup = |s: u32| {
        package(
            &[(
                "Sheet1",
                sheet_with(
                    &format!(r#"<col min="2" max="2" style="{s}"/>"#),
                    r#"<c r="A1"><v>1</v></c>"#,
                ),
            )],
            &[],
            None,
            &custom_styles(true),
        )
    };
    eq(&dup(1), &dup(4));
    ne(&dup(1), &dup(2));
    // the same for a row's `s`
    let row = |s: u32| {
        package(
            &[(
                "Sheet1",
                format!(r#"{SHEET_HEAD}<row r="1" s="{s}" customFormat="1"/></sheetData>"#),
            )],
            &[],
            None,
            &custom_styles(true),
        )
    };
    eq(&row(1), &row(4));
    ne(&row(1), &row(2));
}

#[test]
fn m2_a_col_excel_would_repair_is_not_normalized_away() {
    let w = r#"width="10" customWidth="1""#;
    let ok = cols_book(&format!(
        r#"<col min="2" max="2" {w}/><col min="3" max="3" width="11" customWidth="1"/><col min="4" max="4" {w}/>"#
    ));
    // overlapping: the later wins, which a repair would not keep
    let overlap = cols_book(&format!(
        r#"<col min="2" max="4" {w}/><col min="3" max="3" width="11" customWidth="1"/>"#
    ));
    ne(&ok, &overlap);
    eq(&overlap, &overlap);
    // out of order
    let ordered = cols_book(&format!(
        r#"<col min="2" max="2" {w}/><col min="5" max="5" {w}/>"#
    ));
    let swapped = cols_book(&format!(
        r#"<col min="5" max="5" {w}/><col min="2" max="2" {w}/>"#
    ));
    ne(&ordered, &swapped);
    // min > max is not "no column"
    ne(
        &cols_book(&format!(r#"<col min="4" max="2" {w}/>"#)),
        &cols_book(""),
    );
    // min = 0 is not column 1 or nothing
    ne(
        &cols_book(&format!(r#"<col min="0" max="0" {w}/>"#)),
        &cols_book(""),
    );
    // max past the last column is not cut to it
    ne(
        &cols_book(&format!(r#"<col min="16384" max="16384" {w}/>"#)),
        &cols_book(&format!(r#"<col min="16384" max="16385" {w}/>"#)),
    );
}

#[test]
fn n1_values_that_do_not_parse_are_kept_raw() {
    let b = |v: &str| {
        book(&format!(
            r#"<row r="1"><c r="A1" t="b"><v>{v}</v></c></row>"#
        ))
    };
    eq(&b("1"), &b("true"));
    eq(&b("0"), &b("false"));
    ne(&b("0"), &b("2"));
    ne(&b("2"), &b("3"));
    // a font index that is not a number is not font 0
    let font = |id: &str| {
        let styles = custom_styles(false).replace(
            r#"<xf numFmtId="0" fontId="1" fillId="0""#,
            &format!(r#"<xf numFmtId="0" fontId="{id}" fillId="0""#),
        );
        package(
            &[(
                "Sheet1",
                format!(
                    r#"{SHEET_HEAD}<row r="1"><c r="A1" s="1"><v>1</v></c></row></sheetData>"#
                ),
            )],
            &[],
            None,
            &styles,
        )
    };
    ne(&font("0"), &font("zz"));
    ne(&font("yy"), &font("zz"));
}

#[test]
fn m9_a_missing_styles_part_allows_only_s_0() {
    let cell = |s: &str| {
        without_styles(&package(
            &[(
                "Sheet1",
                format!(
                    r#"{SHEET_HEAD}<row r="1"><c r="A1" s="{s}"><v>1</v></c></row></sheetData>"#
                ),
            )],
            &[],
            None,
            &custom_styles(false),
        ))
    };
    eq(&cell("0"), &cell("0"));
    let m = project(&cell("0"));
    assert!(m.ts_0().values().any(|v| v.contains("<no styles>")));
    assert!(std::panic::catch_unwind(|| project(&cell("1"))).is_err());
}

#[test]
fn m9_an_alternate_content_style_table_is_compared_raw() {
    let styles = format!(
        r#"{}<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"/>"#,
        custom_styles(false)
    );
    let cell = |s: u32| {
        package(
            &[(
                "Sheet1",
                format!(
                    r#"{SHEET_HEAD}<row r="1"><c r="A1" s="{s}"><v>1</v></c></row></sheetData>"#
                ),
            )],
            &[],
            None,
            &styles,
        )
    };
    eq(&cell(1), &cell(1));
    // the raw `s` is the content: 1 and 2 differ
    ne(&cell(1), &cell(2));
    // and the table is kept whole in the model: a change in it is seen
    let other = styles.replace(r#"<sz val="11"/>"#, r#"<sz val="12"/>"#);
    assert_ne!(styles, other);
    let with = |st: &str| {
        package(
            &[(
                "Sheet1",
                format!(
                    r#"{SHEET_HEAD}<row r="1"><c r="A1" s="1"><v>1</v></c></row></sheetData>"#
                ),
            )],
            &[],
            None,
            st,
        )
    };
    ne(&with(&styles), &with(&other));
}

#[test]
fn n_a_metadata_part_is_excluded_by_relationship_not_by_name() {
    eq(&meta_workbook(), &meta_workbook_named("xl/metadata2.xml"));
    eq(
        &meta_workbook(),
        &meta_workbook_named("xl/richData/metadata.xml"),
    );
}

#[test]
fn o_other_value_types_and_sheets_without_r_do_not_panic() {
    let m = project(&book(
        r#"<row r="1"><c r="A1" t="d"><v>2024-01-02T00:00:00Z</v></c><c r="B1" t="zz"><v>q</v></c><c r="C1"><v>1e</v></c></row>"#,
    ));
    assert!(first_diff(&m, &m).is_none());
    // raw values are values
    ne(
        &book(r#"<row r="1"><c r="A1" t="d"><v>2024-01-02T00:00:00Z</v></c></row>"#),
        &book(r#"<row r="1"><c r="A1" t="d"><v>2024-01-03T00:00:00Z</v></c></row>"#),
    );
    let no_r = |v: u32| {
        package(
            &[(
                "Sheet1",
                format!(r#"<sheetData><row><c><v>{v}</v></c></row></sheetData>"#),
            )],
            &[],
            None,
            &custom_styles(false),
        )
    };
    eq(&no_r(1), &no_r(1));
    ne(&no_r(1), &no_r(2));
}

#[test]
fn a_worksheet_without_sheet_data_keeps_its_rest_and_columns() {
    let b = |w: u32| {
        package(
            &[(
                "Sheet1",
                format!(r#"<cols><col min="1" max="1" width="{w}"/></cols>"#),
            )],
            &[],
            None,
            &custom_styles(false),
        )
    };
    eq(&b(5), &b(5));
    ne(&b(5), &b(6));
}

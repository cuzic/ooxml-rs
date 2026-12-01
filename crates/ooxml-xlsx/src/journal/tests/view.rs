//! J1d: the View (ADR-0024 §6.1, §6.3, §4.3): oracle 2's View law, the
//! per-group echo rules, the F12 style reads and `dimension` against the
//! save, with a mutant for each.

use std::assert_matches;

use super::*;
use crate::journal::op::{Field, StyleGroup};
use crate::journal::replay::tests::oracle;
use crate::journal::tests::fixtures::oracle_workbook;
use crate::journal::view::{Echo, StyleRead};

fn open(base: &[u8]) -> Journal {
    Journal::open(base.to_vec()).unwrap()
}

fn put(j: &mut Journal, op: OpInput) -> u64 {
    j.append(Api::Native, op).unwrap_or_else(|e| panic!("{e:?}"))
}

fn k(j: &Journal, a1: &str, field: Field) -> Key {
    j.field_key(0, at(a1), field)
}

const FONT: Field = Field::Style(StyleGroup::Font);
const FILL: Field = Field::Style(StyleGroup::Fill);
const NUMFMT: Field = Field::Style(StyleGroup::NumFmt);
const BORDER: Field = Field::Style(StyleGroup::Border);

fn sheet_dimension(out: &[u8], sheet: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(out)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(sheet).unwrap(), &mut s).unwrap();
    let i = s.find(r#"<dimension ref=""#).unwrap() + 16;
    s[i..i + s[i..].find('"').unwrap()].to_owned()
}

// ---- the View law ----

#[test]
fn view_law_echoes_the_input_until_the_key_is_written_again() {
    let mut j = open(&oracle());
    let q1 = put(&mut j, num("A2", 7.0));
    let key = k(&j, "A2", Field::Content);
    assert_eq!(j.echo_seq(&key), Some(q1));
    assert_matches!(j.echo(&key), Some(Echo::Cell(CellCall::Number(v))) if *v == 7.0);
    // a second write ends the first echo and echoes itself
    let q2 = put(&mut j, c1("A2", CellCall::String("hi".into())));
    assert_eq!(j.echo_seq(&key), Some(q2));
    assert_matches!(j.echo(&key), Some(Echo::Cell(CellCall::String(s))) if s == "hi");
    // a key never written has no echo
    assert_eq!(j.echo_seq(&k(&j, "B2", Field::Content)), None);
}

#[test]
fn write_cells_echoes_its_item_for_the_cell() {
    let mut j = open(&oracle());
    put(
        &mut j,
        write_cells(&[
            ("A2", WriteValue::Number(5.0)),
            ("B3", WriteValue::String("x".into())),
        ]),
    );
    assert_matches!(
        j.echo(&k(&j, "A2", Field::Content)),
        Some(Echo::Write(WriteValue::Number(v))) if *v == 5.0
    );
    assert_matches!(
        j.echo(&k(&j, "B3", Field::Content)),
        Some(Echo::Write(WriteValue::String(s))) if s == "x"
    );
}

#[test]
fn an_op_r1_skipped_still_echoes() {
    let mut j = open(&oracle());
    let q = put(&mut j, num("A1", 1.0)); // the Base value: a no-op
    assert!(!j.log().last().unwrap().applied);
    let key = k(&j, "A1", Field::Content);
    assert_eq!(j.echo_seq(&key), Some(q));
    assert_matches!(j.echo(&key), Some(Echo::Cell(CellCall::Number(v))) if *v == 1.0);
    // and it ends the echo of an earlier write
    let q2 = put(&mut j, num("A1", 4.0));
    let q3 = put(&mut j, num("A1", 4.0));
    assert!(!j.log().last().unwrap().applied);
    assert_ne!(q2, q3);
    assert_eq!(j.echo_seq(&key), Some(q3));
}

// ---- per group (F3) ----

fn per_group_scenario(per_cell: bool) {
    let mut j = open(&oracle());
    j.mutant_echo_per_cell = per_cell;
    let v = put(&mut j, num("A2", 7.0));
    let font = put(&mut j, c1("A2", CellCall::Font(italic())));
    let fill = put(&mut j, c1("A2", CellCall::Fill(red())));
    // a style patch never ends a value echo; set_fill never ends a font echo
    assert_eq!(j.echo_seq(&k(&j, "A2", Field::Content)), Some(v));
    assert_eq!(j.echo_seq(&k(&j, "A2", FONT)), Some(font));
    assert_eq!(j.echo_seq(&k(&j, "A2", FILL)), Some(fill));
    // set_font again ends only the font echo
    let font2 = put(&mut j, c1("A2", CellCall::Font(bold())));
    assert_eq!(j.echo_seq(&k(&j, "A2", FONT)), Some(font2));
    assert_eq!(j.echo_seq(&k(&j, "A2", FILL)), Some(fill));
    // a value write ends no style echo
    put(&mut j, num("A2", 8.0));
    assert_eq!(j.echo_seq(&k(&j, "A2", FILL)), Some(fill));
    // a full style ends every group, and not the value
    let full = put(&mut j, c1("A2", CellCall::Format(full_format())));
    for f in [FONT, FILL, NUMFMT, BORDER] {
        assert_eq!(j.echo_seq(&k(&j, "A2", f)), Some(full), "{f:?}");
    }
    assert_ne!(j.echo_seq(&k(&j, "A2", Field::Content)), Some(full));
    // another cell is untouched
    assert_eq!(j.echo_seq(&k(&j, "A3", FONT)), None);
}

#[test]
fn echo_ends_per_style_group() {
    per_group_scenario(false);
}

#[test]
fn mutant_echo_ended_per_cell_is_killed() {
    let r = std::panic::catch_unwind(|| per_group_scenario(true));
    assert!(r.is_err(), "the per-cell mutant survived");
}

#[test]
fn a_date_write_ends_the_numfmt_echo_only() {
    let mut j = open(&oracle());
    let n = put(&mut j, c1("A2", CellCall::NumFormat("0.0".into())));
    let f = put(&mut j, c1("A2", CellCall::Font(italic())));
    let d = put(&mut j, c1("A2", CellCall::DateTime(date())));
    assert_eq!(j.echo_seq(&k(&j, "A2", NUMFMT)), Some(d));
    assert_eq!(j.echo_seq(&k(&j, "A2", FONT)), Some(f));
    assert_ne!(n, d);
}

#[test]
fn a_failed_append_leaves_no_echo_and_the_save_clears_them() {
    let mut j = open(&oracle());
    assert!(j.append(Api::Native, num("A2", f64::NAN)).is_err());
    assert_eq!(j.echo_seq(&k(&j, "A2", Field::Content)), None);
    put(&mut j, num("A2", 3.0));
    j.save().unwrap();
    // §10.1 under (A′): the echo records of J1 do not survive a save (J3)
    assert_eq!(j.echo_seq(&k(&j, "A2", Field::Content)), None);
}

// ---- F12 ----

fn session_style_scenario(expose: bool) {
    let mut j = open(&oracle());
    j.mutant_expose_session_xf = expose;
    // A3 has Base xf 1 (bold)
    assert_eq!(j.style_index(0, at("A3")).unwrap(), Some(StyleRead::Base(1)));
    // a missing cell has no style
    assert_eq!(j.style_index(0, at("F9")).unwrap(), None);
    // a new style is a session xf: no index, but fully resolved
    put(&mut j, c1("A2", CellCall::Font(italic())));
    assert_eq!(j.style_index(0, at("A2")).unwrap(), Some(StyleRead::Session));
}

#[test]
fn a_session_style_reads_as_session() {
    session_style_scenario(false);
}

#[test]
fn mutant_session_xf_index_exposed_is_killed() {
    let r = std::panic::catch_unwind(|| session_style_scenario(true));
    assert!(r.is_err(), "the exposing mutant survived");
}

#[test]
fn resolved_style_names_the_parts_and_a_save_numbers_the_session_xf() {
    let mut j = open(&oracle());
    put(&mut j, c1("A2", CellCall::Font(italic())));
    put(&mut j, c1("A2", CellCall::Fill(red())));
    put(&mut j, c1("A2", CellCall::NumFormat("0.0".into())));
    let before = j.resolved_style(0, at("A2")).unwrap().unwrap();
    assert!(before.font.as_ref().unwrap().italic);
    assert_matches!(&before.fill, Some(Fill::Pattern { fg: Some(c), .. }) if *c == Color::rgb(0xFF0000));
    assert_eq!(before.num_fmt.as_deref(), Some("0.0"));
    assert_eq!(j.style_index(0, at("A2")).unwrap(), Some(StyleRead::Session));
    assert_eq!(j.resolved_style(0, at("F9")).unwrap(), None);
    let n_before = j.base_counts.cell_xfs;
    j.save().unwrap();
    // after the save the item is a Base item, in the new numbering
    let Some(StyleRead::Base(i)) = j.style_index(0, at("A2")).unwrap() else {
        panic!("a saved style reads as a Base index");
    };
    assert!(i >= n_before && i < j.base_counts.cell_xfs, "{i}");
    assert_eq!(j.resolved_style(0, at("A2")).unwrap().unwrap(), before);
    // the shadow takes that index with no translation
    put(&mut j, c1("B3", CellCall::StyleIndex(i)));
    assert_eq!(j.style_index(0, at("B3")).unwrap(), Some(StyleRead::Base(i)));
}

// ---- dimension ----

fn dimension_scenario(by_tracked: bool) {
    let base = oracle_workbook("A1:A2");
    // (ops, sheet) over a Base whose dimension is A1:A2
    let cases: Vec<Vec<OpInput>> = vec![
        vec![],
        vec![num("C3", 9.0)],
        // written and restored: grows nothing (C3 is 7 in the Base)
        vec![num("C3", 9.0), num("C3", 7.0), num("A1", 5.0)],
        // an R1-skipped write-back
        vec![num("C3", 7.0), num("A1", 1.0)],
        vec![num("A1", 5.0), num("E7", 1.0)],
        vec![c1("D1", CellCall::Font(italic())), num("A2", 3.0)],
        vec![write_cells(&[("B2", WriteValue::Number(1.0)), ("C3", WriteValue::Number(7.0))])],
    ];
    for ops in cases {
        let mut j = open(&base);
        j.mutant_dimension_by_tracked = by_tracked;
        for op in &ops {
            put(&mut j, op.clone());
        }
        let view = j.dimension(0).unwrap().unwrap().to_string();
        // the dimension of the sheet with no write
        assert_eq!(j.dimension(1).unwrap().unwrap().to_string(), "A1");
        let out = j.save().unwrap();
        assert_eq!(view, sheet_dimension(&out, "xl/worksheets/sheet1.xml"), "{ops:?}");
    }
}

#[test]
fn the_view_dimension_is_the_one_the_save_writes() {
    dimension_scenario(false);
}

#[test]
fn dimension_grows_by_the_changed_set_only() {
    let base = oracle_workbook("A1:A2");
    let mut j = open(&base);
    put(&mut j, num("C3", 9.0));
    put(&mut j, num("C3", 7.0)); // restored: no growth
    assert_eq!(j.dimension(0).unwrap().unwrap().to_string(), "A1:A2");
    put(&mut j, num("D4", 1.0));
    assert_eq!(j.dimension(0).unwrap().unwrap().to_string(), "A1:D4");
}

#[test]
fn mutant_dimension_grown_by_a_restored_cell_is_killed() {
    // the scenario alone cannot tell: it compares with a save that uses the
    // same flag-free rule, so this checks the view against the fixed answer
    let base = oracle_workbook("A1:A2");
    let mut j = open(&base);
    j.mutant_dimension_by_tracked = true;
    put(&mut j, num("C3", 9.0));
    put(&mut j, num("C3", 7.0));
    assert_eq!(j.dimension(0).unwrap().unwrap().to_string(), "A1:C3");
    let r = std::panic::catch_unwind(|| dimension_scenario(true));
    assert!(r.is_err(), "the by-tracked mutant survived");
}

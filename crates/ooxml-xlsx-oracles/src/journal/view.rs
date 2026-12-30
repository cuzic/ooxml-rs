//! J1d: the View (ADR-0024 §6.1, §6.3, §4.3): oracle 2's View law, the
//! per-group echo rules, the F12 style reads and `dimension` against the
//! save, with a mutant for each.

use std::assert_matches;

use proptest::prelude::*;

use super::*;
use crate::lib_journal::op::{Field, StyleGroup};
use crate::journal::replay::oracle;
use crate::journal::fixtures::oracle_workbook;
use crate::lib_journal::view::{Echo, StyleRead};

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
    assert_eq!(j.echo_seq(&key).unwrap(), Some(q1));
    assert_matches!(j.echo(&key).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 7.0);
    // a second write ends the first echo and echoes itself
    let q2 = put(&mut j, c1("A2", CellCall::String("hi".into())));
    assert_eq!(j.echo_seq(&key).unwrap(), Some(q2));
    assert_matches!(j.echo(&key).unwrap(), Some(Echo::Cell(CellCall::String(s))) if s == "hi");
    // a key never written has no echo
    assert_eq!(j.echo_seq(&k(&j, "B2", Field::Content)).unwrap(), None);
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
        j.echo(&k(&j, "A2", Field::Content)).unwrap(),
        Some(Echo::Write(WriteValue::Number(v))) if *v == 5.0
    );
    assert_matches!(
        j.echo(&k(&j, "B3", Field::Content)).unwrap(),
        Some(Echo::Write(WriteValue::String(s))) if s == "x"
    );
}

#[test]
fn an_op_r1_skipped_still_echoes() {
    let mut j = open(&oracle());
    let q = put(&mut j, num("A1", 1.0)); // the Base value: a no-op
    assert!(!j.log().last().unwrap().ts_applied());
    let key = k(&j, "A1", Field::Content);
    assert_eq!(j.echo_seq(&key).unwrap(), Some(q));
    assert_matches!(j.echo(&key).unwrap(), Some(Echo::Cell(CellCall::Number(v))) if *v == 1.0);
    // and it ends the echo of an earlier write
    let q2 = put(&mut j, num("A1", 4.0));
    let q3 = put(&mut j, num("A1", 4.0));
    assert!(!j.log().last().unwrap().ts_applied());
    assert_ne!(q2, q3);
    assert_eq!(j.echo_seq(&key).unwrap(), Some(q3));
}

// ---- per group (F3) ----

fn per_group_scenario(per_cell: bool) {
    let mut j = open(&oracle());
    *j.ts_mutant_echo_per_cell_mut() = per_cell;
    let v = put(&mut j, num("A2", 7.0));
    let font = put(&mut j, c1("A2", CellCall::Font(italic())));
    let fill = put(&mut j, c1("A2", CellCall::Fill(red())));
    // a style patch never ends a value echo; set_fill never ends a font echo
    assert_eq!(j.echo_seq(&k(&j, "A2", Field::Content)).unwrap(), Some(v));
    assert_eq!(j.echo_seq(&k(&j, "A2", FONT)).unwrap(), Some(font));
    assert_eq!(j.echo_seq(&k(&j, "A2", FILL)).unwrap(), Some(fill));
    // set_font again ends only the font echo
    let font2 = put(&mut j, c1("A2", CellCall::Font(bold())));
    assert_eq!(j.echo_seq(&k(&j, "A2", FONT)).unwrap(), Some(font2));
    assert_eq!(j.echo_seq(&k(&j, "A2", FILL)).unwrap(), Some(fill));
    // a value write ends no style echo
    put(&mut j, num("A2", 8.0));
    assert_eq!(j.echo_seq(&k(&j, "A2", FILL)).unwrap(), Some(fill));
    // a full style ends every group, and not the value
    let full = put(&mut j, c1("A2", CellCall::Format(full_format())));
    for f in [FONT, FILL, NUMFMT, BORDER] {
        assert_eq!(j.echo_seq(&k(&j, "A2", f)).unwrap(), Some(full), "{f:?}");
    }
    assert_ne!(j.echo_seq(&k(&j, "A2", Field::Content)).unwrap(), Some(full));
    // another cell is untouched
    assert_eq!(j.echo_seq(&k(&j, "A3", FONT)).unwrap(), None);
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
    assert_eq!(j.echo_seq(&k(&j, "A2", NUMFMT)).unwrap(), Some(d));
    assert_eq!(j.echo_seq(&k(&j, "A2", FONT)).unwrap(), Some(f));
    assert_ne!(n, d);
}

#[test]
fn a_failed_append_leaves_no_echo_and_the_save_keeps_the_live_one() {
    let mut j = open(&oracle());
    assert!(j.append(Api::Native, num("A2", f64::NAN)).is_err());
    assert_eq!(j.echo_seq(&k(&j, "A2", Field::Content)).unwrap(), None);
    put(&mut j, num("A2", 3.0));
    j.save().unwrap();
    // §10.1 (J3a): the live echo survives the save as a record; the failed
    // append left none
    assert_eq!(j.echo_seq(&k(&j, "A2", Field::Content)).unwrap(), Some(1));
    assert_eq!(j.records().len(), 1);
}

// ---- F12 ----

fn session_style_scenario(expose: bool) {
    let mut j = open(&oracle());
    *j.ts_mutant_expose_session_xf_mut() = expose;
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
    assert!(before.ts_font().as_ref().unwrap().italic);
    assert_matches!(&before.ts_fill(), Some(Fill::Pattern { fg: Some(c), .. }) if *c == Color::rgb(0xFF0000));
    assert_eq!(before.ts_num_fmt().as_deref(), Some("0.0"));
    assert_eq!(j.style_index(0, at("A2")).unwrap(), Some(StyleRead::Session));
    assert_eq!(j.resolved_style(0, at("F9")).unwrap(), None);
    let n_before = j.ts_base_counts().ts_cell_xfs();
    j.save().unwrap();
    // after the save the item is a Base item, in the new numbering
    let Some(StyleRead::Base(i)) = j.style_index(0, at("A2")).unwrap() else {
        panic!("a saved style reads as a Base index");
    };
    assert!(i >= n_before && i < j.ts_base_counts().ts_cell_xfs(), "{i}");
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
        *j.ts_mutant_dimension_by_tracked_mut() = by_tracked;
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
fn dimension_of_a_missing_sheet_is_an_error_not_a_panic() {
    let base = oracle_workbook("A1:A2");
    let mut j = open(&base);
    assert!(matches!(j.dimension(9), Err(JournalError::Op(Error::NoSuchSheet(_)))));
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
    *j.ts_mutant_dimension_by_tracked_mut() = true;
    put(&mut j, num("C3", 9.0));
    put(&mut j, num("C3", 7.0));
    assert_eq!(j.dimension(0).unwrap().unwrap().to_string(), "A1:C3");
    let r = std::panic::catch_unwind(|| dimension_scenario(true));
    assert!(r.is_err(), "the by-tracked mutant survived");
}

// ---- the merge with J1c / J1f ----

/// A barrier op is not echoed, but a cell it changes ends that cell's
/// `Content` echo; a cell it leaves as it was keeps it.
fn barrier_scenario(keep: bool) {
    use crate::journal::barrier::merge_clearing;
    let mut j = open(&oracle());
    *j.ts_mutant_barrier_keeps_echo_mut() = keep;
    put(&mut j, num("B2", 7.0));
    let c2 = put(&mut j, c1("C2", CellCall::Font(italic())));
    put(&mut j, merge_clearing("A2:C2"));
    // B2 was cleared by the merge: no echo, the normalized read
    assert_eq!(j.echo_seq(&k(&j, "B2", Field::Content)).unwrap(), None);
    // a style echo of a merged cell is not ended (the merge writes content)
    assert_eq!(j.echo_seq(&k(&j, "C2", FONT)).unwrap(), Some(c2));
    // after an unmerge a new write echoes again
    put(&mut j, crate::journal::barrier::unmerge("A2:C2"));
    let again = put(&mut j, num("B2", 8.0));
    assert_eq!(j.echo_seq(&k(&j, "B2", Field::Content)).unwrap(), Some(again));
}

#[test]
fn a_barrier_op_ends_the_echo_of_a_cell_it_changes() {
    barrier_scenario(false);
}

#[test]
fn mutant_barrier_keeps_echo_is_killed() {
    let r = std::panic::catch_unwind(|| barrier_scenario(true));
    assert!(r.is_err(), "the barrier-keeps-echo mutant survived");
}

#[test]
fn a_broken_journal_refuses_view_reads() {
    let mut j = open(&oracle());
    put(&mut j, num("A2", 7.0));
    let key = k(&j, "A2", Field::Content);
    *j.ts_broken_mut() = true;
    assert_matches!(j.echo_seq(&key), Err(JournalError::Broken { .. }));
    assert_matches!(j.echo(&key), Err(JournalError::Broken { .. }));
    assert_matches!(j.style_index(0, at("A2")), Err(JournalError::Broken { .. }));
    assert_matches!(j.resolved_style(0, at("A2")), Err(JournalError::Broken { .. }));
    assert_matches!(j.dimension(0), Err(JournalError::Broken { .. }));
}

/// A panic part-way through a write, then a View read with nothing between:
/// the read settles first, so it is the pre-panic read (without the settle
/// it reads the poisoned shadow).
#[cfg(feature = "fault-injection")]
fn view_panic_probe(no_settle: bool) -> Result<Option<crate::CellRange>, JournalError> {
    use crate::workbook::ApplyStep;
    let mut j = open(&oracle_workbook("A1:C5"));
    *j.ts_mutant_view_no_settle_mut() = no_settle;
    let q = put(&mut j, num("A1", 5.0));
    j.shadow_mut().inject_apply_panic(ApplyStep::LaterTarget);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        j.append(
            Api::Native,
            write_cells(&[("A1", WriteValue::Number(100.0)), ("H20", WriteValue::Number(200.0))]),
        )
    }));
    assert!(r.is_err(), "the injected panic unwinds");
    let dim = j.dimension(0);
    if !no_settle {
        assert_eq!(j.echo_seq(&k(&j, "A1", Field::Content)).unwrap(), Some(q));
        assert_eq!(j.resolved_style(0, at("H20")).unwrap(), None);
    }
    dim
}

#[cfg(feature = "fault-injection")]
#[test]
fn a_view_read_after_a_panicked_write_is_the_pre_panic_read() {
    let dim = view_panic_probe(false).expect("the read settles");
    assert_eq!(dim.unwrap().to_string(), "A1:C5");
    let m = view_panic_probe(true);
    assert!(
        !matches!(&m, Ok(Some(d)) if d.to_string() == "A1:C5"),
        "the no-settle mutant survived: {m:?}"
    );
}

// ---- the View's dimension against the save, over oracle 1's generator ----

/// `dimension` reads what the save writes on every sheet, and reading changes
/// nothing.
fn check_dimension(case: &super::oracle1::Case) -> Result<(), String> {
    let mut p = super::oracle1::drive(
        case,
        &mut super::oracle1::Tally::default(),
        &mut super::oracle1::FaultQueue::new(),
    );
    let sheets = p.seq.sheet_names().count();
    let before = state_of_journal(&p.j);
    let view: Vec<Option<String>> =
        (0..sheets)
            // a chart sheet (J3e-a: the generators draw them) has no dimension
            .map(|i| match p.j.dimension(i) {
                Err(super::JournalError::Op(crate::Error::NotAWorksheet(_))) => None,
                r => r.unwrap().map(|r| r.to_string()),
            })
            .collect();
    if state_of_journal(&p.j) != before {
        return Err("reading `dimension` changed the Journal".into());
    }
    let out = p.j.save().unwrap();
    let mut saved = Workbook::from_bytes(out.clone()).unwrap();
    for (i, v) in view.iter().enumerate() {
        if saved.worksheet_by_index(i).is_err() {
            // a chart sheet: no dimension, no worksheet part
            assert_eq!(*v, None, "sheet {i}");
            continue;
        }
        // sheet ops name a new sheet's part by the registry, not by its index
        let part = saved.worksheet_by_index(i).map_or_else(|_| format!("xl/worksheets/sheet{}.xml", i + 1), |w| w.part_name().trim_start_matches('/').to_owned());
        let text = String::from_utf8_lossy(&super::allowed::part(&out, &part)).into_owned();
        let written = text
            .split_once("<dimension ref=\"")
            .and_then(|(_, r)| r.split_once('"'))
            // a structural op writes the range in full (`A1:A1`); the View shows
            // the range as `CellRange` prints it
            .map(|(r, _)| crate::CellRange::parse(r).map_or_else(|_| r.to_owned(), |c| c.to_string()));
        if *v != written {
            return Err(format!("sheet {i}: the View reads {v:?}, the save writes {written:?}\nops: {:#?}", p.applied));
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(super::oracle1::cases()))]

    /// PR #248, m3: over every generated case (barrier ops, row and column
    /// ops and the generator's injected faults included).
    #[test]
    fn the_view_dimension_is_the_saves_for_generated_cases(case in super::oracle1::case_s()) {
        check_dimension(&case).map_err(TestCaseError::fail)?;
    }
}

//! `move_range` as a Journal op (ADR-0041 § 3, Delivery 3): the fixture, the decision tables that a
//! pull request runs, the refusals (`Err ⇒ byte-identical`, the session usable), the record, the
//! echoes, and the generator's reach.

use super::*;
use super::oracle1::{Fx, GenOp};
use crate::lib_journal::op::Op;
use crate::CellRange;

/// `Sheet1` (`A1:H8`): a block `B2:C3` (10, 20 / 30, 40) and references to it.
///
/// | | A | B | C | D | E | F | G | H |
/// |---|---|---|---|---|---|---|---|---|
/// | 1 | 1 | | | "x" | `=SUM(B2:C3)` (F) | | | hyperlink `H1:H2` |
/// | 2 | 2 | 10 | 20 | "x" | `=B2*2` (F) | shared `=B2+1` master | | |
/// | 3 | 3 | 30 | 40 | | `=Sheet2!A1+C3` (X, F) | shared | | |
/// | 4 | 4 | | | | `=SUM(C4:C5)` (E: for a block with C4 and not C5) | shared | | |
/// | 5 | 5 | | | | `=MyBlock` (a name) | `=Rel` | | |
/// | 6 | | | | | `=D2` (U: outside) | | | |
///
/// Names `MyBlock` = `Sheet1!$B$2:$C$3` and `Rel` = `Sheet1!B2`; a CF on `E1:E6` (`$B2>5`), a DV on
/// `G1` (`Sheet1!$B$2`), a single-cell hyperlink on `B2`. `Sheet2!A1` = `Sheet1!B2+Sheet1!C3`,
/// `A2` = `SUM(Sheet1!B2:C3)`.
pub(crate) fn move_workbook() -> Vec<u8> {
    let s1 = r#"<dimension ref="A1:H8"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="D1" t="s"><v>0</v></c><c r="E1"><f>SUM(B2:C3)</f><v>100</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2" s="1"><v>10</v></c><c r="C2"><v>20</v></c><c r="D2" t="s"><v>0</v></c><c r="E2"><f>B2*2</f><v>20</v></c><c r="F2"><f t="shared" ref="F2:F4" si="0">B2+1</f><v>11</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3"><v>30</v></c><c r="C3"><v>40</v></c><c r="E3"><f>Sheet2!A1+C3</f><v>50</v></c><c r="F3"><f t="shared" si="0"/><v>31</v></c></row><row r="4"><c r="A4"><v>4</v></c><c r="E4"><f>SUM(C4:C5)</f><v>0</v></c><c r="F4"><f t="shared" si="0"/><v>1</v></c></row><row r="5"><c r="A5"><v>5</v></c><c r="E5"><f>SUM(MyBlock)</f><v>100</v></c><c r="F5"><f>Rel+1</f><v>11</v></c><c r="H5"><f>ABS(A1:A2)</f><v>1</v></c></row><row r="6"><c r="E6"><f>D2</f><v>0</v></c><c r="J6"><f t="dataTable" ref="J6" dt2D="0" dtr="0" r1="H3"/><v>1</v></c></row></sheetData><conditionalFormatting sqref="E1:E6"><cfRule type="expression" priority="1"><formula>$B2&gt;5</formula></cfRule></conditionalFormatting><dataValidations count="1"><dataValidation type="whole" operator="greaterThan" allowBlank="1" sqref="G1"><formula1>Sheet1!$B$2</formula1></dataValidation></dataValidations><hyperlinks><hyperlink ref="B2" location="Sheet2!A1"/><hyperlink ref="H1:H2" location="Sheet2!A2"/></hyperlinks>"#.to_owned();
    let s2 = r#"<dimension ref="A1:A2"/><sheetData><row r="1"><c r="A1"><f>Sheet1!B2+Sheet1!C3</f><v>50</v></c></row><row r="2"><c r="A2"><f>SUM(Sheet1!B2:C3)</f><v>100</v></c></row></sheetData>"#.to_owned();
    let bytes = super::fixtures::package(&[("Sheet1", s1), ("Sheet2", s2)], &[super::fixtures::plain("x")], None, &super::fixtures::custom_styles(false));
    // two cells share the one string
    let bytes = super::fixed::rezip_replace(&bytes, "xl/sharedStrings.xml", r#"count="1""#, r#"count="2""#);
    super::fixed::rezip_replace(
        &bytes,
        "xl/workbook.xml",
        r#"<calcPr calcId="191029"/>"#,
        r#"<definedNames><definedName name="MyBlock">Sheet1!$B$2:$C$3</definedName><definedName name="Rel">Sheet1!B2</definedName></definedNames><calcPr calcId="191029"/>"#,
    )
}

/// A move on `Sheet1` (or `sheet`), `range` as A1 text.
pub(super) fn mv(sheet: usize, range: &str, rows: i32, cols: i32, translate: bool) -> OpInput {
    OpInput::ts_new(sheet, OpKind::MoveRange { range: CellRange::parse(range).unwrap(), rows, cols, translate })
}

#[test]
fn the_fixture_opens_and_a_move_runs_on_it() {
    let mut pair = Pair::new(&move_workbook());
    pair.step(mv(0, "B2:C3", 0, 3, false)).unwrap();
    pair.finish_live();
}

use super::oracle1::{FaultQueue, Focus, MoveG, Tally, drive, focused_case_s, move_g_s};

/// Draws moves on every fixture and tallies what the Journal does with them: accepted (by the
/// direction `D` overlaps `S`), and each refusal's reason. Printed, then floored.
#[test]
fn the_generator_reaches_every_refusal_and_overlap_direction() {
    if crate::journal::skip_in_pr("the_generator_reaches_every_refusal_and_overlap_direction") {
        return;
    }
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut n: BTreeMap<String, u32> = BTreeMap::new();
    let fixtures = [Fx::Move, Fx::Oracle("A1:C5"), Fx::Position, Fx::Group, Fx::Thread];
    for i in 0..1500 {
        let g: MoveG = move_g_s().new_tree(&mut runner).unwrap().current();
        let fx = fixtures[i % fixtures.len()];
        let mut pair = Pair::new(&fx.bytes());
        let input = g.input();
        let OpKind::MoveRange { range, rows, cols, translate } = *input.ts_kind() else { unreachable!() };
        let key = match pair.step(input) {
            Ok(()) => {
                let (h, w) = ((range.last.row - range.first.row + 1) as i32, (range.last.col - range.first.col + 1) as i32);
                let overlap = rows.abs() < h && cols.abs() < w;
                for (on, name) in [(overlap && rows > 0, "overlap down"), (overlap && rows < 0, "overlap up"), (overlap && cols > 0, "overlap right"), (overlap && cols < 0, "overlap left"), (translate && (rows != 0 || cols != 0), "translate")] {
                    if on {
                        *n.entry(name.to_owned()).or_default() += 1;
                    }
                }
                if rows == 0 && cols == 0 { "no-op".to_owned() } else { "accepted".to_owned() }
            }
            Err(Error::MoveRefused { reason }) => format!("{reason:?}").split('(').next().unwrap().to_owned(),
            Err(e) => format!("other: {e:?}"),
        };
        *n.entry(key).or_default() += 1;
        pair.finish();
    }
    println!("1,500 draws: {n:?}");
    for (arm, floor) in [("accepted", 100), ("no-op", 1), ("OutOfSheet", 20), ("Merge", 5), ("Array", 5), ("MultiCellHyperlink", 3), ("PartialReference", 10), ("OffSheet", 2), ("overlap down", 5), ("overlap up", 5), ("overlap right", 5), ("overlap left", 5), ("translate", 10)] {
        let got = n.get(arm).copied().unwrap_or(0);
        assert!(got >= floor, "{arm} drawn {got} times (floor {floor}): {n:?}");
    }
}

/// The focused move generator: each case meets oracle 1, replays byte for byte, and a floor of its
/// moves is logged (the rest refused or no-ops).
#[test]
fn the_move_generator_logs_moves_and_each_case_replays() {
    if crate::journal::skip_in_pr("the_move_generator_logs_moves_and_each_case_replays") {
        return;
    }
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let (mut drawn, mut logged) = (0, 0);
    for _ in 0..100 {
        let case = focused_case_s(Some(Focus::Move)).new_tree(&mut runner).unwrap().current();
        drawn += case.ops.iter().filter(|op| matches!(op, GenOp::Move(_))).count();
        let mut p = drive(&case, &mut Tally::default(), &mut FaultQueue::new());
        logged += p.j.log().iter().filter(|l| matches!(l.ts_op(), Op::MoveRange { .. })).count();
        p.finish();
        let before = p.j.shadow().to_bytes().unwrap();
        p.j.rebuild().expect("replay");
        assert!(p.j.shadow().to_bytes().unwrap() == before, "replay changed the shadow\nops: {:#?}", case.ops);
    }
    println!("move ops drawn {drawn}, logged {logged}");
    assert!(logged >= 40, "logged moves {logged} of {drawn}");
    assert!(drawn - logged >= 20, "refused or no-op moves {}", drawn - logged);
}

// ---------------------------------------------------------------- refusals (§ 3: `Err ⇒ byte-identical`)

use crate::error::Error;
use crate::lib_journal::op::{BarrierCall, Field};
use crate::lib_journal::{Journal, JournalError};

fn run_ops(j: &mut Journal, ops: &[OpInput]) {
    for op in ops {
        j.append(Api::Native, op.clone()).expect("the prefix is accepted");
    }
}

fn add_table(range: &str, name: &str) -> OpInput {
    let t = crate::Table::new(CellRange::parse(range).unwrap()).name(name).header_row(true);
    barrier::barrier(0, None, BarrierCall::AddTable(t))
}

fn a1_of(j: &Journal, k: &CellKey) -> String {
    let (sheet, at) = index_of_key(j, k);
    format!("{sheet}!{at}")
}

/// The journal's changed set as `sheet!A1` text.
fn changed(j: &Journal) -> BTreeSet<String> {
    j.changed_cells().iter().map(|k| a1_of(j, k)).collect()
}

/// A refused move leaves the Journal as it was (state, log, saved bytes), and the session goes on:
/// a later write saves what a Journal that never saw the move saves.
fn refused(base: &[u8], prefix: &[OpInput], bad: OpInput, later: OpInput, is_expected: impl Fn(&Error) -> bool) {
    let mut j = Journal::open(base.to_vec()).unwrap();
    run_ops(&mut j, prefix);
    let before = state_of_journal(&j);
    let err = j.append(Api::Native, bad.clone()).unwrap_err();
    match &err {
        JournalError::Op(e) if is_expected(e) => {}
        other => panic!("{bad:?}: refused as {other:?}"),
    }
    assert_eq!(state_of_journal(&j), before, "{bad:?}: a refusal changed the Journal");
    let mut never = Journal::open(base.to_vec()).unwrap();
    run_ops(&mut never, prefix);
    let (a, b) = (j.save().unwrap(), never.save().unwrap());
    assert!(a == b, "{bad:?}: the saved output differs from a Journal that never saw the move");
    if prefix.is_empty() {
        assert!(a == base, "{bad:?}: with no other op the output is the input, byte for byte");
    }
    run_ops(&mut j, std::slice::from_ref(&later));
    run_ops(&mut never, std::slice::from_ref(&later));
    assert!(j.save().unwrap() == never.save().unwrap(), "{bad:?}: the session is not usable after the refusal");
}

#[test]
fn a_refused_move_changes_nothing_and_the_session_goes_on() {
    let m = move_workbook();
    let prefix = [num("A1", 5.0), formula("D6", "A1+1")];
    for (base, pre, op, name) in [
        (m.clone(), &prefix[..], mv(0, "B2:C3", -5, 0, false), "OutOfSheet"),
        (m.clone(), &[][..], mv(0, "B2:C3", 1_048_575, 0, false), "OutOfSheet below"),
        (Fx::Oracle("A1:C5").bytes(), &prefix[..], mv(0, "B4", 0, 1, false), "Merge"),
        (Fx::Group.bytes(), &prefix[..], mv(0, "G2", 0, 1, false), "Array"),
        (m.clone(), &[add_table("J1:K3", "Tq0")][..], mv(0, "J1", 3, 0, false), "Table"),
        (Fx::Thread.bytes(), &prefix[..], mv(0, "B2", 1, 0, false), "ThreadedComment"),
        (Fx::Thread.bytes(), &prefix[..], mv(0, "A2", 0, 1, false), "ThreadedComment into D"),
        (m.clone(), &prefix[..], mv(0, "H1", 3, 0, false), "MultiCellHyperlink"),
        (m.clone(), &prefix[..], mv(0, "C4", 1, 0, false), "PartialReference"),
        (m.clone(), &[][..], mv(0, "E3", 0, -4, true), "OffSheet"),
        (m.clone(), &prefix[..], mv(0, "A1:A2", 3, 0, false), "ImplicitIntersection"),
        (m.clone(), &prefix[..], mv(0, "A3", 0, 7, false), "AttributeRef"),
        // the sequential op's `OutOfOrder` (rows 2 before 1 on Sheet2): review M1
        (Fx::OutOfOrder.bytes(), &[][..], mv(1, "A1", 0, 1, false), "OutOfOrder"),
    ] {
        let want = |e: &Error| match e {
            Error::MoveRefused { reason } => format!("{reason:?}").starts_with(name.split(' ').next().unwrap()),
            Error::OutOfOrder(_) => name == "OutOfOrder",
            _ => false,
        };
        println!("{name}");
        // (a write to `A1` of the out-of-order fixture would refuse for the dependent on `Sheet2`)
        let later = if name == "OutOfOrder" { num("B5", 9.0) } else { num("A1", 9.0) };
        refused(&base, pre, op, later, want);
    }
}

/// #907: an inverted range is `InvalidArgument` on both sides, and the Journal records nothing.
#[test]
fn an_inverted_range_is_refused_and_changes_nothing() {
    let m = move_workbook();
    let at = |a1: &str| CellIndex::parse(a1).unwrap();
    for (first, last) in [("C3", "B3"), ("B3", "B2"), ("C3", "B2"), ("B6", "B2"), ("E2", "B2"), ("E6", "B2")] {
        for (rows, cols) in [(0, 3), (0, 0)] {
            let range = CellRange { first: at(first), last: at(last) };
            let bad = OpInput::ts_new(0, OpKind::MoveRange { range, rows, cols, translate: false });
            let mut seq = crate::Workbook::from_bytes(m.clone()).unwrap();
            let want = seq.worksheet_by_index(0).unwrap().move_range(range, rows, cols, false).unwrap_err();
            assert!(matches!(want, Error::InvalidArgument { .. }), "{want:?}");
            refused(&m, &[], bad.clone(), num("A1", 9.0), |e| matches!(e, Error::InvalidArgument { .. }));
            refused(&m, &[num("A1", 5.0)], bad, num("A1", 9.0), |e| matches!(e, Error::InvalidArgument { .. }));
        }
    }
}

#[test]
fn a_move_that_overlaps_a_merge_or_leaves_the_sheet_is_the_sequential_refusal() {
    // the Journal's refusal is the sequential one (oracle 1 compares discriminants; this names it)
    let mut seq = crate::Workbook::from_bytes(Fx::Oracle("A1:C5").bytes()).unwrap();
    let want = seq.worksheet_by_index(0).unwrap().move_range(CellRange::parse("B4").unwrap(), 0, 1, false).unwrap_err();
    let mut j = Journal::open(Fx::Oracle("A1:C5").bytes()).unwrap();
    let got = j.append(Api::Native, mv(0, "B4", 0, 1, false)).unwrap_err();
    assert!(matches!((&want, &got), (Error::MoveRefused { .. }, JournalError::Op(Error::MoveRefused { .. }))), "{want:?} / {got:?}");
}

// ---------------------------------------------------------------- the record and the epoch (§ 3 Commit)

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// The changed set is the positions of `S ∪ D` that have a cell before or after, and every cell whose
/// formula the move rewrote (here `E1`, the hand-off of `F4` and `Sheet2`'s two), and each has a content
/// mark; a move closes the epoch, so nothing is left open.
#[test]
fn the_changed_set_is_the_cells_of_s_and_d_and_the_rewritten_formulas() {
    let mut j = Journal::open(move_workbook()).unwrap();
    run_ops(&mut j, &[num("A1", 7.0)]);
    run_ops(&mut j, &[mv(0, "B2:C3", 0, 3, false)]);
    let seq = j.current_seq();
    let want = set(&["0!A1", "0!B2", "0!C2", "0!B3", "0!C3", "0!E2", "0!F2", "0!E3", "0!F3", "0!E1", "0!F4", "1!A1", "1!A2"]);
    assert_eq!(changed(&j), want);
    assert_eq!(j.open_snapshots(), 0, "the epoch is closed");
    for (k, c) in j.ts_carried() {
        if a1_of(&j, k) != "0!A1" {
            assert_eq!(c.ts_content_seq(), Some(seq), "{}: a content mark at the move", a1_of(&j, k));
        }
    }
    // the cells that are not formulas before were not formulas in the Base: only E2, F2, E3 and the rewritten ones were
    check_full(&move_workbook(), &[num("A1", 7.0), mv(0, "B2:C3", 0, 3, false)]);
}

/// A column move takes a snapshot of its cells, not of a million positions.
#[test]
fn a_whole_column_move_marks_only_its_cells() {
    let mut j = Journal::open(move_workbook()).unwrap();
    run_ops(&mut j, &[OpInput::ts_new(0, OpKind::MoveRange { range: CellRange::parse("B1:C1048576").unwrap(), rows: 0, cols: 3, translate: false })]);
    let got = changed(&j);
    assert!(got.contains("0!B2") && got.contains("0!B3") && got.contains("0!C2"), "{got:?}");
    assert!(got.len() < 40, "{} cells", got.len());
}

#[test]
fn a_zero_offset_leaves_no_trace() {
    let mut j = Journal::open(move_workbook()).unwrap();
    run_ops(&mut j, &[num("A1", 7.0)]);
    let (seq, len, bytes, epoch) = (j.current_seq(), j.log().len(), j.shadow().to_bytes().unwrap(), j.ts_epoch());
    run_ops(&mut j, &[mv(0, "B2:C3", 0, 0, false)]);
    assert_eq!((seq, len, bytes, epoch), (j.current_seq(), j.log().len(), j.shadow().to_bytes().unwrap(), j.ts_epoch()));
    // but its validation ran: an unknown sheet is still refused
    assert!(matches!(j.append(Api::Native, mv(7, "B2:C3", 0, 0, false)), Err(JournalError::Op(_))));
}

/// §6.1: the echoes of the cells of `S ∪ D` end at the move, and so does that of a session formula
/// the move rewrote; one it left alone keeps its echo.
#[test]
fn a_move_ends_the_echoes_of_s_and_d_and_of_the_formulas_it_rewrites() {
    let base = move_workbook();
    let ops = vec![num("B2", 99.0), num("E2", 98.0), formula("G6", "SUM(B2:C3)"), formula("G7", "A1+1"), num("A5", 3.0), mv(0, "B2:C3", 0, 3, false)];
    let mut j = Journal::open(base.clone()).unwrap();
    run_ops(&mut j, &ops);
    let seq = j.current_seq();
    let key = |a1: &str| j.field_key(0, at(a1), Field::Content);
    let keys: BTreeMap<&str, Key> = ["B2", "E2", "G6", "G7", "A5"].into_iter().map(|a| (a, key(a))).collect();
    let key = |a1: &str| keys[a1];
    assert!(j.echo(&key("B2")).unwrap().is_none(), "a cell of S");
    assert!(j.echo(&key("E2")).unwrap().is_none(), "a cell of D");
    assert!(j.echo(&key("G6")).unwrap().is_none(), "a session formula the move rewrote (`SUM(E2:F3)`)");
    assert!(j.echo(&key("G7")).unwrap().is_some(), "a formula it left alone");
    assert!(j.echo(&key("A5")).unwrap().is_some(), "a cell outside");
    assert_eq!(j.ts_echo_ends().get(&(key("B2"), 1)), Some(&seq));
    check_full(&base, &ops);
}

fn check_full(base: &[u8], ops: &[OpInput]) {
    let mut pair = Pair::new(base);
    for op in ops {
        pair.step(op.clone()).unwrap();
    }
    pair.finish_live();
    // replay: the shadow is the same after a rebuild
    let before = (pair.j.shadow().to_bytes().unwrap(), pair.j.ts_epoch());
    pair.j.rebuild().unwrap();
    assert!(before == (pair.j.shadow().to_bytes().unwrap(), pair.j.ts_epoch()), "replay differs");
}

/// Oracle 13 over a move: a second session after a save runs the same moves on the live Journal and on a
/// fresh open of the output, and they agree, refusals included.
#[test]
fn a_move_survives_a_save_and_the_next_session() {
    use super::oracle1::Step;
    let mut pair = Pair::new(&move_workbook());
    for op in [num("A1", 7.0), mv(0, "B2:C3", 0, 3, true), mv(0, "E2:F3", 0, -3, false)] {
        pair.step(op).unwrap();
    }
    let second = [mv(0, "A1:A3", 0, 5, false), mv(0, "F2:F4", 0, -1, true), mv(0, "B2", -9, 0, false), mv(1, "A1:A2", 1, 0, false)];
    let steps: Vec<Step> = second.into_iter().map(Step::Op).collect();
    super::bisim::bisimulate(&mut pair.j, &steps, None).unwrap();
}

/// Oracle 1 over a sweep of blocks and offsets on the fixture: each accepted or refused identically
/// on the sequential side and the Journal, with every predicate and the save.
#[test]
fn the_decision_table_sweep_meets_oracle_1() {
    let base = move_workbook();
    let (mut ok, mut refused) = (0, 0);
    for r in 0..6u32 {
        for c in 0..8u32 {
            for (h, w) in [(0u32, 0u32), (1, 2)] {
                for (k, (dr, dc)) in [(0, 1), (1, 0), (-1, 0), (1, -1)].into_iter().enumerate() {
                    let range = CellRange { first: CellIndex { row: r, col: c }, last: CellIndex { row: r + h, col: c + w } };
                    let mut pair = Pair::new(&base);
                    let input = OpInput::ts_new(0, OpKind::MoveRange { range, rows: dr, cols: dc, translate: k % 2 == 1 });
                    match pair.step(input) {
                        Ok(()) => ok += 1,
                        Err(_) => refused += 1,
                    }
                    pair.finish();
                }
            }
        }
    }
    println!("sweep: {ok} accepted, {refused} refused");
    assert!(ok > 150 && refused > 30, "{ok} accepted, {refused} refused");
}

/// Review m1: a formula the session wrote and wrote back is tracked with `differs == false`; a move
/// that rewrites it must still put it in the changed set (and mark it).
#[test]
fn a_rewritten_cell_the_session_wrote_back_is_in_the_changed_set() {
    let ops = [formula("E1", "B2"), formula("E1", "SUM(B2:C3)"), mv(0, "B2:C3", 0, 3, false)];
    let mut j = Journal::open(move_workbook()).unwrap();
    run_ops(&mut j, &ops);
    assert!(changed(&j).contains("0!E1"), "{:?}", changed(&j));
    check_full(&move_workbook(), &ops);
}

/// Review m3: what accepted moves rewrite (a name, a CF and a DV formula, a shared group's cells)
/// and the refusals the table draws, over the same sweep of blocks and offsets as the decision table.
/// It runs in PRs: it needs no Journal.
#[test]
fn the_sweep_rewrites_names_cf_dv_and_shared_groups_and_meets_every_refusal_the_fixture_can_draw() {
    let base = move_workbook();
    let mut n: BTreeMap<String, u32> = BTreeMap::new();
    for r in 0..8u32 {
        for c in 0..10u32 {
            for (h, w) in [(0u32, 0u32), (1, 2)] {
                for (k, (dr, dc)) in [(0, 1), (1, 0), (-1, 0), (1, -1), (0, 7)].into_iter().enumerate() {
                    let range = CellRange { first: CellIndex { row: r, col: c }, last: CellIndex { row: r + h, col: c + w } };
                    let mut wb = crate::Workbook::from_bytes(base.clone()).unwrap();
                    match wb.worksheet_by_index(0).unwrap().move_range(range, dr, dc, k % 2 == 1) {
                        Ok(report) => {
                            for l in &report.rewritten {
                                let kind = if l.location.starts_with("defined name") {
                                    "name"
                                } else if l.location == "formula" {
                                    "cf"
                                } else if l.location == "formula1" {
                                    "dv"
                                } else if l.part.ends_with("sheet1.xml") && l.location.starts_with('F') && l.location.ends_with(" formula") {
                                    "shared group"
                                } else {
                                    continue;
                                };
                                *n.entry(kind.to_owned()).or_default() += 1;
                            }
                        }
                        Err(Error::MoveRefused { reason }) => {
                            *n.entry(format!("{reason:?}").split('(').next().unwrap().to_owned()).or_default() += 1;
                        }
                        Err(e) => panic!("{e:?}"),
                    }
                }
            }
        }
    }
    println!("sweep: {n:?}");
    for arm in ["name", "cf", "dv", "shared group", "ImplicitIntersection", "AttributeRef", "PartialReference", "OutOfSheet", "Merge"] {
        // `Merge` is not on this fixture: its floor is the Oracle fixture's, in the generator test
        if arm != "Merge" {
            assert!(n.get(arm).copied().unwrap_or(0) >= 1, "{arm} never drawn: {n:?}");
        }
    }
}

/// Review m2: a fault inside a move is undone by replay: `Internal` at seq n+1, the Journal not broken
/// and equal to its never-failed twin, and the same move appended again takes the same seq.
#[cfg(feature = "fault-injection")]
#[test]
fn a_fault_in_a_move_is_undone_by_replay() {
    use crate::journal::replay::{feed, same, twin};
    use crate::workbook::ApplyStep;
    let base = move_workbook();
    let prefix = vec![num("A1", 2.0), formula("G6", "SUM(B2:C3)")];
    let mut reached = Vec::new();
    let steps = [ApplyStep::Registry, ApplyStep::StructuralRebuild, ApplyStep::Strip, ApplyStep::Registries, ApplyStep::Target, ApplyStep::Index];
    for (which, op) in [mv(0, "B2:C3", 0, 3, false), mv(0, "B2:C3", 0, 3, true), mv(0, "F2:F4", 0, 1, false)].into_iter().enumerate() {
        for step in steps {
            let mut j = Journal::open(base.clone()).unwrap();
            let ok = feed(&mut j, &prefix);
            let n = ok.len() as u64;
            j.shadow_mut().inject_apply_failure(step);
            let Err(JournalError::Internal { seq, .. }) = j.append(Api::Native, op.clone()) else { continue };
            reached.push((which, step));
            assert_eq!(seq, n + 1, "{op:?} at {step:?}");
            assert!(!j.ts_broken(), "{op:?} at {step:?}");
            let mut t = twin(&base, &ok);
            same(&mut j, &mut t);
            assert_eq!(j.append(Api::Native, op.clone()).unwrap(), n + 1, "{op:?} at {step:?}");
            t.append(Api::Native, op.clone()).unwrap();
            same(&mut j, &mut t);
            assert!(j.shadow().to_bytes().unwrap() == t.shadow().to_bytes().unwrap(), "{op:?} at {step:?}");
        }
    }
    println!("faults reached: {reached:?}");
    for which in 0..3 {
        assert!(reached.iter().any(|&(w, _)| w == which), "no fault reached move {which}: {reached:?}");
    }
}

/// #944 round 1 M1: Sheet2!A1 is a Base array (`A1:C1`, no result cells, `dimension` A1:A2) that a move
/// rewrites without the session writing it; neither the Journal nor a copy of the sheet widens
/// `dimension` to its corner, as the sequential path does not.
fn base_array_workbook() -> Vec<u8> {
    let bytes = move_workbook();
    super::fixed::rezip_replace(
        &bytes,
        "xl/worksheets/sheet2.xml",
        r#"<c r="A1"><f>Sheet1!B2+Sheet1!C3</f><v>50</v></c>"#,
        r#"<c r="A1"><f t="array" ref="A1:C1">Sheet1!B2+1</f><v>11</v></c>"#,
    )
}

#[test]
fn a_move_rewriting_a_base_array_leaves_its_dimension_alone() {
    let mut pair = Pair::new(&base_array_workbook());
    pair.step(mv(0, "B2:C3", 0, 3, false)).unwrap();
    pair.finish();
}

#[test]
fn a_copy_of_a_sheet_whose_base_array_a_move_rewrote_leaves_its_dimension_alone() {
    let mut pair = Pair::new(&base_array_workbook());
    pair.step(mv(0, "B2:C3", 0, 3, false)).unwrap();
    let copy = crate::lib_journal::op::SheetCall::Copy { source: 1, new_name: "Cb".into(), position: 2 };
    pair.step(OpInput::ts_new(0, OpKind::Sheet(copy))).unwrap();
    pair.finish();
}

/// #944 (main run 53114092264, seed 282a563b): a copy of a sheet a `move_range` wrote on has the
/// source's extent, not the Base's grown by the copy's own changed set.
#[test]
fn a_copy_of_a_moved_sheet_is_bounded_by_the_source_extent() {
    use crate::lib_journal::op::SheetCall;
    let mut pair = Pair::new(&super::fixtures::oracle_workbook("A1:C2"));
    let copy = |source: usize, name: &str, position: usize| OpInput::ts_new(0, OpKind::Sheet(SheetCall::Copy { source, new_name: name.into(), position }));
    pair.step(copy(1, "Cb", 2)).unwrap();
    pair.step(OpInput::ts_new(2, OpKind::Cell { at: crate::CellIndex { row: 0, col: 0 }, call: crate::lib_journal::op::CellCall::Formula("1+1".into()) })).unwrap();
    pair.step(mv(0, "B1:B1", 3, 2, false)).unwrap();
    pair.step(copy(0, "Cp", 0)).unwrap();
    pair.finish();
}

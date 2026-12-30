//! The first save's `sst` activation (ADR-0024, "the save's `sst` activation takes the open's
//! counts"): R4 activates an inactive string registry, which counted the `t="s"` cells by reading
//! and scanning every census sheet. It now takes the count the open's (or a reopen's) style scan
//! read of each sheet whose text is still the Base's, and the count of an edited tree from its
//! edits. In tests every such activation is compared with one that reads every sheet
//! (`VERIFY_SST_SCAN`); the tests below also turn that off and compare directly.

use super::fixtures::{custom_styles, package, plain};
use super::*;
use crate::lib_journal::ids::{Axis, StepKind};
use crate::mutant_hooks::{Guard, Hook};
use crate::registry::strings::{SST_SCAN_HITS, SharedStrings, VERIFY_SST_SCAN};

/// `Sheet1`: `t="s"` cells on every row, one spelled `t=" s "`, one `t="&#115;"`. `Sheet2`:
/// `t="s"` cells, an SML `c` under its own prefix declaration (a removal of its row cannot be
/// read without a reader) and a foreign `c` with `t="s"` (the scan counts SML `c` only).
fn base() -> Vec<u8> {
    let row = |r: u32, t: &str| format!(r#"<row r="{r}"><c r="A{r}" t="{t}"><v>{}</v></c><c r="B{r}"><v>{r}</v></c><c r="C{r}" t="s"><v>0</v></c></row>"#, r % 2);
    let mut s1 = String::from("<sheetData>");
    for r in 1..=8 {
        s1 += &row(r, match r {
            3 => " s ",
            4 => "&#115;",
            5 => "n",
            _ => "s",
        });
    }
    s1 += "</sheetData>";
    let s2 = format!(
        r#"<sheetData><row r="1"><c r="A1" t="s"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2"><c r="A2" t="s"><v>0</v></c></row><row r="3"><x:c xmlns:x="{}" r="A3" t="s"><x:v>1</x:v></x:c></row></sheetData><extLst><ext uri="x" xmlns:y="urn:y"><y:c t="s"/></ext></extLst>"#,
        crate::SML_NS
    );
    package(&[("Sheet1", s1), ("Sheet2", s2)], &[plain("x"), plain("y")], None, &custom_styles(false))
}

fn on(sheet: usize, row: u32, col: u32, call: CellCall) -> OpInput {
    OpInput::ts_new(sheet, OpKind::Cell { at: CellIndex { row, col }, call })
}

fn rows(sheet: usize, kind: StepKind, at: u32, count: u32) -> OpInput {
    OpInput::ts_new(sheet, OpKind::Structural { axis: Axis::Row, kind, at, count })
}

/// Each op, then the activation with the open's counts against one that reads every sheet
/// (verification off): the same registry; `taken` sheets took their count without a read.
fn ops() -> Vec<(OpInput, u64)> {
    vec![
        // every row re-rendered (`r` moves): the tags spelled `t=" s "` and `t="&#115;"` too
        (rows(0, StepKind::Insert, 0, 2), 2),
        // a `t="s"` cell made a number: its old tag is no longer written
        (on(0, 2, 0, CellCall::Number(1.0)), 2),
        (on(1, 0, 0, CellCall::Number(1.0)), 2),
        // the cells spelled `t=" s "` and `t="&#115;"`
        (on(0, 4, 0, CellCall::Number(1.0)), 2),
        (on(0, 5, 0, CellCall::Bool(true)), 2),
        // a number made a string cell (the registry is then active: the check below activates
        // a fresh one all the same)
        (on(0, 6, 0, CellCall::String("z".into())), 2),
        // a whole row removed (a gap of `sheetData`)
        (rows(0, StepKind::Delete, 3, 1), 2),
        // the row of the prefixed `c`: the removed text declares a prefix, so the sheet is read
        (rows(1, StepKind::Delete, 2, 1), 1),
    ]
}

fn dump(r: crate::error::Result<Option<SharedStrings>>) -> Option<String> {
    r.unwrap().map(|s| s.lookup_dump())
}

/// The count from the edits equals a scan of the serialized sheet after each op, and is taken.
#[test]
fn the_count_from_the_edits_equals_a_whole_scan() {
    VERIFY_SST_SCAN.set(false);
    let mut j = Journal::open(base()).unwrap();
    assert!(!j.ts_shadow().ts_text_memo().is_empty(), "the open's counts");
    for (i, (op, taken)) in ops().into_iter().enumerate() {
        j.append(Api::Native, op).unwrap_or_else(|e| panic!("{i}: {e:?}"));
        let hits = SST_SCAN_HITS.get();
        let with = dump(SharedStrings::activate_with(&mut j.ts_shadow_mut(), true));
        assert_eq!(SST_SCAN_HITS.get() - hits, taken, "op {i}");
        assert_eq!(with, dump(SharedStrings::activate(&mut j.ts_shadow_mut())), "op {i}");
    }
    VERIFY_SST_SCAN.set(true);
}

/// Sessions of saves, with the verification on: the output equals sessions without the counts,
/// the saves took them, and a save keeps none (its registry stays active).
#[test]
fn saves_with_the_open_counts_equal_saves_without_them() {
    {
        let run = |counts: bool| {
            let mut j = Journal::open(base()).unwrap();
            let hits = SST_SCAN_HITS.get();
            let mut out = Vec::new();
            for (op, _) in ops() {
                if !counts {
                    j.ts_shadow_mut().ts_text_memo_mut().clear();
                }
                j.append(Api::Native, op).unwrap();
                out.push(j.save().unwrap());
                // a rebase keeps the output's entries only (ADR-0032 §3)
                assert!(j.ts_shadow().ts_text_memo().archives().iter().all(|&a| a == j.ts_shadow().ts_pkg().archive_id()));
                let kept = j.ts_shadow().ts_registries().ts_strings().as_ref().map(SharedStrings::lookup_dump);
                assert_eq!(kept, dump(SharedStrings::activate(&mut j.ts_shadow_mut())), "the kept registry");
            }
            (out, SST_SCAN_HITS.get() - hits)
        };
        let (with, hits) = run(true);
        let (without, none) = run(false);
        assert!(with == without, "the counts change the output");
        assert_eq!(none, 0);
        assert!(hits > 0, "the counts were never taken");
    }
}

/// A failed save keeps the counts (`Err` => byte-identical Base; ADR-0032 §3: they describe the
/// Base's texts still); the next save takes them and writes what a session without the failure
/// writes.
#[test]
#[cfg(feature = "fault-injection")]
fn a_failed_save_keeps_the_counts() {
    use crate::lib_journal::commit::SaveStep;
    let session = |fail: bool| {
        let mut j = Journal::open(base()).unwrap();
        j.append(Api::Native, on(0, 0, 0, CellCall::Number(1.0))).unwrap();
        if fail {
            let before = j.base().clone();
            *j.ts_save_fault_mut() = Some((SaveStep::Serialize, false));
            assert!(j.save().is_err());
            assert!(j.base() == &before, "Err => byte-identical");
            assert!(!j.ts_shadow().ts_text_memo().is_empty());
        }
        let hits = SST_SCAN_HITS.get();
        let out = j.save().unwrap();
        (out, SST_SCAN_HITS.get() - hits)
    };
    let (failed, after_failure) = session(true);
    let (clean, hits) = session(false);
    assert!(failed == clean);
    assert!(after_failure > 0);
    assert!(hits > 0);
}

/// The mutants, each killed by the direct comparison (verification off): the open's count taken
/// for an edited sheet, and the count from the edits without what they removed.
#[test]
fn mutant_sst_scan_reused_for_an_edited_sheet_is_killed() {
    killed(Hook::SstScanReusesEdited);
}

#[test]
fn mutant_sst_delta_ignoring_removed_text_is_killed() {
    killed(Hook::SstDeltaIgnoresRemoved);
}

fn killed(hook: Hook) {
    VERIFY_SST_SCAN.set(false);
    let mut j = Journal::open(base()).unwrap();
    j.append(Api::Native, on(0, 0, 0, CellCall::Number(1.0))).unwrap();
    let with = {
        let _g = Guard::set(hook);
        dump(SharedStrings::activate_with(&mut j.ts_shadow_mut(), true))
    };
    assert_ne!(with, dump(SharedStrings::activate(&mut j.ts_shadow_mut())), "{hook:?} survives");
    VERIFY_SST_SCAN.set(true);
}

/// PR #616 m1: the guards that make the count from the edits fall back (read the sheet), each
/// with an edit that needs it. `Sheet1` holds a row with a namespace declaration, a row in
/// another default namespace (not SML, its `c` does not count) and an `ext`
/// that redeclares the default namespace (its `c` is not SML); `Sheet2` a cell with `t="s"` and a prefixed `q:t="s"` (the scan reads
/// the unprefixed `t` only).
fn guarded_base() -> Vec<u8> {
    let s1 = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row><row r="2" xmlns:p="urn:p"><c r="A2" t="s"><v>1</v></c></row><row r="3" xmlns="urn:o"><c t="s"/></row></sheetData><extLst><ext uri="u" xmlns="urn:o"><c t="s"/></ext></extLst>"#;
    let s2 = r#"<sheetData><row r="1" xmlns:q="urn:q"><c r="A1" t="s" q:t="s"><v>0</v></c><c r="B1" q:t="s"><v>1</v></c></row></sheetData>"#;
    package(&[("Sheet1", s1.into()), ("Sheet2", s2.into())], &[plain("x"), plain("y")], None, &custom_styles(false))
}

/// `edit`, then the activation with the open's counts (verification off) equals one that reads
/// every sheet, and took `taken` sheets without a read.
fn guarded(edit: impl FnOnce(&mut Journal), taken: u64) {
    VERIFY_SST_SCAN.set(false);
    let mut j = Journal::open(guarded_base()).unwrap();
    edit(&mut j);
    let hits = SST_SCAN_HITS.get();
    let with = dump(SharedStrings::activate_with(&mut j.ts_shadow_mut(), true));
    let took = SST_SCAN_HITS.get() - hits;
    // the values first: a guard's mutant shows as a wrong count, not only as a sheet taken
    assert_eq!(with, dump(SharedStrings::activate(&mut j.ts_shadow_mut())));
    assert_eq!(took, taken);
    VERIFY_SST_SCAN.set(true);
}

/// The first row (its `t="s"` cell) copied to the end of `sheetData` while it stays: a span
/// written twice, out of source order (the `r.start < at` check of `keep`). A row, not a `c`:
/// the same edit with the first `c` copied still fell back without that check.
#[test]
fn a_copied_row_falls_back() {
    guarded(
        |j| {
            let doc = j.ts_shadow_mut().ts_pkg_mut().xml_part_mut("xl/worksheets/sheet1.xml").unwrap();
            let row = doc.root().children()[0].as_element().unwrap().children()[0].as_element().unwrap().clone();
            assert!(doc.insert_element_at(&[0], 2, row));
        },
        1,
    );
}

/// The removal of a row that declares a namespace: what it bound only a reader can tell (the
/// `xmlns` check of the removed text).
#[test]
fn a_removed_namespace_declaration_falls_back() {
    guarded(
        |j| {
            let doc = j.ts_shadow_mut().ts_pkg_mut().xml_part_mut("xl/worksheets/sheet1.xml").unwrap();
            assert!(doc.remove_element_at(&[0, 1], |_, _| false).is_some());
        },
        1,
    );
}

/// The removal of a `row` that redeclares the default namespace (`xmlns="urn:o"`): its `c` is not
/// SML, which only a reader can tell; without the fallback the count would subtract it (PR #733
/// round 2 m1).
#[test]
fn a_removed_default_namespace_declaration_falls_back() {
    guarded(
        |j| {
            let doc = j.ts_shadow_mut().ts_pkg_mut().xml_part_mut("xl/worksheets/sheet1.xml").unwrap();
            assert!(doc.remove_element_at(&[0, 2], |_, _| false).is_some());
        },
        1,
    );
}

/// The removal of an `ext` that declares `xmlns="urn:o"`: off `sheetData/row` no `c` counts
/// (#721), so the count needs no reader and both sheets are taken.
#[test]
fn a_removed_declaration_off_the_rows_is_taken() {
    guarded(
        |j| {
            let doc = j.ts_shadow_mut().ts_pkg_mut().xml_part_mut("xl/worksheets/sheet1.xml").unwrap();
            assert!(doc.remove_element_at(&[1, 0], |_, _| false).is_some());
        },
        2,
    );
}

/// The cell with `t="s" q:t="s"` made a number: its old tag counts the unprefixed `t` only.
#[test]
fn a_prefixed_t_in_an_old_tag_is_not_counted() {
    guarded(
        |j| {
            j.append(Api::Native, on(1, 0, 0, CellCall::Number(1.0))).unwrap();
        },
        2,
    );
}

/// A string write's activation (`Workbook::shared_strings_active`) takes the counts too: after
/// the open, after a structural op (which drops the registry), in a replay (the fresh shadow keeps
/// the Base's counts), and after a save (the output's counts, ADR-0032 §3). With the verification on, and with the output of every save equal to a session
/// whose shadow never held counts.
#[test]
fn a_string_write_takes_the_open_counts() {
    type Step = Box<dyn Fn(&mut Journal)>;
    {
        for text in ["new", "y"] {
            let write = move |r: u32| -> Step { Box::new(move |j| {
                j.append(Api::Native, on(0, r, 0, CellCall::String(text.into()))).unwrap();
            }) };
            let op = |op: OpInput| -> Step { Box::new(move |j| {
                j.append(Api::Native, op.clone()).unwrap();
            }) };
            let steps: Vec<Step> = vec![
                write(0),
                op(rows(0, StepKind::Insert, 0, 1)),
                write(1),
                // the replay re-applies the three ops above: two activations
                Box::new(|j| j.rebuild().unwrap()),
                op(rows(1, StepKind::Delete, 0, 1)),
                write(2),
                Box::new(|j| {
                    let at = j.current_seq() - 2;
                    j.truncate(at).unwrap()
                }),
                write(3),
            ];
            let run = |counts: bool| {
                let mut j = Journal::open(base()).unwrap();
                let mut hits = Vec::new();
                let mut out = Vec::new();
                for _ in 0..2 {
                    for s in &steps {
                        if !counts {
                            j.ts_shadow_mut().ts_text_memo_mut().clear();
                        }
                        let h = SST_SCAN_HITS.get();
                        s(&mut j);
                        hits.push(SST_SCAN_HITS.get() - h);
                    }
                    out.push(j.save().unwrap());
                }
                (out, hits)
            };
            let (with, hits) = run(true);
            let (without, none) = run(false);
            assert!(with == without, "{text:?}: the counts change the output");
            assert!(none.iter().all(|&n| n == 0), "{text:?}: {none:?}");
            // sheets that took their count, per step ("y" is the value `A1` already holds, which
            // R1 skips: the registry it activated does not outlive the insert); after a `Rebase`
            // save the memo holds the counts of the sheets the save did not re-render (ADR-0032
            // §3; a re-rendered sheet's count is not carried, G2 note), which the activations after
            // the structural ops take
            let first = if text == "y" { [2, 0, 2, 4, 0, 0, 4, 0] } else { [2, 0, 0, 2, 0, 0, 2, 0] };
            let second = [0, 0, 0, 1, 0, 0, 1, 0];
            assert_eq!(hits, [first, second].concat(), "{text:?}");
        }
    }
}

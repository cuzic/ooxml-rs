//! The style scan memo (ADR-0024, "the save's style refresh reads only re-rendered parts"):
//! a save's `refresh_styles_registry` takes the scan of every part whose text is still the
//! Base's from what the last save read, and reads the rest. Every activation that used the
//! memo is compared with a whole scan in tests (`VERIFY_SCAN_MEMO`); the mutants below turn
//! that comparison off and check the kept registry against a whole scan here.

use super::fixtures::{custom_styles, package, plain};
use super::*;
use crate::journal::SavePolicy;
use crate::journal::commit::SaveMutant;
use crate::registry::styles::{SCAN_MEMO_HITS, Styles, VERIFY_SCAN_MEMO};

fn base() -> Vec<u8> {
    let sheet = |v: u32| format!(r#"<sheetData><row r="1"><c r="A1"><v>{v}</v></c><c r="B1" s="1"><v>2</v></c></row></sheetData>"#);
    package(&[("Sheet1", sheet(1)), ("Sheet2", sheet(5))], &[plain("x")], None, &custom_styles(false))
}

fn on(sheet: usize, row: u32, col: u32, call: CellCall) -> OpInput {
    OpInput { sheet, kind: OpKind::Cell { at: CellIndex { row, col }, call } }
}

fn put(j: &mut Journal, op: OpInput) {
    j.append(Api::Native, op).unwrap_or_else(|e| panic!("{e:?}"));
}

/// The shadow's style registry against a whole scan of the shadow (under `Rebase` the registry
/// the save refreshed is kept).
fn registry_is_a_whole_scan(j: &mut Journal) -> bool {
    let kept = j.shadow.registries.styles.as_ref().map(Styles::dump);
    let fresh = Styles::activate(&mut j.shadow).ok().map(|s| s.dump());
    kept == fresh
}

/// A session of saves in both policies: with the memo on (the default verification compares
/// each activation that used it with a whole scan), the bytes equal a session without the memo,
/// and the memo is taken for the parts the session left alone.
#[test]
fn saves_with_the_scan_memo_equal_saves_without_it() {
    for policy in [SavePolicy::Rebase, SavePolicy::Reopen] {
        let run = |memo: bool| {
            let mut j = Journal::open(base()).unwrap();
            j.set_save_policy(policy);
            let mut out = Vec::new();
            let hits = SCAN_MEMO_HITS.get();
            put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
            out.push(j.save().unwrap());
            for (sheet, call) in [
                (0, CellCall::Fill(red())),
                (1, CellCall::Number(9.0)),
                (1, CellCall::String("numFmtId=\"900\" dxfId=\"7\"".into())),
                (0, CellCall::Font(italic())),
            ] {
                if !memo {
                    j.style_scan = None;
                }
                put(&mut j, on(sheet, 2, 1, call));
                out.push(j.save().unwrap());
                assert!(registry_is_a_whole_scan(&mut j) || policy == SavePolicy::Reopen, "{policy:?}");
            }
            (out, SCAN_MEMO_HITS.get() - hits)
        };
        let (with, hits) = run(true);
        let (without, none) = run(false);
        assert!(with == without, "{policy:?}: the memo changes the output");
        assert_eq!(none, 0, "{policy:?}");
        assert!(hits > 0, "{policy:?}: the memo was never taken");
    }
}

/// A failed save leaves no memo: the next save reads every part.
#[test]
#[cfg(feature = "fault-injection")]
fn a_failed_save_leaves_no_scan_memo() {
    use crate::journal::commit::SaveStep;
    let mut j = Journal::open(base()).unwrap();
    put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
    j.save().unwrap();
    assert!(j.style_scan.is_some());
    put(&mut j, on(0, 1, 0, CellCall::Fill(red())));
    let before = j.base().clone();
    j.save_fault = Some((SaveStep::Serialize, false));
    assert!(j.save().is_err());
    assert!(j.base() == &before, "Err => byte-identical");
    assert!(j.style_scan.is_none());
}

/// The session the mutants are run in (`Rebase`): a styled `Sheet1` saved, then `mid` (which
/// may fail a save and leave `Sheet1` as the Base has it), then a last save; whether every
/// registry the saves kept equals a whole scan.
fn kept_registries_are_whole_scans(mutant: Option<SaveMutant>, fail_one: bool) -> bool {
    let verify = VERIFY_SCAN_MEMO.replace(false);
    let mut j = Journal::open(base()).unwrap();
    j.mutant = mutant;
    let mut ok = true;
    put(&mut j, on(0, 0, 0, CellCall::Font(bold())));
    j.save().unwrap();
    ok &= registry_is_a_whole_scan(&mut j);
    // a new `xf` on `Sheet1`: its largest `s` goes up
    put(&mut j, on(0, 1, 0, CellCall::Fill(red())));
    if fail_one {
        #[cfg(feature = "fault-injection")]
        {
            j.save_fault = Some((crate::journal::commit::SaveStep::Serialize, false));
            assert!(j.save().is_err());
            // back to the Base: `Sheet1` reads the Base's text again
            let mark = j.commit_mark;
            j.truncate(mark).unwrap();
        }
        put(&mut j, on(1, 3, 0, CellCall::Number(3.0)));
    }
    j.save().unwrap();
    ok &= registry_is_a_whole_scan(&mut j);
    VERIFY_SCAN_MEMO.set(verify);
    ok
}

#[test]
fn the_session_keeps_whole_scans() {
    assert!(kept_registries_are_whole_scans(None, false));
    #[cfg(feature = "fault-injection")]
    assert!(kept_registries_are_whole_scans(None, true));
}

/// Mutant: the memo is taken for an edited part (the restyled `Sheet1`).
#[test]
fn mutant_scan_memo_for_an_edited_part_is_killed() {
    let _g = crate::mutant_hooks::Guard::set(crate::mutant_hooks::Hook::StyleScanReusesEdited);
    assert!(!kept_registries_are_whole_scans(None, false));
}

/// Mutant: a failed save leaves the memo of the output it did not publish; after a truncate
/// `Sheet1` reads the Base's text, which the memo does not describe.
#[test]
#[cfg(feature = "fault-injection")]
fn mutant_scan_memo_kept_after_a_failed_save_is_killed() {
    assert!(!kept_registries_are_whole_scans(Some(SaveMutant::KeepScanMemoOnError), true));
}

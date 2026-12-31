//! ADR-0029 R2: a save the core declines, or whose rebase fails, fails (§1, outcome 3).
//! `Err` => byte-identical: the Base and the log are unchanged, `recover` replays the log
//! onto the **old** Base (the shadow equals a fresh Journal on the Base that runs the same
//! ops), and a retry once the cause is gone saves the reference bytes. The error is the one
//! a reopen of the output reports first (§4): the metadata open of the declined output.

use super::commit::{open, run_ops, saved};
use super::fixtures::oracle_workbook;
use super::rebase::{check_shadow, chart_drawing_base, force_full, full_outcomes, same_as_fresh};
use super::*;
use crate::lib_journal::JournalError;
use crate::lib_journal::commit::{SERIALIZED, SaveMutant};
use crate::lib_journal::op::BarrierCall;
use crate::lib_journal::replay::{SHADOW_MAX_PACKAGE_BYTES, SHADOW_MAX_PART_BYTES};
use ooxml_core::Error as Core;

const STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument";

fn base() -> Vec<u8> {
    oracle_workbook("A1:C5")
}

/// The sum of the declared sizes of `bytes`' zip entries.
fn declared(bytes: &[u8]) -> u64 {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..z.len()).map(|i| z.by_index_raw(i).unwrap().size()).sum()
}

/// The declared size of `name` in `bytes`, if it is there.
fn entry_size(bytes: &[u8], name: &str) -> Option<u64> {
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name(name).ok().map(|f| f.size())
}

/// Sets the shadows' limits until dropped (`open_shadow` bakes them into every shadow,
/// the replay's included).
struct Limits;

fn limits(part: Option<u64>, package: Option<u64>) -> Limits {
    SHADOW_MAX_PART_BYTES.set(part);
    SHADOW_MAX_PACKAGE_BYTES.set(package);
    Limits
}

impl Drop for Limits {
    fn drop(&mut self) {
        SHADOW_MAX_PART_BYTES.set(None);
        SHADOW_MAX_PACKAGE_BYTES.set(None);
    }
}

/// The `source` of a failed save.
fn source(r: Result<Vec<u8>, JournalError>) -> crate::Error {
    match r {
        Err(JournalError::Internal { source, .. }) => source,
        other => panic!("not a failed save: {:?}", other.map(|b| b.len())),
    }
}

/// Round 2 m1: the error of the metadata open of the output the save serialized (and
/// declined), with the shadow's `ParseOptions`; the save's `source` must be this, field
/// for field.
fn metadata_error(j: &Journal) -> String {
    let out = SERIALIZED.take().expect("the save serialized an output");
    let Err(e) = ooxml_core::Package::from_bytes_with(out, j.shadow().ts_pkg().parse_options()) else { panic!("the metadata open refuses the output") };
    format!("{:?}", crate::Error::Core(e))
}

/// The checks after a failed save: the Base is byte-identical, the log is the same, and the
/// shadow `recover` rebuilt reads as a fresh Journal on the Base running the same ops (oracle
/// 13's comparison; the retries below compare the next outputs).
fn unchanged(j: &mut Journal, base: &[u8], ops: &[OpInput], log: usize, when: &str) {
    assert!(**j.base() == *base, "{when}: the Base changed");
    assert_eq!(j.log().len(), log, "{when}: the log changed");
    assert_eq!(j.commit_mark(), 0, "{when}: the commit mark moved");
    assert!(j.ts_stale().is_none() && !j.ts_broken(), "{when}: the Journal is not settled");
    let mut twin = open(base, None);
    run_ops(&mut twin, ops);
    super::bisim::compare(j, &mut twin, when).unwrap();
}

/// Ops that grow the shared strings (and so the output) by about `n` × 200 bytes.
fn long_strings(n: u32) -> Vec<OpInput> {
    (0..n).map(|i| on(0, 20 + i, 0, CellCall::String(format!("{i:04}{}", "x".repeat(200))))).collect()
}

fn on(sheet: usize, row: u32, col: u32, call: CellCall) -> OpInput {
    OpInput::ts_new(sheet, OpKind::Cell { at: crate::reference::CellIndex { row, col }, call })
}

// ---- the core's declines ----

/// `PackageTooLarge`: the session grows the output past the shadow's `max_package_bytes`.
fn package_too_large_case(m: Option<SaveMutant>) {
    let base = base();
    let limit = declared(&base) + 5_000;
    let ops = long_strings(60);
    let reference = saved(&base, &ops, None);
    {
        let _l = limits(None, Some(limit));
        let mut j = open(&base, m);
        run_ops(&mut j, &ops);
        let log = j.log().len();
        let e = source(j.save());
        std::assert_matches!(&e, crate::Error::Core(Core::PackageTooLarge { size, limit: l }) if *l == limit && *size > limit);
        assert_eq!(format!("{e:?}"), metadata_error(&j), "the error of a reopen of the declined output");
        unchanged(&mut j, &base, &ops, log, "PackageTooLarge");
        // the hook is still set: a retry fails the same way and changes nothing
        let again = source(j.save());
        assert_eq!(format!("{again:?}"), format!("{e:?}"));
        assert!(**j.base() == *base);
        // and a truncate to the mark saves the Base
        j.truncate(j.commit_mark()).unwrap();
        assert!(j.save().unwrap() == base);
    }
    // without the hook a new Journal on the same Base saves the reference bytes
    let mut j = open(&base, None);
    run_ops(&mut j, &ops);
    assert!(j.save().unwrap() == reference);
}

#[test]
fn a_save_over_max_package_bytes_fails_and_changes_nothing() {
    package_too_large_case(None);
}

/// The second mutant of §6 R2: the metadata open is skipped, every decline reports `Malformed`.
#[test]
fn mutant_decline_without_the_metadata_open_is_killed() {
    let r = std::panic::catch_unwind(|| package_too_large_case(Some(SaveMutant::DeclineWithoutMetadataOpen)));
    assert!(r.is_err(), "DeclineWithoutMetadataOpen survived the PackageTooLarge case");
    let r = std::panic::catch_unwind(|| strict_case(Some(SaveMutant::DeclineWithoutMetadataOpen)));
    assert!(r.is_err(), "DeclineWithoutMetadataOpen survived the Strict case");
}

/// The first mutant of §6 R2: a decline returns `Ok` and keeps the old shadow.
#[test]
fn mutant_decline_keeps_the_shadow_is_killed() {
    let r = std::panic::catch_unwind(|| package_too_large_case(Some(SaveMutant::DeclineKeepsShadow)));
    assert!(r.is_err(), "DeclineKeepsShadow survived the PackageTooLarge case");
}

/// Makes the package relationships Strict (no public op writes one, #532 round 2 m1).
fn make_strict(j: &mut Journal) {
    let rels = String::from_utf8(j.shadow().ts_pkg().read_part("_rels/.rels").unwrap()).unwrap();
    let strict = rels.replace("http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument", STRICT);
    assert_ne!(rels, strict);
    j.shadow_mut().ts_pkg_mut().set_part("_rels/.rels", strict).unwrap();
}

/// `StrictPackage` (the former `a_strict_package_relationship_declines_the_rebase_and_the_reopen_refuses`,
/// made single-path): the source is `StrictNotSupported` with the injected type; the
/// injection is outside the log, so the replay drops it and the retry saves the reference.
fn strict_case(m: Option<SaveMutant>) {
    let base = base();
    let ops = [num("A1", 6.0)];
    let reference = saved(&base, &ops, None);
    let mut j = open(&base, m);
    run_ops(&mut j, &ops);
    make_strict(&mut j);
    assert!(j.shadow().to_bytes_rebasable().unwrap().1.is_err(), "the core declines");
    let log = j.log().len();
    let e = source(j.save());
    std::assert_matches!(&e, crate::Error::Core(Core::StrictNotSupported(t)) if t == STRICT);
    assert_eq!(format!("{e:?}"), metadata_error(&j), "the error of a reopen of the declined output");
    unchanged(&mut j, &base, &ops, log, "StrictPackage");
    assert!(j.save().unwrap() == reference, "a retry gives the reference bytes");
}

#[test]
fn a_strict_package_relationship_fails_the_save_and_changes_nothing() {
    strict_case(None);
}

/// A Base whose sheet has one short note: its comments part is not read at open.
fn note_base() -> Vec<u8> {
    let mut j = open(&base(), None);
    run_ops(&mut j, &[super::barrier2::cell_call("A1", BarrierCall::AddNote(crate::Note::new("n").author("Ana")))]);
    j.save().unwrap()
}

/// `PartTooLarge` on a part the save writes: the comments part, at or below the lowered limit
/// in the Base (so the op that parses it passes), grown above it by the session.
#[test]
fn a_save_that_grows_a_written_part_past_max_part_bytes_fails_and_changes_nothing() {
    let base = note_base();
    let largest = {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&base)).unwrap();
        (0..z.len()).map(|i| z.by_index_raw(i).unwrap().size()).max().unwrap()
    };
    let limit = largest + 100;
    let ops: Vec<OpInput> = (0..60)
        .map(|i| super::barrier2::cell_call(&format!("B{}", i + 2), BarrierCall::AddNote(crate::Note::new("y".repeat(300)).author("Ana"))))
        .collect();
    let reference = saved(&base, &ops, None);
    {
        let _l = limits(Some(limit), None);
        let mut j = open(&base, None);
        run_ops(&mut j, &ops);
        let log = j.log().len();
        let r = j.save();
        let out = SERIALIZED.take().expect("serialized");
        let e = source(r);
        let crate::Error::Core(Core::PartTooLarge { part, limit: l }) = &e else { panic!("{e:?}") };
        assert_eq!(*l, limit);
        assert!(entry_size(&out, part).is_some_and(|n| n > limit), "{part} is a written part above the limit");
        assert!(entry_size(&base, part).is_none_or(|n| n <= limit), "{part} is within the limit in the Base");
        unchanged(&mut j, &base, &ops, log, "PartTooLarge");
        let again = source(j.save());
        assert_eq!(format!("{again:?}"), format!("{e:?}"), "a retry with the hook set fails the same way");
        assert!(**j.base() == *base);
    }
    let mut j = open(&base, None);
    run_ops(&mut j, &ops);
    assert!(j.save().unwrap() == reference);
}

/// Round 2 M1: a part copied from the Base above the limit (a media part no open reads) is
/// not refused; the output's copy is the Base's, and the output opens under the same limit.
#[test]
fn a_copied_part_over_max_part_bytes_still_saves() {
    let media = "xl/media/image1.png";
    let base = {
        let mut png = super::barrier2::png();
        png.extend(std::iter::repeat_n(0u8, 50_000));
        let mut j = open(&base(), None);
        let anchor = crate::Anchor::one_cell(crate::Marker::from(at("E2")), crate::Size::Natural);
        run_ops(&mut j, &[super::barrier2::on(0, BarrierCall::InsertImage(anchor, crate::Image::from_bytes(png).unwrap()))]);
        j.save().unwrap()
    };
    let size = entry_size(&base, media).expect("the media part");
    let limit = 20_000;
    assert!(size > limit);
    let _l = limits(Some(limit), None);
    let mut j = open(&base, None);
    run_ops(&mut j, &[num("A1", 6.0)]);
    let out = j.save().unwrap();
    let read = |b: &[u8]| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut z.by_name(media).unwrap(), &mut v).unwrap();
        v
    };
    assert!(read(&out) == read(&base), "the copy is the Base's");
    drop(Journal::open(out).unwrap());
    run_ops(&mut j, &[num("A2", 7.0)]);
    j.save().unwrap();
}

/// The order of the metadata checks (round 2 m2): a package both too large and Strict reports
/// `PackageTooLarge`, as a reopen does; a written part above the part limit in a Strict package
/// reports `StrictNotSupported`.
#[test]
fn a_declined_save_reports_what_a_reopen_reports_first() {
    let base = base();
    let ops = long_strings(60);
    {
        let _l = limits(None, Some(declared(&base) + 5_000));
        let mut j = open(&base, None);
        run_ops(&mut j, &ops);
        make_strict(&mut j);
        let e = source(j.save());
        std::assert_matches!(&e, crate::Error::Core(Core::PackageTooLarge { .. }));
        assert_eq!(format!("{e:?}"), metadata_error(&j));
        assert!(**j.base() == *base);
    }
    let largest = {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&base)).unwrap();
        (0..z.len()).map(|i| z.by_index_raw(i).unwrap().size()).max().unwrap()
    };
    let _l = limits(Some(largest + 100), None);
    let mut j = open(&base, None);
    run_ops(&mut j, &ops);
    make_strict(&mut j);
    let e = source(j.save());
    std::assert_matches!(&e, crate::Error::Core(Core::StrictNotSupported(t)) if t == STRICT);
    assert_eq!(format!("{e:?}"), metadata_error(&j));
    assert!(**j.base() == *base);
}

// ---- failures after the core rebase ----

/// A save under a mutant that fails once, then the retry without it: the failure changes
/// nothing, and the retry saves the reference bytes.
fn fails_once(base: &[u8], ops: &[OpInput], m: SaveMutant, want: &str) {
    let reference = saved(base, ops, None);
    let mut j = open(base, Some(m));
    run_ops(&mut j, ops);
    let log = j.log().len();
    let e = source(j.save());
    std::assert_matches!(&e, crate::Error::Malformed(why) | crate::Error::Poisoned(why) if why.contains(want));
    *j.ts_mutant_mut() = None;
    unchanged(&mut j, base, ops, log, &format!("{m:?}"));
    assert!(j.save().unwrap() == reference, "{m:?}: the retry's bytes");
    let mut fresh = open(&reference, None);
    check_shadow(&mut j, &mut fresh, "after the retry").unwrap();
}

/// The former `a_failed_rebase_is_a_reopen`: a failed `rebase_after_save` fails the save.
#[test]
fn a_failed_rebase_fails_the_save_and_changes_nothing() {
    let ops = [num("A1", 6.0), c1("B3", CellCall::String("new".into())), formula("A3", "A1+1")];
    fails_once(&base(), &ops, SaveMutant::RebaseFails, "injected failure");
}

/// PR #623 n2: the full rebuild fails just before `from_package` (after the core rebase): the
/// save fails, and the placeholder never outlives the call.
#[test]
fn a_failed_full_rebuild_fails_the_save_and_changes_nothing() {
    let ops = [num("B3", 6.0), super::sheets::ren("Sheet1", "Data")];
    fails_once(&chart_drawing_base(), &ops, SaveMutant::FullRebuildFails, "before from_package");
    // the same under the forcing switch, on a save that would be vouched
    let _g = force_full();
    fails_once(&base(), &[num("A1", 6.0)], SaveMutant::FullRebuildFails, "before from_package");
}

/// PR #623 n1: new `sst` counts R4 cannot give make the plan `full` (round 3 n3); the save
/// succeeds on the full path with the bytes of a fresh Journal.
fn sst_count_failure_case(m: SaveMutant) {
    let base = base();
    let ops = [c1("B3", CellCall::String("new".into())), num("A1", 6.0)];
    let full = full_outcomes();
    let mut j = open(&base, Some(m));
    run_ops(&mut j, &ops);
    let out = j.save().unwrap();
    assert_eq!(full_outcomes() - full, 1, "the save took the full rebuild");
    same_as_fresh(&base, &ops, &out, "a failed sst count").unwrap();
    let mut fresh = open(&out, None);
    check_shadow(&mut j, &mut fresh, "after the full save").unwrap();
}

#[test]
fn a_failed_sst_count_takes_the_full_rebuild() {
    sst_count_failure_case(SaveMutant::SstCountsFail);
}

/// The upgrade removed (PR #623 mutant C): the vouched rebase has no counts, and the save fails.
#[test]
fn mutant_no_sst_full_upgrade_is_killed() {
    let r = std::panic::catch_unwind(|| sst_count_failure_case(SaveMutant::NoSstFullUpgrade));
    assert!(r.is_err(), "NoSstFullUpgrade survived");
}

/// §6 R2: no code path of the save opens its own output again.
#[test]
fn the_save_never_opens_its_output() {
    let src = include_str!("../../../ooxml-xlsx/src/journal/commit.rs");
    assert!(!src.contains("open_shadow"), "journal/commit.rs calls open_shadow");
}

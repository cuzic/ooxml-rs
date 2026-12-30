// Imports of the library module these tests used to sit in (unused ones are removed by cargo fix).
use crate::lib_journal::op::{
    Api, BarrierCall, CellCall, OpInput, OpKind,
};
use crate::lib_journal::JournalError;
use crate::error::{Error, TruncateRefusal};
use crate::{
    CellIndex, CellRange, CellWrite, ReadOptions, SheetRef, UsedRange,
    Workbook,
};

#[cfg(test)]
mod m3_h_tests {
    use super::*;
    use crate::{CellValue, Link};

    fn at(a: &str) -> CellIndex {
        CellIndex::parse(a).unwrap()
    }
    fn jn() -> Journal {
        Journal::new().unwrap()
    }
    fn url(u: &str) -> Link {
        Link::Url(u.into())
    }

    #[test]
    fn set_replaces_and_fills_empty_cell_in_one_call() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        j.set_hyperlink(s, at("A1"), &url("https://a.example/"), None, Some("tip"), None).unwrap();
        j.set_hyperlink(s, at("A1"), &url("https://b.example/"), Some("shown"), None, None).unwrap();
        let links = j.hyperlinks(s).unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target.as_deref(), Some("https://b.example/"));
        assert_eq!((links[0].display.as_deref(), links[0].tooltip.as_deref()), (Some("shown"), None));
        // the value was set by the first call only (the cell was empty then)
        let r = j.read_range(s, CellRange::parse("A1").unwrap(), &ReadOptions::default()).unwrap();
        assert!(format!("{r:?}").contains("https://a.example/"));
    }

    #[test]
    fn remove_is_noop_without_link_and_exact_only() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        let before = j.to_bytes().unwrap();
        j.remove_hyperlink(s, at("A1")).unwrap();
        assert_eq!(j.to_bytes().unwrap(), before);
        j.set_hyperlink(s, at("B2"), &Link::Location("Sheet1!A1".into()), None, None, None).unwrap();
        j.remove_hyperlink(s, at("B2")).unwrap();
        assert!(j.hyperlinks(s).unwrap().is_empty());
    }

    #[test]
    fn refusals_are_byte_identical() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        j.merge(s, CellRange::parse("C1:D2").unwrap(), false).unwrap();
        j.set_hyperlink(s, at("A1"), &url("https://a.example/"), None, None, None).unwrap();
        let before = j.to_bytes().unwrap();
        // non-anchor merged cell, bad URL (after the old link was removed in the same call)
        assert!(matches!(j.set_hyperlink(s, at("D2"), &url("https://x.example/"), None, None, None), Err(Error::MergedCell { .. })));
        assert!(j.set_hyperlink(s, at("A1"), &url("no scheme"), None, None, None).is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
        assert_eq!(j.hyperlinks(s).unwrap().len(), 1);
        let _ = CellValue::Empty;
    }

    #[test]
    fn formula_cell_keeps_its_formula_and_empty_cell_is_filled() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        j.write_cells(s, &[(at("B1"), CellWrite::Formula("A1*2"))]).unwrap();
        j.set_hyperlink(s, at("B1"), &url("https://a.example/"), None, None, None).unwrap();
        j.set_hyperlink(s, at("B2"), &url("https://a.example/"), None, None, Some("custom")).unwrap();
        let r = format!("{:?}", j.read_range(s, CellRange::parse("B1:B2").unwrap(), &ReadOptions::default()).unwrap());
        assert!(!r.contains("https://a.example/"), "{r}");
        assert!(r.contains("custom"), "{r}");
    }

    // B1-r2: shared master and member and an array anchor (no cached values) keep their formulas
    #[test]
    fn shared_and_array_formula_cells_are_not_filled() {
        let s1 = r#"<dimension ref="A1:D3"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">A1*2</f></c><c r="D1"><f t="array" ref="D1:D2">A1+1</f></c></row><row r="2"><c r="B2"><f t="shared" si="0"/></c></row><row r="3"><c r="B3"><f t="shared" si="0"/></c></row></sheetData>"#;
        let base = crate::journal::fixtures::package(&[("Sheet1", s1.to_owned())], &[], None, &crate::journal::fixtures::custom_styles(false));
        let mut j = Journal::from_bytes(base).unwrap();
        let s = SheetRef::Index(0);
        for a in ["B1", "B2", "D1"] {
            j.set_hyperlink(s, at(a), &url("https://a.example/"), None, None, None).unwrap();
        }
        assert_eq!(j.hyperlinks(s).unwrap().len(), 3);
        let r = format!("{:?}", j.read_range(s, CellRange::parse("B1:D3").unwrap(), &ReadOptions::default()).unwrap());
        assert!(!r.contains("https://a.example/"), "{r}");
        let saved = j.to_bytes().unwrap();
        let z = zip_sheet(&saved);
        assert!(z.contains(r#"t="shared" ref="B1:B3" si="0""#) && z.contains(r#"t="array" ref="D1:D2""#), "{z}");
    }

    // m1-r3: an empty array result cell is refused by the fill's value write, and nothing changes
    #[test]
    fn link_on_empty_array_result_cell_is_refused_untouched() {
        let s1 = r#"<dimension ref="A1:D2"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="D1"><f t="array" ref="D1:D2">A1+1</f></c></row><row r="2"><c r="D2"/></row></sheetData>"#;
        let base = crate::journal::fixtures::package(&[("Sheet1", s1.to_owned())], &[], None, &crate::journal::fixtures::custom_styles(false));
        let mut j = Journal::from_bytes(base).unwrap();
        let before = j.to_bytes().unwrap();
        let r = j.set_hyperlink(SheetRef::Index(0), at("D2"), &url("https://a.example/"), None, None, None);
        assert!(matches!(r, Err(Error::ArrayResultCell { .. })), "{r:?}");
        assert_eq!(j.to_bytes().unwrap(), before);
        assert!(j.hyperlinks(SheetRef::Index(0)).unwrap().is_empty());
    }

    fn zip_sheet(bytes: &[u8]) -> String {
        use std::io::Read;
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        a.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn remove_inside_multi_cell_link_is_refused_untouched() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        j.append(0, OpKind::Barrier {
            range: Some("A1:A3".into()),
            call: BarrierCall::SetHyperlink(url("https://r.example/"), crate::LinkOptions::default()),
        }).unwrap();
        let before = j.to_bytes().unwrap();
        assert!(matches!(j.remove_hyperlink(s, at("A2")), Err(Error::HyperlinkOverlap { .. })));
        assert_eq!(j.to_bytes().unwrap(), before);
    }

    #[test]
    fn multi_cell_link_refuses_inner_cell() {
        let mut j = jn();
        let s = SheetRef::Index(0);
        // a range link (as a file would hold it) is made through the ops of the native call
        j.append(0, OpKind::Barrier {
            range: Some("A1:A3".into()),
            call: BarrierCall::SetHyperlink(url("https://r.example/"), crate::LinkOptions::default()),
        }).unwrap();
        let before = j.to_bytes().unwrap();
        assert!(matches!(j.set_hyperlink(s, at("A2"), &url("https://x.example/"), None, None, None), Err(Error::HyperlinkOverlap { .. })));
        assert_eq!(j.to_bytes().unwrap(), before);
    }
}
use crate::lib_journal::public::*;
use crate::lib_journal::ids::{HandleId, SheetId};

#[test]
fn lift_maps_every_journal_error() {
    let k = |e: JournalError| lift(e).kind();
    assert_eq!(k(JournalError::Op(Error::NoStylesPart)), "NoStylesPart");
    assert_eq!(k(JournalError::Unsupported { op: "o", reason: "r" }), "JournalUnsupported");
    assert_eq!(k(JournalError::Internal { seq: 3, source: Error::NoStylesPart }), "JournalInternal");
    assert_eq!(k(JournalError::StaleHandle { id: HandleId::Sheet(SheetId::Base(1)) }), "StaleHandle");
    assert_eq!(k(JournalError::Broken { at: 2 }), "JournalBroken");
    for e in [
        JournalError::TruncateBeforeCommit { seq: 1, committed: 2 },
        JournalError::TruncateInsideCall { seq: 1, call_end: 2 },
        JournalError::TruncatePastEnd { seq: 3, last: 2 },
    ] {
        assert_eq!(k(e), "TruncateRefused");
    }
    let Error::JournalInternal { seq, source } = lift(JournalError::Internal { seq: 3, source: Error::NoStylesPart })
    else {
        panic!("Internal")
    };
    assert_eq!((seq, source.kind()), (3, "NoStylesPart"));
    assert!(matches!(
        lift(JournalError::TruncatePastEnd { seq: 3, last: 2 }),
        Error::TruncateRefused { seq: 3, reason: TruncateRefusal::PastEnd { last: 2 } }
    ));
    assert!(matches!(lift(JournalError::Broken { at: 2 }), Error::JournalBroken { at: 2 }));
}

#[test]
fn api_python_marks_later_ops() {
    use crate::lib_journal::op::Origin;
    let mut j = Journal::new().unwrap();
    j.write_cells(SheetRef::Index(0), &[(CellIndex { row: 0, col: 0 }, CellWrite::Number(1.0))]).unwrap();
    j.set_api_python();
    j.write_cells(SheetRef::Index(0), &[(CellIndex { row: 1, col: 0 }, CellWrite::Number(2.0))]).unwrap();
    let apis: Vec<Api> = j
        .ts_inner()
        .log()
        .iter()
        .map(|o| {
            let Origin::Session { api, .. } = o.ts_origin();
            api
        })
        .collect();
    assert_eq!(apis, [Api::Native, Api::Python]);
}

/// Round 1 M3: the two range writes record the Journal's api.
#[test]
fn api_python_marks_range_writes() {
    use crate::lib_journal::op::Origin;
    let mut j = Journal::new().unwrap();
    j.set_api_python();
    let at = |row, col| CellIndex { row, col };
    j.write_changed_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
    let r = CellRange { first: at(0, 0), last: at(1, 1) };
    assert_eq!(j.clear_range(SheetRef::Index(0), r).unwrap(), 1);
    let apis: Vec<Api> = j
        .ts_inner()
        .log()
        .iter()
        .map(|o| {
            let Origin::Session { api, .. } = o.ts_origin();
            api
        })
        .collect();
    assert_eq!(apis, [Api::Python, Api::Python]);
}

#[cfg(feature = "fault-injection")]
fn panicked() -> Journal {
    use crate::workbook::ApplyStep;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let mut j = Journal::new().unwrap();
    j.add_sheet("Extra", 1).unwrap();
    j.ts_inner_mut().shadow_mut().inject_apply_panic(ApplyStep::Target);
    let at = CellIndex { row: 0, col: 0 };
    let r = catch_unwind(AssertUnwindSafe(|| j.write_cells(SheetRef::Index(0), &[(at, CellWrite::Number(1.0))])));
    assert!(r.is_err(), "the injected panic got out");
    assert!(j.ts_inner().ts_stale().is_some(), "the panicked call left its mark");
    j
}

/// PR #746 m1: a panic in the middle of a multi-op call undoes the whole call, not only
/// the op that panicked.
#[test]
#[cfg(feature = "fault-injection")]
fn a_panic_in_a_multi_op_call_undoes_the_whole_call() {
    use crate::workbook::ApplyStep;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let at = |row, col| CellIndex { row, col };
    // one Base for both: `Workbook::new` stamps docProps/core.xml with the wall clock (#822)
    let base = Workbook::new().unwrap().to_bytes().unwrap();
    let mut j = Journal::from_bytes(base.clone()).unwrap();
    j.write_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
    let seq = j.current_seq();
    let mut twin = Journal::from_bytes(base).unwrap();
    twin.write_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
    let before = twin.to_bytes().unwrap();
    let r = catch_unwind(AssertUnwindSafe(|| {
        j.multi_op_call(|j| {
            for k in 0..3 {
                if k == 2 {
                    j.ts_inner_mut().shadow_mut().inject_apply_panic(ApplyStep::Target);
                }
                j.append(0, OpKind::Cell { at: at(k, 1), call: CellCall::NumFormat("0.0".into()) })?;
            }
            Ok(())
        })
    }));
    assert!(r.is_err(), "the injected panic got out");
    // `to_bytes` settles the interrupted call first
    assert_eq!(j.to_bytes().unwrap(), before, "the saved output is the one before the batch");
    assert_eq!(j.current_seq(), seq, "none of the batch remains");
    assert!(j.ts_inner().ts_calls().is_empty() && j.ts_inner().ts_open_call().is_none());
}

/// Round 1 M4: `sheet_names` settles first and reports the state after
/// the panicked call is undone.
#[test]
#[cfg(feature = "fault-injection")]
fn sheet_names_settles_a_panicked_call() {
    let mut j = panicked();
    assert_eq!(j.sheet_names().unwrap(), ["Sheet1", "Extra"]);
    assert!(j.ts_inner().ts_stale().is_none(), "settled");
    assert_eq!(j.current_seq(), 1, "the panicked write took no seq");
}

/// Round 1 M4: `edit_refusal` does not report the poisoned shadow of a
/// call the next call would undo.
#[test]
#[cfg(feature = "fault-injection")]
fn edit_refusal_settles_a_panicked_call() {
    let mut j = panicked();
    assert!(j.ts_inner().shadow().edit_refusal().is_some(), "the shadow is poisoned before the settle");
    assert!(j.edit_refusal().is_none());
    assert!(j.ts_inner().ts_stale().is_none());
}

/// A Journal whose replay failed (m1): the failing call reports it as
/// broken.
#[cfg(feature = "fault-injection")]
fn broken() -> (Journal, Error) {
    use crate::workbook::ApplyStep;
    let mut j = Journal::new().unwrap();
    let at = |row, col| CellIndex { row, col };
    j.write_cells(SheetRef::Index(0), &[(at(0, 0), CellWrite::Number(1.0))]).unwrap();
    j.write_cells(SheetRef::Index(0), &[(at(1, 0), CellWrite::Number(2.0))]).unwrap();
    *j.ts_inner_mut().ts_replay_fault_mut() = Some((ApplyStep::Target, false));
    j.ts_inner_mut().shadow_mut().inject_apply_failure(ApplyStep::Target);
    let e = j.write_cells(SheetRef::Index(0), &[(at(2, 0), CellWrite::Number(3.0))]).unwrap_err();
    (j, e)
}

/// U8b-2: the public fault hook arms the shadow: the next edit fails
/// undone (`Err` leaves the commit bytes as they were), a second arm
/// reports the first, and an unarmed Journal is unaffected.
#[test]
#[cfg(feature = "fault-injection")]
fn inject_fault_fails_the_next_edit_and_undoes_it() {
    use crate::workbook::ApplyStep;
    let mut j = Journal::new().unwrap();
    let before = j.to_bytes().unwrap();
    let at = CellIndex { row: 0, col: 0 };
    assert!(!j.inject_fault(ApplyStep::Registries, false));
    assert!(j.inject_fault(ApplyStep::Target, false), "the first arm is reported");
    let e = j.write_cells(SheetRef::Index(0), &[(at, CellWrite::Number(1.0))]).unwrap_err();
    assert!(matches!(e, Error::JournalInternal { .. }), "{e:?}");
    assert_eq!(j.to_bytes().unwrap(), before);
    // the fault was consumed: the same edit now goes through
    j.write_cells(SheetRef::Index(0), &[(at, CellWrite::Number(1.0))]).unwrap();
    assert_ne!(j.to_bytes().unwrap(), before);
}

/// Round 1 m1: a failed replay is `JournalBroken`, not `JournalInternal`.
#[test]
#[cfg(feature = "fault-injection")]
fn a_failed_replay_is_reported_as_broken() {
    let (j, e) = broken();
    assert!(matches!(e, Error::JournalBroken { at: 0 }), "{e:?}");
    assert!(j.ts_inner().ts_broken());
}

/// Round 1 m3: every public method of a broken Journal refuses with
/// `JournalBroken`; only `truncate` to the commit mark gets through.
#[test]
#[cfg(feature = "fault-injection")]
fn a_broken_journal_refuses_every_method() {
    let (mut j, _) = broken();
    let at = |row, col| CellIndex { row, col };
    let r = CellRange { first: at(0, 0), last: at(1, 1) };
    let s = SheetRef::Index(0);
    let w = [(at(5, 5), CellWrite::Number(1.0))];
    let ro = ReadOptions::default();
    let is_broken = |e: &Error| matches!(e, Error::JournalBroken { .. });
    assert!(is_broken(&j.sheet_names().unwrap_err()));
    assert!(is_broken(&j.date1904().unwrap_err()));
    assert!(is_broken(&j.used_range(s, UsedRange::Values).unwrap_err()));
    assert!(is_broken(&j.first_free_row(s, None, UsedRange::Values).unwrap_err()));
    assert!(is_broken(&j.read_range(s, r, &ro).unwrap_err()));
    assert!(is_broken(&j.defined_names().unwrap_err()));
    assert!(is_broken(&j.resolve_defined_name("n", None).unwrap_err()));
    assert!(j.edit_refusal().is_some_and(|e| is_broken(&e)));
    assert!(is_broken(&j.write_cells(s, &w).unwrap_err()));
    assert!(is_broken(&j.write_changed_cells(s, &w).unwrap_err()));
    assert!(is_broken(&j.clear_range(s, r).unwrap_err()));
    assert!(is_broken(&j.add_sheet("B", 0).unwrap_err()));
    assert!(is_broken(&j.rename_sheet("Sheet1", "C").unwrap_err()));
    assert!(is_broken(&j.delete_sheet("Sheet1").unwrap_err()));
    assert!(is_broken(&j.move_sheet(0, 0).unwrap_err()));
    assert!(is_broken(&j.insert_rows(s, 0, 1).unwrap_err()));
    assert!(is_broken(&j.delete_rows(s, 0, 1).unwrap_err()));
    assert!(is_broken(&j.insert_cols(s, 0, 1).unwrap_err()));
    assert!(is_broken(&j.delete_cols(s, 0, 1).unwrap_err()));
    assert!(is_broken(&j.to_bytes().unwrap_err()));
    let path = std::env::temp_dir().join(format!("ooxml-u8a-broken-{}.xlsx", std::process::id()));
    assert!(is_broken(&j.save(&path).unwrap_err()));
    assert!(!path.exists(), "a refused save writes nothing");
    j.truncate(0).unwrap();
    assert_eq!(j.sheet_names().unwrap(), ["Sheet1"]);
    assert_eq!(j.current_seq(), 0);
}

// ADR-0039 G-R2..G-R4
fn sheet_read_journal() -> Journal {
    use crate::lib_journal::op::{BarrierCall, ColCall, OpInput, OpKind, RowCall};
    let mut j = Journal::from_bytes(crate::journal::fixtures::oracle_workbook("A1:C5")).unwrap();
    let ops = [
        OpKind::Row { row: 1, call: RowCall::Height(30.0) },
        OpKind::Cols { first: 3, last: 3, call: ColCall::Width(20.0) },
        OpKind::Barrier { range: Some("F1:G2".into()), call: BarrierCall::Merge },
        OpKind::Barrier { range: None, call: BarrierCall::FreezePanes(1, 2) },
    ];
    for kind in ops {
        j.ts_inner_mut().append(Api::Native, OpInput::ts_new(0, kind)).unwrap();
    }
    j
}

#[test]
fn sheet_reads_see_the_session_and_change_nothing() {
    let mut j = sheet_read_journal();
    let before = j.to_bytes().unwrap();
    let s = SheetRef::Index(0);
    let r = |a| CellRange::parse(a).unwrap();
    assert_eq!(j.merged_ranges(s).unwrap(), [r("B4:C4"), r("F1:G2")]);
    let cols = j.column_ranges(s).unwrap();
    assert_eq!(cols.len(), 2);
    assert_eq!((cols[0].first, cols[0].last, cols[0].width, cols[0].custom_width), (1, 1, Some(10.0), true));
    assert_eq!((cols[1].first, cols[1].width, cols[1].hidden), (3, Some(20.0), false));
    let rows = j.row_dimensions(s).unwrap();
    assert_eq!(rows, [crate::RowDimension { row: 1, height: Some(30.0), hidden: false }]);
    let pane = j.pane(s).unwrap().unwrap();
    assert_eq!((pane.frozen_rows, pane.frozen_cols, pane.state), (1, 2, crate::PaneState::Frozen));
    assert_eq!(pane.top_left_cell, Some(CellIndex { row: 1, col: 2 }));
    assert_eq!(j.pane(SheetRef::Index(1)).unwrap(), None);
    assert_eq!(j.to_bytes().unwrap(), before, "reads change nothing");
}

#[test]
fn sheet_reads_refuse_an_unknown_sheet_unchanged() {
    let mut j = sheet_read_journal();
    let before = j.to_bytes().unwrap();
    let bad = SheetRef::Name("Nope");
    assert!(j.merged_ranges(bad).is_err());
    assert!(j.column_ranges(bad).is_err());
    assert!(j.row_dimensions(SheetRef::Index(9)).is_err());
    assert!(j.pane(bad).is_err());
    assert_eq!(j.to_bytes().unwrap(), before);
}

/// Round 1 m1, n1: a pane without `state` is `Split`, `frozenSplit` is read, and the
/// first `sheetView` is the one read whatever its `workbookViewId`.
#[test]
fn pane_states_are_read_from_the_first_view() {
    use crate::journal::fixtures::{custom_styles, package};
    let read = |view: &str| {
        let sheet = format!(r#"<sheetViews><sheetView workbookViewId="3">{view}</sheetView></sheetViews><sheetData/>"#);
        let bytes = package(&[("Sheet1", sheet)], &[], None, &custom_styles(false));
        Journal::from_bytes(bytes).unwrap().pane(SheetRef::Index(0)).unwrap().unwrap()
    };
    let c5 = Some(CellIndex { row: 4, col: 2 });
    let split = read(r#"<pane xSplit="2400" ySplit="1200" topLeftCell="C5"/>"#);
    assert_eq!((split.state, split.frozen_rows, split.frozen_cols, split.top_left_cell), (crate::PaneState::Split, 0, 0, c5));
    let explicit = read(r#"<pane xSplit="2400" topLeftCell="C5" state="split"/>"#);
    assert_eq!(explicit.state, crate::PaneState::Split);
    let fs = read(r#"<pane xSplit="2" ySplit="4" topLeftCell="C5" state="frozenSplit"/>"#);
    assert_eq!((fs.state, fs.frozen_rows, fs.frozen_cols, fs.top_left_cell), (crate::PaneState::FrozenSplit, 4, 2, c5));
}

// ADR-0039 C3
#[test]
fn sheet_view_ids_are_listed_in_file_order() {
    use crate::journal::fixtures::{custom_styles, package};
    let ids = |views: &str| {
        let sheet = format!("{views}<sheetData/>");
        let bytes = package(&[("Sheet1", sheet)], &[], None, &custom_styles(false));
        Journal::from_bytes(bytes).unwrap().sheet_view_ids(SheetRef::Index(0)).unwrap()
    };
    assert!(ids("").is_empty());
    assert_eq!(ids(r#"<sheetViews><sheetView workbookViewId="3"/><sheetView workbookViewId="0"/><sheetView/></sheetViews>"#), [Some(3), Some(0), None]);
}

// ADR-0039 G-R6 / G-W7
fn three_sheets() -> Journal {
    let mut j = Journal::new().unwrap();
    j.add_sheet("B", 1).unwrap();
    j.add_sheet("C", 2).unwrap();
    j
}

#[test]
fn active_sheet_reads_and_writes_activetab_and_tabselected() {
    let mut j = three_sheets();
    assert_eq!(j.active_sheet().unwrap(), 0);
    j.set_active_sheet(SheetRef::Name("C")).unwrap();
    assert_eq!(j.active_sheet().unwrap(), 2);
    j.set_active_sheet(SheetRef::Index(1)).unwrap();
    assert_eq!(j.active_sheet().unwrap(), 1);
    let bytes = j.to_bytes().unwrap();
    let mut again = Journal::from_bytes(bytes.clone()).unwrap();
    assert_eq!(again.active_sheet().unwrap(), 1, "a file whose activeTab is not the first sheet");
    let selected: Vec<bool> = (1..=3)
        .map(|i| String::from_utf8(crate::journal::allowed::part(&bytes, &format!("xl/worksheets/sheet{i}.xml"))).unwrap().contains("tabSelected=\"1\""))
        .collect();
    assert_eq!(selected, [false, true, false], "only the active sheet is tabSelected");
    // undo (before any save) returns to the first sheet
    let mut u = three_sheets();
    u.set_active_sheet(SheetRef::Name("C")).unwrap();
    u.set_active_sheet(SheetRef::Index(1)).unwrap();
    u.truncate(u.current_seq() - 1).unwrap();
    assert_eq!(u.active_sheet().unwrap(), 2);
}

#[test]
fn active_sheet_follows_sheet_ops_of_the_session() {
    let mut j = three_sheets();
    j.set_active_sheet(SheetRef::Name("C")).unwrap();
    j.delete_sheet("Sheet1").unwrap();
    assert_eq!(j.active_sheet().unwrap(), 1, "C is now at 1");
    j.move_sheet(1, 0).unwrap();
    assert_eq!(j.active_sheet().unwrap(), 0, "C moved to 0");
    j.add_sheet("D", 0).unwrap();
    assert_eq!(j.active_sheet().unwrap(), 1, "C is still the active sheet");
}

#[test]
fn set_active_sheet_refusals_change_nothing() {
    let mut j = three_sheets();
    let before = j.to_bytes().unwrap();
    assert!(j.set_active_sheet(SheetRef::Name("Nope")).is_err());
    assert!(j.set_active_sheet(SheetRef::Index(9)).is_err());
    assert_eq!(j.to_bytes().unwrap(), before);
    let hide = OpInput::ts_new(1, OpKind::Barrier { range: None, call: BarrierCall::SetSheetState(crate::SheetState::Hidden) });
    j.ts_inner_mut().append(Api::Native, hide).unwrap();
    let before = j.to_bytes().unwrap();
    assert!(matches!(j.set_active_sheet(SheetRef::Name("B")), Err(Error::InvalidSetting { .. })));
    assert_eq!(j.to_bytes().unwrap(), before);
}

/// A workbook of `three_sheets` saved with `workbook.xml`'s `<bookViews>` replaced by `views`.
fn with_book_views(views: &str) -> Vec<u8> {
    use std::io::Write;
    use crate::journal::allowed::entries;
    let bytes = three_sheets().to_bytes().unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (n, body) in entries(&bytes) {
        let body = if n == "xl/workbook.xml" {
            let t = String::from_utf8(body).unwrap();
            let (a, b) = (t.find("<bookViews>").unwrap(), t.find("</bookViews>").unwrap() + "</bookViews>".len());
            format!("{}{views}{}", &t[..a], &t[b..]).into_bytes()
        } else {
            body
        };
        out.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&body).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Round 1 M1: view 0 is the one read and written, whatever a later view says.
#[test]
fn active_sheet_reads_and_writes_the_first_view() {
    let bytes = with_book_views(r#"<bookViews><workbookView/><workbookView activeTab="2"/></bookViews>"#);
    let mut j = Journal::from_bytes(bytes).unwrap();
    assert_eq!(j.active_sheet().unwrap(), 0, "view 0 has no activeTab");
    j.set_active_sheet(SheetRef::Index(2)).unwrap();
    assert_eq!(j.active_sheet().unwrap(), 2);
    let out = j.to_bytes().unwrap();
    let wb = String::from_utf8(crate::journal::allowed::part(&out, "xl/workbook.xml")).unwrap();
    assert!(wb.contains(r#"<workbookView activeTab="2"/><workbookView activeTab="2"/>"#), "{wb}");
    // a first view with activeTab="1" wins over a later "2"
    let bytes = with_book_views(r#"<bookViews><workbookView activeTab="1"/><workbookView activeTab="2"/></bookViews>"#);
    assert_eq!(Journal::from_bytes(bytes).unwrap().active_sheet().unwrap(), 1);
}

/// Round 1 m2: `mc:AlternateContent` in `bookViews` is refused, nothing changes.
#[test]
fn set_active_sheet_refuses_alternate_content_in_book_views() {
    let ac = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="x15"><workbookView/></mc:Choice></mc:AlternateContent>"#;
    let bytes = with_book_views(&format!("<bookViews>{ac}</bookViews>"));
    let mut j = Journal::from_bytes(bytes).unwrap();
    let before = j.to_bytes().unwrap();
    assert!(j.set_active_sheet(SheetRef::Index(2)).is_err());
    assert_eq!(j.to_bytes().unwrap(), before);
    assert_eq!(j.current_seq(), 0, "nothing logged");
}

// ADR-0039 M2 L
#[test]
fn page_setup_reads_and_writes_through_the_journal() {
    use crate::{Orientation, PageSetup};
    let mut j = three_sheets();
    assert_eq!(j.page_setup(SheetRef::Index(0)).unwrap().orientation, None);
    let setup = PageSetup { orientation: Some(Orientation::Landscape), paper_size: Some(3), fit_to_width: Some(1), fit_to_height: Some(0), ..Default::default() };
    j.set_page_setup(SheetRef::Name("B"), &setup).unwrap();
    // a second write keeps what the first set
    j.set_page_setup(SheetRef::Name("B"), &PageSetup { scale: Some(50), ..Default::default() }).unwrap();
    let got = j.page_setup(SheetRef::Index(1)).unwrap();
    assert_eq!((got.orientation, got.paper_size, got.fit_to_width, got.fit_to_height, got.scale), (Some(Orientation::Landscape), Some(3), Some(1), Some(0), Some(50)));
    assert_eq!(j.page_setup(SheetRef::Index(0)).unwrap().paper_size, None, "other sheets are untouched");
    let mut again = Journal::from_bytes(j.to_bytes().unwrap()).unwrap();
    assert_eq!(again.page_setup(SheetRef::Index(1)).unwrap().paper_size, Some(3));
}

/// A refusal (scale outside 10-400) leaves the bytes and the log as they were.
#[test]
fn page_setup_refusal_is_byte_identical() {
    let mut j = three_sheets();
    let (before, seq) = (j.to_bytes().unwrap(), j.current_seq());
    let bad = crate::PageSetup { scale: Some(5), ..Default::default() };
    assert!(matches!(j.set_page_setup(SheetRef::Index(0), &bad), Err(Error::InvalidSetting { .. })));
    assert_eq!(j.to_bytes().unwrap(), before);
    assert_eq!(j.current_seq(), seq, "nothing logged");
}

// ADR-0039 A-write
fn array_base() -> Vec<u8> {
    let s1 = r#"<dimension ref="A1:C2"/><sheetData><row r="1"><c r="A1"><f>X1+1</f><v>1</v></c><c r="C1"><f>A2*2</f><v>10</v></c></row><row r="2"><c r="A2"><v>5</v></c></row></sheetData>"#;
    crate::journal::fixtures::package(&[("Sheet1", s1.to_owned())], &[], None, &crate::journal::fixtures::custom_styles(false))
}

fn rng(a: &str, z: &str) -> CellRange {
    CellRange { first: CellIndex::parse(a).unwrap(), last: CellIndex::parse(z).unwrap() }
}

/// The anchor must be the range's first cell: refused, bytes and log untouched.
#[test]
fn array_formula_refusals_are_byte_identical() {
    let mut j = Journal::from_bytes(array_base()).unwrap();
    let (before, seq) = (j.to_bytes().unwrap(), j.current_seq());
    let at = |a: &str| CellIndex::parse(a).unwrap();
    assert!(j.set_array_formula(SheetRef::Index(0), at("B2"), rng("A1", "A2"), "1+1").is_err());
    assert!(j.set_array_formula(SheetRef::Index(0), at("A5"), rng("A5", "A1"), "1+1").is_err());
    assert!(j.set_array_formula(SheetRef::Index(0), at("A1"), rng("A1", "A2"), "1+").is_err());
    assert_eq!(j.to_bytes().unwrap(), before);
    assert_eq!(j.current_seq(), seq);
}

/// A truncate replays the logged array: the result equals a Journal that never wrote the cut op.
#[test]
fn array_formula_survives_truncate_replay() {
    let at = |a: &str| CellIndex::parse(a).unwrap();
    let mut j = Journal::from_bytes(array_base()).unwrap();
    j.set_array_formula(SheetRef::Index(0), at("E1"), rng("E1", "E3"), "X1:X3+1").unwrap();
    let seq = j.current_seq();
    j.write_cells(SheetRef::Index(0), &[(at("A2"), CellWrite::Number(6.0))]).unwrap();
    j.truncate(seq).unwrap();
    let mut direct = Journal::from_bytes(array_base()).unwrap();
    direct.set_array_formula(SheetRef::Index(0), at("E1"), rng("E1", "E3"), "X1:X3+1").unwrap();
    assert_eq!(j.to_bytes().unwrap(), direct.to_bytes().unwrap());
    // a write into a result cell is refused
    assert!(matches!(
        j.write_cells(SheetRef::Index(0), &[(at("E2"), CellWrite::Number(1.0))]),
        Err(Error::ArrayResultCell { .. })
    ));
}

/// m3: a truncate across the array op leaves its result cells writable again, and the bytes are a
/// fresh run's. Flipping `one_cell_call` to true for the array op (so `truncate` may take the fast
/// path) is an equivalent mutant: `truncate_fast`'s restore rebuilds the census, so this passes
/// either way; the `Fast.eligible = false` branch stays because the ADR-0024 note requires it.
#[test]
fn truncate_across_the_array_op_frees_the_result_cells() {
    let at = |a: &str| CellIndex::parse(a).unwrap();
    let mut j = Journal::from_bytes(array_base()).unwrap();
    let cut = j.current_seq();
    j.write_cells(SheetRef::Index(0), &[(at("A2"), CellWrite::Number(6.0))]).unwrap();
    j.set_array_formula(SheetRef::Index(0), at("E1"), rng("E1", "E3"), "X1:X3+1").unwrap();
    j.truncate(cut).unwrap();
    j.write_cells(SheetRef::Index(0), &[(at("E2"), CellWrite::Number(1.0))]).unwrap();
    let mut fresh = Journal::from_bytes(array_base()).unwrap();
    fresh.write_cells(SheetRef::Index(0), &[(at("E2"), CellWrite::Number(1.0))]).unwrap();
    assert_eq!(j.to_bytes().unwrap(), fresh.to_bytes().unwrap());
}

// ADR-0039 M3 IM
fn png_size(w: u32, h: u32, phys: Option<u32>) -> Vec<u8> {
    let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
    b.extend_from_slice(b"IHDR");
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
    if let Some(ppm) = phys {
        b.extend_from_slice(&[0, 0, 0, 9]);
        b.extend_from_slice(b"pHYs");
        b.extend_from_slice(&ppm.to_be_bytes());
        b.extend_from_slice(&ppm.to_be_bytes());
        b.extend_from_slice(&[1, 0, 0, 0, 0, 0]);
    }
    b.extend_from_slice(&[0, 0, 0, 0]);
    b.extend_from_slice(b"IEND");
    b.extend_from_slice(&[0, 0, 0, 0]);
    b
}

/// The pixel size ignores the DPI the natural EMU size follows (72 dpi = 2835 px/m).
#[test]
fn image_pixel_size_ignores_dpi() {
    let png = png_size(40, 30, Some(2835));
    assert_eq!(Journal::image_pixel_size(&png).unwrap(), ("png", Some((40, 30))));
    let gif = b"GIF89a\x02\x00\x03\x00".to_vec();
    assert_eq!(Journal::image_pixel_size(&gif).unwrap(), ("gif", Some((2, 3))));
    let mut bmp = [0u8; 54];
    bmp[..2].copy_from_slice(b"BM");
    bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&2_i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&3_i32.to_le_bytes());
    assert_eq!(Journal::image_pixel_size(&bmp).unwrap(), ("bmp", None));
    assert!(Journal::image_pixel_size(b"not a picture").is_err());

    // JPEG: width and height are not swapped, and a 72-dpi JFIF does not change them.
    let mut jpeg = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x01\x00\x48\x00\x48\x00\x00\xff\xc0\x00\x0b\x08".to_vec();
    jpeg.extend_from_slice(&[0, 20, 0, 30]);
    jpeg.extend_from_slice(b"\x01\x01\x11\x00\xff\xda\x00\x08\x01\x01\x00\x00\x3f\x00\x00\xff\xd9");
    assert_eq!(Journal::image_pixel_size(&jpeg).unwrap(), ("jpeg", Some((30, 20))));
}

/// An extent past the EMU limit is refused with nothing logged and the bytes unchanged.
#[test]
fn insert_image_over_the_emu_limit_is_refused_byte_identical() {
    let mut j = Journal::from_bytes(array_base()).unwrap();
    let (before, seq) = (j.to_bytes().unwrap(), j.current_seq());
    let at = CellIndex::parse("B2").unwrap();
    let over = crate::images::MAX_EMU + 1;
    for (w, h) in [(over, 9525), (9525, over)] {
        assert!(j.insert_image(SheetRef::Index(0), at, &png_size(4, 3, None), w, h).is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
        assert_eq!(j.current_seq(), seq);
    }
}

/// The anchor is one cell sized width x 9525 by height x 9525 EMU; a refusal changes nothing.
#[test]
fn insert_image_sizes_in_pixels_and_refusals_are_byte_identical() {
    let mut j = Journal::from_bytes(array_base()).unwrap();
    let (before, seq) = (j.to_bytes().unwrap(), j.current_seq());
    let at = CellIndex::parse("B2").unwrap();
    for (bytes, w, h) in [(png_size(4, 3, None), 0, 5), (png_size(4, 3, None), 5, 0), (b"junk".to_vec(), 1, 1)] {
        assert!(j.insert_image(SheetRef::Index(0), at, &bytes, w * 9525, h * 9525).is_err());
        assert_eq!(j.to_bytes().unwrap(), before);
        assert_eq!(j.current_seq(), seq, "nothing logged");
    }
    j.insert_image(SheetRef::Index(0), at, &png_size(4, 3, Some(2835)), 40 * 9525, 30 * 9525).unwrap();
    let z = zip::ZipArchive::new(std::io::Cursor::new(j.to_bytes().unwrap())).unwrap();
    let drawing = (0..z.len()).map(|i| z.name_for_index(i).unwrap().unwrap().into_owned()).find(|n| n.contains("drawings/drawing")).unwrap();
    let mut z = z;
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut z.by_name(&drawing).unwrap(), &mut xml).unwrap();
    assert!(xml.contains(r#"cx="381000" cy="285750""#), "{xml}");
}

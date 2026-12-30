//! Dense range reads from the settled Journal shadow (ADR-0023 U4c).

use super::{Journal, JournalError};
use crate::edit::CalcInputs;
use crate::read_range::PendingCacheMask;
use crate::{CellRange, RangeRead, ReadOptions, Workbook};

impl Journal {
    /// Reads the shadow with pending cache strips applied to the projection.
    /// Style indices are internal to the shadow session.
    pub(crate) fn read_range(
        &mut self,
        sheet: usize,
        range: CellRange,
        options: &ReadOptions,
    ) -> Result<RangeRead, JournalError> {
        self.read_range_using(sheet, range, options, PendingCacheMask::for_range)
    }

    fn read_range_using<'a>(
        &'a mut self,
        sheet: usize,
        range: CellRange,
        options: &ReadOptions,
        mut select_mask: impl FnMut(&mut Workbook, CalcInputs<'a>, usize) -> PendingCacheMask<'a>,
    ) -> Result<RangeRead, JournalError> {
        if self.broken {
            return Err(JournalError::Broken {
                at: self.commit_mark,
            });
        }
        self.settle()?;
        // The calc inputs cost O(session-written cells) per generation (#745),
        // and only a formula cell holding a cache asks the mask. A first pass
        // that stops at that ask serves every other range without them.
        let mut asked = false;
        #[cfg(any(test, feature = "test-support"))]
        let skip_probe = self.norm_mutant() == Some(super::normalized::NormMutant::ReadAlwaysInputs);
        #[cfg(not(any(test, feature = "test-support")))]
        let skip_probe = false;
        if !skip_probe {
            let first = self.shadow.worksheet_by_index(sheet).and_then(|mut worksheet| {
                worksheet.read_range_with_cache_mask(
                    range,
                    options,
                    Some(&mut |_, _, _| {
                        asked = true;
                        Err(crate::Error::Malformed("mask asked".into()))
                    }),
                )
            });
            if !asked {
                return first.map_err(JournalError::Op);
            }
        }
        self.refresh_inputs().map_err(JournalError::Op)?;
        let inputs = self
            .calc_cache
            .as_ref()
            .expect("refreshed")
            .inputs
            .as_edit();
        self.shadow
            .worksheet_by_index(sheet)
            .and_then(|mut worksheet| {
                if !PendingCacheMask::has_pending(&inputs) {
                    return worksheet.read_range(range, options);
                }
                let mut mask = None;
                worksheet.read_range_with_cache_mask(
                    range,
                    options,
                    Some(&mut |workbook, at, candidates| {
                        mask.get_or_insert_with(|| select_mask(workbook, inputs, candidates))
                            .strips(workbook, sheet, at)
                    }),
                )
            })
            .map_err(JournalError::Op)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::op::Api;
    use crate::journal::tests::{
        Pair,
        fixtures::{custom_styles, oracle_workbook, out_of_order_dependent_workbook, package},
        formula, num,
    };
    use crate::{CellIndex, DateRead, FormulaRead, ReadValue, SheetRef, Workbook};

    type MaskSelector = for<'a> fn(&mut Workbook, CalcInputs<'a>, usize) -> PendingCacheMask<'a>;

    fn plan<'a>(book: &mut Workbook, inputs: CalcInputs<'a>, _: usize) -> PendingCacheMask<'a> {
        PendingCacheMask::new(book, inputs)
    }

    fn per_cell<'a>(_: &mut Workbook, inputs: CalcInputs<'a>, _: usize) -> PendingCacheMask<'a> {
        PendingCacheMask::PerCell(inputs)
    }

    const MASK_SELECTORS: [MaskSelector; 2] = [plan, per_cell];

    fn compare(seq: &mut Workbook, journal: &mut Journal, range: &str) {
        let range = CellRange::parse(range).unwrap();
        for dates in [DateRead::Typed, DateRead::Serial] {
            for formulas in [FormulaRead::Omit, FormulaRead::Text] {
                let opts = ReadOptions {
                    dates,
                    formulas,
                    ..ReadOptions::default()
                };
                let expected = seq.read_range(SheetRef::Index(0), range, &opts).unwrap();
                for selector in MASK_SELECTORS {
                    assert_eq!(
                        journal.read_range_using(0, range, &opts, selector).unwrap(),
                        expected
                    );
                }
                assert_eq!(journal.read_range(0, range, &opts).unwrap(), expected);
            }
        }
    }

    #[test]
    fn range_read_masks_pending_strips_and_keeps_r2_restored_caches() {
        let base = oracle_workbook("A1:C5");
        let mut journal = Journal::open(base.clone()).unwrap();
        for op in [num("C1", 5.0), formula("C1", "A1*2")] {
            journal.append(Api::Native, op).unwrap();
        }
        // R2 restores the Base formula and cache. A sequential rewrite of
        // the same text loses the cache, so the unchanged Base is the twin.
        let mut seq = Workbook::from_bytes(base).unwrap();
        // Prime the shared input cache for the preceding generation.
        journal
            .read_normalized(0, CellIndex::parse("C1").unwrap())
            .unwrap();
        compare(&mut seq, &mut journal, "A1:D6");
        let changed = num("A1", 9.0);
        journal.append(Api::Native, changed.clone()).unwrap();
        super::super::op::apply_seq(&mut seq, &changed).unwrap();
        compare(&mut seq, &mut journal, "A1:D6");
    }

    #[test]
    fn range_read_strips_spill_results_even_without_display_roles() {
        for incomplete in [false, true] {
            let extra = if incomplete {
                r#"<c r="E1"><f t="array">3</f></c>"#
            } else {
                ""
            };
            let bytes = package(
                &[(
                    "Sheet1",
                    format!(
                        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" t="e"><f ref="B1:D1">A1</f><v>#SPILL!</v></c><c r="C1" t="inlineStr"><is><r><t>old</t></r></is></c><c r="D1"><v>7</v></c>{extra}</row></sheetData>"#
                    ),
                )],
                &[],
                None,
                &custom_styles(false),
            );
            let mut pair = Pair::new(&bytes);
            let range = CellRange::parse("B1:D1").unwrap();
            let opts = ReadOptions::default();
            let before = pair.j.read_range(0, range, &opts).unwrap();
            assert_eq!(before.roles_incomplete, incomplete.then_some("Malformed"));
            assert_eq!(before.cells[0].value, ReadValue::Error("#SPILL!".into()));
            assert_eq!(before.cells[1].value, ReadValue::Text("old".into()));
            assert!(before.cells[1].rich_text);
            assert_eq!(before.cells[2].value, ReadValue::Number(7.0));
            assert_eq!(before.cells[1].role.formula, None);
            pair.step(num("A1", 9.0)).unwrap();
            compare(&mut pair.seq, &mut pair.j, "B1:D1");
            let after = pair.j.read_range(0, range, &opts).unwrap();
            assert_eq!(after.roles_incomplete, before.roles_incomplete);
            assert!(after.cells[0].has_formula);
            assert_eq!(after.cells[0].value, ReadValue::Blank);
            assert_eq!(after.cells[1].value, ReadValue::Blank);
            assert!(!after.cells[1].rich_text);
            assert!(after.cells[1].stored);
            assert_eq!(after.cells[2].value, ReadValue::Blank);
        }
    }

    #[test]
    fn range_read_selects_one_mask_by_the_number_of_cached_candidates() {
        const DATA: &str = concat!(
            r#"<sheetData><row r="1"><c r="A1"><v>1</v></c>"#,
            r#"<c r="B1"><f>A1*2</f><v>2</v></c><c r="C1"><f>A1*3</f><v>3</v></c>"#,
            r#"<c r="D1"><f>A1*4</f><v>4</v></c><c r="E1"><f>A1*5</f><v>5</v></c>"#,
            r#"<c r="F1"><f>A1*6</f><v>6</v></c><c r="G1"><f>A1*7</f></c></row></sheetData>"#,
        );
        let bytes = package(&[("Sheet1", DATA.into())], &[], None, &custom_styles(false));
        let mut journal = Journal::open(bytes).unwrap();
        journal.append(Api::Native, num("A1", 9.0)).unwrap();
        for (range, candidates, bulk) in [
            ("G1:Z1", 0, false),
            ("B1:B100", 1, false),
            ("B1:C1", 2, true),
            ("B1:E1", 4, true),
            ("B1:F1", 5, true),
        ] {
            let mut selections = Vec::new();
            let range = CellRange::parse(range).unwrap();
            journal
                .read_range_using(0, range, &ReadOptions::default(), |book, inputs, count| {
                    let mask = PendingCacheMask::for_range(book, inputs, count);
                    selections.push((count, matches!(mask, PendingCacheMask::Planned(_))));
                    mask
                })
                .unwrap();
            if candidates == 0 {
                assert!(selections.is_empty());
            } else {
                assert_eq!(selections, [(candidates, bulk)]);
            }
        }
    }

    #[test]
    fn range_read_strategies_keep_strip_errors_local() {
        let mut package =
            ooxml_core::Package::from_bytes(out_of_order_dependent_workbook()).unwrap();
        let part = "xl/worksheets/sheet1.xml";
        let xml = String::from_utf8(package.read_part(part).unwrap()).unwrap();
        let with_dependent = xml.replace("</row>", r#"<c r="B1"><f>A1+1</f><v>2</v></c></row>"#);
        package.set_part(part, with_dependent.into_bytes()).unwrap();
        let mut journal = Journal::open(package.to_bytes().unwrap()).unwrap();
        // The public write would refuse the malformed sheet. Supply its
        // pending inputs to exercise read-side strip error locality.
        journal.refresh_inputs().unwrap();
        let inputs = &mut journal.calc_cache.as_mut().unwrap().inputs;
        let seed = CellIndex::parse("A1").unwrap();
        inputs.seeds.push((0, seed));
        inputs.written.push((0, seed, 1));
        assert!(journal.shadow.pending_strips(&inputs.as_edit()).is_err());
        let before = journal.shadow().to_bytes().unwrap();
        let opts = ReadOptions::default();
        for selector in MASK_SELECTORS {
            let read = |journal: &mut Journal, sheet, range| {
                journal.read_range_using(sheet, CellRange::parse(range).unwrap(), &opts, selector)
            };
            let local = read(&mut journal, 0, "B1").unwrap();
            assert_eq!(local.cells[0].value, ReadValue::Blank);
            std::assert_matches!(read(&mut journal, 1, "A1"),
                Err(JournalError::Op(error)) if error.kind() == "OutOfOrder");
            assert_eq!(journal.shadow().to_bytes().unwrap(), before);
        }
    }

    #[test]
    fn refused_range_reads_preserve_commit_bytes() {
        let base = oracle_workbook("A1:C5");
        let journal = || {
            let mut journal = Journal::open(base.clone()).unwrap();
            journal.append(Api::Native, num("A1", 9.0)).unwrap();
            journal
        };
        let expected = journal().save().unwrap();
        let cell = CellRange::parse("C1").unwrap();
        let invalid = CellRange {
            last: CellIndex {
                row: crate::reference::MAX_ROWS,
                col: 0,
            },
            ..cell
        };
        for (range, opts, kind) in [
            (
                cell,
                ReadOptions {
                    max_cells: 0,
                    ..ReadOptions::default()
                },
                "RangeTooLarge",
            ),
            (invalid, ReadOptions::default(), "OutOfRange"),
        ] {
            let mut actual = journal();
            let err = actual.read_range(0, range, &opts).unwrap_err();
            std::assert_matches!(err, JournalError::Op(error) if error.kind() == kind);
            assert_eq!(actual.save().unwrap(), expected);
        }

        let mut actual = journal();
        actual.broken = true;
        let opts = ReadOptions::default();
        std::assert_matches!(
            actual.read_range(0, cell, &opts),
            Err(JournalError::Broken { .. })
        );
        std::assert_matches!(actual.save(), Err(JournalError::Broken { .. }));
        // A broken Journal refuses Commit. Clear the injected flag to
        // compare its otherwise unchanged pending Commit with the control.
        actual.broken = false;
        assert_eq!(actual.save().unwrap(), expected);
    }

    #[cfg(feature = "fault-injection")]
    #[test]
    fn range_read_settles_a_panicked_write() {
        use crate::journal::op::WriteValue;
        use crate::journal::tests::write_cells;
        use crate::workbook::ApplyStep;
        use std::panic::{AssertUnwindSafe, catch_unwind};

        let mut journal = Journal::open(oracle_workbook("A1:C5")).unwrap();
        journal.append(Api::Native, num("A3", 30.0)).unwrap();
        let range = CellRange::parse("A1:A3").unwrap();
        let opts = ReadOptions::default();
        let before = journal.read_range(0, range, &opts).unwrap();
        journal
            .shadow_mut()
            .inject_apply_panic(ApplyStep::LaterTarget);
        let panic = catch_unwind(AssertUnwindSafe(|| {
            journal.append(
                Api::Native,
                write_cells(&[
                    ("A1", WriteValue::Number(100.0)),
                    ("A2", WriteValue::Number(200.0)),
                ]),
            )
        }));
        assert!(panic.is_err(), "the injected panic unwinds");
        assert_eq!(journal.read_range(0, range, &opts).unwrap(), before);
    }

    #[test]
    #[ignore = "PR 354 round 1 M1 performance measurement"]
    fn journal_range_read_many_caches_cost() {
        use std::fmt::Write as _;
        use std::hint::black_box;
        use std::time::{Duration, Instant};

        for (label, sizes) in [
            ("running total", [2_000, 4_000]),
            ("array results", [5_000, 10_000]),
        ] {
            for rows in sizes {
                let has_array = label == "array results";
                let mut data = String::from(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c>"#);
                if has_array {
                    write!(
                        data,
                        r#"<c r="B1"><f t="array" ref="B1:B{rows}">A1*2</f><v>2</v></c>"#
                    )
                    .unwrap();
                }
                data.push_str("</row>");
                for row in 2..=rows {
                    if has_array {
                        write!(data, r#"<row r="{row}"><c r="B{row}"><v>2</v></c></row>"#).unwrap();
                    } else {
                        let prev = row - 1;
                        write!(
                            data,
                            r#"<row r="{row}"><c r="A{row}"><f>A{prev}+1</f><v>{row}</v></c></row>"#
                        )
                        .unwrap();
                    }
                }
                data.push_str("</sheetData>");
                let bytes = package(&[("Sheet1", data)], &[], None, &custom_styles(false));
                let range = CellRange::parse(&if has_array {
                    format!("B1:B{rows}")
                } else {
                    format!("A1:A{rows}")
                })
                .unwrap();
                let mut times = [Duration::ZERO; 3];
                for time in &mut times {
                    let mut journal = Journal::open(bytes.clone()).unwrap();
                    journal.append(Api::Native, num("A1", 9.0)).unwrap();
                    journal.used_range(0, crate::UsedRange::Stored).unwrap();
                    let start = Instant::now();
                    let result = black_box(
                        journal
                            .read_range(0, range, &ReadOptions::default())
                            .unwrap(),
                    );
                    *time = start.elapsed();
                    assert_eq!(result.cells.len(), rows);
                    assert!(
                        result.cells[usize::from(!has_array)..]
                            .iter()
                            .all(|cell| cell.value == ReadValue::Blank)
                    );
                }
                times.sort_unstable();
                println!(
                    "{label}, {rows} rows: {:.2} ms",
                    times[1].as_secs_f64() * 1000.0
                );
            }
        }
    }

    // The public benchmark emits this fixture. Keeping the Journal timing
    // here lets the benchmark exercise the private API on the same file.
    #[test]
    #[ignore = "oracle 14 performance measurement"]
    fn journal_range_read_cost() {
        use std::hint::black_box;
        use std::time::{Duration, Instant};

        let dir = std::env::var_os("OOXML_RANGE_BENCH_DIR").unwrap();
        let bytes = std::fs::read(std::path::Path::new(&dir).join("Numeric.xlsx")).unwrap();
        let range = CellRange::parse("A1:CV10000").unwrap();
        let opts = ReadOptions::default();
        for pending in [false, true] {
            let mut times = [Duration::ZERO; 5];
            for time in &mut times {
                let mut journal = Journal::open(bytes.clone()).unwrap();
                if pending {
                    journal.append(Api::Native, num("A1", 9.0)).unwrap();
                }
                // Warm worksheet indexes, while leaving each range read
                // to refresh its own calc inputs and query the strip.
                journal.used_range(0, crate::UsedRange::Stored).unwrap();
                let start = Instant::now();
                let result = black_box(journal.read_range(0, range, &opts).unwrap());
                *time = start.elapsed();
                assert_eq!(result.cells.len(), 1_000_000);
                let expected = if pending {
                    ReadValue::Blank
                } else {
                    ReadValue::Number(2.0)
                };
                assert_eq!(result.cells[1].value, expected);
            }
            times.sort_unstable();
            println!(
                "Journal pending={pending}: {:.2} ms",
                times[2].as_secs_f64() * 1000.0
            );
        }
    }
}

//! Dense range reads from the settled Journal shadow (ADR-0023 U4c).

use super::{Journal, JournalError};
use crate::read_range::PendingCacheMask;
use crate::{CellRange, RangeRead, ReadOptions};

impl Journal {
    /// Reads the shadow with pending cache strips applied to the projection.
    /// Style indices are internal to the shadow session.
    pub(crate) fn read_range(
        &mut self,
        sheet: usize,
        range: CellRange,
        options: &ReadOptions,
    ) -> Result<RangeRead, JournalError> {
        if self.broken {
            return Err(JournalError::Broken {
                at: self.commit_mark,
            });
        }
        self.settle()?;
        self.refresh_inputs().map_err(JournalError::Op)?;
        let inputs = self
            .calc_cache
            .as_ref()
            .expect("refreshed")
            .inputs
            .as_edit();
        let mask = PendingCacheMask::new(&mut self.shadow, inputs);
        self.shadow
            .worksheet_by_index(sheet)
            .and_then(|mut worksheet| match mask {
                PendingCacheMask::None => worksheet.read_range(range, options),
                _ => worksheet.read_range_with_cache_mask(
                    range,
                    options,
                    Some(&mut |workbook, at| mask.strips(workbook, sheet, at)),
                ),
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
        fixtures::{custom_styles, oracle_workbook, package},
        formula, num,
    };
    use crate::{CellIndex, DateRead, FormulaRead, ReadValue, SheetRef, Workbook};

    fn compare(seq: &mut Workbook, journal: &mut Journal, range: &str) {
        let range = CellRange::parse(range).unwrap();
        for dates in [DateRead::Typed, DateRead::Serial] {
            for formulas in [FormulaRead::Omit, FormulaRead::Text] {
                let opts = ReadOptions {
                    dates,
                    formulas,
                    ..ReadOptions::default()
                };
                assert_eq!(
                    journal.read_range(0, range, &opts).unwrap(),
                    seq.read_range(SheetRef::Index(0), range, &opts).unwrap(),
                );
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

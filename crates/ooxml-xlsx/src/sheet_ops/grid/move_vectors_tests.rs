//! ADR-0041 test oracle 1: Excel's own text for 20,160 references after a cut and paste
//! (`spikes/adr-0041`), against the rewriter. The classes F, X, U come from a brute-force cell-set
//! model written independently of `MoveSpec::classify`.

use std::collections::HashSet;

use super::move_ref::{MoveError, MoveSpec, Rewriter};
use crate::formula::lexer::Prefix;
use crate::{CellIndex, CellRange};

type Cells = HashSet<(u32, u32)>;

fn spike(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../spikes/adr-0041/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn full() -> bool {
    std::env::var_os("OOXML_FULL_ORACLES").is_some_and(|v| !v.is_empty() && v != "0")
}

fn excel(name: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    for line in spike(name).lines() {
        let mut parts = line.splitn(3, '|');
        let (k, i, f) = (
            parts.next().unwrap().parse::<usize>().unwrap(),
            parts.next().unwrap().parse::<usize>().unwrap(),
            parts.next().unwrap(),
        );
        if out.len() <= k {
            out.resize(k + 1, Vec::new());
        }
        assert_eq!(out[k].len(), i);
        out[k].push(f.to_owned());
    }
    out
}

fn rewrite(spec: &MoveSpec, text: &str) -> Result<Option<String>, MoveError> {
    Rewriter { spec, applies: &|p| matches!(p, Prefix::None), intersection: false, chart: false, name: false, moved: None }
        .rewrite(text)
}

fn cells(r: CellRange) -> Cells {
    (r.first.row..=r.last.row).flat_map(|row| (r.first.col..=r.last.col).map(move |col| (row, col))).collect()
}

/// `(case, S, rows, cols, refs)` of a `cases*.txt` file; `D` is given by its top-left cell.
fn cases(name: &str) -> Vec<(CellRange, i32, i32, Vec<String>)> {
    spike(name)
        .lines()
        .map(|line| {
            let mut f = line.split(';').skip(1);
            let s = CellRange::parse(f.next().unwrap()).unwrap();
            let d = CellIndex::parse(f.next().unwrap()).unwrap();
            let refs = f.next().unwrap().split(',').map(str::to_owned).collect();
            (s, d.row as i32 - s.first.row as i32, d.col as i32 - s.first.col as i32, refs)
        })
        .collect()
}

#[test]
fn excel_text_of_every_cell_reference_after_a_move() {
    let want = excel("out2.txt");
    let (mut f, mut x, mut u, mut e) = (0, 0, 0, 0);
    for (k, (s, rows, cols, refs)) in cases("cases.txt").into_iter().enumerate() {
        if !full() && k % 8 != 0 {
            continue;
        }
        let spec = MoveSpec::new(s, rows, cols).unwrap();
        let d = CellRange {
            first: CellIndex { row: (s.first.row as i32 + rows) as u32, col: (s.first.col as i32 + cols) as u32 },
            last: CellIndex { row: (s.last.row as i32 + rows) as u32, col: (s.last.col as i32 + cols) as u32 },
        };
        let (cs, cd) = (cells(s), cells(d));
        let union: Cells = cs.union(&cd).copied().collect();
        for (i, text) in refs.iter().enumerate() {
            let r = CellRange::parse(text).unwrap_or_else(|_| {
                let at = CellIndex::parse(text).unwrap();
                CellRange { first: at, last: at }
            });
            let cr = cells(r);
            let line = |a: (u32, u32), b: (u32, u32)| cells(CellRange {
                first: CellIndex { row: a.0, col: a.1 },
                last: CellIndex { row: b.0, col: b.1 },
            });
            let (r1, c1, r2, c2) = (r.first.row, r.first.col, r.last.row, r.last.col);
            let edge = [line((r1, c1), (r1, c2)), line((r2, c1), (r2, c2)), line((r1, c1), (r2, c1)), line((r1, c2), (r2, c2))]
                .iter()
                .any(|l| l.is_subset(&union));
            let formula = format!("SUM({text})");
            let got = rewrite(&spec, &formula);
            let label = format!("case {k} S={s} -> ({rows},{cols}) ref {text}");
            if cr.is_subset(&cs) {
                f += 1;
                let exp = format!("={}", got.as_ref().unwrap().as_deref().unwrap_or(&formula));
                assert_eq!(exp, want[k][i], "F {label}");
            } else if cr.is_subset(&cd) && cr.is_disjoint(&cs) {
                x += 1;
                assert_eq!(format!("={}", got.unwrap().unwrap()), want[k][i], "X {label}");
            } else if cr.is_disjoint(&union) || !edge {
                u += 1;
                assert_eq!(got, Ok(None), "U {label}");
                assert_eq!(format!("={formula}"), want[k][i], "U {label}");
            } else {
                e += 1;
                assert_eq!(got, Err(MoveError::Partial(text.clone())), "E {label}");
            }
        }
    }
    assert!(f > 0 && x > 0 && u > 0 && e > 0, "{f} {x} {u} {e}");
}

#[test]
fn excel_text_of_every_whole_row_and_column_reference() {
    let want = excel("out3.txt");
    let mut checked = 0;
    for (k, (s, rows, cols, refs)) in cases("cases3.txt").into_iter().enumerate() {
        if !full() && k % 4 != 0 {
            continue;
        }
        let spec = MoveSpec::new(s, rows, cols).unwrap();
        for (i, text) in refs.iter().enumerate() {
            // no whole line lies in a block, and the short edge of a whole row or column is at the
            // sheet border: Excel left every one of them alone
            let formula = format!("SUM({text})");
            assert_eq!(rewrite(&spec, &formula), Ok(None), "case {k} S={s} ref {text}");
            assert_eq!(want[k][i], format!("={formula}"), "case {k} ref {text}");
            checked += 1;
        }
    }
    assert!(checked > 0);
}

//! `dependents_of_seeds` adds the seed formulas the walk did not find, once each, in seed order
//! (a row op seeds every formula it rewrites). `VERIFY_SEED_DEDUP` (on in tests) compares every
//! call with the search it replaced; these pin the cases directly.

use super::fixtures::large_workbook;
use crate::formula::precedents::Rect;
use crate::{CellIndex, Workbook};

#[test]
fn seed_formulas_are_added_once_in_order_after_the_walk() {
    let mut wb = Workbook::from_bytes(large_workbook(10)).unwrap();
    // `K{r}` = `A{r}*2`
    let k = |row: u32| *wb.ts_census().ts_by_pos().get(&(0, CellIndex { row, col: 10 })).unwrap();
    let (k2, k3, k5) = (k(1), k(2), k(4));
    // a seed repeated
    assert_eq!(*wb.dependents_of_seeds(&[k3, k3], Vec::new()).ts_formulas(), [k3]);
    // a seed the walk found already (`A3` is read by `K3`)
    assert_eq!(*wb.dependents_of_seeds(&[k3, k5], vec![Rect::cell(0, 2, 0)]).ts_formulas(), [k3, k5]);
    // seed order, not id order
    assert_eq!(*wb.dependents_of_seeds(&[k5, k2], Vec::new()).ts_formulas(), [k5, k2]);
}

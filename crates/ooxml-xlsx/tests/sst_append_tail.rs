//! #984: a new shared string is appended from the table's tail; the table is checked once.

mod common;

use common::*;
use ooxml_xlsx::{Error, Workbook};

const SST: &str = "xl/sharedStrings.xml";

fn seed() -> Vec<u8> {
    let mut wb = Workbook::new().unwrap();
    wb.add_worksheet().unwrap().write_string(0, 0, "seed").unwrap();
    wb.to_bytes().unwrap()
}

fn write(input: &[u8], strings: &[&str]) -> (Workbook, ooxml_xlsx::Result<()>) {
    let mut wb = Workbook::from_bytes(input.to_vec()).unwrap();
    let r = (|| {
        let mut ws = wb.worksheet().unwrap();
        for (i, s) in strings.iter().enumerate() {
            ws.write_string(i as u32 + 1, 0, s)?;
        }
        Ok(())
    })();
    (wb, r)
}

#[test]
fn appends_land_before_a_trailing_extlst_and_counts_follow() {
    let input = seed();
    let t = text(&input, SST);
    let input = rebuild(&input, &[(SST, t.replacen("</sst>", "<extLst/></sst>", 1).into_bytes())]);
    let (wb, r) = write(&input, &["b", "c", "seed", "d"]);
    r.unwrap();
    let out = text(&wb.to_bytes().unwrap(), SST);
    assert!(out.contains("<si><t>seed</t></si><si><t>b</t></si><si><t>c</t></si><si><t>d</t></si><extLst/></sst>"), "{out}");
    assert!(out.contains("uniqueCount=\"4\""), "{out}");
    assert!(out.contains("count=\"5\""), "{out}");
}

#[test]
fn out_of_order_table_is_refused_unchanged_on_every_write() {
    let input = seed();
    let t = text(&input, SST);
    let input = rebuild(&input, &[(SST, t.replacen("</sst>", "<extLst/><si><t>late</t></si></sst>", 1).into_bytes())]);
    for strings in [&["x"][..], &["x", "y"][..]] {
        let (wb, r) = write(&input, strings);
        assert!(matches!(r, Err(Error::Core(ooxml_core::Error::UnresolvedSibling(_)))), "{r:?}");
        assert_eq!(text(&wb.to_bytes().unwrap(), SST), text(&input, SST));
    }
}

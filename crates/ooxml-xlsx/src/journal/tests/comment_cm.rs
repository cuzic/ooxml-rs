//! ADR-0039 M3 CM: `Journal::set_comment`/`remove_comment`/`comment` and the note box size.

use crate::{CellIndex, CellRange, Journal, SheetRef};

const S: SheetRef<'static> = SheetRef::Index(0);

fn at(a1: &str) -> CellIndex {
    CellIndex::parse(a1).unwrap()
}

fn part(bytes: &[u8], name: &str) -> String {
    let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
    String::from_utf8(pkg.read_part(name).unwrap().to_vec()).unwrap()
}

fn vml(j: &mut Journal) -> String {
    let bytes = j.to_bytes().unwrap();
    let pkg = ooxml_core::Package::from_bytes(bytes).unwrap();
    let name = pkg.part_names().find(|n| n.ends_with(".vml")).expect("a vml part").to_owned();
    String::from_utf8(pkg.read_part(&name).unwrap().to_vec()).unwrap()
}

#[test]
fn a_comment_has_its_size_in_style_and_anchor_and_reads_back() {
    let mut j = Journal::new().unwrap();
    j.set_comment(S, at("B2"), "hi", "Ann", 300, 100).unwrap();
    let v = vml(&mut j);
    assert!(v.contains("width:300px;height:100px"), "{v}");
    // B2: left = 2, x_offset = 15, top = 0, y_offset = 10: the end is 315 px right, 110 px down
    assert!(v.contains("<x:Anchor>2, 15, 0, 10, 6, 59, 5, 10</x:Anchor>"), "{v}");
    assert_eq!(j.comment(S, at("B2")).unwrap(), Some(("Ann".into(), "hi".into(), Some((300, 100)))));
    assert_eq!(j.comment(S, at("B3")).unwrap(), None);
}

#[test]
fn assignment_replaces_and_none_removes_and_is_a_no_op_without_a_note() {
    let mut j = Journal::new().unwrap();
    j.remove_comment(S, at("A1")).unwrap();
    assert_eq!(j.current_seq(), 0, "removing nothing logs nothing");
    j.set_comment(S, at("A1"), "one", "Ann", 144, 79).unwrap();
    let seq = j.current_seq();
    j.set_comment(S, at("A1"), "two", "Bob", 200, 90).unwrap();
    assert_eq!(j.current_seq(), seq + 2, "remove then add");
    assert_eq!(j.comment(S, at("A1")).unwrap(), Some(("Bob".into(), "two".into(), Some((200, 90)))));
    assert_eq!(vml(&mut j).matches("<v:shape ").count(), 1);
    j.remove_comment(S, at("A1")).unwrap();
    assert_eq!(j.comment(S, at("A1")).unwrap(), None);
}

#[test]
fn refusals_leave_the_bytes_and_the_log_alone() {
    let mut j = Journal::new().unwrap();
    j.merge(S, CellRange::parse("A1:B2").unwrap(), false).unwrap();
    j.set_comment(S, at("A1"), "x", "Ann", 144, 79).unwrap();
    let (bytes, seq) = (j.to_bytes().unwrap(), j.current_seq());
    for (cell, w, h) in [("B2", 144, 79), ("C3", 0, 79), ("C3", 144, 100_001)] {
        assert!(j.set_comment(S, at(cell), "y", "Bob", w, h).is_err(), "{cell} {w} {h}");
        assert_eq!((j.to_bytes().unwrap(), j.current_seq()), (bytes.clone(), seq));
    }
    let e = j.set_comment(S, at("B2"), "y", "Bob", 144, 79).unwrap_err();
    assert_eq!(e.kind(), "MergedCell");
    assert_eq!(part(&j.to_bytes().unwrap(), "[Content_Types].xml"), part(&bytes, "[Content_Types].xml"));
}

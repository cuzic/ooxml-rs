//! ADR-0039 M3 DN: `replace_defined_name` / `remove_defined_name` on the Journal public API.

use crate::{Error, Journal, NameScope};

fn two_sheets() -> Journal {
    let mut j = Journal::new().unwrap();
    j.add_sheet("Two", 1).unwrap();
    j
}

fn names(j: &mut Journal) -> Vec<(String, String, Option<String>, bool, NameScope)> {
    j.defined_names().unwrap().into_iter().map(|d| (d.name, d.formula, d.comment, d.hidden, d.scope)).collect()
}

#[test]
fn replace_writes_the_hidden_flag_and_comment_and_survives_save() {
    let mut j = two_sheets();
    j.replace_defined_name("Rng", "Sheet1!$A$1", None, Some("note"), true).unwrap();
    let saved = j.to_bytes().unwrap();
    let mut back = Journal::from_bytes(saved).unwrap();
    assert_eq!(names(&mut back), vec![("Rng".into(), "Sheet1!$A$1".into(), Some("note".into()), true, NameScope::Workbook)]);
}

#[test]
fn replace_drops_what_the_new_name_lacks_and_keeps_one_op() {
    let mut j = two_sheets();
    j.replace_defined_name("Rng", "Sheet1!$A$1", None, Some("note"), true).unwrap();
    let seq = j.current_seq();
    j.replace_defined_name("Rng", "Sheet1!$B$2", None, None, false).unwrap();
    assert_eq!(j.current_seq(), seq + 1, "remove and add are one op");
    assert_eq!(names(&mut j), vec![("Rng".into(), "Sheet1!$B$2".into(), None, false, NameScope::Workbook)]);
    // an equal name logs nothing
    j.replace_defined_name("Rng", "Sheet1!$B$2", None, None, false).unwrap();
    assert_eq!(j.current_seq(), seq + 1);
    // the same attributes: updated in place
    j.replace_defined_name("Rng", "Sheet1!$C$3", None, None, false).unwrap();
    assert_eq!(names(&mut j)[0].1, "Sheet1!$C$3");
}

#[test]
fn remove_deletes_and_a_missing_name_logs_nothing() {
    let mut j = two_sheets();
    j.replace_defined_name("Rng", "Sheet1!$A$1", Some(1), None, false).unwrap();
    j.replace_defined_name("Rng", "Sheet1!$A$2", None, None, false).unwrap();
    let seq = j.current_seq();
    j.remove_defined_name("Gone", None).unwrap();
    j.remove_defined_name("Rng", Some(0)).unwrap();
    assert_eq!(j.current_seq(), seq);
    j.remove_defined_name("Rng", Some(1)).unwrap();
    assert_eq!(names(&mut j), vec![("Rng".into(), "Sheet1!$A$2".into(), None, false, NameScope::Workbook)]);
}

#[test]
fn a_sheet_scope_follows_its_sheet_across_move_sheet() {
    let mut j = two_sheets();
    j.replace_defined_name("Loc", "Two!$A$1", Some(1), None, false).unwrap();
    j.move_sheet(1, 0).unwrap();
    assert_eq!(names(&mut j)[0].4, NameScope::Sheet(0));
    let mut back = Journal::from_bytes(j.to_bytes().unwrap()).unwrap();
    assert_eq!(names(&mut back)[0].4, NameScope::Sheet(0));
}

#[test]
fn a_refused_replace_changes_nothing() {
    let mut j = two_sheets();
    j.replace_defined_name("Rng", "Sheet1!$A$1", None, Some("c"), false).unwrap();
    let (bytes, seq) = (j.to_bytes().unwrap(), j.current_seq());
    let cases: [(&str, Result<(), Error>); 4] = [
        ("empty formula", j.replace_defined_name("Rng", "", None, None, false)),
        ("case-only difference", j.replace_defined_name("rng", "1", None, None, false)),
        ("invalid name", j.replace_defined_name("1bad", "1", None, None, false)),
        ("scope past the sheets", j.replace_defined_name("Z", "1", Some(7), None, false)),
    ];
    for (what, r) in cases {
        assert!(r.is_err(), "{what}");
    }
    assert_eq!((j.to_bytes().unwrap(), j.current_seq()), (bytes, seq), "Err => byte-identical, nothing logged");
}

#[test]
fn replace_is_in_place_and_keeps_attributes_the_native_cannot_read() {
    use super::fixed::rezip_replace;
    let mut j = two_sheets();
    j.set_global_defined_names([("First", "Sheet1!$A$1"), ("Macro", "Sheet1!$A$2"), ("Last", "Sheet1!$A$3")]).unwrap();
    let base = rezip_replace(
        &j.to_bytes().unwrap(),
        "xl/workbook.xml",
        "<definedName name=\"Macro\"",
        "<definedName name=\"Macro\" function=\"1\" vbProcedure=\"1\" description=\"d\"",
    );
    let part = |bytes: &[u8]| {
        let pkg = ooxml_core::Package::from_bytes(bytes.to_vec()).unwrap();
        String::from_utf8(pkg.read_part("xl/workbook.xml").unwrap().to_vec()).unwrap()
    };
    for (comment, hidden) in [(Some("note"), true), (None, false)] {
        let mut j = Journal::from_bytes(base.clone()).unwrap();
        j.replace_defined_name("Macro", "Sheet1!$A$2", None, Some("first"), true).unwrap();
        j.replace_defined_name("Macro", "Sheet1!$B$2", None, comment, hidden).unwrap();
        let xml = part(&j.to_bytes().unwrap());
        for kept in ["function=\"1\"", "vbProcedure=\"1\"", "description=\"d\""] {
            assert!(xml.contains(kept), "{kept} survives: {xml}");
        }
        let at = |n: &str| xml.find(&format!("name=\"{n}\"")).unwrap();
        assert!(at("First") < at("Macro") && at("Macro") < at("Last"), "position kept");
        assert_eq!(xml.contains("comment="), comment.is_some(), "comment {comment:?}");
        assert_eq!(xml.contains("hidden="), hidden, "hidden {hidden}");
    }
}

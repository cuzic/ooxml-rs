//! ADR-0039 M3 DV: `Journal::replace_validation` and `Journal::validations`.

use crate::{ErrorStyle, Journal, SheetRef, Validation, ValidationOperator, ValidationType};

const S: SheetRef<'static> = SheetRef::Index(0);

fn sqrefs(j: &mut Journal) -> Vec<String> {
    j.validations(S).unwrap().into_iter().map(|v| v.sqref).collect()
}

#[test]
fn replace_removes_the_exact_old_one_adds_the_new_and_moves_it_last() {
    let mut j = Journal::new().unwrap();
    j.replace_validation(S, None, "A1", &Validation::list(&["a", "b"])).unwrap();
    j.replace_validation(S, None, "C1:C3", &Validation::custom("1>0")).unwrap();
    let seq = j.current_seq();
    j.replace_validation(S, Some("A1"), "A1 B2:B5", &Validation::list(&["x"])).unwrap();
    assert_eq!(j.current_seq(), seq + 2, "one removal and one addition");
    assert_eq!(sqrefs(&mut j), ["C1:C3", "A1 B2:B5"]);
    // an old sqref that is not there is skipped
    j.replace_validation(S, Some("Z9"), "D1", &Validation::custom("1>0")).unwrap();
    assert_eq!(sqrefs(&mut j), ["C1:C3", "A1 B2:B5", "D1"]);
}

#[test]
fn an_empty_new_sqref_only_removes_and_nothing_to_do_logs_nothing() {
    let mut j = Journal::new().unwrap();
    j.replace_validation(S, None, "A1", &Validation::list(&["a"])).unwrap();
    let seq = j.current_seq();
    j.replace_validation(S, Some("B1"), "", &Validation::list(&["a"])).unwrap();
    j.replace_validation(S, None, "", &Validation::list(&["a"])).unwrap();
    assert_eq!(j.current_seq(), seq);
    j.replace_validation(S, Some("A1"), "", &Validation::list(&["a"])).unwrap();
    assert!(sqrefs(&mut j).is_empty());
}

#[test]
fn a_refused_replacement_keeps_the_bytes_and_the_log_and_the_old_rule() {
    let mut j = Journal::new().unwrap();
    j.replace_validation(S, None, "A1", &Validation::list(&["a"])).unwrap();
    j.replace_validation(S, None, "B1:B3", &Validation::custom("1>0")).unwrap();
    let (bytes, seq) = (j.to_bytes().unwrap(), j.current_seq());
    // overlap with B1:B3, a comma in a list item, a bad sqref: the removal of A1 is undone each time
    let overlap = j.replace_validation(S, Some("A1"), "B2", &Validation::list(&["a"])).unwrap_err();
    assert_eq!(overlap.kind(), "ValidationOverlap");
    assert!(j.replace_validation(S, Some("A1"), "A1", &Validation::list(&["a,b"])).is_err());
    assert!(j.replace_validation(S, Some("A1"), "not a range", &Validation::list(&["a"])).is_err());
    assert_eq!((j.to_bytes().unwrap(), j.current_seq()), (bytes, seq));
    assert_eq!(sqrefs(&mut j), ["A1", "B1:B3"]);
}

#[test]
fn the_typed_read_has_every_field() {
    let mut j = Journal::new().unwrap();
    let v = Validation::compare(ValidationType::Decimal, ValidationOperator::NotBetween, "0", Some("1"))
        .allow_blank(true)
        .input_message("pt", "pm")
        .error_message("et", "em", ErrorStyle::Warning)
        .show_messages(false, true);
    j.replace_validation(S, None, "A1:A9", &v).unwrap();
    j.replace_validation(S, None, "C1", &Validation::list(&["a", "b"]).hide_dropdown(true)).unwrap();
    let r = j.validations(S).unwrap();
    assert_eq!(r[0].kind, Some(ValidationType::Decimal));
    assert_eq!(r[0].operator, Some(ValidationOperator::NotBetween));
    assert_eq!((r[0].formula1.as_deref(), r[0].formula2.as_deref()), (Some("0"), Some("1")));
    assert!(r[0].allow_blank && !r[0].show_input && r[0].show_error && !r[0].hide_dropdown);
    assert_eq!(r[0].error_style, Some(ErrorStyle::Warning));
    assert_eq!((r[0].error_title.as_deref(), r[0].error.as_deref()), (Some("et"), Some("em")));
    assert_eq!((r[0].prompt_title.as_deref(), r[0].prompt.as_deref()), (Some("pt"), Some("pm")));
    assert_eq!(r[1].formula1.as_deref(), Some("\"a,b\""));
    assert!(r[1].hide_dropdown && r[1].unsupported.is_none() && r[1].operator.is_none());
}

#[test]
fn a_structural_edit_moves_the_ranges_the_read_reports() {
    let mut j = Journal::new().unwrap();
    j.replace_validation(S, None, "B2:B3", &Validation::custom("1>0")).unwrap();
    j.insert_rows(S, 1, 2).unwrap();
    assert_eq!(sqrefs(&mut j), ["B4:B5"]);
}

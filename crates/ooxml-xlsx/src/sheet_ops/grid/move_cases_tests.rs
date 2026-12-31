//! ADR-0041 test oracle 1, the named spike cases c1-c28 (`spikes/adr-0041/mvspike*.out`).
//! `T(text)`: Excel's text (after `=`). `Partial` / `Implicit`: the ADR refuses where Excel's text
//! is only the old reference or an `@` formula.

use super::move_ref::{MoveError, MoveSpec, Moved, Rewriter};
use crate::formula::lexer::Prefix;
use crate::{CellIndex, CellRange};

#[derive(Clone, Copy)]
enum Want {
    T(&'static str),
    Partial,
    Implicit,
}
use Want::{Implicit, Partial, T};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A cell formula of the moved sheet (rule I applies).
    Cell,
    /// A cell formula of sheet `T` (references carry `S!`).
    Other,
    /// A formula that is dynamic or an array (no rule I).
    Dynamic,
    /// A formula of a cell that moves with the block.
    Moved,
    /// Conditional formatting, data validation (rule I applies).
    Cf,
    /// A list data validation source.
    List,
    Name,
    Chart,
}
use Kind::{Cell, Cf, Chart, Dynamic, List, Moved as Mv, Name, Other};

const MAXR: &str = "1048576";

fn spec(s: &str, to: &str) -> MoveSpec {
    let s = s.replace("{M}", MAXR);
    let s = if let Some((a, b)) = s.split_once(':') {
        let whole_col = |x: &str| x.chars().all(|c| c.is_ascii_alphabetic());
        let whole_row = |x: &str| x.chars().all(|c| c.is_ascii_digit());
        if whole_col(a) && whole_col(b) {
            format!("{a}1:{b}{MAXR}")
        } else if whole_row(a) && whole_row(b) {
            format!("A{a}:XFD{b}")
        } else {
            s
        }
    } else {
        s
    };
    let s = CellRange::parse(&s).unwrap();
    let to = CellIndex::parse(to).unwrap();
    MoveSpec::new(
        s,
        i32::try_from(i64::from(to.row) - i64::from(s.first.row)).unwrap(),
        i32::try_from(i64::from(to.col) - i64::from(s.first.col)).unwrap(),
    )
    .unwrap()
}

fn run(spec: &MoveSpec, kind: Kind, text: &str) -> Result<Option<String>, MoveError> {
    let applies = |p: &Prefix| match p {
        Prefix::None => matches!(kind, Cell | Dynamic | Mv | Cf | List),
        Prefix::Sheet(s) => s == "S",
        _ => false,
    };
    let no_name = |_: &str| false;
    Rewriter {
        spec,
        applies: &applies,
        intersection: matches!(kind, Cell | Other | Mv | Cf),
        chart: kind == Chart,
        name: kind == Name,
        moved: (kind == Mv).then_some(Moved { translate: false, is_name: &no_name }),
    }
    .rewrite(text)
}

fn check(case: &str, spec: &MoveSpec, kind: Kind, text: &str, want: Want) {
    let got = run(spec, kind, text);
    let label = format!("{case}: {text}");
    match want {
        T(excel) => {
            let after = got.unwrap_or_else(|e| panic!("{label}: refused {e:?}")).unwrap_or_else(|| text.to_owned());
            assert_eq!(after, excel, "{label}");
        }
        Partial => assert!(matches!(got, Err(MoveError::Partial(_))), "{label}: {got:?}"),
        Implicit => assert!(matches!(got, Err(MoveError::Implicit(_))), "{label}: {got:?}"),
    }
}

#[test]
fn the_named_spike_cases() {
    let mut e_whole = 0;
    #[rustfmt::skip]
    let table: &[(&str, &str, &str, Kind, &str, Want)] = &[
        ("c1", "A1:B2", "C5", Cell, "SUM(A1:B2)", T("SUM(C5:D6)")),
        ("c1", "A1:B2", "C5", Cell, "A1", T("C5")),
        ("c1", "A1:B2", "C5", Cell, "$A$1", T("$C$5")),
        ("c1", "A1:B2", "C5", Cell, "A1:B1", Implicit),
        ("c1", "A1:B2", "C5", Cell, "B2", T("D6")),
        ("c2", "A1:A5", "F1", Cell, "SUM(A1:A10)", Partial),
        ("c2", "A1:A5", "F1", Cell, "SUM(A3:A12)", Partial),
        ("c2", "A1:A5", "F1", Cell, "SUM(A1:A5)", T("SUM(F1:F5)")),
        ("c2", "A1:A5", "F1", Cell, "SUM(A2:A3)", T("SUM(F2:F3)")),
        ("c3a", "A10", "A12", Cell, "SUM(A1:A10)", Partial),
        ("c3a", "A10", "A12", Cell, "SUM(A5:A10)", Partial),
        ("c3a", "A10", "A12", Cell, "A10", T("A12")),
        ("c3a", "A10", "A12", Cell, "SUM(A10:A20)", Partial),
        ("c3b", "A10", "B10", Cell, "SUM(A1:A10)", Partial),
        ("c3b", "A10", "B10", Cell, "SUM(A10:B10)", Partial),
        ("c3c", "A1", "A15", Cell, "SUM(A1:A10)", Partial),
        ("c3d", "A9:A10", "A11", Cell, "SUM(A1:A10)", Partial),
        ("c3d", "A9:A10", "A11", Cell, "SUM(A9:A10)", T("SUM(A11:A12)")),
        ("c3e", "B1:C1", "B3", Cell, "SUM(A1:C1)", Partial),
        ("c3e", "B1:C1", "B3", Cell, "SUM(B1:D1)", Partial),
        ("c3f", "A10:B10", "A12", Cell, "SUM(A1:B10)", Partial),
        ("c3g", "A10", "A5", Cell, "SUM(A1:A10)", Partial),
        ("c4", "A1:B2", "E5", Cell, "E5", T("#REF!")),
        ("c4", "A1:B2", "E5", Cell, "SUM(E5:E6)", T("SUM(#REF!)")),
        ("c4", "A1:B2", "E5", Cell, "SUM(E5:E20)", Partial),
        ("c4", "A1:B2", "E5", Cell, "SUM(D4:G7)", T("SUM(D4:G7)")),
        ("c4", "A1:B2", "E5", Cell, "SUM(E5:F6)", T("SUM(#REF!)")),
        ("c4", "A1:B2", "E5", Cell, "$F$6", T("#REF!")),
        ("c4", "A1:B2", "E5", Cell, "SUM(F6:G6)", Partial),
        ("c5", "A1:A3", "A2", Cell, "A1", T("A2")),
        ("c5", "A1:A3", "A2", Cell, "A3", T("A4")),
        ("c5", "A1:A3", "A2", Cell, "SUM(A1:A3)", T("SUM(A2:A4)")),
        ("c5", "A1:A3", "A2", Cell, "A4", T("#REF!")),
        ("c5", "A1:A3", "A2", Cell, "SUM(A3:A4)", Partial),
        ("c5", "A1:A3", "A2", Cell, "SUM(A2:A3)", T("SUM(A3:A4)")),
        ("c5", "A1:A3", "A2", Cell, "SUM(A1:A4)", Partial),
        ("c5", "A1:A3", "A2", Cell, "SUM(A4:A5)", Partial),
        // moved formulas keep their own references under § 2.1
        ("c6", "A1:C1", "D5", Mv, "F5+E5+$B$1+B1+A2", T("#REF!+#REF!+$E$5+E5+A2")),
        ("c6", "A1:C1", "D5", Mv, "A1", T("D5")),
        ("c6", "A1:C1", "D5", Mv, "Z1", T("Z1")),
        ("c6b", "A1:B1", "B1", Mv, "B1+C1", T("C1+#REF!")),
        ("c6b", "A1:B1", "B1", Mv, "A1+C1", T("B1+#REF!")),
        ("c7", "A1:B2", "C5", Other, "S!A1", T("S!C5")),
        ("c7", "A1:B2", "C5", Other, "SUM(S!A1:B2)", T("SUM(S!C5:D6)")),
        ("c7", "A1:B2", "C5", Other, "SUM(S:U!A1)", T("SUM(S:U!A1)")),
        ("c7", "A1:B2", "C5", Other, "SUM(S!A1:A9)", Partial),
        ("c7", "A1:B2", "C5", Other, "SUM(S:T!A1:B2)", T("SUM(S:T!A1:B2)")),
        // names (R-n): a relative axis keeps the name as it is
        ("c8", "A1:B2", "C5", Name, "S!$A$1:$B$2", T("S!$C$5:$D$6")),
        ("c8", "A1:B2", "C5", Name, "S!$A$1:$A$10", Partial),
        ("c8", "A1:B2", "C5", Name, "S!$B$2", T("S!$D$6")),
        ("c8", "A1:B2", "C5", Name, "S!$A$1+S!$Z$1", T("S!$C$5+S!$Z$1")),
        ("c8", "A1:B2", "C5", Name, "S!B2", T("S!B2")),
        ("c14", "A1:B2", "C5", Name, "S!A1", T("S!A1")),
        ("c21", "A1:B2", "C5", Name, "S!A1", T("S!A1")),
        ("c28", "A1:B2", "C5", Name, "S!A1", T("S!A1")),
        ("c9a", "A1:A10", "C1", Cf, "A1>0", T("C1>0")),
        ("c9a", "A1:A10", "C1", Cf, "$A$1>0", T("$C$1>0")),
        ("c9a", "A1:A10", "C1", Cf, "SUM($A$1:$A$10)>0", T("SUM($C$1:$C$10)>0")),
        ("c9b", "A1:A5", "C1", Cf, "A1>0", T("C1>0")),
        ("c9b", "A1:A5", "C1", Cf, "$A$1>0", T("$C$1>0")),
        ("c9c", "A1", "C1", Cf, "A1>0", T("C1>0")),
        ("c9d", "A1", "C1", Cf, "A1>0", T("C1>0")),
        ("c10", "A1:A5", "B1", List, "$A$1:$A$5", T("$B$1:$B$5")),
        ("c10", "A1:A5", "B1", List, "$A$1:$A$9", Partial),
        ("c10", "A1:A5", "B1", Cf, "A3", T("B3")),
        ("c11", "A:A", "C1", Cell, "SUM(A:A)", T("SUM(C:C)")),
        ("c11", "A:A", "C1", Cell, "A5", T("C5")),
        ("c11", "A:A", "C1", Cell, "SUM(A1:A10)", T("SUM(C1:C10)")),
        ("c11b", "A:A", "C1", Cell, "SUM(A:A)", T("SUM(C:C)")),
        ("c11b", "A:A", "C1", Cell, "SUM(A:B)", Partial),
        ("c12", "A1:A3", "C5", Chart, "S!$A$1:$A$3", T("S!$C$5:$C$7")),
        ("c12", "A1:A3", "C5", Chart, "S!$A$1:$A$9", Partial),
        ("c13", "A1:A3", "F1", Cell, "A1", T("F1")),
        ("c13", "A1:A3", "F1", Cell, "A2", T("F2")),
        ("c13", "A1:A3", "F1", Cell, "A3", T("F3")),
        ("c13", "A1:A3", "F1", Cell, "A4", T("A4")),
        ("c13", "A1:A3", "F1", Cell, "A5", T("A5")),
        ("c15", "1:2", "A5", Cell, "SUM(2:2)", T("SUM(6:6)")),
        ("c16", "A1:B2", "C5", Cell, "$A1", T("$C5")),
        ("c16", "A1:B2", "C5", Cell, "A$1", T("C$5")),
        ("c16", "A1:B2", "C5", Cell, "SUM($A$1:B2)", T("SUM($C$5:D6)")),
        ("c16", "A1:B2", "C5", Cell, "SUM($A1:$B2)", T("SUM($C5:$D6)")),
        ("c16", "A1:B2", "C5", Name, "S!$A1", T("S!$A1")),
        ("c16", "A1:B2", "C5", Name, "S!A$1:B$2", T("S!A$1:B$2")),
        ("c16", "A1:B2", "C5", Name, "S!$A$1:$B$2", T("S!$C$5:$D$6")),
        ("c16", "A1:B2", "C5", Name, "S!$1:$2", T("S!$1:$2")),
        // bare ranges: Excel shows `@` (implicit intersection) wherever the old text is kept
        ("c18", "A1:B2", "C5", Cell, "A1:B1", Implicit),
        ("c18", "A1:B2", "C5", Cell, "A1:A2", Implicit),
        ("c18", "A1:B2", "C5", Cell, "A1", T("C5")),
        ("c18", "A1:B2", "C5", Cell, "INDEX(A1:B1,1,2)", T("INDEX(C5:D5,1,2)")),
        ("c18", "A1:B2", "C5", Cell, "(A1:B1)", Implicit),
        ("c18", "A1:B2", "C5", Cell, "A1:B1+0", Implicit),
        ("c18", "A1:B2", "C5", Cell, "$A$1:$B$1", Implicit),
        ("c18", "A1:B2", "C5", Cell, "A1:B2", Implicit),
        ("c18", "A1:B2", "C5", Dynamic, "A1:B1", T("C5:D5")),
        ("c18", "A1:B2", "C5", Dynamic, "SUM(A1:B1)", T("SUM(C5:D5)")),
        ("c18", "A1:B2", "C5", Dynamic, "A1:A2", T("C5:C6")),
        ("c19", "A1:B2", "C5", Cell, "A1:B1", Implicit),
        ("c19", "A1:B2", "C5", Cell, "SUM(A1:B1)", T("SUM(C5:D5)")),
        ("c20", "A:A", "C1", Cell, "SUM(A:A)", T("SUM(C:C)")),
        ("c20", "A:A", "C1", Cell, "SUM(2:2)", T("SUM(2:2)")),
        ("c20", "A:A", "C1", Cell, "A:A", Implicit),
        ("c22", "A1:B2", "C5", Cell, "ABS(A1:B1)", Implicit),
        ("c22", "A1:B2", "C5", Cell, "IF(A1:B1>0,1,0)", Implicit),
        ("c22", "A1:B2", "C5", Cell, "A1:B1>0", Implicit),
        ("c22", "A1:B2", "C5", Cell, "VLOOKUP(1,A1:B2,2,0)", T("VLOOKUP(1,C5:D6,2,0)")),
        ("c22", "A1:B2", "C5", Cell, "SUMPRODUCT(A1:B1)", T("SUMPRODUCT(C5:D5)")),
        ("c22", "A1:B2", "C5", Cell, "ROWS(A1:B1)", T("ROWS(C5:D5)")),
        ("c22", "A1:B2", "C5", Cell, "-A1:B1", Implicit),
        ("c22", "A1:B2", "C5", Cell, "ABS(A1:A2)", Implicit),
        ("c22", "A1:B2", "C5", Cell, "MATCH(1,A1:B1,0)", T("MATCH(1,C5:D5,0)")),
        ("c22", "A1:B2", "C5", Cell, "SUM(A1:B1,A1:B1)", T("SUM(C5:D5,C5:D5)")),
        ("c23", "A1:B2", "E5", Other, "S!E5", T("S!#REF!")),
        ("c23", "A1:B2", "E5", Other, "SUM(S!E5:F6)", T("SUM(S!#REF!)")),
        ("c23", "A1:B2", "E5", Other, "S!F6+1", T("S!#REF!+1")),
        ("c24", "A1:A3", "C1", Cell, "SUM(A:A)", T("SUM(A:A)")),
        ("c24", "A1:A3", "C1", Cell, "SUM(1:1)", T("SUM(1:1)")),
        ("c24", "A1:A3", "C1", Cell, "SUM(A1:A1048576)", T("SUM(A1:A1048576)")),
        ("c25", "A:A", "C1", Other, "SUM(S!C:C)", T("SUM(S!#REF!)")),
        ("c25", "A:A", "C1", Other, "SUM(S!C:D)", Partial),
        ("c25", "A:A", "C1", Other, "SUM(S!B:C)", Partial),
        ("c25", "A:A", "C1", Other, "SUM(S!A:C)", Partial),
        ("c25", "A:A", "C1", Other, "SUM(S!A:A)", T("SUM(S!C:C)")),
        ("c25", "A:A", "C1", Other, "SUM(S!A:B)", Partial),
        ("c25", "A:A", "C1", Other, "S!C5", T("S!#REF!")),
        ("c25", "A:A", "C1", Other, "SUM(S!C1:C3)", T("SUM(S!#REF!)")),
        ("c26", "A:B", "B1", Other, "SUM(S!C:C)", T("SUM(S!#REF!)")),
        ("c26", "A:B", "B1", Other, "SUM(S!B:C)", Partial),
        ("c26", "A:B", "B1", Other, "SUM(S!A:B)", T("SUM(S!B:C)")),
        ("c26", "A:B", "B1", Other, "SUM(S!C:D)", Partial),
        ("c26", "A:B", "B1", Other, "SUM(S!A:C)", Partial),
        ("c26", "A:B", "B1", Other, "SUM(S!B:B)", T("SUM(S!C:C)")),
        ("c27", "1:1", "A3", Other, "SUM(S!3:3)", T("SUM(S!#REF!)")),
        ("c27", "1:1", "A3", Other, "SUM(S!3:4)", Partial),
        ("c27", "1:1", "A3", Other, "SUM(S!2:3)", Partial),
        ("c27", "1:1", "A3", Other, "SUM(S!1:3)", Partial),
    ];
    for (case, s, to, kind, text, want) in table {
        let spec = spec(s, to);
        check(case, &spec, *kind, text, *want);
        if matches!(*case, "c25" | "c26" | "c27") && matches!(want, Partial) {
            e_whole += 1;
        }
    }
    assert_eq!(e_whole, 10, "the ten E references of c25-c27");
}

/// ADR-0041 § 2.3: with `translate`, a reference into the block follows first (so `$A1` keeps
/// its mark and reaches the moved cell); every other reference takes openpyxl's shift.
#[test]
fn translate_follows_before_it_shifts() {
    let spec = spec("A1:B1", "B2");
    let none = |_: &str| false;
    let run = |text: &str| {
        Rewriter {
            spec: &spec,
            applies: &|p| matches!(p, Prefix::None),
            intersection: false,
            chart: false,
            name: false,
            moved: Some(Moved { translate: true, is_name: &none }),
        }
        .rewrite(text)
    };
    assert_eq!(run("$A1"), Ok(Some("$B2".into())));
    assert_eq!(run("C9"), Ok(Some("D10".into())));
    assert_eq!(run("B1"), Ok(Some("C2".into())));
    assert_eq!(run("$Z$9"), Ok(None));
}

//! ADR-0041 Delivery 2: `Worksheet::move_range` (sequential).

mod common;

use common::{p1, part, text};
use ooxml_core::{Package, PartNameRequest, Target};
use ooxml_xlsx::{CellRange, Error, MoveReason, Workbook};

const S1: &str = "xl/worksheets/sheet1.xml";
const S2: &str = "xl/worksheets/sheet2.xml";

fn range(a1: &str) -> CellRange {
    CellRange::parse(a1).unwrap()
}

fn two() -> Vec<u8> {
    p1::book(
        &[
            (
                "Data",
                "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f>SUM(A1:A2)</f><v>3</v></c></row>\
                 <row r='2'><c r='A2'><v>2</v></c><c r='C2' t='s'><v>0</v></c></row>\
                 <row r='3'><c r='A3'><v>3</v></c></row>\
                 <row r='5'><c r='E5'><f>A1+A2</f><v>3</v></c></row>",
            ),
            ("Other", "<row r='1'><c r='A1'><f>Data!A2*2</f><v>4</v></c><c r='B1'><f>SUM(Data!A1:A2)</f></c></row>"),
        ],
        r#"<definedName name="Pt">Data!$A$2</definedName><definedName name="Rel">Data!A2</definedName>"#,
        "",
    )
}

fn moved(bytes: &[u8], a1: &str, rows: i32, cols: i32, translate: bool) -> (Vec<u8>, ooxml_xlsx::MoveReport) {
    let mut wb = Workbook::from_bytes(bytes.to_vec()).unwrap();
    let report = wb.worksheet_mut("Data").unwrap().move_range(range(a1), rows, cols, translate).unwrap();
    (wb.to_bytes().unwrap(), report)
}

fn refused(bytes: &[u8], a1: &str, rows: i32, cols: i32) -> Error {
    let mut wb = Workbook::from_bytes(bytes.to_vec()).unwrap();
    let err = wb.worksheet_mut("Data").unwrap().move_range(range(a1), rows, cols, false).unwrap_err();
    assert_eq!(wb.to_bytes().unwrap(), Workbook::from_bytes(bytes.to_vec()).unwrap().to_bytes().unwrap());
    err
}

fn cell_xml(bytes: &[u8], part: &str, at: &str) -> String {
    let t = text(bytes, part);
    let start = t
        .find(&format!("<c r=\"{at}\""))
        .or_else(|| t.find(&format!("<c r='{at}'")))
        .unwrap_or_else(|| panic!("no {at} in {t}"));
    let end = t[start..].find("</c>").map_or_else(|| t[start..].find("/>").unwrap() + 2, |e| e + 4);
    t[start..start + end].to_owned()
}

fn formula(bytes: &[u8], part: &str, at: &str) -> String {
    let c = cell_xml(bytes, part, at);
    let from = c.find("<f").unwrap();
    let body = &c[c[from..].find('>').unwrap() + from + 1..];
    body[..body.find("</f>").unwrap_or(0)].to_owned()
}

fn has_cell(bytes: &[u8], part: &str, at: &str) -> bool {
    let t = text(bytes, part);
    t.contains(&format!("<c r=\"{at}\"")) || t.contains(&format!("<c r='{at}'"))
}

#[test]
fn no_op_is_empty_and_changes_nothing() {
    let input = two();
    let mut wb = Workbook::from_bytes(input.clone()).unwrap();
    let report = wb.worksheet_mut("Data").unwrap().move_range(range("A1:A2"), 0, 0, false).unwrap();
    assert!(report.moved.is_empty() && report.rewritten.is_empty());
    assert_eq!(wb.to_bytes().unwrap(), Workbook::from_bytes(input).unwrap().to_bytes().unwrap());
}

#[test]
fn cells_move_and_references_follow_everywhere() {
    let (out, report) = moved(&two(), "A1:A3", 0, 3, false);
    assert!(has_cell(&out, S1, "D1") && has_cell(&out, S1, "D2") && has_cell(&out, S1, "D3"), "{}", text(&out, S1));
    assert!(!has_cell(&out, S1, "A1") && !has_cell(&out, S1, "A2"));
    assert_eq!(report.moved.len(), 3);
    assert_eq!(formula(&out, S1, "B1"), "SUM(D1:D2)");
    assert_eq!(formula(&out, S1, "E5"), "D1+D2");
    assert_eq!(formula(&out, S2, "A1"), "Data!D2*2");
    assert_eq!(formula(&out, S2, "B1"), "SUM(Data!D1:D2)");
    let wb = text(&out, "xl/workbook.xml");
    assert!(wb.contains("Data!$D$2") && wb.contains("Data!A2<"), "{wb}");
    assert!(report.rewritten.len() >= 4, "{report:?}");
}

#[test]
fn overwritten_references_become_ref_error_and_destination_cells_vanish() {
    let (out, _) = moved(&two(), "A1:A2", 2, 0, false);
    // S = A1:A2 lands on A3:A4: the old A3 is gone, the moved A1 is the new A3
    assert!(cell_xml(&out, S1, "A3").contains("<v>1</v>"));
    assert_eq!(formula(&out, S1, "E5"), "A3+A4");
    let book = p1::book(
        &[("Data", "<row r='1'><c r='A1'><v>1</v></c><c r='E1'><f>A2+A1</f></c></row><row r='2'><c r='A2'><v>2</v></c></row>"), ("Other", "<row r='1'><c r='A1'><f>Data!A2*2</f></c></row>")],
        "",
        "",
    );
    let (out, _) = moved(&book, "A1", 1, 0, false);
    assert_eq!(formula(&out, S1, "E1"), "#REF!+A2");
    assert_eq!(formula(&out, S2, "A1"), "Data!#REF!*2");
    assert!(cell_xml(&out, S1, "A2").contains("<v>1</v>"));
}

#[test]
fn translate_shifts_moved_formulas_openpyxl_style() {
    let (out, _) = moved(&two(), "E5", 1, 1, true);
    assert_eq!(formula(&out, S1, "F6"), "B2+B3");
    let (out, _) = moved(&two(), "E5", 1, 1, false);
    assert_eq!(formula(&out, S1, "F6"), "A1+A2");
}

#[test]
fn a_partial_reference_refuses_byte_identical() {
    let e = refused(&two(), "A1", 0, 3);
    assert!(matches!(e, Error::MoveRefused { reason: MoveReason::PartialReference(_) }), "{e:?}");
    assert!(matches!(refused(&two(), "A1", 0, 20_000), Error::MoveRefused { reason: MoveReason::OutOfSheet(_) }));
}

#[test]
fn rule_i_refuses_a_range_in_a_scalar_context() {
    let book = p1::book(&[("Data", "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><v>2</v></c><c r='D1'><f>ABS(A1:B1)</f></c></row>")], "", "");
    let e = refused(&book, "A1:B1", 3, 0);
    assert!(matches!(e, Error::MoveRefused { reason: MoveReason::ImplicitIntersection(_) }), "{e:?}");
}

#[test]
fn moved_formula_loses_its_cached_value_and_dependents_are_stripped() {
    let (out, _) = moved(&two(), "B1", 0, 4, false);
    let c = cell_xml(&out, S1, "F1");
    assert!(!c.contains("<v>"), "{c}");
}

#[test]
fn a_move_outside_changes_only_what_it_must() {
    let input = two();
    let (out, _) = moved(&input, "E5", 1, 1, false);
    assert_eq!(text(&out, S2), text(&input, S2));
    // only the recalculation flag differs
    assert_eq!(text(&out, "xl/workbook.xml").replace("<calcPr fullCalcOnLoad=\"1\"/>", ""), text(&input, "xl/workbook.xml"));
}

/// `two()` with `tail` after its `sheetData`.
fn with_tail(tail: &str) -> Vec<u8> {
    let bytes = two();
    let sheet = text(&bytes, S1).replace("</sheetData>", &format!("</sheetData>{tail}"));
    common::rebuild(&bytes, &[(S1, sheet.into_bytes())])
}

#[test]
fn each_refusal_leaves_the_workbook_byte_identical() {
    type Check = fn(&MoveReason) -> bool;
    let cases: [(&str, &str, i32, i32, Check); 4] = [
        ("<mergeCells count=\"1\"><mergeCell ref=\"A2:B2\"/></mergeCells>", "A1:A2", 1, 0, |r| matches!(r, MoveReason::Merge(_))),
        ("<hyperlinks><hyperlink ref=\"A1:A2\" location=\"Data!B1\"/></hyperlinks>", "A1:A2", 0, 3, |r| matches!(r, MoveReason::MultiCellHyperlink(_))),
        ("", "A1", 1, 0, |r| matches!(r, MoveReason::PartialReference(_))),
        ("", "A1", 0, 99_999, |r| matches!(r, MoveReason::OutOfSheet(_))),
    ];
    for (tail, a1, rows, cols, check) in cases {
        let input = with_tail(tail);
        let mut wb = Workbook::from_bytes(input).unwrap();
        let before = wb.to_bytes().unwrap();
        let err = wb.worksheet_mut("Data").unwrap().move_range(range(a1), rows, cols, false).unwrap_err();
        assert!(matches!(&err, Error::MoveRefused { reason } if check(reason)), "{tail}: {err:?}");
        assert_eq!(wb.to_bytes().unwrap(), before, "{tail}");
    }
}

#[test]
fn array_and_rich_value_cells_refuse() {
    let book = |cell: &str| p1::book(&[("Data", &format!("<row r='1'><c r='A1'><v>1</v></c>{cell}</row>"))], "", "");
    for (cell, moved_range) in [
        ("<c r='C1'><f t='array' ref='C1:C2'>A1</f></c>", "C1"),
        ("<c r='C1' vm='1'><v>1</v></c>", "C1"),
    ] {
        let input = book(cell);
        let mut wb = Workbook::from_bytes(input.clone()).unwrap();
        let before = wb.to_bytes().unwrap();
        let err = wb.worksheet_mut("Data").unwrap().move_range(range(moved_range), 5, 0, false).unwrap_err();
        assert!(matches!(err, Error::MoveRefused { reason: MoveReason::Array(_) | MoveReason::RichValue(_) }), "{cell}: {err:?}");
        assert_eq!(wb.to_bytes().unwrap(), before);
    }
}

#[test]
fn hyperlinks_follow_a_moved_cell_and_go_with_an_overwritten_one() {
    let input = with_tail("<hyperlinks><hyperlink ref=\"A1\" location=\"Data!B1\"/><hyperlink ref=\"D1\" location=\"Data!B1\"/></hyperlinks>");
    let (out, _) = moved(&input, "A1:A2", 0, 3, false);
    let sheet = text(&out, S1);
    assert!(sheet.contains("<hyperlink ref=\"D1\"") && !sheet.contains("ref=\"A1\""), "{sheet}");
    assert_eq!(sheet.matches("<hyperlink ").count(), 1, "{sheet}");
}

#[test]
fn conditional_formatting_and_validation_formulas_are_rewritten_once_at_the_anchor() {
    let input = with_tail(
        "<conditionalFormatting sqref=\"H1:H3\"><cfRule type=\"expression\" priority=\"1\"><formula>A1&gt;0</formula></cfRule></conditionalFormatting>\
         <dataValidations count=\"1\"><dataValidation type=\"list\" sqref=\"H5\"><formula1>$A$1:$A$2</formula1></dataValidation></dataValidations>",
    );
    let (out, _) = moved(&input, "A1:A2", 0, 3, false);
    let sheet = text(&out, S1);
    assert!(sheet.contains("<formula>D1&gt;0</formula>"), "{sheet}");
    assert!(sheet.contains("<formula1>$D$1:$D$2</formula1>"), "{sheet}");
}

#[test]
fn defined_names_follow_unless_relative() {
    let (out, _) = moved(&two(), "A1:A2", 0, 3, false);
    let wb = text(&out, "xl/workbook.xml");
    assert!(wb.contains("Data!$D$2") && wb.contains(">Data!A2<"), "{wb}");
}

#[test]
fn shared_formulas_keep_the_group_when_the_survivors_agree() {
    let book = |cells: &str| p1::book(&[("Data", cells)], "", "");
    let group = book(
        "<row r='1'><c r='A1'><v>1</v></c><c r='B1'><f t='shared' ref='B1:B3' si='0'>A1*2</f></c></row>\
         <row r='2'><c r='A2'><v>2</v></c><c r='B2'><f t='shared' si='0'/></c></row>\
         <row r='3'><c r='A3'><v>3</v></c><c r='B3'><f t='shared' si='0'/></c></row>",
    );
    // moving the master leaves B2:B3 sharing; B1 gets its own text
    let (out, _) = moved(&group, "B1", 0, 4, false);
    assert_eq!(formula(&out, S1, "F1"), "A1*2");
    assert!(text(&out, S1).contains("si='0'") || text(&out, S1).contains("si=\"0\""));
    assert!(formula(&out, S1, "B2").is_empty() || formula(&out, S1, "B2") == "A2*2");
    // moved members detach: each takes its own formula
    let (out, report) = moved(&group, "B1:B3", 0, 4, false);
    assert_eq!(report.moved.len(), 3);
    assert_eq!(formula(&out, S1, "F3"), "A3*2");
    assert!(!text(&out, S1).contains("shared"), "{}", text(&out, S1));
}

const NOTES: &str = "xl/comments1.xml";
const VML: &str = "xl/drawings/vmlDrawing1.vml";

const ANCHOR: &str = " 1, 21, 1, 31, 5, 22, 5, 32 ";

/// `two()` with a legacy note on each of `cells` (ref, row, column, shape id).
fn with_notes(cells: &[(&str, u32, u32, u32)]) -> Vec<u8> {
    notes_on(two(), ANCHOR, cells)
}

fn notes_on(base: Vec<u8>, anchor: &str, cells: &[(&str, u32, u32, u32)]) -> Vec<u8> {
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let shape = |row: u32, col: u32, id: u32| {
        format!("<v:shape id='_x0000_s{id}'><x:ClientData ObjectType='Note'><x:Anchor>{anchor}</x:Anchor><x:Row> {row} </x:Row><x:Column> {col} </x:Column></x:ClientData></v:shape>")
    };
    let mut pkg = Package::from_bytes(base).unwrap();
    let list: String = cells.iter().map(|(at, _, _, _)| format!("<comment ref='{at}' authorId='0'><text><t>note {at}</t></text></comment>")).collect();
    let comments = format!("<comments xmlns='http://schemas.openxmlformats.org/spreadsheetml/2006/main'><authors><author>A</author></authors><commentList>{list}</commentList></comments>");
    let shapes: String = cells.iter().map(|(_, r, c, id)| shape(*r, *c, *id)).collect();
    let vml = format!("<xml xmlns:v='urn:schemas-microsoft-com:vml' xmlns:x='urn:schemas-microsoft-com:office:excel'>{shapes}</xml>");
    for (name, ct, bytes) in [
        (NOTES, "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml", comments),
        (VML, "application/vnd.openxmlformats-officedocument.vmlDrawing", vml),
    ] {
        pkg.add_part(PartNameRequest::Exact(name.into()), ct, bytes.into_bytes()).unwrap();
    }
    pkg.add_relationship(Some(S1), &format!("{REL}/comments"), Target::Part(NOTES.into())).unwrap();
    let rel = pkg.add_relationship(Some(S1), &format!("{REL}/vmlDrawing"), Target::Part(VML.into())).unwrap();
    let sheet = String::from_utf8(pkg.read_part(S1).unwrap()).unwrap().replace("</worksheet>", &format!("<legacyDrawing xmlns:r='{REL}' r:id='{rel}'/></worksheet>"));
    pkg.set_part(S1, sheet.into_bytes()).unwrap();
    pkg.to_bytes().unwrap()
}

#[test]
fn notes_move_with_their_cells_and_overwritten_ones_go() {
    let input = with_notes(&[("A1", 0, 0, 1025), ("C1", 0, 2, 1026)]);
    // A1 -> C1 overwrites the note at C1
    let (out, _) = moved(&input, "A1:A2", 0, 2, false);
    let notes = text(&out, NOTES);
    assert!(notes.contains("ref='C1'") && notes.contains("note A1") && !notes.contains("note C1"), "{notes}");
    let vml = text(&out, VML);
    assert!(vml.contains("<x:Column> 2 </x:Column>") && !vml.contains("_x0000_s1026"), "{vml}");
    assert!(vml.contains("<x:Anchor> 3, 21, 1, 31, 7, 22, 5, 32 </x:Anchor>"), "{vml}");
    assert_ne!(part(&out, NOTES), part(&input, NOTES));
}

#[test]
fn a_note_on_the_source_only_moves_and_one_on_the_destination_only_goes() {
    let (out, _) = moved(&with_notes(&[("A1", 0, 0, 1025)]), "A1:A2", 0, 2, false);
    let (notes, vml) = (text(&out, NOTES), text(&out, VML));
    assert!(notes.contains("ref='C1'") && !notes.contains("ref='A1'"), "{notes}");
    assert!(vml.contains("_x0000_s1025") && vml.contains("<x:Column> 2 </x:Column>"), "{vml}");
    let (out, _) = moved(&with_notes(&[("C1", 0, 2, 1026)]), "A1:A2", 0, 2, false);
    let (notes, vml) = (text(&out, NOTES), text(&out, VML));
    assert!(!notes.contains("note C1") && !vml.contains("_x0000_s1026"), "{notes} {vml}");
}

/// An independent grid model: constants with a style in A1:H8, formulas `=<cell>` in column K,
/// one hyperlink and one note on random cells, and a random move. Every landing position (up to
/// J10) is checked.
#[test]
fn random_moves_match_a_grid_model() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % u64::from(n)) as u32
    };
    let col = |c: u32| char::from(b'A' + c as u8);
    let inside = |r: i64, c: i64, a: (u32, u32, u32, u32)| r >= a.0.into() && r <= a.2.into() && c >= a.1.into() && c <= a.3.into();
    for round in 0..if common_full() { 400 } else { 60 } {
        let mut grid = std::collections::BTreeMap::new();
        let mut rows = String::new();
        for r in 0..8 {
            rows.push_str(&format!("<row r='{}'>", r + 1));
            for c in 0..8 {
                if next(3) != 0 {
                    let style = 1 + (r + c) % 4;
                    grid.insert((r, c), (r * 10 + c, style));
                    rows.push_str(&format!("<c r='{}{}' s='{style}'><v>{}</v></c>", col(c), r + 1, r * 10 + c));
                }
            }
            let target = (next(8), next(8));
            rows.push_str(&format!("<c r='K{}'><f>{}{}</f></c></row>", r + 1, col(target.1), target.0 + 1));
        }
        let (link, note) = ((next(8), next(8)), (next(8), next(8)));
        let tail = format!("<hyperlinks><hyperlink ref=\"{}{}\" location=\"Data!K1\"/></hyperlinks>", col(link.1), link.0 + 1);
        let base = p1::book(&[("Data", &rows)], "", "");
        let sheet = text(&base, S1).replace("</sheetData>", &format!("</sheetData>{tail}"));
        let base = common::rebuild(&base, &[(S1, sheet.into_bytes())]);
        let book = notes_on(base, " 5, 21, 5, 31, 9, 22, 9, 32 ", &[(&format!("{}{}", col(note.1), note.0 + 1), note.0, note.1, 1025)]);
        let (r1, c1) = (next(6), next(6));
        let (r2, c2) = (r1 + next(3), c1 + next(3));
        let (dr, dc) = (next(5) as i32 - 2, next(5) as i32 - 2);
        let s = (r1, c1, r2, c2);
        let d = (i64::from(r1) + i64::from(dr), i64::from(c1) + i64::from(dc), i64::from(r2) + i64::from(dr), i64::from(c2) + i64::from(dc));
        if d.0 < 0 || d.1 < 0 || dr == 0 && dc == 0 {
            continue;
        }
        let dblk = (d.0 as u32, d.1 as u32, d.2 as u32, d.3 as u32);
        let mut wb = Workbook::from_bytes(book.clone()).unwrap();
        let a1 = format!("{}{}:{}{}", col(c1), r1 + 1, col(c2), r2 + 1);
        let out = match wb.worksheet_mut("Data").unwrap().move_range(range(&a1), dr, dc, false) {
            Ok(_) => wb.to_bytes().unwrap(),
            Err(Error::MoveRefused { .. }) => continue,
            Err(e) => panic!("round {round}: {e:?}"),
        };
        let label = |at: &str| format!("round {round} {a1} ({dr},{dc}) {at}");
        let fate = |r: u32, c: u32| {
            if inside(r.into(), c.into(), s) {
                Some(((i64::from(r) + i64::from(dr)) as u32, (i64::from(c) + i64::from(dc)) as u32))
            } else if inside(r.into(), c.into(), dblk) {
                None
            } else {
                Some((r, c))
            }
        };
        // constants and styles
        let mut model = std::collections::BTreeMap::new();
        for (&(r, c), &v) in &grid {
            if let Some(to) = fate(r, c) {
                model.insert(to, v);
            }
        }
        for r in 0..10 {
            for c in 0..10 {
                let at = format!("{}{}", col(c), r + 1);
                let got = has_cell(&out, S1, &at).then(|| cell_xml(&out, S1, &at));
                match (model.get(&(r, c)), got) {
                    (Some((v, style)), Some(x)) => {
                        assert!(x.contains(&format!("<v>{v}</v>")) && x.contains(&format!("s='{style}'")), "{}: {x}", label(&at));
                    }
                    (None, None) => {}
                    (m, g) => panic!("{}: model {m:?}, got {g:?}", label(&at)),
                }
            }
        }
        // formulas follow their targets through the same model
        for r in 0..8 {
            let k = format!("K{}", r + 1);
            let before = formula(&book, S1, &k);
            let (tc, tr) = (u32::from(before.as_bytes()[0] - b'A'), before[1..].parse::<u32>().unwrap() - 1);
            let want = match fate(tr, tc) {
                Some((nr, nc)) => format!("{}{}", col(nc), nr + 1),
                None => "#REF!".to_owned(),
            };
            assert_eq!(formula(&out, S1, &k), want, "{} was {before}", label(&k));
        }
        // the hyperlink and the note move with their cells, or go with an overwritten one
        let sheet = text(&out, S1);
        let notes = text(&out, NOTES);
        match fate(link.0, link.1) {
            Some((r, c)) => assert!(sheet.contains(&format!("<hyperlink ref=\"{}{}\"", col(c), r + 1)), "{}: {sheet}", label("hyperlink")),
            None => assert!(!sheet.contains("<hyperlink "), "{}: {sheet}", label("hyperlink")),
        }
        match fate(note.0, note.1) {
            Some((r, c)) => assert!(notes.contains(&format!("ref='{}{}'", col(c), r + 1)), "{}: {notes}", label("note")),
            None => assert!(!notes.contains("<comment "), "{}: {notes}", label("note")),
        }
    }
}

fn common_full() -> bool {
    std::env::var_os("OOXML_FULL_ORACLES").is_some_and(|v| !v.is_empty() && v != "0")
}

const FEATURE_SRC: &str = "<c r='A1' s='3' t='inlineStr' xmlns:u='urn:u' u:flag='1'><is><r><rPr><b/></rPr><t>rich</t></r><r><t> text</t></r></is><u:extra a='1'/></c>";
const FEATURE_DST: &str = "<c r='C1' s='5' t='inlineStr'><is><t>dst</t></is></c>";

fn feature_book(source: bool, destination: bool) -> Vec<u8> {
    let cells = format!("{}{}", if source { FEATURE_SRC } else { "" }, if destination { FEATURE_DST } else { "" });
    let links = format!(
        "<hyperlinks>{}{}</hyperlinks>",
        if source { "<hyperlink ref=\"A1\" location=\"Data!E9\"/>" } else { "" },
        if destination { "<hyperlink ref=\"C1\" location=\"Data!F9\"/>" } else { "" },
    );
    p1::book(&[("Data", &format!("<row r='1'>{cells}</row>"))], "", "")
        .pipe_with_tail(&links)
}

trait Tail {
    fn pipe_with_tail(self, tail: &str) -> Vec<u8>;
}

impl Tail for Vec<u8> {
    fn pipe_with_tail(self, tail: &str) -> Vec<u8> {
        let sheet = text(&self, S1).replace("</sheetData>", &format!("</sheetData>{tail}")).replace("<hyperlinks></hyperlinks>", "");
        common::rebuild(&self, &[(S1, sheet.into_bytes())])
    }
}

/// ADR-0041 § 1.2: the whole cell (style, strings, unknown attributes and children) and its
/// hyperlink travel; the destination's own are gone, source only, destination only, or both.
#[test]
fn cell_features_travel_from_the_source_and_vanish_from_the_destination() {
    for (source, destination) in [(true, false), (false, true), (true, true)] {
        let (out, _) = moved(&feature_book(source, destination), "A1", 0, 2, false);
        let sheet = text(&out, S1);
        let label = format!("source={source} destination={destination}: {sheet}");
        assert!(!sheet.contains("r='A1'") && !sheet.contains("r=\"A1\""), "{label}");
        assert!(!sheet.contains("dst") && !sheet.contains("s='5'"), "{label}");
        assert!(!sheet.contains("location=\"Data!F9\""), "{label}");
        if source {
            let moved_cell = FEATURE_SRC.replace("r='A1'", "r='C1'");
            assert!(sheet.contains(&moved_cell), "{label}");
            assert!(sheet.contains("<hyperlink ref=\"C1\" location=\"Data!E9\"/>"), "{label}");
        } else {
            assert!(!sheet.contains("r='C1'") && !sheet.contains("<hyperlink"), "{label}");
        }
    }
}

#[test]
fn cells_arriving_in_a_row_with_an_ext_list_go_before_it() {
    let book = p1::book(
        &[(
            "Data",
            "<row r='1'><c r='A1'><v>1</v></c><extLst><ext uri='{X}'/></extLst></row><row r='2'><c r='A2'><v>3</v></c></row>",
        )],
        "",
        "",
    );
    let (out, _) = moved(&book, "A2", -1, 3, false);
    let sheet = text(&out, S1);
    let (cell, ext) = (sheet.find("r='D1'").expect("D1"), sheet.find("<extLst>").expect("extLst"));
    assert!(cell < ext, "{sheet}");
    assert!(!sheet.contains("r='A2'"), "{sheet}");
}

#[test]
fn a_note_whose_default_anchor_would_go_below_zero_refuses() {
    let base = p1::book(&[("Data", "<row r='2'><c r='A2'><v>1</v></c></row>")], "", "");
    // Excel's default anchor of a note on A2 has TopRow 0
    let input = notes_on(base, " 1, 15, 0, 2, 3, 15, 4, 16 ", &[("A2", 1, 0, 1025)]);
    let mut wb = Workbook::from_bytes(input).unwrap();
    let before = wb.to_bytes().unwrap();
    let err = wb.worksheet_mut("Data").unwrap().move_range(range("A2"), -1, 0, false).unwrap_err();
    assert!(matches!(err, Error::StructureBlocked { .. }), "{err:?}");
    assert_eq!(wb.to_bytes().unwrap(), before);
}

#[test]
fn overwriting_shared_string_cells_lowers_the_count_only() {
    let base = p1::book(
        &[("Data", "<row r='1'><c r='A1'><v>1</v></c><c r='C1' t='s'><v>0</v></c></row><row r='2'><c r='C2' t='s'><v>1</v></c></row>")],
        "",
        "",
    );
    let mut pkg = Package::from_bytes(base).unwrap();
    pkg.add_part(
        PartNameRequest::Exact("xl/sharedStrings.xml".into()),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml",
        b"<sst xmlns='http://schemas.openxmlformats.org/spreadsheetml/2006/main' count='2' uniqueCount='2'><si><t>x</t></si><si><t>y</t></si></sst>".to_vec(),
    )
    .unwrap();
    pkg.add_relationship(
        Some("xl/workbook.xml"),
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings",
        Target::Part("xl/sharedStrings.xml".into()),
    )
    .unwrap();
    let input = pkg.to_bytes().unwrap();
    let (out, _) = moved(&input, "A1", 0, 2, false);
    let sst = text(&out, "xl/sharedStrings.xml");
    assert!(sst.contains("count=\"1\"") || sst.contains("count='1'"), "{sst}");
    assert!(sst.contains("uniqueCount=\"2\"") || sst.contains("uniqueCount='2'"), "{sst}");
}

#[test]
fn a_dynamic_array_formula_outside_the_block_follows_it() {
    let mut wb = Workbook::new().unwrap();
    wb.worksheet().unwrap().cell_mut(0, 5).unwrap().set_dynamic_formula("_xlfn._xlws.SORT(A1:A3)").unwrap();
    let input = wb.to_bytes().unwrap();
    let mut wb = Workbook::from_bytes(input).unwrap();
    wb.worksheet_mut("Sheet1").unwrap().move_range(range("A1:A3"), 0, 2, false).unwrap();
    let out = wb.to_bytes().unwrap();
    assert_eq!(formula(&out, S1, "F1"), "_xlfn._xlws.SORT(C1:C3)");
    assert!(cell_xml(&out, S1, "F1").contains("t=\"array\""), "{}", cell_xml(&out, S1, "F1"));
}

#[test]
fn a_hyperlink_location_stays_and_print_area_follows() {
    let book = p1::book(
        &[("Data", "<row r='1'><c r='A1'><v>1</v></c></row>")],
        r#"<definedName name="_xlnm.Print_Area" localSheetId="0">Data!$A$1:$B$2</definedName><definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Data!$A$1:$B$2</definedName>"#,
        "",
    );
    let sheet = text(&book, S1).replace("</sheetData>", "</sheetData><hyperlinks><hyperlink ref=\"H1\" location=\"Data!A1\"/></hyperlinks>");
    let book = common::rebuild(&book, &[(S1, sheet.into_bytes())]);
    let (out, _) = moved(&book, "A1:B2", 4, 2, false);
    assert!(text(&out, S1).contains("<hyperlink ref=\"H1\" location=\"Data!A1\"/>"));
    let wb = text(&out, "xl/workbook.xml");
    assert!(wb.contains(">Data!$C$5:$D$6<"), "{wb}");
    assert!(wb.contains("_FilterDatabase\" localSheetId=\"0\" hidden=\"1\">Data!$A$1:$B$2<"), "{wb}");
}

/// `dimension` covers every position of `S ∪ D` that had a cell, not only the cells' new places
/// (ADR-0041 D3: the Journal grows it by the changed set). The stored `A1` lies about the cell at `B2`;
/// the move takes it to `A1`, and the emptied `B2` still counts.
#[test]
fn the_dimension_grows_over_the_emptied_positions_of_the_block() {
    let base = p1::book(&[("Data", "<row r='1'><c r='A1'><v>1</v></c></row><row r='2'><c r='B2'><v>2</v></c></row>")], "", "");
    let xml = text(&base, S1).replace("<sheetData>", r#"<dimension ref="A1"/><sheetData>"#);
    let base = p1::with_part(&base, S1, &xml);
    let (out, _) = moved(&base, "B2", -1, -1, false);
    assert!(text(&out, S1).contains(r#"<dimension ref="A1:B2"/>"#), "{}", text(&out, S1));
}

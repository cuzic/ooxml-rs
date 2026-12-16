mod common;

use common::*;
use ooxml_xlsx::Workbook;

const TYPES: &str = "[Content_Types].xml";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const XLTM: &str = "application/vnd.ms-excel.template.macroEnabled.main+xml";
const BLANK: &[u8] = include_bytes!("../template/blank.xlsx");

#[test]
fn opens_macro_template() {
    let input = rebuild(BLANK, &[(TYPES, patched(BLANK, TYPES, XLSX, XLTM))]);
    let book = Workbook::from_bytes(input.clone()).unwrap();
    assert_eq!(book.to_bytes().unwrap(), input);
}

const XLSM: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";
const XLTX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml";
const BOOK: &str = "xl/workbook.xml";
const RELS: &str = "xl/_rels/workbook.xml.rels";
const SIGS: &str = "xl/custom/_rels/code.bin.rels";
const REL: &str = "http://schemas.microsoft.com/office/2006/relationships";
const PROJECT: &str = "xl/custom/code.bin";
const PRINTER: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.printerSettings";
const SHEET: &str = "xl/worksheets/sheet1.xml";

fn signed(mime: &str) -> Vec<u8> {
    let mut types = format!(
        r#"<Default Extension="bin" ContentType="{PRINTER}"/><Override PartName="/{PROJECT}" ContentType="application/vnd.ms-office.vbaProject"/>"#
    );
    let mut sigs = String::from(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (id, suffix, version) in [
        ("one", "", "2006"),
        ("two", "Agile", "2014"),
        ("three", "V3", "2020/07"),
    ] {
        types.push_str(&format!(r#"<Override PartName="/xl/{id}.bin" ContentType="application/vnd.ms-office.vbaProjectSignature{suffix}"/>"#));
        sigs.push_str(&format!(r#"<Relationship Id="{id}" Type="http://schemas.microsoft.com/office/{version}/relationships/vbaProjectSignature{suffix}" Target="../{id}.bin"/>"#));
    }
    sigs.push_str("</Relationships>");
    let types = text(BLANK, TYPES)
        .replace(XLSX, mime)
        .replace("</Types>", &format!("{types}</Types>"));
    let rel = format!(
        r#"<Relationship Id="code" Type="{REL}/vbaProject" Target="custom/code.bin"/></Relationships>"#
    );
    rebuild(BLANK, &[
        (TYPES, types.into_bytes()),
        (BOOK, patched(BLANK, BOOK, "<workbookPr ", r#"<workbookPr codeName="ThisWorkbook" "#)),
        (SHEET, patched(BLANK, SHEET, "<dimension ", r#"<sheetPr codeName="Module1"/><dimension "#)),
        (RELS, patched(BLANK, RELS, "</Relationships>", &rel)),
        (PROJECT, vec![0xff]), (SIGS, sigs.into_bytes()),
        ("xl/one.bin", vec![1]), ("xl/two.bin", vec![2]), ("xl/three.bin", vec![3]),
        ("xl/printerSettings/p.bin", vec![4]),
        ("xl/drawings/shape.xml", br#"<sp macro="Run"/>"#.to_vec()),
        ("xl/drawings/shape.vml", br#"<x:FmlaMacro xmlns:x="urn:schemas-microsoft-com:office:excel">Run</x:FmlaMacro>"#.to_vec()),
    ])
}

#[test]
fn removes_only_project_and_all_three_signatures() {
    let dir = temp_dir("remove-vba");
    for (before, after, ext) in [(XLSM, XLSX, "xlsx"), (XLTM, XLTX, "xltx")] {
        let input = signed(before);
        let mut book = Workbook::from_bytes(input.clone()).unwrap();
        let mismatch = dir.join("unchanged.xlsm");
        book.save(&mismatch).unwrap();
        assert!(book.remove_vba_project().unwrap());
        assert!(!book.remove_vba_project().unwrap());
        let output = book.to_bytes().unwrap();
        let gone = [PROJECT, SIGS, "xl/one.bin", "xl/two.bin", "xl/three.bin"];
        let keep = |bytes: &[u8]| {
            entries(bytes)
                .into_iter()
                .filter(|e| ![TYPES, RELS].contains(&e.0.as_str()))
                .collect::<Vec<_>>()
        };
        let mut expected = keep(&input);
        expected.retain(|e| !gone.contains(&e.0.as_str()));
        assert_eq!(keep(&output), expected);
        assert_eq!(part(&output, RELS), part(BLANK, RELS));
        let types = text(&output, TYPES);
        for name in gone {
            assert!(!types.contains(name));
        }
        assert!(!types.contains(before));
        assert_eq!(book.package().content_type(BOOK), Some(after));
        assert_eq!(
            book.package().content_type("xl/printerSettings/p.bin"),
            Some(PRINTER)
        );
        for path in [&mismatch, &dir.join("no_extension")] {
            std::assert_matches!(
                book.fork().save(path),
                Err(ooxml_xlsx::Error::ExtensionMismatch)
            );
        }
        assert_eq!(std::fs::read(&mismatch).unwrap(), input);
        assert_eq!(book.to_bytes().unwrap(), output);
        let path = dir.join(format!("result.{}", ext.to_ascii_uppercase()));
        book.save(&path).unwrap();
        let mut reopened = Workbook::open(path).unwrap();
        assert_eq!(reopened.package().content_type(BOOK), Some(after));
        assert!(!reopened.remove_vba_project().unwrap());
        reopened.save(mismatch).unwrap();
        assert_eq!(reopened.to_bytes().unwrap(), output);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

fn refused(input: Vec<u8>) -> ooxml_xlsx::Error {
    let mut book = Workbook::from_bytes(input.clone()).unwrap();
    let error = book.remove_vba_project().unwrap_err();
    assert_eq!(book.to_bytes().unwrap(), input);
    error
}

#[test]
fn refuses_inconsistent_graphs_without_changes() {
    use ooxml_xlsx::Error;
    std::assert_matches!(
        refused(signed(
            "application/vnd.ms-excel.addin.macroEnabled.main+xml"
        )),
        Error::AddinNeedsVba
    );
    for mime in [XLSX, XLTX, "application/unknown"] {
        std::assert_matches!(refused(signed(mime)), Error::Malformed(_));
    }
    let input = signed(XLSM);
    let edit = |name: &str, from: &str, to: &str| {
        rebuild(&input, &[(name, patched(&input, name, from, to))])
    };
    let shared = r#"<Relationship Id="shared" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/revisionHeaders" Target="revisions/log.xml"/></Relationships>"#;
    std::assert_matches!(
        refused(edit(RELS, "</Relationships>", shared)),
        Error::SharedWorkbook
    );
    for (name, from, to) in [
        (RELS, "custom/code.bin", "missing.bin"),
        (RELS, "Id=\"code\"", "Id=\"rId1\""),
        (RELS, "Id=\"code\"", "Id=\"code\" TargetMode=\"External\""),
        (SIGS, "../one.bin", "../missing.bin"),
        (SIGS, "Id=\"two\"", "Id=\"one\""),
        (SIGS, "Id=\"two\"", "Id=\"two\" TargetMode=\"External\""),
        (SIGS, "../two.bin", "../one.bin"),
        (SIGS, "../one.bin", "../printerSettings/p.bin"),
    ] {
        refused(edit(name, from, to));
    }
    for (name, kind, target) in [
        (RELS, "vbaProject", "custom/code.bin"),
        (SIGS, "vbaProjectSignature", "../one.bin"),
    ] {
        let extra = format!(
            r#"<Relationship Id="duplicate" Type="{REL}/{kind}" Target="{target}"/></Relationships>"#
        );
        refused(edit(name, "</Relationships>", &extra));
    }
    for (input, source) in [
        (edit(RELS, "/vbaProject\"", "/unknown\""), BOOK),
        (edit(SIGS, "SignatureV3", "SignatureUnknown"), PROJECT),
        (
            rebuild(&input, &[("xl/_rels/one.bin.rels", part(&input, SIGS))]),
            "xl/one.bin",
        ),
    ] {
        std::assert_matches!(refused(input), Error::StructureBlocked { part, .. } if part == source);
    }
}

#[test]
fn agile_uri_aliases_represent_one_signature_kind() {
    let input = signed(XLSM);
    let alternate = patched(&input, SIGS, "office/2014/", "office/2006/");
    let mut book = Workbook::from_bytes(rebuild(&input, &[(SIGS, alternate)])).unwrap();
    assert!(book.remove_vba_project().unwrap());
    assert!(!book.package().contains("xl/two.bin"));

    let duplicate = format!(
        r#"<Relationship Id="alias" Type="{REL}/vbaProjectSignatureAgile" Target="../two.bin"/></Relationships>"#
    );
    refused(rebuild(
        &input,
        &[(SIGS, patched(&input, SIGS, "</Relationships>", &duplicate))],
    ));
}

#[test]
fn unsigned_fixture_and_no_project() {
    let mut book = Workbook::from_bytes(read("poi/62629_target.xlsm")).unwrap();
    assert!(book.remove_vba_project().unwrap());
    let mut reopened = Workbook::from_bytes(book.to_bytes().unwrap()).unwrap();
    assert_eq!(reopened.xml_workbook_type(), Some("xlsx"));
    assert!(!reopened.package().contains("xl/vbaProject.bin"));
    assert!(!reopened.remove_vba_project().unwrap());

    let mut book = Workbook::new().unwrap();
    book.set_template_workbook_type("xlsm").unwrap();
    let before = book.to_bytes().unwrap();
    assert!(!book.remove_vba_project().unwrap());
    assert_eq!(book.to_bytes().unwrap(), before);
    let dir = temp_dir("no-project");
    book.save(dir.join("mismatch.xlsx")).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn drops_vba_default_only_after_the_last_bin_part() {
    const VBA: &str = "application/vnd.ms-office.vbaProject";
    let rel = format!(
        r#"<Relationship Id="code" Type="{REL}/vbaProject" Target="custom/code.bin"/></Relationships>"#
    );
    for other in [None, Some("xl/printer.BIN"), Some("xl/other.bin")] {
        let mut types = format!(r#"<Default Extension="Bin" ContentType="{VBA}"/>"#);
        if other == Some("xl/printer.BIN") {
            types.push_str(&format!(
                r#"<Override PartName="/xl/printer.BIN" ContentType="{PRINTER}"/>"#
            ));
        }
        let types = text(BLANK, TYPES)
            .replace(XLSX, XLSM)
            .replace("</Types>", &format!("{types}</Types>"));
        let mut edits = vec![
            (TYPES, types.into_bytes()),
            (RELS, patched(BLANK, RELS, "</Relationships>", &rel)),
            (PROJECT, vec![1]),
        ];
        if let Some(name) = other {
            edits.push((name, vec![2]));
        }
        let mut book = Workbook::from_bytes(rebuild(BLANK, &edits)).unwrap();
        assert!(book.remove_vba_project().unwrap());
        let output = book.to_bytes().unwrap();
        assert_eq!(text(&output, TYPES).contains(VBA), other.is_some());
        let reopened = Workbook::from_bytes(output).unwrap();
        for pkg in [book.package(), reopened.package()] {
            assert_eq!(pkg.content_type("probe.bin"), other.map(|_| VBA));
            if let Some(name) = other {
                assert_eq!(
                    pkg.content_type(name),
                    Some(if name == "xl/printer.BIN" {
                        PRINTER
                    } else {
                        VBA
                    })
                );
                assert_eq!(pkg.read_part(name).unwrap(), [2]);
            }
        }
    }
}

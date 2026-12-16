//! Hand-built fixtures (ported from the spike): the oracle workbook, the
//! group workbook and the synthetic large sheet.

use std::io::{Cursor, Write};

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// `styles.xml`'s content: `cellXfs` 0 default, 1 bold, 2 gray fill, 3 numFmt 14;
/// with `duplicate`, a fifth entry equal to the second.
pub(crate) fn custom_styles(duplicate: bool) -> String {
    let (count, extra) = if duplicate {
        (
            5,
            r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#,
        )
    } else {
        (4, "")
    };
    format!(
        r#"<fonts count="2"><font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font><font><b/><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="{count}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="0" fillId="1" borderId="0" xfId="0" applyFill="1"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>{extra}</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles><dxfs count="0"/>"#
    )
}

/// A plain shared-string item.
pub(crate) fn plain(s: &str) -> String {
    format!("<si><t>{s}</t></si>")
}

/// A rich item: `"ab"` in a bold run, then `"c"`.
pub(crate) fn rich() -> String {
    r#"<si><r><rPr><b/><sz val="11"/><color theme="1"/><rFont val="Calibri"/><family val="2"/><scheme val="minor"/></rPr><t>ab</t></r><r><t>c</t></r></si>"#.to_owned()
}

pub(crate) fn zip(parts: &[(&str, String)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts {
        z.start_file(*name, opts).expect("zip");
        z.write_all(body.as_bytes()).expect("zip");
    }
    z.finish().expect("zip").into_inner()
}

/// A package of worksheets (`sheetId` = 1, 2, …), `sst` items (raw `si`
/// elements), an optional calcChain and a styles body.
pub(crate) fn package(
    sheets: &[(&str, String)],
    sst: &[String],
    calc_chain: Option<&str>,
    styles: &str,
) -> Vec<u8> {
    package_ext(sheets, sst, calc_chain, styles, &[])
}

/// `bytes` without its styles part and the workbook's relationship to it.
pub(crate) fn without_styles(bytes: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("a package");
    let mut parts: Vec<(String, String)> = Vec::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("an entry");
        let name = f.name().expect("a name").into_owned();
        if name == "xl/styles.xml" {
            continue;
        }
        let mut body = String::new();
        f.read_to_string(&mut body).expect("text");
        if name == "xl/_rels/workbook.xml.rels" {
            let a = body.find(r#"<Relationship Id="rIdS""#).expect("styles rel");
            let b = a + body[a..].find("/>").expect("end") + 2;
            body.replace_range(a..b, "");
        }
        parts.push((name, body));
    }
    let parts: Vec<(&str, String)> = parts.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
    zip(&parts)
}

/// A part a [`package_ext`] adds, with its content type and its workbook relationship.
pub(crate) struct Extra<'a> {
    /// The part name, e.g. `xl/metadata.xml`.
    pub(crate) name: &'a str,
    pub(crate) body: String,
    pub(crate) content_type: &'a str,
    pub(crate) rel_type: &'a str,
}

/// [`package`] with more parts, each related from the workbook.
pub(crate) fn package_ext(
    sheets: &[(&str, String)],
    sst: &[String],
    calc_chain: Option<&str>,
    styles: &str,
    extra: &[Extra<'_>],
) -> Vec<u8> {
    let decl = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
    let mut ct = String::from(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#,
    );
    let mut rels = String::from(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rIdT" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#,
    );
    let mut list = String::new();
    let mut parts: Vec<(String, String)> = Vec::new();
    for (i, (name, body)) in sheets.iter().enumerate() {
        let n = i + 1;
        ct.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        rels.push_str(&format!(r#"<Relationship Id="rId{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{n}.xml"/>"#));
        list.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#
        ));
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!("{decl}<worksheet {NS}>{body}</worksheet>"),
        ));
    }
    if let Some(cc) = calc_chain {
        ct.push_str(r#"<Override PartName="/xl/calcChain.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml"/>"#);
        rels.push_str(r#"<Relationship Id="rIdC" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain" Target="calcChain.xml"/>"#);
        parts.push(("xl/calcChain.xml".into(), format!(r#"{decl}<calcChain xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{cc}</calcChain>"#)));
    }
    for (i, e) in extra.iter().enumerate() {
        ct.push_str(&format!(
            r#"<Override PartName="/{}" ContentType="{}"/>"#,
            e.name, e.content_type
        ));
        rels.push_str(&format!(
            r#"<Relationship Id="rIdX{i}" Type="{}" Target="{}"/>"#,
            e.rel_type,
            e.name.trim_start_matches("xl/")
        ));
        parts.push((e.name.to_owned(), format!("{decl}{}", e.body)));
    }
    ct.push_str("</Types>");
    rels.push_str("</Relationships>");
    let si: String = sst.concat();
    let mut all: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", format!("{decl}{ct}")),
        (
            "_rels/.rels",
            format!(
                r#"{decl}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"{decl}<workbook {NS}><bookViews><workbookView/></bookViews><sheets>{list}</sheets><calcPr calcId="191029"/></workbook>"#
            ),
        ),
        ("xl/_rels/workbook.xml.rels", format!("{decl}{rels}")),
        (
            "xl/styles.xml",
            format!(
                r#"{decl}<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{styles}</styleSheet>"#
            ),
        ),
        (
            "xl/sharedStrings.xml",
            format!(
                r#"{decl}<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{}" uniqueCount="{}">{si}</sst>"#,
                sst.len(),
                sst.len()
            ),
        ),
    ];
    for (n, b) in &parts {
        all.push((n.as_str(), b.clone()));
    }
    zip(&all)
}

/// The oracle workbook. `Sheet1` (dimension `dim`):
///
/// | | A | B (`col/@style` = 1, bold) | C | D |
/// |---|---|---|---|---|
/// | 1 | 1 | "x" | `=A1*2` (2) | rich "ab" (bold) + "c" (`t="s"`, `si` 2) |
/// | 2 | 2 | | `=SUM(A1:A3)` (6) | inline "il" |
/// | 3 | 3 (`s=1` bold) | | 7 | |
/// | 4 | TRUE | "m" (merge `B4:C4`) | | |
/// | 5 | `=1+1` (2) | | | |
/// | 6 | row `customFormat`, `s=2` (gray fill), no cells | | | |
///
/// `Sheet2!A1` = `Sheet1!A1+1` (2). `cellXfs`: 0 default, 1 bold, 2 gray
/// fill, 3 numFmt 14. A calcChain lists the four formulas.
pub(crate) fn oracle_workbook(dim: &str) -> Vec<u8> {
    let s1 = format!(
        r#"<dimension ref="{dim}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="2" max="2" width="10" style="1" customWidth="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" t="s"><v>0</v></c><c r="C1"><f>A1*2</f><v>2</v></c><c r="D1" t="s"><v>2</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="C2"><f>SUM(A1:A3)</f><v>6</v></c><c r="D2" t="inlineStr"><is><t>il</t></is></c></row><row r="3"><c r="A3" s="1"><v>3</v></c><c r="C3"><v>7</v></c></row><row r="4"><c r="A4" t="b"><v>1</v></c><c r="B4" t="s"><v>1</v></c></row><row r="5"><c r="A5"><f>1+1</f><v>2</v></c></row><row r="6" s="2" customFormat="1"/></sheetData><mergeCells count="1"><mergeCell ref="B4:C4"/></mergeCells>"#
    );
    let s2 = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><f>Sheet1!A1+1</f><v>2</v></c></row></sheetData>"#.to_owned();
    package(
        &[("Sheet1", s1), ("Sheet2", s2)],
        &[plain("x"), plain("m"), rich()],
        Some(r#"<c r="C1" i="1"/><c r="C2"/><c r="A5"/><c r="A1" i="2"/>"#),
        &custom_styles(false),
    )
}

/// The position-dependent workbook (J2h, round 8 M6): formulas whose result
/// changes under a structural op although no cell they read changes. `Sheet1`
/// (dimension `A1:C8`), defined name `MyRange` = `Sheet1!$A$2:$A$4`:
///
/// | | A | B | C |
/// |---|---|---|---|
/// | 1 | 1 | `=ROW()` (1) | `=SUM(A:A)` (19, a whole column) |
/// | 2 | 2 | `=COLUMN()` (2) | `=ROWS(MyRange)` (3, a name through `ROWS`) |
/// | 3 | 3 | `=CELL("address",A3)` ("$A$3") | `=SUM(8:8)` (4, a whole row) |
/// | 4 | 4 | `=ADDRESS(1,1)` ("$A$1") | `=SUM(MyRange)` (9) |
/// | 5 | 5 | `=OFFSET(A1,2,0)` (3) | |
/// | 6 | | `=INDIRECT("A2")` (2) | |
/// | 8 | 4 | | |
///
/// `Sheet2!A1` = `SUM(Sheet1:Sheet2!A2)` (12, a 3-D range), `Sheet2!A2` = 10.
/// A calcChain lists the formulas.
pub(crate) fn position_workbook() -> Vec<u8> {
    position_workbook_in(true)
}

/// [`position_workbook`] without the 3-D range (`Sheet2!A1` = `Sheet1!A2+Sheet2!A2`):
/// the generator's fixture, because a write on `Sheet1!A2` makes the Journal
/// strip the 3-D dependent and the sequential side not (J2h finding, the PR's
/// open questions).
pub(crate) fn position_workbook_flat() -> Vec<u8> {
    position_workbook_in(false)
}

fn position_workbook_in(three_d: bool) -> Vec<u8> {
    let s1 = r#"<dimension ref="A1:C8"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>ROW()</f><v>1</v></c><c r="C1"><f>SUM(A:A)</f><v>19</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><f>COLUMN()</f><v>2</v></c><c r="C2"><f>ROWS(MyRange)</f><v>3</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3" t="str"><f>CELL("address",A3)</f><v>$A$3</v></c><c r="C3"><f>SUM(8:8)</f><v>4</v></c></row><row r="4"><c r="A4"><v>4</v></c><c r="B4" t="str"><f>ADDRESS(1,1)</f><v>$A$1</v></c><c r="C4"><f>SUM(MyRange)</f><v>9</v></c></row><row r="5"><c r="A5"><v>5</v></c><c r="B5"><f>OFFSET(A1,2,0)</f><v>3</v></c></row><row r="6"><c r="B6"><f>INDIRECT("A2")</f><v>2</v></c></row><row r="8"><c r="A8"><v>4</v></c></row></sheetData>"#.to_owned();
    let f = if three_d { "SUM(Sheet1:Sheet2!A2)" } else { "Sheet1!A2+Sheet2!A2" };
    let s2 = format!(r#"<dimension ref="A1:A2"/><sheetData><row r="1"><c r="A1"><f>{f}</f><v>12</v></c></row><row r="2"><c r="A2"><v>10</v></c></row></sheetData>"#);
    let bytes = package(
        &[("Sheet1", s1), ("Sheet2", s2)],
        &[plain("x")],
        Some(
            r#"<c r="B1"/><c r="C1"/><c r="B2"/><c r="C2"/><c r="B3"/><c r="C3"/><c r="B4"/><c r="C4"/><c r="B5"/><c r="B6"/><c r="A1" i="2"/>"#,
        ),
        &custom_styles(false),
    );
    super::fixed::rezip_replace(
        &bytes,
        "xl/workbook.xml",
        r#"<calcPr calcId="191029"/>"#,
        r#"<definedNames><definedName name="MyRange">Sheet1!$A$2:$A$4</definedName></definedNames><calcPr calcId="191029"/>"#,
    )
}

/// A workbook whose `Sheet2` depends on `Sheet1!A1` but has its rows out of
/// order: `edit_refusal()` is `None`, and the strip of that dependent's cache
/// is refused (`OutOfOrder`), so a write to `Sheet1!A1` is refused under the
/// default policy (PR 159 review, M1).
pub(crate) fn out_of_order_dependent_workbook() -> Vec<u8> {
    let s1 =
        r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#
            .to_owned();
    let s2 = r#"<dimension ref="A1:A2"/><sheetData><row r="2"><c r="A2"><v>3</v></c></row><row r="1"><c r="A1"><f>Sheet1!A1+1</f><v>2</v></c></row></sheetData>"#.to_owned();
    package(
        &[("Sheet1", s1), ("Sheet2", s2)],
        &[plain("x")],
        None,
        &custom_styles(false),
    )
}

/// A synthetic sheet of `rows` x 10 numbers (A..J) plus `K = A*2` formulas
/// with cached values, and a shared-string table.
pub(crate) fn large_workbook(rows: u32) -> Vec<u8> {
    large_workbook_with(rows, false)
}

/// [`large_workbook`]; `styled` gives column `B` `s="{r % 4}"`, so the largest `s` (3) is on
/// every fourth row of the sheet.
pub(crate) fn large_workbook_with(rows: u32, styled: bool) -> Vec<u8> {
    let mut sd = String::with_capacity(rows as usize * 300);
    for r in 1..=rows {
        sd.push_str(&format!(r#"<row r="{r}" spans="1:11">"#));
        for (i, c) in "ABCDEFGHIJ".chars().enumerate() {
            let s = if styled && c == 'B' { format!(r#" s="{}""#, r % 4) } else { String::new() };
            sd.push_str(&format!(
                r#"<c r="{c}{r}"{s}><v>{}</v></c>"#,
                r as usize * 10 + i
            ));
        }
        sd.push_str(&format!(
            r#"<c r="K{r}"><f>A{r}*2</f><v>{}</v></c></row>"#,
            r * 20
        ));
    }
    let s1 = format!(
        r#"<dimension ref="A1:K{rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData>{sd}</sheetData>"#
    );
    package(
        &[("Sheet1", s1)],
        &[plain("x")],
        None,
        &custom_styles(false),
    )
}

/// The group workbook. `Sheet1` (dimension `dim`):
///
/// | | A | B | C | D | E | G | H |
/// |---|---|---|---|---|---|---|---|
/// | 1 | | | 10 | 20 | 30 | | `=SUM(C2:E3)` (129) |
/// | 2 | 1 | | member | **master** `$A2+D$1` (`ref` C2:E3) | member | `{=A2:A3*2}` (2) | |
/// | 3 | 2 | | member | member | member | (4) | |
/// | 4 | | `=D3+1` (23) | | | | | |
/// | 6 | 5 | 5 (merge `A6:B6`, a value in the non-anchor cell) | | | | | |
///
/// Shared group `si=0` over `C2:E3` with its master at `D2`. `Sheet2!A1` =
/// `Sheet1!C2*2` (22). A calcChain lists the formulas.
pub(crate) fn group_workbook(dim: &str) -> Vec<u8> {
    let m = |r: &str, v: u32| format!(r#"<c r="{r}"><f t="shared" si="0"/><v>{v}</v></c>"#);
    let s1 = format!(
        r#"<dimension ref="{dim}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1"><c r="C1"><v>10</v></c><c r="D1"><v>20</v></c><c r="E1"><v>30</v></c><c r="H1"><f>SUM(C2:E3)</f><v>129</v></c></row><row r="2"><c r="A2"><v>1</v></c>{}<c r="D2"><f t="shared" ref="C2:E3" si="0">$A2+D$1</f><v>21</v></c>{}<c r="G2"><f t="array" ref="G2:G3">A2:A3*2</f><v>2</v></c></row><row r="3"><c r="A3"><v>2</v></c>{}{}{}<c r="G3"><v>4</v></c></row><row r="4"><c r="B4"><f>D3+1</f><v>23</v></c></row><row r="6"><c r="A6"><v>5</v></c><c r="B6"><v>5</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="A6:B6"/></mergeCells>"#,
        m("C2", 11),
        m("E2", 31),
        m("C3", 12),
        m("D3", 22),
        m("E3", 32),
    );
    let s2 = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><f>Sheet1!C2*2</f><v>22</v></c></row></sheetData>"#.to_owned();
    package(
        &[("Sheet1", s1), ("Sheet2", s2)],
        &[plain("x")],
        Some(
            r#"<c r="H1" i="1"/><c r="D2"/><c r="C2"/><c r="E2"/><c r="C3"/><c r="D3"/><c r="E3"/><c r="G2"/><c r="B4"/><c r="A1" i="2"/>"#,
        ),
        &custom_styles(false),
    )
}

const MD_NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray""#;

/// A metadata part: types `XLDAPR` and `XLRICHVALUE`, with the given
/// `futureMetadata` blocks (of `XLDAPR`), `cellMetadata` blocks and
/// `valueMetadata` blocks (raw `bk` elements).
pub(crate) fn metadata_with(future: &str, cell: &str, value: &str) -> String {
    let flags = r#"minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1""#;
    format!(
        r#"<metadata {MD_NS}><metadataTypes count="2"><metadataType name="XLDAPR" {flags} cellMeta="1"/><metadataType name="XLRICHVALUE" {flags}/></metadataTypes><futureMetadata name="XLDAPR" count="1">{future}</futureMetadata><cellMetadata count="1">{cell}</cellMetadata><valueMetadata count="1">{value}</valueMetadata></metadata>"#
    )
}

/// A future block of `XLDAPR` with the given `fCollapsed`.
pub(crate) fn dapr_block(collapsed: u8) -> String {
    format!(
        r#"<bk><extLst><ext uri="{{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}}"><xda:dynamicArrayProperties fDynamic="1" fCollapsed="{collapsed}"/></ext></extLst></bk>"#
    )
}

/// The default metadata part: `cellMetadata` block 1 is type 1 / future
/// block 0; `valueMetadata` block 1 is type 2 (no future block).
pub(crate) fn metadata_body() -> String {
    metadata_with(
        &dapr_block(0),
        r#"<bk><rc t="1" v="0"/></bk>"#,
        r#"<bk><rc t="2" v="0"/></bk>"#,
    )
}

pub(crate) const REL_METADATA_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata";
pub(crate) const CT_METADATA: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml";

/// The oracle workbook's `Sheet1` (dimension `dim`) body with a column run,
/// a dynamic anchor, a rich-value cell and a volatile formula added.
fn meta_sheet(dim: &str, cols: &str) -> String {
    format!(
        r#"<dimension ref="{dim}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="2" max="2" width="10" style="1" customWidth="1"/>{cols}</cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" t="s"><v>0</v></c><c r="C1"><f>A1*2</f><v>2</v></c><c r="D1" t="s"><v>2</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="C2"><f>SUM(A1:A3)</f><v>6</v></c><c r="D2" t="inlineStr"><is><t>il</t></is></c><c r="E2" vm="1"><v>0</v></c><c r="F2" cm="1"><f t="array" ref="F2:F4">_xlfn.SEQUENCE(3)</f><v>1</v></c></row><row r="3"><c r="A3" s="1"><v>3</v></c><c r="C3"><v>7</v></c><c r="F3"><v>2</v></c></row><row r="4"><c r="A4" t="b"><v>1</v></c><c r="B4" t="s"><v>1</v></c><c r="F4"><v>3</v></c></row><row r="5"><c r="A5"><f>1+1</f><v>2</v></c><c r="E5"><f ca="1">A1+0</f><v>1</v></c></row><row r="6" s="2" customFormat="1"/></sheetData><mergeCells count="1"><mergeCell ref="B4:C4"/></mergeCells>"#
    )
}

/// [`meta_workbook`] with the metadata part under another name.
pub(crate) fn meta_workbook_named(metadata_name: &str) -> Vec<u8> {
    let s2 = r#"<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><f>Sheet1!A1+1</f><v>2</v></c></row></sheetData>"#.to_owned();
    package_ext(
        &[
            (
                "Sheet1",
                meta_sheet(
                    "A1:F6",
                    r#"<col min="5" max="7" width="12" customWidth="1"/>"#,
                ),
            ),
            ("Sheet2", s2),
        ],
        &[plain("x"), plain("m"), rich()],
        Some(r#"<c r="C1" i="1"/><c r="C2"/><c r="A5"/><c r="E5"/><c r="F2"/><c r="A1" i="2"/>"#),
        &custom_styles(false),
        &[Extra {
            name: metadata_name,
            body: metadata_body(),
            content_type: CT_METADATA,
            rel_type: REL_METADATA_TYPE,
        }],
    )
}

/// The oracle workbook plus a metadata part (`xl/metadata.xml`: `XLDAPR` with
/// one future block, `XLRICHVALUE` with none), a dynamic anchor `F2`
/// (`cm="1"`, array over `F2:F4`, results `F3`, `F4`), a rich-value cell
/// `E2` (`vm="1"`), a volatile formula `E5` (`ca="1"`) and a second `cols`
/// run (`E:G`, width 12).
pub(crate) fn meta_workbook() -> Vec<u8> {
    meta_workbook_named("xl/metadata.xml")
}

#[test]
fn every_fixture_is_editable() {
    use crate::workbook::Workbook;
    for (name, bytes) in [
        ("oracle A1:C5", oracle_workbook("A1:C5")),
        ("oracle A1:A2", oracle_workbook("A1:A2")),
        ("oracle A1", oracle_workbook("A1")),
        ("group", group_workbook("A1:H6")),
        ("large", large_workbook(20)),
        ("meta", meta_workbook()),
        ("position", position_workbook()),
    ] {
        let wb = Workbook::from_bytes(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            wb.edit_refusal().is_none(),
            "{name}: {:?}",
            wb.edit_refusal()
        );
    }
}

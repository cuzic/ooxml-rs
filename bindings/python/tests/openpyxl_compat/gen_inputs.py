"""python -I gen_inputs.py <dir>: build input workbooks with real openpyxl 3.1.5 (trusted, ours)."""
import datetime as dt
import os
import sys

import openpyxl

d = sys.argv[1]
wb = openpyxl.Workbook()
ws = wb.active
fmts = ["dd/mm/yyyy", "yyyy-mm-dd hh:mm", "h:mm AM/PM", "[hh]:mm", "0.00"]
for i, f in enumerate(fmts, 1):
    ws.cell(1, i, 0).number_format = f
ws["A3"] = "x"
wb.save(os.path.join(d, "datefmts.xlsx"))

wb = openpyxl.Workbook()
ws = wb.active
ws.title = "Data"
for r in range(1, 6):
    ws.cell(r, 1, r)
    ws.cell(r, 2, f"=A{r}*2")
ws["D1"] = "=SUM(B1:B5)"
ws2 = wb.create_sheet("Other")
ws2["A1"] = "=Data!B3"
ws2["A2"] = "=SUM(Data!A1:A5)"
wb.save(os.path.join(d, "refs.xlsx"))

# ADR-0039 A-read: an array formula over B1:B3 (B2/B3 hold plain values as a cached result would) and a plain neighbour
from openpyxl.worksheet.formula import ArrayFormula

wb = openpyxl.Workbook()
ws = wb.active
for r in range(1, 4):
    ws.cell(r, 1, r)
ws["B1"] = ArrayFormula("B1:B3", "=A1:A3*2")
ws["B2"] = 4
ws["B3"] = 6
ws["C1"] = "=A1"
wb.save(os.path.join(d, "array.xlsx"))

# ADR-0039 M3 RT: rich text as Excel stores it: two shared strings with runs (with and without rPr), an inline string
# with runs, and a plain inline string. (openpyxl 3.1 writes inline strings, so the parts are patched by hand.)
import zipfile

p = os.path.join(d, "rich.xlsx")
wb = openpyxl.Workbook()
ws = wb.active
for ref, v in (("A1", "PH1"), ("A2", "PH2"), ("A3", "plain"), ("A4", "PH4")):
    ws[ref] = v
wb.save(p)
with zipfile.ZipFile(p) as zin:
    parts = {n: zin.read(n) for n in zin.namelist()}
sheet = parts["xl/worksheets/sheet1.xml"].decode()
for ref, k in (("A1", 0), ("A2", 1)):
    old = f'<c r="{ref}" t="inlineStr"><is><t>PH{k + 1}</t></is></c>'
    assert old in sheet
    sheet = sheet.replace(old, f'<c r="{ref}" t="s"><v>{k}</v></c>')
old = '<is><t>PH4</t></is>'
assert old in sheet
sheet = sheet.replace(old, '<is><r><rPr><b/></rPr><t>in</t></r><r><t>line</t></r></is>')
parts["xl/worksheets/sheet1.xml"] = sheet.encode()
ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
parts["xl/sharedStrings.xml"] = (
    f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{ns}" count="2" uniqueCount="2">'
    '<si><r><rPr><b/><sz val="14"/><color rgb="FFFF0000"/><rFont val="Arial"/></rPr><t xml:space="preserve">Bold </t></r>'
    '<r><t xml:space="preserve">and plain </t></r><r><rPr><i/><u/><vertAlign val="superscript"/></rPr><t>end</t></r></si>'
    "<si><r><t>only plain</t></r></si></sst>"
).encode()
ct = parts["[Content_Types].xml"].decode()
parts["[Content_Types].xml"] = ct.replace("</Types>", '<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>').encode()
rels = parts["xl/_rels/workbook.xml.rels"].decode()
parts["xl/_rels/workbook.xml.rels"] = rels.replace("</Relationships>", '<Relationship Id="rIdSst" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/></Relationships>').encode()
with zipfile.ZipFile(p, "w", zipfile.ZIP_DEFLATED) as zout:
    for n, b in parts.items():
        zout.writestr(n, b)

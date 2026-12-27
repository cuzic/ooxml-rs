"""ADR-0039 G-R1: Workbook.cell_styles, the per-cell resolved style read."""

from __future__ import annotations

import io
import re
import zipfile

import pytest

import ooxml_rs as R

STYLES = (
    '<numFmts count="1"><numFmt numFmtId="164" formatCode="0.0%"/></numFmts>'
    '<fonts count="4"><font><sz val="11"/><name val="Calibri"/></font><font><b/></font>'
    "<font><b/><foo/></font><font><b/><sz val=\"9\"/><name val=\"Arial\"/></font></fonts>"
    '<fills count="2"><fill><patternFill patternType="none"/></fill>'
    '<fill><patternFill patternType="gray125"/></fill></fills>'
    '<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>'
    '<cellStyleXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>'
    '<xf numFmtId="0" fontId="3" fillId="0" borderId="0"/></cellStyleXfs>'
    '<cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'
    '<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0"/>'
    '<xf numFmtId="164" fontId="0" fillId="1" borderId="0" xfId="1"><alignment horizontal="center" wrapText="1"/></xf>'
    '<xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0"/></cellXfs>'
    '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>'
)


def _blob() -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(R.Workbook.new().to_bytes())) as src, zipfile.ZipFile(out, "w") as dst:
        for name in src.namelist():
            data = src.read(name).decode() if name.endswith(".xml") else src.read(name)
            if name == "xl/styles.xml":
                data = re.sub(r"(<styleSheet[^>]*>).*(</styleSheet>)", lambda m: m[1] + STYLES + m[2], data, flags=re.S)
            if name == "xl/worksheets/sheet1.xml":
                cells = "".join(f'<c r="{c}1" s="{i}"><v>1</v></c>' for i, c in enumerate("ABCD"))
                data = re.sub(r"<sheetData\s*/>|<sheetData>.*</sheetData>", f'<sheetData><row r="1">{cells}</row></sheetData>', data, flags=re.S)
            dst.writestr(name, data)
    return out.getvalue()


def test_groups_are_read_as_written():
    wb = R.Workbook.from_bytes(_blob())
    (row,) = wb.cell_styles("Sheet1", "A1:E1")
    assert row[0]["number_format"] == "General" and row[0]["fill"] == {"type": "none"}
    assert row[4] is None
    # `<font><b/></font>`: only bold; name and size stay absent
    assert row[1]["font"]["bold"] is True and row[1]["font"]["name"] is None and row[1]["font"]["size"] is None
    # xfId=1: the cell's own groups, the named style is not merged
    c = row[2]
    assert c["number_format"] == "0.0%" and c["font"]["name"] == "Calibri" and c["font"]["size"] == 11.0
    assert c["fill"]["pattern"] == "gray125" and c["alignment"]["horizontal"] == "center" and c["alignment"]["wrap_text"] is True
    assert row[3]["font"] == "not_expressible" and row[3]["fill"] == {"type": "none"}


def test_a_session_style_reads_the_same_after_save_and_reopen():
    wb = R.Workbook.from_bytes(_blob())
    wb.write_cells("Sheet1", [("B2", 5)])
    before = wb.cell_styles(0, ("A1", "C2"))
    assert before[1][1] is not None
    again = R.Workbook.from_bytes(wb.to_bytes())
    assert again.cell_styles(0, ("A1", "C2")) == before


def test_refusals_leave_the_save_unchanged():
    wb = R.Workbook.from_bytes(_blob())
    snap = wb.to_bytes()
    with pytest.raises(Exception):
        wb.cell_styles("Nope", "A1:B1")
    with pytest.raises(Exception):
        wb.cell_styles(0, "not a range")
    assert wb.to_bytes() == snap

"""ADR-0039 G-W1b (set_alignment) and G-W6 (write_date)."""

from __future__ import annotations

import datetime as dt
import io
import re
import zipfile

import pytest

import ooxml_rs as R


def _styles(wb: R.Workbook) -> str:
    with zipfile.ZipFile(io.BytesIO(wb.to_bytes())) as z:
        return z.read("xl/styles.xml").decode()


def _xfs(styles: str) -> list[str]:
    block = re.search(r"<cellXfs[^>]*>(.*?)</cellXfs>", styles, re.S).group(1)
    return re.findall(r"<xf\b.*?(?:/>|</xf>)", block, re.S)


def _sheet(wb: R.Workbook) -> str:
    with zipfile.ZipFile(io.BytesIO(wb.to_bytes())) as z:
        return z.read("xl/worksheets/sheet1.xml").decode()


def test_set_alignment_keeps_value_and_other_groups():
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", 1), ("B1", 2)])
    wb.set_alignment(0, ["A1", (1, 2)], horizontal="center", wrap_text=True, indent=1, text_rotation=45)
    assert wb.read_range(0, "A1:B1") == [[1, 2]]
    xfs = _xfs(_styles(wb))
    aligned = [x for x in xfs if 'horizontal="center"' in x]
    assert aligned and 'wrapText="1"' in aligned[0] and 'indent="1"' in aligned[0] and 'textRotation="45"' in aligned[0]


def test_set_alignment_after_number_format_keeps_numfmt():
    wb = R.Workbook.new()
    wb.write_date(0, 1, "A", dt.date(2024, 1, 2), "yyyy-mm-dd")
    wb.set_alignment(0, ["A1"], vertical="top")
    x = next(x for x in _xfs(_styles(wb)) if 'vertical="top"' in x)
    assert 'applyNumberFormat="1"' in x and 'numFmtId="0"' not in x


def test_write_date_numfmt_only_and_values():
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", 1)])
    wb.set_alignment(0, ["A1"], horizontal="right")
    wb.write_date(0, 1, 1, dt.datetime(2024, 1, 2, 12, 0), "dd/mm/yyyy hh:mm")
    wb.write_date(0, 2, 1, dt.timedelta(days=1, hours=12), "[h]:mm")
    wb.write_date(0, 3, "A", dt.time(6, 0), "h:mm")
    styles = _styles(wb)
    assert 'formatCode="dd/mm/yyyy hh:mm"' in styles and 'formatCode="[h]:mm"' in styles
    # alignment of A1 survived the date write
    assert any('horizontal="right"' in x and "applyNumberFormat" in x for x in _xfs(styles))
    sheet = _sheet(wb)
    assert "45293.5" in sheet and "1.5" in sheet and "0.25" in sheet


@pytest.mark.parametrize(
    "call",
    [
        lambda wb: wb.write_date("Nope", 1, 1, dt.date(2024, 1, 2), "yyyy"),
        lambda wb: wb.write_date(0, 1, 1, dt.timedelta(days=-1), "[h]"),
        lambda wb: wb.write_date(0, 1, 1, "2024-01-02", "yyyy"),
        lambda wb: wb.set_alignment(0, ["A1", "B1"], horizontal="sideways"),
        lambda wb: wb.set_alignment("Nope", ["A1"], horizontal="left"),
        lambda wb: wb.set_alignment(0, ["A1", "ZZZZZ99999999"], horizontal="left"),
    ],
)
def test_refusal_is_byte_identical(call):
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", 1)])
    before = wb.to_bytes()
    with pytest.raises(Exception):
        call(wb)
    assert wb.to_bytes() == before

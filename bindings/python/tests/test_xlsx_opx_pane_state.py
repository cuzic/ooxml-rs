"""ADR-0039 G-R4: pane state strings read through the native `pane` binding (left open by the #743 review)."""

from __future__ import annotations

import io
import re
import zipfile

import ooxml_rs as R


def _with_pane(pane_attrs: str) -> R.Workbook:
    out = io.BytesIO()
    pane = f'<sheetViews><sheetView workbookViewId="0"><pane {pane_attrs}/></sheetView></sheetViews>'
    with zipfile.ZipFile(io.BytesIO(R.Workbook.new().to_bytes())) as src, zipfile.ZipFile(out, "w") as dst:
        for name in src.namelist():
            data = src.read(name)
            if name == "xl/worksheets/sheet1.xml":
                xml = re.sub(r"<sheetViews>.*?</sheetViews>|<sheetViews\s*/>", "", data.decode(), flags=re.S)
                data = xml.replace("<sheetData", pane + "<sheetData", 1).encode()
            dst.writestr(name, data)
    return R.Workbook.from_bytes(out.getvalue())


def test_pane_without_state_reads_split():
    wb = _with_pane('xSplit="1" ySplit="2" topLeftCell="B3"')
    assert wb.pane(0)["state"] == "split"


def test_pane_frozen_split_state_is_kept():
    wb = _with_pane('xSplit="1" ySplit="2" topLeftCell="B3" state="frozenSplit"')
    assert wb.pane(0)["state"] == "frozenSplit"

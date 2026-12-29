"""ADR-0039 M2 unit P: cell.protection read and write (Protection(locked, hidden))."""

from __future__ import annotations

import io
import re
import zipfile
from copy import copy

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Alignment, Font, Protection


def _bytes(wb) -> bytes:
    return wb._native.to_bytes()


def _prot_patched(wb, new):
    """The workbook with every `<protection .../>` of xl/styles.xml replaced by `new` (a form the layer cannot write)."""
    src = zipfile.ZipFile(io.BytesIO(_bytes(wb)))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for i in src.infolist():
            data = src.read(i.filename)
            if i.filename == "xl/styles.xml":
                text, n = re.subn(r"<protection[^>]*/>", new, data.decode())
                assert n
                data = text.encode()
            z.writestr(i, data)
    out.seek(0)
    return load_workbook(out)


def test_defaults_and_roundtrip():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "x"
    for ref in ("A1", "Z9"):  # a stored cell and a missing one read the default xf
        assert (ws[ref].protection.locked, ws[ref].protection.hidden) == (True, False)
    ws["A1"].protection = Protection(locked=False, hidden=True)
    ws["A2"].protection = Protection(hidden=True)
    assert (ws["A1"].protection.locked, ws["A1"].protection.hidden) == (False, True)
    assert (ws["A2"].protection.locked, ws["A2"].protection.hidden) == (True, True)
    ws2 = load_workbook(io.BytesIO(_bytes(wb))).active
    assert ws2["A1"].protection == Protection(locked=False, hidden=True) and ws2["A2"].protection.hidden is True


def test_other_groups_and_value_kept_and_replace():
    ws = Workbook().active
    ws["A1"] = "x"
    ws["A1"].font = Font(name="Arial", size=10, bold=True)
    ws["A1"].alignment = Alignment(horizontal="center")
    ws["A1"].protection = Protection(locked=False)
    ws["A1"].protection = Protection(hidden=True)  # replaces the whole group
    c = ws["A1"]
    assert (c.value, c.font.name, c.font.b, c.alignment.horizontal) == ("x", "Arial", True, "center")
    assert (c.protection.locked, c.protection.hidden) == (True, True)
    ws["B1"].protection = c.protection  # a read value goes back in
    assert ws["B1"].protection == c.protection and copy(c.protection) == c.protection


def test_values_are_immutable_when_read_and_mutable_when_built():
    ws = Workbook().active
    with pytest.raises(AttributeError):
        ws["A1"].protection.locked = False
    p = Protection()
    p.locked = False
    assert p.locked is False and Protection("false").locked is False and Protection(None).locked is False


def test_wrong_type_refused_byte_identical():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = 1
    before = _bytes(wb)
    for bad in (True, "locked", Alignment()):
        with pytest.raises(UnsupportedFeatureError):
            ws["A1"].protection = bad
    assert _bytes(wb) == before


def test_unexpressible_protection_refused_at_read_and_write_byte_identical():
    wb = Workbook()
    wb.active["A1"].protection = Protection(locked=False)
    wb = _prot_patched(wb, '<protection locked="0" foo="1"/>')
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        wb.active["A1"].protection
    assert _bytes(wb) == before


def test_attribute_absent_reads_default():
    wb = Workbook()
    wb.active["A1"].protection = Protection(locked=False, hidden=True)
    p = _prot_patched(wb, '<protection hidden="1"/>').active["A1"].protection
    assert (p.locked, p.hidden) == (True, True)

"""ADR-0039 u11: an explicit False font flag is written as upstream writes it."""

from __future__ import annotations

import io
import re
import zipfile

import pytest

from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.styles import Font


def _fonts(wb) -> str:
    z = zipfile.ZipFile(io.BytesIO(wb._native.to_bytes()))
    return re.search(r"<fonts.*?</fonts>", z.read("xl/styles.xml").decode(), re.S).group(0)


@pytest.mark.parametrize("flag", ["strike", "condense", "extend"])
def test_explicit_false_flag_is_val_zero_and_reads_back(flag):
    wb = Workbook()
    wb.active["A1"].font = Font(**{flag: False})
    assert re.search(rf'<{flag} val="0"\s*/>', _fonts(wb))
    back = load_workbook(io.BytesIO(wb._native.to_bytes()))
    assert getattr(back.active["A1"].font, flag) is False
    assert getattr(Font(), flag) is None


def test_bold_and_italic_false_write_nothing_like_upstream():
    wb = Workbook()
    wb.active["A1"].font = Font(bold=False, italic=False, name="Arial")
    f = _fonts(wb)
    assert not re.search(r"<[bi](\s|/)", f)


def test_true_and_false_flags_mix_and_unset_stay_absent():
    wb = Workbook()
    wb.active["A1"].font = Font(strike=True, condense=False)
    f = _fonts(wb)
    assert re.search(r"<strike\s*/>", f) and re.search(r'<condense val="0"\s*/>', f) and "extend" not in f


def test_outline_and_shadow_still_refused():
    wb = Workbook()
    with pytest.raises(UnsupportedFeatureError):
        wb.active["A1"].font = Font(outline=False)
    with pytest.raises(UnsupportedFeatureError):
        wb.active["A1"].font = Font(shadow=True)


def test_differential_font_still_refuses_false_flags():
    from ooxml_rs.openpyxl.formatting.rule import CellIsRule

    wb = Workbook()
    with pytest.raises(UnsupportedFeatureError):
        wb.active.conditional_formatting.add("A1", CellIsRule(operator="equal", formula=["1"], font=Font(strike=False)))


def test_off_is_refused_by_rich_text_and_differential_fonts_and_changes_nothing():
    wb = Workbook()
    ws = wb.active
    ws["A1"] = "x"
    n = wb._native
    before = n.to_bytes()
    with pytest.raises(ValueError):
        n.set_rich_text(0, (1, 1), [("a", {"bold": True, "off": ("strike",)})])
    assert n.to_bytes() == before
    from ooxml_rs.openpyxl.formatting.rule import CellIsRule

    rule, dxf = CellIsRule(operator="equal", formula=["1"], font=Font(bold=True))._native(1)
    before = n.to_bytes()
    with pytest.raises(TypeError):  # an unknown key of the differential font
        n.add_conditional_format(0, "B1", rule, {**dxf, "font": {**dxf["font"], "off": ("strike",)}})
    assert n.to_bytes() == before

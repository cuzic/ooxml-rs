"""ADR-0039 M3 CF: ``ws.conditional_formatting`` (rules written at ``add``, snapshot reads)."""

import io
import zipfile

import pytest

from ooxml_rs import InvalidInputError
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.formatting.rule import (
    CellIsRule, ColorScale, ColorScaleRule, DataBar, DataBarRule, FormatObject, FormulaRule, IconSet, IconSetRule, Rule,
)
from ooxml_rs.openpyxl.styles import Alignment, Border, Font, PatternFill, Side
from ooxml_rs.openpyxl.styles.differential import DifferentialStyle
from ooxml_rs.openpyxl.styles.numbers import NumberFormat


def _bytes(wb):
    return wb._native.to_bytes()


def _reload(wb):
    return load_workbook(io.BytesIO(_bytes(wb)))


def _part(wb, name):
    with zipfile.ZipFile(io.BytesIO(_bytes(wb))) as z:
        return z.read(name).decode()


RED = PatternFill(start_color="EE1111", end_color="EE1111", fill_type="solid")


def test_factories_are_written_at_the_call_and_read_back():
    wb = Workbook()
    ws = wb.active
    first = CellIsRule(operator=">", formula=["5"], font=Font(bold=True, color="9C0006"), fill=RED, stopIfTrue=True)
    ws.conditional_formatting.add("A1:A10", first)
    ws.conditional_formatting.add("B1:B10", FormulaRule(formula=["B1>0"], border=Border(left=Side(style="thin", color="FF0000"))))
    ws.conditional_formatting.add("C1:C10", ColorScaleRule(start_type="min", start_color="AA0000", end_type="max", end_color="00AA00"))
    ws.conditional_formatting.add("D1:D10", IconSetRule("3Arrows", "percent", [0, 33, 67]))
    ws.conditional_formatting.add("E1:E10", DataBarRule(start_type="min", end_type="max", color="638EC6"))
    assert first.priority == 1
    back = _reload(wb).active.conditional_formatting
    assert [str(cf.sqref) for cf in back] == ["A1:A10", "B1:B10", "C1:C10", "D1:D10", "E1:E10"]
    a = back["A1:A10"][0]
    assert (a.type, a.operator, a.formula, a.priority, a.stopIfTrue) == ("cellIs", "greaterThan", ["5"], 1, True)
    assert a.dxf.font.b and a.dxf.font.color.rgb == "009C0006" and a.dxf.fill.fgColor.rgb == "00EE1111"
    cs = back["C1:C10"][0].colorScale
    assert [(f.type, f.val) for f in cs.cfvo] == [("min", None), ("max", None)] and [c.rgb for c in cs.color] == ["00AA0000", "0000AA00"]
    ic = back["D1:D10"][0].iconSet
    assert (ic.iconSet, [(f.type, f.val) for f in ic.cfvo]) == ("3Arrows", [("percent", 0.0), ("percent", 33.0), ("percent", 67.0)])
    assert back["E1:E10"][0].dataBar.color.rgb == "00638EC6"
    assert [r.priority for cf in back for r in cf.rules] == [1, 2, 3, 4, 5]


def test_the_session_reads_without_saving_and_reads_are_snapshots():
    wb = Workbook()
    ws = wb.active
    ws.conditional_formatting.add("A1:A3", CellIsRule(operator="equal", formula=["1"], fill=RED))
    cf = list(ws.conditional_formatting)[0]
    cf.rules[0].formula = ["2"]  # a snapshot: nothing reaches the file
    cf.rules[0].dxf.fill = PatternFill(start_color="000000", end_color="000000", fill_type="solid")
    again = ws.conditional_formatting["A1:A3"][0]
    assert again.formula == ["1"] and again.dxf.fill.fgColor.rgb == "00EE1111"
    assert len(ws.conditional_formatting) == 1 and bool(ws.conditional_formatting)
    with pytest.raises(KeyError):
        ws.conditional_formatting["Z1"]


def test_equal_formats_share_one_dxf_and_no_index_reaches_python():
    wb = Workbook()
    ws = wb.active
    style = DifferentialStyle(font=Font(italic=True), fill=PatternFill(bgColor="DDEBF7"), numFmt=NumberFormat(numFmtId=165, formatCode="0.0%"))
    for i, col in enumerate("ABC"):
        ws.conditional_formatting.add(f"{col}1:{col}5", Rule(type="top10", rank=i + 1, dxf=style))
    assert _part(wb, "xl/styles.xml").count("<dxf>") == 1
    rules = [r for cf in _reload(wb).active.conditional_formatting for r in cf.rules]
    assert [r.rank for r in rules] == [1, 2, 3] and all(r.dxf.numFmt.formatCode == "0.0%" for r in rules)
    assert all(not hasattr(r, "_dxf_index") for r in rules)


def test_priority_counts_loaded_rules_and_skips_taken_numbers():
    wb = Workbook()
    ws = wb.active
    for i in range(3):
        ws.conditional_formatting.add(f"A{i + 1}", CellIsRule(operator="equal", formula=[str(i)], fill=RED))
    wb = _reload(wb)
    ws = wb.active
    late = FormulaRule(formula=["A1>0"], fill=RED)
    ws.conditional_formatting.add("B1:B3", late)
    assert late.priority == 4  # upstream: max_priority counts the three loaded rules
    taken = Rule(type="expression", formula=["B1>0"], priority=2)  # taken by a loaded rule
    ws.conditional_formatting.add("C1:C3", taken)
    assert taken.priority == 5  # the next free number after 2 .. 4, which are used
    free = Rule(type="expression", formula=["C1>0"], priority=50)
    ws.conditional_formatting.add("D1:D3", free)
    assert free.priority == 50
    after = FormulaRule(formula=["D1>0"])
    ws.conditional_formatting.add("E1:E3", after)
    assert after.priority == 7  # six rules before it, and 7 is free
    assert sorted(r.priority for cf in _reload(wb).active.conditional_formatting for r in cf.rules) == [1, 2, 3, 4, 5, 7, 50]


def test_refusals_leave_the_bytes_identical_and_the_session_usable():
    wb = Workbook()
    ws = wb.active
    wb.create_sheet("Other")
    ws.conditional_formatting.add("A1:A3", CellIsRule(operator="greaterThan", formula=["1"], font=Font(bold=True)))
    before = _bytes(wb)
    rule_a = CellIsRule(operator="equal", formula=["Other!$A$1"], font=Font(italic=True))
    with pytest.raises(InvalidInputError):  # another sheet in a formula
        ws.conditional_formatting.add("B1:B3", rule_a)
    with pytest.raises(UnsupportedFeatureError):
        ws.conditional_formatting.add("C1:C3", Rule(type="expression", formula=["C1>0"], dxf=DifferentialStyle(alignment=Alignment(wrapText=True))))
    with pytest.raises(ValueError):
        ws.conditional_formatting.add("not a range", FormulaRule(formula=["1"]))
    with pytest.raises(ValueError):
        ws.conditional_formatting.add("D1", "rule")
    assert _bytes(wb) == before  # Err => byte-identical, the dxf of the refused rule included
    ws.conditional_formatting.add("B1:B3", CellIsRule(operator="equal", formula=["2"], font=Font(italic=True)))
    assert _part(wb, "xl/styles.xml").count("<dxf>") == 2


def test_unwritable_rules_and_attributes_are_unsupported():
    ws = Workbook().active
    for rule in [
        Rule(type="cellIs", formula=["1"]),  # no operator
        Rule(type="containsText", operator="containsText", text="x"),  # no formula: the native would write its own
        Rule(type="iconSet", iconSet=IconSet(iconSet="3Arrows", cfvo=[FormatObject("percent", 0), FormatObject("percent", 33), FormatObject("percent", 67)], percent=True)),
        Rule(type="colorScale", colorScale=ColorScale(cfvo=[FormatObject("min"), FormatObject("max")], color=["AA0000"])),
        Rule(type="dataBar", dataBar=DataBar(cfvo=[FormatObject("min"), FormatObject("max")])),  # no colour
        Rule(type="cellIs", operator="equal", formula=["1"], dxfId=0),
        Rule(type="cellIs", operator="equal", formula=["1"], rank=3),  # an attribute the type does not write
    ]:
        with pytest.raises(UnsupportedFeatureError):
            ws.conditional_formatting.add("A1", rule)
    with pytest.raises(UnsupportedFeatureError):
        del ws.conditional_formatting["A1"]
    assert ws.conditional_formatting.__len__() == 0


def test_x14_rules_read_as_unsupported_and_a_linked_x14_data_bar_reads_as_its_base_rule():
    wb = Workbook()
    ws = wb.active
    ws.conditional_formatting.add("A1:A3", DataBarRule(start_type="min", end_type="max", color="638EC6"))
    native = wb._native
    assert native.conditional_formats("Sheet")["standalone_x14"] == 0
    # a standalone x14 icon rule next to it
    raw = _bytes(wb)
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        sheet = z.read("xl/worksheets/sheet1.xml").decode()
    ext = ('<extLst><ext xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}">'
           '<x14:conditionalFormattings><x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">'
           '<x14:cfRule type="iconSet" priority="9" id="{11111111-1111-4111-8111-111111111111}"><x14:iconSet iconSet="3Stars">'
           '<x14:cfvo type="percent"/><x14:cfvo type="percent"><xm:f>33</xm:f></x14:cfvo><x14:cfvo type="percent"><xm:f>67</xm:f></x14:cfvo></x14:iconSet></x14:cfRule>'
           '<xm:sqref>B1:B3</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst>')
    patched = sheet.replace("</worksheet>", ext + "</worksheet>")
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(raw)) as zin, zipfile.ZipFile(out, "w") as zout:
        for item in zin.infolist():
            zout.writestr(item, patched if item.filename == "xl/worksheets/sheet1.xml" else zin.read(item.filename))
    ws2 = load_workbook(io.BytesIO(out.getvalue())).active
    with pytest.raises(UnsupportedFeatureError):
        list(ws2.conditional_formatting)
    # the add still works; upstream's number counts the one standard rule (the x14 rule is not loaded upstream)
    rule = FormulaRule(formula=["C1>0"])
    ws2.conditional_formatting.add("C1:C3", rule)
    assert rule.priority == 2
    rule9 = Rule(type="expression", formula=["D1>0"], priority=9)  # taken by the x14 rule
    ws2.conditional_formatting.add("D1:D3", rule9)
    assert rule9.priority == 10


def test_a_structural_edit_moves_the_format_with_its_cells():
    wb = Workbook()
    ws = wb.active
    ws.conditional_formatting.add("A3:A5", CellIsRule(operator="greaterThan", formula=["3"], fill=RED))
    ws.insert_rows(1, 2)
    assert [str(cf.sqref) for cf in ws.conditional_formatting] == ["A5:A7"]


def test_a_dxf_id_naming_no_format_raises_at_the_read_and_add_still_works():
    wb = Workbook()
    ws = wb.active
    ws.conditional_formatting.add("A1", CellIsRule(operator="equal", formula=["1"], font=Font(bold=True)))
    raw = _bytes(wb)
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(raw)) as zin, zipfile.ZipFile(out, "w") as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename == "xl/styles.xml":
                s = data.decode()
                a = s.index("<dxfs")
                b = s.index("</dxfs>") + len("</dxfs>")
                data = (s[:a] + '<dxfs count="0"/>' + s[b:]).encode()
            zout.writestr(item, data)
    ws2 = load_workbook(io.BytesIO(out.getvalue())).active
    with pytest.raises(UnsupportedFeatureError):
        list(ws2.conditional_formatting)  # upstream: IndexError
    rule = FormulaRule(formula=["C1>0"])
    ws2.conditional_formatting.add("C1:C3", rule)  # the cheap read does not resolve formats
    assert rule.priority == 2

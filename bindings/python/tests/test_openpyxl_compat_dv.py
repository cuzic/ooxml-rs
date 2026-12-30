"""ADR-0039 M3 DV: ``DataValidation``, ``ws.add_data_validation`` and ``ws.data_validations``."""

import io

import pytest

from ooxml_rs import InvalidInputError, RefusedError
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.worksheet.datavalidation import DataValidation


def _bytes(wb):
    return wb._native.to_bytes()


def _reload(wb):
    return load_workbook(io.BytesIO(_bytes(wb)))


def _sqrefs(wb, ws=None):
    return [str(d.sqref) for d in (ws or wb.active).data_validations.dataValidation]


def test_registration_writes_and_reads_back_every_field():
    wb = Workbook()
    ws = wb.active
    dv = DataValidation(type="decimal", operator="notBetween", formula1=0, formula2="1.5", allow_blank=True,
                        showErrorMessage=True, errorStyle="warning", errorTitle="et", error="em",
                        showInputMessage=True, promptTitle="pt", prompt="pm", sqref="B2:B3 A1")
    ws.add_data_validation(dv)
    (r,) = _reload(wb).active.data_validations.dataValidation
    assert (str(r.sqref), r.type, r.operator, r.formula1, r.formula2) == ("A1 B2:B3", "decimal", "notBetween", "0", "1.5")
    assert (r.allowBlank, r.showErrorMessage, r.showInputMessage, r.showDropDown) == (True, True, True, False)
    assert (r.errorStyle, r.errorTitle, r.error, r.promptTitle, r.prompt) == ("warning", "et", "em", "pt", "pm")
    assert "A1" in r and "B3" in r and "B4" not in r


def test_inline_list_and_formula_list_and_dropdown_flag():
    wb = Workbook()
    ws = wb.active
    ws.add_data_validation(DataValidation(type="list", formula1='"a,b""c"', sqref="A1", showDropDown=True))
    ws.add_data_validation(DataValidation(type="list", formula1="$B$1:$B$3", sqref="C1"))
    a, c = ws.data_validations.dataValidation
    assert (a.formula1, a.showDropDown, c.formula1, c.showDropDown) == ('"a,b""c"', True, "$B$1:$B$3", False)


def test_live_update_on_add_and_assignment_and_empty_writes_nothing():
    wb = Workbook()
    ws = wb.active
    empty = DataValidation(type="whole", operator="equal", formula1="3")
    ws.add_data_validation(empty)
    assert ws.data_validations.dataValidation == []
    dv = DataValidation(type="textLength", operator="lessThan", formula1=5)
    ws.add_data_validation(dv)
    dv.add("A1")
    dv.add(ws["A2"])
    dv.add("A2")
    assert _sqrefs(wb) == ["A1 A2"]
    dv.error = "later"
    dv.showErrorMessage = True
    dv.formula1 = 9
    (r,) = _reload(wb).active.data_validations.dataValidation
    assert (r.error, r.showErrorMessage, r.formula1, str(r.sqref)) == ("later", True, "9", "A1 A2")
    empty.add("C1")
    dv.sqref = ""
    assert _sqrefs(wb) == ["C1"]  # an empty sqref writes nothing: the old rule is gone


def test_refusal_leaves_the_object_and_the_bytes_alone():
    wb = Workbook()
    ws = wb.active
    one = DataValidation(type="whole", operator="equal", formula1="1", sqref="A1:A5")
    two = DataValidation(type="whole", operator="equal", formula1="2", sqref="C1")
    ws.add_data_validation(one)
    ws.add_data_validation(two)
    before = _bytes(wb)
    with pytest.raises(RefusedError):
        two.add("A3")
    assert str(two.sqref) == "C1" and _bytes(wb) == before
    with pytest.raises(InvalidInputError):
        two.operator = "between"  # between needs formula2
    assert two.operator == "equal" and _bytes(wb) == before
    overlap = DataValidation(type="whole", operator="equal", formula1="2", sqref="A5")
    with pytest.raises(RefusedError):
        ws.add_data_validation(overlap)
    assert _bytes(wb) == before and _sqrefs(wb) == ["A1:A5", "C1"]
    overlap.sqref = "Z1"  # not registered: a later registration works
    ws.add_data_validation(overlap)
    assert _sqrefs(wb) == ["A1:A5", "C1", "Z1"]


def test_unwritable_combinations_raise_not_dropped():
    ws = Workbook().active
    for kw in ({"type": "whole"}, {"type": "list", "formula1": '"a"', "operator": "equal"},
               {"type": "custom", "formula1": "1>0", "formula2": "1"}, {"type": "list"}, {"formula1": "1"}):
        with pytest.raises(UnsupportedFeatureError, match="without the formulas"):
            ws.add_data_validation(DataValidation(sqref="A1", **kw))
    assert ws.data_validations.dataValidation == []
    with pytest.raises(UnsupportedFeatureError):
        ws.add_data_validation(DataValidation(type="list", formula1='"a"', imeMode="on", sqref="A1"))


def test_structural_edit_detaches_the_object():
    wb = Workbook()
    ws = wb.active
    dv = DataValidation(type="list", formula1='"a"', sqref="A5:A6")
    ws.add_data_validation(dv)
    ws.insert_rows(1, 2)
    assert _sqrefs(wb) == ["A7:A8"]
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        dv.add("C1")
    with pytest.raises(UnsupportedFeatureError):
        dv.error = "x"
    assert _bytes(wb) == before and str(dv.sqref) == "A5:A6"
    fresh = DataValidation(type="list", formula1='"b"', sqref="C1")
    ws.add_data_validation(fresh)
    fresh.add("C2")  # registered after the edit: live
    assert _sqrefs(wb) == ["A7:A8", "C1 C2"]


def test_descriptors_aliases_and_errors_as_upstream():
    dv = DataValidation()
    for name, bad in (("type", "x"), ("operator", "x"), ("errorStyle", "x")):
        with pytest.raises(ValueError, match="Value must be one of"):
            setattr(dv, name, bad)
    with pytest.raises(TypeError):
        dv.error = 3
    with pytest.raises(TypeError):
        dv.sqref = 5
    dv.allow_blank, dv.hide_drop_down, dv.validation_type, dv.cells = True, True, "list", "A1 B1"
    assert (dv.allowBlank, dv.showDropDown, dv.type, str(dv.ranges)) == (True, True, "list", "A1 B1")
    assert DataValidation(formula1=100.5).formula1 == "100.5"
    with pytest.raises(UnsupportedFeatureError):
        dv.nonsense
    with pytest.raises(UnsupportedFeatureError):
        ws = Workbook().active
        ws.add_data_validation(dv)
        ws.add_data_validation(dv)


def test_read_snapshots_do_not_write_and_unsupported_rules_raise_at_the_access():
    wb = Workbook()
    ws = wb.active
    ws.add_data_validation(DataValidation(type="list", formula1='"a"', sqref="A1"))
    (snap,) = ws.data_validations.dataValidation
    before = _bytes(wb)
    snap.add("B1")
    snap.error = "x"
    assert _bytes(wb) == before
    with pytest.raises(UnsupportedFeatureError):
        ws.data_validations.dataValidation = []
    xml = b'<dataValidations count="1"><dataValidation type="list" imeMode="on" sqref="A1"><formula1>"a"</formula1></dataValidation></dataValidations>'
    # a rule with an attribute the value class lacks is refused at the read (made by hand: the native cannot write it)
    wb2 = Workbook()
    wb2.active["A1"] = 1
    import zipfile

    def make(xml):
        out = io.BytesIO()
        with zipfile.ZipFile(io.BytesIO(_bytes(wb2))) as zi, zipfile.ZipFile(out, "w") as zo:
            for n in zi.namelist():
                d = zi.read(n)
                if n == "xl/worksheets/sheet1.xml":
                    d = d.replace(b"</sheetData>", b"</sheetData>" + xml, 1)
                zo.writestr(n, d)
        return load_workbook(io.BytesIO(out.getvalue()))

    back = make(xml)
    (rule,) = back.active.data_validations.dataValidation  # m1: an imeMode reads
    assert (rule.imeMode, rule.formula1) == ("on", '"a"')
    before = _bytes(back)
    with pytest.raises(UnsupportedFeatureError, match="imeMode"):  # but it is not written back
        back.active.add_data_validation(DataValidation(type="list", formula1='"a"', imeMode="on", sqref="B1"))
    assert _bytes(back) == before
    bad = xml.replace(b'imeMode="on"', b'imeMode="bogus"')
    with pytest.raises(UnsupportedFeatureError, match="imeMode"):
        make(bad).active.data_validations


def test_assigning_to_a_registered_dv_without_sqref_writes_nothing_and_is_not_refused():
    wb = Workbook()
    ws = wb.active
    dv = DataValidation()
    ws.add_data_validation(dv)
    before = _bytes(wb)
    dv.type = "list"  # m3: an incomplete type/formula combination, but nothing is written yet
    assert _bytes(wb) == before
    dv.formula1 = '"a,b"'
    dv.sqref = "A1"
    (r,) = _reload(wb).active.data_validations.dataValidation
    assert (r.type, r.formula1, str(r.sqref)) == ("list", '"a,b"', "A1")

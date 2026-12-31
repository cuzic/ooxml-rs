"""ADR-0039 M3 DN: defined names through ``wb.defined_names`` / ``ws.defined_names``."""

import io

import pytest

from ooxml_rs import InvalidInputError, RefusedError
from ooxml_rs.openpyxl import Workbook, load_workbook
from ooxml_rs.openpyxl.exceptions import UnsupportedFeatureError
from ooxml_rs.openpyxl.utils import absolute_coordinate, quote_sheetname
from ooxml_rs.openpyxl.workbook.defined_name import DefinedName


def _bytes(wb):
    return wb._native.to_bytes()


def _reload(wb):
    return load_workbook(io.BytesIO(_bytes(wb)))


def test_assignment_replaces_and_add_del_work():
    wb = Workbook()
    wb.defined_names["a"] = DefinedName("a", attr_text="Sheet!$A$1", comment="c", hidden=True)
    wb.defined_names.add(DefinedName("b", attr_text="Sheet!$B$2:$B$4"))
    assert list(wb.defined_names) == ["a", "b"] and "a" in wb.defined_names and len(wb.defined_names) == 2
    wb.defined_names["a"] = DefinedName("a", attr_text="Sheet!$A$2")  # replaces: comment and hidden go
    a = _reload(wb).defined_names["a"]
    assert (a.attr_text, a.comment, a.hidden) == ("Sheet!$A$2", None, None)
    del wb.defined_names["b"]
    assert list(wb.defined_names) == ["a"]
    with pytest.raises(KeyError):
        del wb.defined_names["b"]
    with pytest.raises(KeyError):
        wb.defined_names["b"]


def test_dict_errors_match_upstream():
    wb = Workbook()
    with pytest.raises(TypeError, match="instance of DefinedName"):
        wb.defined_names["x"] = "Sheet!$A$1"
    with pytest.raises(ValueError, match="Key must be the same"):
        wb.defined_names["x"] = DefinedName("y", attr_text="1")


def test_sheet_scope_follows_its_sheet_across_move_sheet():
    wb = Workbook()
    two = wb.create_sheet("Two")
    wb.defined_names["n"] = DefinedName("n", attr_text="Sheet!$A$1")
    two.defined_names["n"] = DefinedName("n", attr_text="Two!$A$1")
    assert list(wb.defined_names) == ["n"] and list(two.defined_names) == ["n"]
    wb.move_sheet("Two", offset=-1)
    back = _reload(wb)
    assert back["Two"].defined_names["n"].attr_text == "Two!$A$1" and back["Two"].defined_names["n"].localSheetId == 0
    assert back["Sheet"].defined_names.get("n") is None
    del two.defined_names["n"]
    assert list(two.defined_names) == [] and wb.defined_names["n"].attr_text == "Sheet!$A$1"


def test_destinations_and_flags_of_a_read_name():
    wb = Workbook()
    wb.active.title = "My Sheet"
    ref = f"{quote_sheetname('My Sheet')}!{absolute_coordinate('A1:B2')}"
    wb.defined_names.add(DefinedName("r", attr_text=ref, hidden=True, comment="why"))
    d = _reload(wb).defined_names["r"]
    assert list(d.destinations) == [("My Sheet", "$A$1:$B$2")]
    assert (d.type, d.hidden, d.comment, d.is_external, d.is_reserved) == ("RANGE", True, "why", False, None)


def test_builtin_names_are_not_listed_nor_written():
    wb = Workbook()
    wb._native.set_print_references("Sheet", False, ["Sheet!$A$1:$B$2"])
    assert list(wb.defined_names) == []
    before = _bytes(wb)
    with pytest.raises(UnsupportedFeatureError):
        wb.defined_names.add(DefinedName("_xlnm.Print_Area", attr_text="Sheet!$A$1"))
    assert _bytes(wb) == before


@pytest.mark.parametrize(
    "make, exc",
    [
        (lambda: DefinedName("1bad", attr_text="Sheet!$A$1"), InvalidInputError),  # the native refuses an invalid name
        (lambda: DefinedName("d", attr_text="1", description="x"), UnsupportedFeatureError),
        (lambda: DefinedName("d", attr_text="1", localSheetId=0), UnsupportedFeatureError),
        (lambda: DefinedName("d"), UnsupportedFeatureError),
        (lambda: DefinedName("d", attr_text=""), UnsupportedFeatureError),
    ],
)
def test_a_refused_write_changes_nothing(make, exc):  # Err => byte-identical
    wb = Workbook()
    wb.defined_names["keep"] = DefinedName("keep", attr_text="Sheet!$A$1", comment="c")
    before = _bytes(wb)
    with pytest.raises(exc):
        wb.defined_names.add(make())
    assert _bytes(wb) == before


def test_case_only_collision_is_refused_without_change():
    wb = Workbook()
    wb.defined_names["Mixed"] = DefinedName("Mixed", attr_text="Sheet!$A$1")
    before = _bytes(wb)
    with pytest.raises(InvalidInputError):
        wb.defined_names["mixed"] = DefinedName("mixed", attr_text="Sheet!$A$2")
    assert _bytes(wb) == before


def test_a_removed_sheet_cannot_hold_names():
    wb = Workbook()
    two = wb.create_sheet("Two")
    two.defined_names["x"] = DefinedName("x", attr_text="Two!$A$1")
    wb.remove(two)
    with pytest.raises(RefusedError):
        two.defined_names["x"]


def test_replacing_a_name_keeps_attributes_the_layer_cannot_read_and_its_position():  # m3
    import zipfile

    wb = Workbook()
    for n, c in (("First", "A1"), ("Macro", "A2"), ("Last", "A3")):
        wb.defined_names[n] = DefinedName(n, attr_text=f"Sheet!${c[0]}${c[1:]}")
    src = io.BytesIO(_bytes(wb))
    out = io.BytesIO()
    with zipfile.ZipFile(src) as zi, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zo:
        for item in zi.infolist():
            data = zi.read(item.filename)
            if item.filename == "xl/workbook.xml":
                data = data.replace(
                    b'<definedName name="Macro"', b'<definedName name="Macro" function="1" vbProcedure="1" description="d"'
                )
            zo.writestr(item, data)
    wb2 = load_workbook(io.BytesIO(out.getvalue()))
    d = wb2.defined_names["Macro"]
    d.comment = "new note"
    wb2.defined_names["Macro"] = d
    with zipfile.ZipFile(io.BytesIO(_bytes(wb2))) as z:
        xml = z.read("xl/workbook.xml").decode()
    for kept in ('function="1"', 'vbProcedure="1"', 'description="d"', 'comment="new note"'):
        assert kept in xml, kept
    assert xml.index('name="First"') < xml.index('name="Macro"') < xml.index('name="Last"')

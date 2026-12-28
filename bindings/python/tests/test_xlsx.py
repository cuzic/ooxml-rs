"""xlsx on the Journal: reads, writes, the value mapping (ADR-0023 U8b-1).

Oracles 1, 2, 3 and 4 of ADR-0023, through Python; the mapping branches of
§11.4; a small GIL check (the thread tests proper are U8b-2).
"""

from __future__ import annotations

import datetime as dt
import io
import math
import re
import threading
import time
import zipfile
from pathlib import Path

import pytest

import ooxml_rs as R

FIXTURES = Path(__file__).resolve().parent.parent.parent.parent / "reference" / "fixtures" / "xlsx"
SML = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"


# ---- hand-built workbooks (the template of Workbook.new(), patched) ------


def _patch(blob: bytes, edits: dict[str, object], extra: dict[str, str] | None = None) -> bytes:
    """Rewrites parts of an archive: ``edits`` maps a part to a function of
    its text; ``extra`` adds new parts."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(blob)) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for name in src.namelist():
            data = src.read(name)
            if name in edits:
                data = edits[name](data.decode()).encode()  # type: ignore[operator]
            dst.writestr(name, data)
        for name, text in (extra or {}).items():
            dst.writestr(name, text)
    return out.getvalue()


def book(cells: str = "", after: str = "", workbook_pr: str = "", names: str = "") -> bytes:
    """One sheet ("Sheet1") with ``cells`` as ``sheetData`` rows; ``after`` goes right after it."""

    def sheet(text: str) -> str:
        return text.replace("<sheetData/>", f"<sheetData>{cells}</sheetData>{after}")

    def workbook(text: str) -> str:
        if workbook_pr:
            text = text.replace('<workbookPr defaultThemeVersion="124226"/>', workbook_pr)
        if names:
            text = text.replace("</sheets>", f"</sheets><definedNames>{names}</definedNames>")
        return text

    return _patch(
        R.Workbook.new().to_bytes(),
        {"xl/worksheets/sheet1.xml": sheet, "xl/workbook.xml": workbook},
    )


def inline(ref: str, text: str) -> str:
    return f'<c r="{ref}" t="inlineStr"><is><t>{text}</t></is></c>'


def num(ref: str, value: float) -> str:
    return f'<c r="{ref}"><v>{value}</v></c>'


def with_table(cells: str) -> bytes:
    """Sheet1 with a table ``Sales`` over A1:B3 (header cells A1, B1)."""
    ns = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    blob = book(cells, after='<tableParts count="1"><tablePart r:id="rId1"/></tableParts>')
    # tableParts must follow pageMargins: move it.
    blob = _patch(
        blob,
        {
            "xl/worksheets/sheet1.xml": lambda t: re.sub(
                r"(<tableParts.*?</tableParts>)(.*?)(</worksheet>)", r"\2\1\3", t, flags=re.S
            ),
            "[Content_Types].xml": lambda t: t.replace(
                "</Types>",
                '<Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-'
                'officedocument.spreadsheetml.table+xml"/></Types>',
            ),
        },
        {
            "xl/worksheets/_rels/sheet1.xml.rels": (
                '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                f'<Relationship Id="rId1" Type="{ns}/table" Target="../tables/table1.xml"/></Relationships>'
            ),
            "xl/tables/table1.xml": (
                f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><table xmlns="{SML}" id="1" '
                'name="Sales" displayName="Sales" ref="A1:B3"><tableColumns count="2">'
                '<tableColumn id="1" name="A"/><tableColumn id="2" name="B"/></tableColumns></table>'
            ),
        },
    )
    return blob


A1ROW = '<row r="1"><c r="A1"><v>1</v></c></row>'
# A fill-down shared group B1:B4 (A*2) next to numbers, a plain formula and a total.
SHARED = (
    '<row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B4" si="0">A1*2</f><v>2</v></c></row>'
    '<row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>4</v></c></row>'
    '<row r="3"><c r="A3"><v>3</v></c><c r="B3"><f t="shared" si="0"/><v>6</v></c></row>'
    '<row r="4"><c r="A4"><v>4</v></c><c r="B4"><f t="shared" si="0"/><v>8</v></c>'
    '<c r="C4"><f>SUM(B1:B4)</f><v>20</v></c></row>'
)
ARRAY = (
    '<row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="array" ref="B1:B3">A1:A3*2</f><v>2</v></c></row>'
    '<row r="2"><c r="A2"><v>2</v></c><c r="B2"><v>4</v></c></row>'
    '<row r="3"><c r="A3"><v>3</v></c><c r="B3"><v>6</v></c></row>'
)
MERGE_AFTER = '<mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells>'
# A region with text, numbers, a formula with a cache, a merge, blanks and a shared column.
RICH = (
    f'<row r="1">{inline("A1", "h1")}{inline("B1", "h2")}<c r="D1"><v>7</v></c></row>'
    '<row r="2"><c r="A2"><v>1</v></c><c r="B2"><v>10</v></c>'
    '<c r="C2"><f t="shared" ref="C2:C4" si="0">A2*2</f><v>2</v></c></row>'
    '<row r="3"><c r="A3"><v>2</v></c><c r="B3"><v>20</v></c><c r="C3"><f t="shared" si="0"/><v>4</v></c></row>'
    '<row r="4"><c r="A4"><v>3</v></c><c r="C4"><f t="shared" si="0"/><v>6</v></c>'
    '<c r="E4"><f>SUM(A2:A4)</f><v>6</v></c></row>'
    f'<row r="6">{inline("A6", "tail")}</row>'
)


def reopened(wb: R.Workbook) -> R.Workbook:
    return R.Workbook.from_bytes(wb.to_bytes())


# ---- oracle 1: no-op round trip over every fixture ------------------------

FIXTURE_FILES = sorted(p for p in FIXTURES.rglob("*") if p.suffix in {".xlsx", ".xlsm"})


@pytest.mark.parametrize("path", FIXTURE_FILES, ids=lambda p: str(p.relative_to(FIXTURES)))
def test_oracle1_reads_leave_the_bytes_alone(path: Path):
    blob = path.read_bytes()
    try:
        wb = R.Workbook.from_bytes(blob)
    except R.OoxmlError:
        pytest.skip("not an openable workbook (kept as a negative fixture)")
    assert wb.to_bytes() == blob, "an open with no edit must commit the input's bytes"
    for sheet, _ in enumerate(wb.sheet_names()):
        try:
            for mode in ("values", "stored"):
                wb.used_range(sheet, mode)
                wb.first_free_row(sheet, None, mode)
            stored = wb.used_range(sheet, "stored")
            if stored is not None:
                for formulas in ("value", "formula", "both"):
                    for dates in (True, False):
                        try:
                            wb.read_range(sheet, stored, formulas=formulas, dates=dates)
                        except R.RefusedError as error:
                            # an Unavailable formula in "formula" mode, or a refused sheet kind
                            assert (error.crate, error.kind) == ("binding", "FormulaUnavailable")
                            assert error.cell is not None
                wb.read_range(sheet, stored, header=True)
        except R.OoxmlError as error:
            # sheets the reads refuse by design: too big for one read, not a
            # worksheet, rows without an r attribute
            assert error.kind in {"RangeTooLarge", "NotAWorksheet", "MissingReference"}, error
    wb.defined_names()
    wb.date1904  # noqa: B018 - a property read
    wb.edit_refusal()
    assert wb.to_bytes() == blob


def test_oracle1_defined_names_resolve():
    blob = book(
        cells=A1ROW,
        names='<definedName name="Box">Sheet1!$A$1:$B$2</definedName>'
        '<definedName name="Box" localSheetId="0">Sheet1!$C$3</definedName>'
        '<definedName name="Hid" hidden="1" comment="note">Sheet1!$D$4</definedName>',
    )
    wb = R.Workbook.from_bytes(blob)
    names = wb.defined_names()
    assert [(n.name, n.scope, n.hidden, n.comment, n.builtin) for n in names] == [
        ("Box", None, False, None, False),
        ("Box", "Sheet1", False, None, False),
        ("Hid", None, True, "note", False),
    ]
    assert names[0].formula == "Sheet1!$A$1:$B$2"
    assert wb.resolve_name("Box") == ("Sheet1", "A1:B2")
    assert wb.resolve_name("Box", scope="Sheet1") == ("Sheet1", "C3")
    assert wb.resolve_name("Box", scope=0) == ("Sheet1", "C3")
    with pytest.raises(R.NotFoundError) as caught:
        wb.resolve_name("Nope")
    assert (caught.value.crate, caught.value.kind) == ("xlsx", "NoSuchName")
    assert wb.to_bytes() == blob


# ---- oracle 2: refusals are byte-identical --------------------------------


REFUSALS = {
    "merge member write": (
        book(f'<row r="1">{num("A1", 1)}{num("B1", 5)}</row>', MERGE_AFTER),
        lambda wb: wb.write_cells(0, [("B1", 6)]),
        R.RefusedError,
        "MergedCell",
    ),
    "merge member clear": (
        book(f'<row r="1">{num("A1", 1)}{num("B1", 5)}</row>', MERGE_AFTER),
        lambda wb: wb.clear(0, "A1:B1"),
        R.RefusedError,
        "MergedCell",
    ),
    "merge member write_range": (
        book(f'<row r="1">{num("A1", 1)}{num("B1", 5)}</row>', MERGE_AFTER),
        lambda wb: wb.write_range(0, "A1", [[1, 6]]),
        R.RefusedError,
        "MergedCell",
    ),
    "array member": (
        book(ARRAY),
        lambda wb: wb.write_cells(0, [("B2", 9)]),
        R.RefusedError,
        "ArrayResultCell",
    ),
    "array anchor": (
        book(ARRAY),
        lambda wb: wb.write_cells(0, [("B1", 9)]),
        R.RefusedError,
        "ArrayAnchor",
    ),
    "array clear": (
        book(ARRAY),
        lambda wb: wb.clear(0, "B2:B3"),
        R.RefusedError,
        "ArrayResultCell",
    ),
    "table header": (
        with_table(f'<row r="1">{inline("A1", "A")}{inline("B1", "B")}</row><row r="2">{num("A2", 1)}</row>'),
        lambda wb: wb.write_range(0, "A1", [[7]]),
        R.RefusedError,
        "TableHeaderCell",
    ),
    "table header clear": (
        with_table(f'<row r="1">{inline("A1", "A")}{inline("B1", "B")}</row><row r="2">{num("A2", 1)}</row>'),
        lambda wb: wb.clear(0, "A1:B3"),
        R.RefusedError,
        "TableHeaderCell",
    ),
    "partial shared group (clear)": (
        book(SHARED),
        lambda wb: wb.clear(0, "B2:B3"),
        R.RefusedError,
        "SharedFormulaMaster",
    ),
    "partial shared group (clear incl. master)": (
        book(SHARED),
        lambda wb: wb.clear(0, "B1:B2"),
        R.RefusedError,
        "SharedFormulaMaster",
    ),
    "rich value cell": (
        book('<row r="1"><c r="A1" vm="1"><v>1</v></c><c r="B1"><v>2</v></c></row>'),
        lambda wb: wb.write_cells(0, [("A1", 9)]),
        R.RefusedError,
        "RichValueCell",
    ),
    "clear over a guarded cell": (
        book('<row r="1"><c r="A1" vm="1"><v>1</v></c><c r="B1"><v>2</v></c></row>'),
        lambda wb: wb.clear(0, "A1:B1"),
        R.RefusedError,
        "RichValueCell",
    ),
    "duplicate write": (
        book(A1ROW),
        lambda wb: wb.write_cells(0, [("A1", 1), ("A1", 2)]),
        R.InvalidInputError,
        "DuplicateCellWrite",
    ),
    "duplicate write_range after a drop": (
        book(f'<row r="1">{num("A1", 1)}</row>'),
        lambda wb: wb.write_cells(0, [((1, 1), "x"), ("A1", "y")]),
        R.InvalidInputError,
        "DuplicateCellWrite",
    ),
    "non-finite number": (
        book(A1ROW),
        lambda wb: wb.write_range(0, "A1", [[math.inf]]),
        R.InvalidInputError,
        "InvalidNumber",
    ),
    "no such sheet": (
        book(A1ROW),
        lambda wb: wb.read_range("Nope", "A1"),
        R.NotFoundError,
        "NoSuchSheet",
    ),
    "no such sheet position": (
        book(A1ROW),
        lambda wb: wb.write_cells(7, [("A1", 1)]),
        R.NotFoundError,
        "NoSuchSheet",
    ),
    "bad reference": (
        book(A1ROW),
        lambda wb: wb.read_range(0, "A0"),
        R.InvalidInputError,
        "InvalidReference",
    ),
    "past the last row": (
        book(A1ROW),
        lambda wb: wb.write_cells(0, [((2_000_000, 1), 1)]),
        R.InvalidInputError,
        "OutOfRange",
    ),
}


@pytest.mark.parametrize("name", REFUSALS)
def test_oracle2_refusals_are_byte_identical(name: str):
    blob, call, expected, kind = REFUSALS[name]
    wb = R.Workbook.from_bytes(blob)
    with pytest.raises(expected) as caught:
        call(wb)
    assert (caught.value.crate, caught.value.kind) == ("xlsx", kind), caught.value
    assert wb.to_bytes() == blob, "Err must leave the bytes as they were"
    assert wb.sheet_names() == ["Sheet1"], "the handle stays usable"


def test_refusal_names_the_cell_and_the_sheet():
    wb = R.Workbook.from_bytes(book(ARRAY))
    with pytest.raises(R.RefusedError) as caught:
        wb.write_cells("Sheet1", [("B2", 9)])
    assert caught.value.cell == "B2"
    assert caught.value.sheet == "Sheet1"


def test_a_refusal_after_edits_leaves_the_edits_alone():
    blob = book(ARRAY)
    wb = R.Workbook.from_bytes(blob)
    wb.write_cells(0, [("D1", "kept")])
    before = wb.to_bytes()
    with pytest.raises(R.RefusedError):
        wb.write_cells(0, [("B2", 9)])
    assert wb.to_bytes() == before
    assert reopened(wb).read_cell(0, "D1") == "kept"


def test_formula_unavailable_names_the_cell():
    # A shared member whose master is absent: its formula cannot be translated.
    cells = '<row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" si="9"/><v>3</v></c></row>'
    blob = book(cells)
    wb = R.Workbook.from_bytes(blob)
    assert wb.read_range(0, "A1:B1") == [[1, 3]]
    with pytest.raises(R.RefusedError) as caught:
        wb.read_range(0, "A1:B1", formulas="formula")
    assert (caught.value.crate, caught.value.kind) == ("binding", "FormulaUnavailable")
    assert caught.value.cell == "B1"
    # the sheet's name, also when the sheet was given by position
    assert caught.value.sheet == "Sheet1"
    with pytest.raises(R.RefusedError) as by_name:
        wb.read_range("Sheet1", "A1:B1", formulas="formula")
    assert by_name.value.sheet == "Sheet1"
    assert wb.read_range(0, "A1:B1", formulas="both") == [[(1, None), (3, None)]]
    with pytest.raises(R.RefusedError):
        wb.read_formula(0, "B1")
    assert wb.to_bytes() == blob


def test_edit_refusal_reports_crate_and_kind():
    wb = R.Workbook.new()
    assert wb.edit_refusal() is None
    for path in sorted((FIXTURES / "synthetic").glob("*.xlsx")):
        found = R.Workbook.from_bytes(path.read_bytes()).edit_refusal()
        if found is not None:
            assert found[0] == "xlsx" and isinstance(found[1], str)
            return
    pytest.skip("no synthetic fixture refuses every edit")


# ---- oracle 3: read, change one cell, write back --------------------------


def test_oracle3_read_write_back_changes_nothing():
    blob = book(RICH, after='<mergeCells count="1"><mergeCell ref="D1:E1"/></mergeCells>')
    for formulas in ("value", "formula"):
        wb = R.Workbook.from_bytes(blob)
        rows = wb.read_range(0, "A1:F6", formulas=formulas)
        assert wb.write_range(0, "A1", rows) == 0
        assert wb.to_bytes() == blob, formulas


def test_oracle3_none_fills_write_nothing():
    blob = book(RICH)
    wb = R.Workbook.from_bytes(blob)
    assert wb.write_range(0, "A1", [[None] * 6] * 6) == 0
    wb.write_cells(0, [("A1", None), ("B1", None)])
    assert wb.to_bytes() == blob


def test_oracle3_one_changed_cell_is_the_only_difference():
    blob = book(RICH)
    wb = R.Workbook.from_bytes(blob)
    rows = wb.read_range(0, "A1:F6", formulas="formula")
    rows[2][1] = 99  # B3
    assert wb.write_range(0, "A1", rows) == 1
    after = reopened(wb)
    base = R.Workbook.from_bytes(blob)
    for formulas in ("value", "formula"):
        a = base.read_range(0, "A1:F6", formulas=formulas)
        b = after.read_range(0, "A1:F6", formulas=formulas)
        diff = [(r, c) for r in range(6) for c in range(6) if a[r][c] != b[r][c]]
        # B3 only; a cached formula elsewhere is not an input of B3
        assert diff == [(2, 1)], (formulas, diff)
    assert after.read_cell(0, "B3") == 99


def test_oracle3_formula_round_trip_keeps_formulas():
    blob = book(RICH)
    wb = R.Workbook.from_bytes(blob)
    rows = wb.read_range(0, "A1:F6", formulas="formula")
    assert rows[1][2] == R.Formula("A2*2")
    assert rows[2][2] == R.Formula("A2*2".replace("A2", "A3")), "a shared member reads as its translated text"
    assert rows[3][4] == R.Formula("SUM(A2:A4)")
    wb.write_range(0, "A1", rows)
    assert wb.to_bytes() == blob
    # a value-mode round trip over formula cells drops the equal caches
    wb = R.Workbook.from_bytes(blob)
    wb.write_range(0, "A1", wb.read_range(0, "A1:F6"))
    assert wb.to_bytes() == blob
    assert str(R.Formula("A1+1")) == "=A1+1"


def test_oracle3_changing_a_formula_replaces_only_it():
    blob = book(RICH)
    wb = R.Workbook.from_bytes(blob)
    rows = wb.read_range(0, "A1:F6", formulas="formula")
    rows[3][4] = R.Formula("SUM(A2:A3)")
    assert wb.write_range(0, "A1", rows) == 1
    assert wb.read_formula(0, "E4") == R.Formula("SUM(A2:A3)")
    assert reopened(wb).read_formula(0, "E4") == R.Formula("SUM(A2:A3)")
    assert reopened(wb).read_formula(0, "C3") == R.Formula("A3*2")


def test_value_over_a_formula_replaces_it_and_str_never_resurrects_one():
    wb = R.Workbook.from_bytes(book(RICH))
    wb.write_cells(0, [("E4", "=SUM(A2:A4)")])
    assert wb.read_cell(0, "E4") == "=SUM(A2:A4)"
    assert wb.read_formula(0, "E4") is None
    wb.write_cells(0, [("A6", R.Formula("1+1"))])
    assert wb.read_formula(0, "A6") == R.Formula("1+1")
    wb.write_cells(0, [("A6", R.Formula("=2+2"))])
    assert wb.read_formula(0, "A6") == R.Formula("2+2"), "one leading = is dropped"


# ---- oracle 4: dates ------------------------------------------------------


def _book_1904() -> bytes:
    return _patch(
        R.Workbook.new().to_bytes(),
        {"xl/workbook.xml": lambda t: t.replace("<workbookPr ", '<workbookPr date1904="1" ')},
    )


DATE_VALUES = [
    dt.datetime(2026, 11, 16, 13, 45, 30, 250000),
    dt.datetime(2024, 2, 29, 0, 0),
    dt.datetime(1904, 1, 1, 0, 0),
    dt.datetime(9999, 12, 31, 23, 59, 59, 999000),
    dt.datetime(1900, 3, 1, 12, 0),
]


@pytest.mark.parametrize("blob_of", [lambda: R.Workbook.new().to_bytes(), _book_1904], ids=["1900", "1904"])
def test_oracle4_temporal_values_round_trip(blob_of):
    wb = R.Workbook.from_bytes(blob_of())
    expect_1904 = blob_of is _book_1904
    assert wb.date1904 is expect_1904
    dates = [d for d in DATE_VALUES if not expect_1904 or d >= dt.datetime(1904, 1, 1)]
    items: list[object] = [
        *dates,
        dt.date(2026, 11, 16),
        dt.date(1999, 12, 31),
        dt.time(0, 0),
        dt.time(6, 0),
        dt.time(23, 59, 59, 999000),
        dt.time(13, 5, 7, 123000),
        dt.timedelta(0),
        dt.timedelta(hours=25, minutes=3, milliseconds=7),
        dt.timedelta(days=400, milliseconds=1),
    ]
    wb.write_range(0, "A1", [items])
    for sheet in (wb, reopened(wb)):
        got = sheet.read_range(0, (("A1"), (1, len(items))))[0]
        assert got[: len(dates)] == dates
        # a date reads as the datetime at midnight (the cell is a date-time value)
        assert got[len(dates)] == dt.datetime(2026, 11, 16)
        assert got[len(dates) + 1] == dt.datetime(1999, 12, 31)
        assert got[len(dates) + 2 : len(dates) + 6] == [
            dt.time(0, 0),
            dt.time(6, 0),
            dt.time(23, 59, 59, 999000),
            dt.time(13, 5, 7, 123000),
        ]
        assert got[len(dates) + 6 :] == [
            dt.timedelta(0),
            dt.timedelta(hours=25, minutes=3, milliseconds=7),
            dt.timedelta(days=400, milliseconds=1),
        ]
    # serials, with dates=False: the date system shows
    serial = reopened(wb).read_range(0, "A1", dates=False)[0][0]
    expected = 46342 + 49530.25 / 86400 - (1462 if expect_1904 else 0)
    assert serial == pytest.approx(expected, abs=1e-8)


def test_oracle4_a_time_is_not_shown_as_a_date():
    import zipfile as z

    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", dt.time(6, 0)), ("B1", dt.datetime(2020, 1, 2, 3, 4)), ("C1", dt.date(2020, 1, 2))])
    blob = wb.to_bytes()
    with z.ZipFile(io.BytesIO(blob)) as archive:
        sheet = archive.read("xl/worksheets/sheet1.xml").decode()
        styles = archive.read("xl/styles.xml").decode()
    xf = {ref: int(s) for ref, s in re.findall(r'<c r="([ABC]1)" s="(\d+)"', sheet)}
    cell_xfs = re.search(r"<cellXfs.*?</cellXfs>", styles, re.S).group(0)
    ids = [int(m) for m in re.findall(r'<xf [^>]*numFmtId="(\d+)"', cell_xfs)]
    assert ids[xf["A1"]] == 21, "time of day: built-in format 21"
    assert ids[xf["B1"]] == 22
    assert ids[xf["C1"]] == 14


def test_oracle4_microseconds_round_to_milliseconds():
    wb = R.Workbook.new()
    wb.write_cells(
        0,
        [
            ("A1", dt.datetime(2020, 1, 1, 0, 0, 0, 1499)),
            ("B1", dt.datetime(2020, 1, 1, 0, 0, 0, 1500)),
            ("C1", dt.datetime(2020, 12, 31, 23, 59, 59, 999500)),  # carries into the next year
            ("D1", dt.time(23, 59, 59, 999500)),  # carries past midnight
            ("E1", dt.timedelta(microseconds=2500)),
        ],
    )
    got = reopened(wb).read_range(0, "A1:E1")[0]
    assert got == [
        dt.datetime(2020, 1, 1, 0, 0, 0, 1000),
        dt.datetime(2020, 1, 1, 0, 0, 0, 2000),
        dt.datetime(2021, 1, 1, 0, 0),
        dt.time(0, 0),
        dt.timedelta(milliseconds=3),
    ]


def test_a_1904_workbook_stores_1904_serials():
    wb = R.Workbook.from_bytes(_book_1904())
    wb.write_cells(0, [("A1", dt.datetime(1904, 1, 2))])
    assert reopened(wb).read_range(0, "A1", dates=False) == [[1]]
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", dt.datetime(1904, 1, 2))])
    assert reopened(wb).read_range(0, "A1", dates=False) == [[1462 + 1]]


# ---- the mapping, branch by branch (§11.4) ---------------------------------


def test_write_branches_and_their_reads():
    wb = R.Workbook.new()
    wb.write_cells(
        0,
        [
            ("A1", True),
            ("B1", 7),
            ("C1", 1.5),
            ("D1", "=not a formula"),
            ("E1", R.CellError("#DIV/0!")),
            ("F1", ""),
            ("G1", 2**53),
            ("H1", 2**53 + 2),
            ("I1", -3.0),
        ],
    )
    row = reopened(wb).read_range(0, "A1:I1")[0]
    assert row[0] is True
    assert row[1] == 7 and type(row[1]) is int
    assert row[2] == 1.5
    assert row[3] == "=not a formula"
    assert row[4] == R.CellError("#DIV/0!") and str(row[4]) == "#DIV/0!"
    assert row[5] == "" and row[5] is not None
    assert row[6] == 2**53 and type(row[6]) is int
    assert type(row[7]) is float and row[7] == float(2**53 + 2)
    assert row[8] == -3 and type(row[8]) is int


def test_bool_is_a_bool_not_a_number():
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", True), ("B1", False), ("C1", 1)])
    row = reopened(wb).read_range(0, "A1:C1")[0]
    assert row == [True, False, 1]
    assert [type(v) for v in row] == [bool, bool, int]


def test_none_writes_nothing_and_clear_clears():
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", 1), ("B1", "x"), ("C1", 3)])
    wb.write_cells(0, [("A1", None), ("B1", R.CLEAR)])
    assert wb.read_range(0, "A1:C1") == [[1, None, 3]]
    # CLEAR never creates a blank cell
    fresh = R.Workbook.new()
    blob = fresh.to_bytes()
    fresh.write_cells(0, [("Z9", R.CLEAR)])
    assert fresh.used_range(0, "stored") is None, "CLEAR over an absent cell creates no cell"
    assert fresh.read_cell(0, "Z9") is None


def test_write_type_errors_and_value_errors():
    wb = R.Workbook.new()
    blob = wb.to_bytes()
    for bad in (object(), [1], {"a": 1}, b"bytes", 1j, {1}):
        with pytest.raises(TypeError):
            wb.write_cells(0, [("A1", bad)])
    aware = dt.timezone(dt.timedelta(hours=9))
    for value in (dt.datetime(2020, 1, 1, tzinfo=aware), dt.time(1, 2, tzinfo=aware)):
        with pytest.raises(ValueError, match="timezone"):
            wb.write_cells(0, [("A1", value)])
    with pytest.raises(ValueError):
        wb.write_cells(0, [("A1", dt.timedelta(days=-1))])
    with pytest.raises(ValueError):
        wb.write_cells(0, [("A1", dt.datetime(1850, 1, 1))])
    with pytest.raises(ValueError):
        wb.write_cells(0, [("A1", 10**400)])
    assert wb.to_bytes() == blob, "a conversion failure happens before any Rust call"
    with pytest.raises(TypeError):
        wb.write_range(0, "A1", ["abc"])
    with pytest.raises(TypeError):
        wb.write_range(0, "A1", [1])
    with pytest.raises(TypeError):
        wb.write_cells(0, [("A1",)])
    assert wb.to_bytes() == blob


def test_read_branches():
    cells = (
        '<row r="1"><c r="A1"><v>3</v></c><c r="B1"><v>0.5</v></c><c r="C1" t="b"><v>1</v></c>'
        '<c r="D1" t="e"><v>#N/A</v></c><c r="E1" t="inlineStr"><is><t></t></is></c>'
        '<c r="F1" t="str"><f>"a"</f><v>a</v></c><c r="G1"/></row>'
    )
    wb = R.Workbook.from_bytes(book(cells))
    row = wb.read_range(0, "A1:H1")[0]
    assert row == [3, 0.5, True, R.CellError("#N/A"), "", "a", None, None]
    assert type(row[0]) is int and type(row[1]) is float
    assert wb.read_cell(0, "C1") is True
    assert wb.read_cell(0, "Z99") is None


def test_defined_name_dataclass_is_frozen():
    name = R.DefinedName("n", "Sheet1!$A$1")
    with pytest.raises(AttributeError):
        name.name = "m"  # type: ignore[misc]


# ---- addressing ------------------------------------------------------------


def test_sheets_by_name_and_position_and_one_based_coordinates():
    wb = R.Workbook.new()
    wb.add_sheet("Second")
    wb.write_cells("Second", [("B2", "x")])
    wb.write_cells(1, [((3, 3), "y")])
    wb.write_cells("sheet1", [("A1", 1)])  # name rules: case-insensitive fallback
    assert wb.sheet_names() == ["Sheet1", "Second"]
    assert wb.read_range("Second", "A1:C3") == [[None, None, None], [None, "x", None], [None, None, "y"]]
    assert wb.read_range(1, ((2, 2), (3, 3)))== [["x", None], [None, "y"]]
    assert wb.read_range(1, ("B2", "C3")) == [["x", None], [None, "y"]]
    assert wb.read_cell(0, (1, 1)) == 1
    assert wb.read_range(1, "C3:B2") == [["x", None], [None, "y"]], "corners are normalized"
    assert wb.read_range(1, "$B$2") == [["x"]]
    assert wb.used_range("Second") == "B2:C3"
    assert wb.first_free_row("Second") == 4
    assert wb.first_free_row(1, "B") == 3
    assert wb.first_free_row(1, 2) == 3
    assert wb.first_free_row(1, "A") == 1


def test_bad_arguments_are_built_in_errors():
    wb = R.Workbook.new()
    for call in (
        lambda: wb.read_range(True, "A1"),
        lambda: wb.read_range(1.5, "A1"),
        lambda: wb.read_range(None, "A1"),
        lambda: wb.read_range(0, 5),
        lambda: wb.read_range(0, ("A1", "B2", "C3")),
        lambda: wb.first_free_row(0, 1.5),
    ):
        with pytest.raises(TypeError):
            call()
    for call in (
        lambda: wb.read_range(-1, "A1"),
        lambda: wb.read_range(0, (0, 1)),
        lambda: wb.read_range(0, (1, 0)),
        lambda: wb.read_range(0, "A1", formulas="nope"),
        lambda: wb.used_range(0, "nope"),
        lambda: wb.first_free_row(0, None, "nope"),
        lambda: wb.add_sheet("X", -1),
    ):
        with pytest.raises(ValueError):
            call()
    with pytest.raises(R.InvalidInputError):
        wb.read_range(0, "A:1")
    with pytest.raises(R.InvalidInputError):
        wb.first_free_row(0, "ZZZZ")


def test_whole_columns_and_rows_clip_to_the_stored_extent():
    wb = R.Workbook.from_bytes(book(RICH))
    assert wb.used_range(0, "stored") == "A1:E6"
    assert wb.read_range(0, "A:B") == wb.read_range(0, "A1:B6")
    assert wb.read_range(0, "C:C") == wb.read_range(0, "C1:C6")
    assert wb.read_range(0, "2:3") == wb.read_range(0, "A2:E3")
    assert wb.read_range(0, "3:2") == wb.read_range(0, "A2:E3")
    assert wb.read_range(0, "Z:AA") == [[None, None]] * 6
    empty = R.Workbook.new()
    assert empty.read_range(0, "A:C") == []
    assert empty.read_range(0, "1:3") == []
    assert empty.read_range(0, "A:C", header=True) == ([], [])
    assert empty.clear(0, "A:C") == 0
    assert wb.clear(0, "A:B") == 8  # h1 h2 1 10 2 20 3 tail
    assert wb.read_range(0, "A:B") == [[None, None]] * 6


def test_header_true_shape():
    blob = book(
        f'<row r="1">{inline("A1", "id")}{num("B1", 2)}<c r="D1" t="b"><v>1</v></c>{inline("E1", "id")}</row>'
        f'<row r="2">{num("A2", 1)}{num("B2", 2)}{inline("D2", "z")}</row>'
    )
    wb = R.Workbook.from_bytes(blob)
    header, rows = wb.read_range(0, "A1:E2", header=True)
    assert header == ["id", "2", "", "True", "id"], "str(), None as \"\", duplicates kept"
    assert rows == [[1, 2, None, "z", None]]
    header, rows = wb.read_range(0, "A1:B1", header=True)
    assert (header, rows) == (["id", "2"], [])
    assert isinstance(header, list) and isinstance(rows, list)
    header, rows = wb.read_range(0, "A1:B2", header=True, formulas="both")
    assert header == ["id", "2"] and rows == [[(1, None), (2, None)]]


def test_formulas_modes():
    wb = R.Workbook.from_bytes(book(RICH))
    value = wb.read_range(0, "D4:E4")
    formula = wb.read_range(0, "D4:E4", formulas="formula")
    both = wb.read_range(0, "D4:E4", formulas="both")
    assert value == [[None, 6]]
    assert formula == [[None, R.Formula("SUM(A2:A4)")]]
    assert both == [[(None, None), (6, R.Formula("SUM(A2:A4)"))]]
    assert wb.read_formula(0, "A2") is None
    assert wb.read_formula(0, "E4") == R.Formula("SUM(A2:A4)")


def test_dates_false_returns_serials():
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", dt.datetime(2020, 1, 1)), ("B1", dt.time(12, 0)), ("C1", dt.timedelta(days=2))])
    assert wb.read_range(0, "A1:C1", dates=False) == [[43831, 0.5, 2]]
    assert wb.read_range(0, "A1:C1", dates=True) == [[dt.datetime(2020, 1, 1), dt.time(12, 0), dt.timedelta(days=2)]]


# ---- writes and structure ---------------------------------------------------


def test_edits_are_visible_before_the_commit_and_after_reopening():
    wb = R.Workbook.from_bytes(book(RICH))
    wb.write_cells(0, [("A2", 100)])
    assert wb.read_cell(0, "A2") == 100
    assert wb.read_cell(0, "C2") is None, "the dependent's cache is stripped, not stale"
    assert reopened(wb).read_cell(0, "A2") == 100


def test_write_range_counts_changed_cells_only():
    wb = R.Workbook.from_bytes(book(RICH))
    assert wb.write_range(0, "A2", [[1, 10], [2, 21]]) == 1
    assert wb.write_range(0, "A2", [[1, 10], [2, 21]]) == 0
    assert wb.write_range(0, (1, 1), ((5, None), (None, 6))) == 2
    assert wb.read_range(0, "A1:B3") == [[5, "h2"], [1, 6], [2, 21]]


def test_append_rows():
    wb = R.Workbook.new()
    assert wb.append_rows(0, [["a", 1], ["b", 2]]) == 1
    assert wb.append_rows(0, [["c", 3]]) == 3
    assert wb.append_rows(0, [[None, 4]], start_column="B") == 4  # 4 lands in C
    assert wb.append_rows(0, [], start_column="B") == 5
    assert wb.read_range(0, "A1:C4") == [["a", 1, None], ["b", 2, None], ["c", 3, None], [None, None, 4]]
    # key_column picks the column that decides where the end is
    wb = R.Workbook.new()
    wb.write_cells(0, [("A5", "far"), ("B1", "near")])
    assert wb.append_rows(0, [["x"]], start_column="C", key_column="B") == 2
    assert wb.append_rows(0, [["y"]], start_column=3, key_column=1) == 6
    assert wb.read_cell(0, "C2") == "x" and wb.read_cell(0, "C6") == "y"


def test_append_rows_is_one_locked_call():
    # first_free_row and the write happen under one lock: concurrent appends never collide.
    wb = R.Workbook.new()
    errors: list[BaseException] = []

    def worker(tag: int) -> None:
        try:
            for i in range(25):
                wb.append_rows(0, [[tag, i]])
        except BaseException as error:  # noqa: BLE001
            errors.append(error)

    threads = [threading.Thread(target=worker, args=(t,)) for t in range(4)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert not errors
    rows = wb.read_range(0, "A:B")
    assert len(rows) == 100 and all(r[0] is not None for r in rows)
    assert sorted((r[0], r[1]) for r in rows) == sorted((t, i) for t in range(4) for i in range(25))


def test_clear_counts_and_keeps_the_rest():
    wb = R.Workbook.from_bytes(book(RICH))
    assert wb.clear(0, "A2:B3") == 4
    assert wb.read_range(0, "A2:B3") == [[None, None], [None, None]]
    assert wb.clear(0, (1, 1)) == 1
    assert wb.clear(0, "H1:H9") == 0


def test_structure_edits_move_cells():
    wb = R.Workbook.new()
    wb.write_range(0, "A1", [[1, 2], [3, 4], [5, 6]])
    wb.insert_rows(0, 2)
    assert wb.read_range(0, "A1:B4") == [[1, 2], [None, None], [3, 4], [5, 6]]
    wb.delete_rows(0, 2, 2)
    assert wb.read_range(0, "A1:B2") == [[1, 2], [5, 6]]
    wb.insert_cols(0, "A")
    assert wb.read_range(0, "A1:C1") == [[None, 1, 2]]
    wb.delete_cols(0, 1, 2)
    assert wb.read_range(0, "A1:B2") == [[2, None], [6, None]]
    wb.insert_rows(0, 1, count=3)
    assert wb.used_range(0) == "A4:A5"
    assert reopened(wb).read_range(0, "A4:A5") == [[2], [6]]


def test_sheet_operations():
    wb = R.Workbook.new()
    wb.add_sheet("B")
    wb.add_sheet("A", 0)
    assert wb.sheet_names() == ["A", "Sheet1", "B"]
    wb.rename_sheet("B", "C")
    wb.rename_sheet(0, "Z")
    assert wb.sheet_names() == ["Z", "Sheet1", "C"]
    wb.move_sheet("C", 0)
    assert wb.sheet_names() == ["C", "Z", "Sheet1"]
    wb.move_sheet(2, 1)
    assert wb.sheet_names() == ["C", "Sheet1", "Z"]
    wb.delete_sheet(1)
    wb.delete_sheet("Z")
    assert wb.sheet_names() == ["C"]
    assert reopened(wb).sheet_names() == ["C"]
    with pytest.raises(R.NotFoundError):
        wb.rename_sheet("nope", "x")
    with pytest.raises(R.NotFoundError):
        wb.delete_sheet(9)
    with pytest.raises(R.NotFoundError):
        wb.move_sheet("nope", 0)


def test_python_ops_are_sessions_that_commit_at_save(tmp_path):
    blob = book(RICH)
    wb = R.Workbook.from_bytes(blob)
    wb.write_cells(0, [("A6", "changed")])
    out = tmp_path / "out.xlsx"
    wb.save(out)
    assert R.Workbook.open(out).read_cell(0, "A6") == "changed"
    assert out.read_bytes() == wb.to_bytes()
    with pytest.raises(FileNotFoundError):
        R.Workbook.open(tmp_path / "missing.xlsx")


# ---- the GIL ---------------------------------------------------------------


def test_long_reads_and_writes_let_other_python_threads_run():
    # A simple check, not the thread tests (U8b-2): while one thread reads and
    # writes through the handle, the main thread keeps running Python.
    rows = [[float(r * 50 + c) for c in range(50)] for r in range(60)]
    wb = R.Workbook.new()
    ticks = 0
    done = threading.Event()
    errors: list[BaseException] = []

    def heavy() -> None:
        try:
            wb.write_range(0, "A1", rows)
            deadline = time.perf_counter() + 0.5
            while time.perf_counter() < deadline:
                wb.read_range(0, "A1:AX20000")
        except BaseException as error:  # noqa: BLE001
            errors.append(error)
        finally:
            done.set()

    worker = threading.Thread(target=heavy)
    worker.start()
    while not done.is_set():
        ticks += 1
        time.sleep(0.001)
    worker.join()
    assert not errors
    assert ticks >= 10, ticks


# ---- round 1 fixes (m1, m2, m3) -------------------------------------------


def test_m1_an_elapsed_value_beyond_timedelta_reads_as_float_days():
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", dt.timedelta(days=1)), ("A2", dt.timedelta(days=2))])
    wb.write_cells(0, [("A2", 1e10)])  # keeps the elapsed-time format
    got = reopened(wb).read_range(0, "A1:A3")
    assert got[0] == [dt.timedelta(days=1)]
    assert got[1] == [1e10], "the cell that does not fit a timedelta is a float of days"
    assert reopened(wb).read_cell(0, "A2") == 1e10


@pytest.mark.parametrize("call", ["write", "cell_col", "cell_row", "sheet"])
def test_m2_huge_ints_are_value_errors(call):
    wb = R.Workbook.new()
    blob = wb.to_bytes()
    big = 2**70
    with pytest.raises(ValueError):
        if call == "write":
            wb.write_cells(0, [((big, 1), 1)])
        elif call == "cell_col":
            wb.write_cells(0, [((1, big), 1)])
        elif call == "cell_row":
            wb.insert_rows(0, big)
        else:
            wb.used_range(big)
    assert wb.to_bytes() == blob


@pytest.mark.parametrize("name", ["insert_rows", "delete_rows", "insert_cols", "delete_cols"])
@pytest.mark.parametrize("count", [-1, 2**70])
def test_m2_bad_counts_are_value_errors(name, count):
    wb = R.Workbook.new()
    blob = wb.to_bytes()
    with pytest.raises(ValueError):
        getattr(wb, name)(0, 1, count)
    assert wb.to_bytes() == blob
    with pytest.raises(TypeError):
        getattr(wb, name)(0, 1, 1.5)


def test_m3_an_error_on_a_sheet_given_by_position_names_the_sheet():
    wb = R.Workbook.new()
    wb.add_sheet("Second")
    with pytest.raises(R.InvalidInputError) as caught:
        wb.write_cells(1, [("A1", float("nan"))])
    assert caught.value.sheet == "Second"
    with pytest.raises(R.InvalidInputError) as caught:
        wb.write_cells("Second", [("A1", float("nan"))])
    assert caught.value.sheet == "Second"
    # a position that resolves to nothing stays an int-less error with no name
    with pytest.raises(R.NotFoundError) as caught:
        wb.write_cells(7, [("A1", 1)])
    assert caught.value.sheet is None


# ---- ADR-0031 P: names, print references, tab colour, tables, copy_sheet ----

_REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"


def table_book() -> bytes:
    """``Sheet1`` with the table ``Sales`` on ``A1:B3`` (headers ``h1``, ``h2``) and a sheet ``Two``."""
    wb = R.Workbook.new()
    wb.write_cells(0, [("A1", "h1"), ("B1", "h2"), ("A2", 3), ("A3", 4)])
    wb.add_sheet("Two")
    table = (
        f'<table xmlns="{SML}" id="1" name="Sales" displayName="Sales" ref="A1:B3">'
        '<autoFilter ref="A1:B3"/><tableColumns count="2"><tableColumn id="1" name="h1"/>'
        '<tableColumn id="2" name="h2"/></tableColumns><tableStyleInfo name="TableStyleMedium2" '
        'showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>'
    )
    rels = (
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        f'<Relationship Id="rIdT1" Type="{_REL}/table" Target="../tables/table1.xml"/></Relationships>'
    )
    ct = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"
    return _patch(
        wb.to_bytes(),
        {
            "xl/worksheets/sheet1.xml": lambda t: t.replace(
                "</worksheet>", '<tableParts count="1"><tablePart r:id="rIdT1"/></tableParts></worksheet>'
            ),
            "[Content_Types].xml": lambda t: t.replace(
                "</Types>", f'<Override PartName="/xl/tables/table1.xml" ContentType="{ct}"/></Types>'
            ),
        },
        {"xl/tables/table1.xml": table, "xl/worksheets/_rels/sheet1.xml.rels": rels},
    )


def _part(blob: bytes, name: str) -> str:
    with zipfile.ZipFile(io.BytesIO(blob)) as z:
        return z.read(name).decode()


def test_p_names_and_print_references():
    wb = R.Workbook.from_bytes(table_book())
    wb.set_defined_name("Total", "Sheet1!$A$1")
    wb.set_defined_name("Local", "Two!$B$2", scope="Two", comment="on Two")
    wb.set_defined_names([("A1st", "Sheet1!$A$2"), ("Pos", "Sheet1!$B$2", 1), ("Total", "")])
    wb.set_print_references(0, False, ["Sheet1!$A$1:$C$9"])
    wb.set_print_references("Two", True, ["Two!$1:$1"])
    got = {(n.name, n.formula, n.scope, n.comment) for n in reopened(wb).defined_names()}
    assert got == {
        ("Local", "Two!$B$2", "Two", "on Two"),
        ("A1st", "Sheet1!$A$2", None, None),
        ("Pos", "Sheet1!$B$2", "Two", None),
        ("_xlnm.Print_Area", "Sheet1!$A$1:$C$9", "Sheet1", None),
        ("_xlnm.Print_Titles", "Two!$1:$1", "Two", None),
    }
    assert reopened(wb).resolve_name("A1st") == ("Sheet1", "A2")


def test_p_tab_color_tables_and_copy_sheet():
    wb = R.Workbook.from_bytes(table_book())
    wb.set_tab_color("Sheet1", 0x00FF00)
    wb.set_tab_color_attributes(1, [("theme", "4"), ("tint", "0.5")])
    wb.rename_table("Sales", "Revenue")
    wb.rename_table_column("Revenue", "h1", "Qty")
    wb.copy_sheet("Sheet1", "Copy")
    wb.copy_sheet(1, "Two copy", 0)
    assert wb.sheet_names() == ["Two copy", "Sheet1", "Two", "Copy"]
    assert wb.read_cell("Sheet1", "A1") == "Qty"
    assert wb.read_cell("Copy", "A2") == 3
    blob = wb.to_bytes()
    assert '<tabColor rgb="FF00FF00"/>' in _part(blob, "xl/worksheets/sheet1.xml")
    assert '<tabColor theme="4" tint="0.5"/>' in _part(blob, "xl/worksheets/sheet2.xml")
    assert 'name="Revenue"' in _part(blob, "xl/tables/table1.xml")
    assert 'name="Qty"' in _part(blob, "xl/tables/table1.xml")
    wb.set_tab_color("Sheet1", None)
    assert "tabColor" not in _part(wb.to_bytes(), "xl/worksheets/sheet1.xml")
    assert reopened(wb).sheet_names() == ["Two copy", "Sheet1", "Two", "Copy"]


P_REFUSALS = {
    "bad name": (lambda wb: wb.set_defined_name("1bad", "1"), R.InvalidInputError, "InvalidName"),
    "scope past the sheets": (lambda wb: wb.set_defined_name("N", "1", scope=9), R.InvalidInputError, "InvalidArgument"),
    "unknown scope": (lambda wb: wb.set_defined_name("N", "1", scope="Nope"), R.NotFoundError, "NoSuchSheet"),
    "a bad edit refuses the batch": (
        lambda wb: wb.set_defined_names([("Ok", "1"), ("2bad", "1")]),
        R.InvalidInputError,
        "InvalidName",
    ),
    "print refs, no sheet": (lambda wb: wb.set_print_references("Nope", True, []), R.NotFoundError, "NoSuchSheet"),
    "tab colour, no sheet": (lambda wb: wb.set_tab_color(7, 1), R.NotFoundError, "NoSuchSheet"),
    "tab colour, bad key": (lambda wb: wb.set_tab_color_attributes(0, [("bogus", "1")]), R.MalformedFileError, "Malformed"),
    # the call's own checks come before the sheet, by position as by name (as in Rust)
    "tab colour, bad key before a position past the sheets": (
        lambda wb: wb.set_tab_color_attributes(9, [("bogus", "1")]),
        R.MalformedFileError,
        "Malformed",
    ),
    "a bad name before an unknown scope": (
        lambda wb: wb.set_defined_names([("1bad", "1"), ("X", "1", "Nope")]),
        R.InvalidInputError,
        "InvalidName",
    ),
    "an unknown scope before a bad name": (
        lambda wb: wb.set_defined_names([("X", "1", "Nope"), ("1bad", "1")]),
        R.NotFoundError,
        "NoSuchSheet",
    ),
    "missing table": (lambda wb: wb.rename_table("Nope", "X"), R.NotFoundError, "NoSuchTable"),
    "bad table name": (lambda wb: wb.rename_table("Sales", "1 bad"), R.InvalidInputError, "InvalidTableName"),
    "missing column": (lambda wb: wb.rename_table_column("Sales", "nope", "x"), R.InvalidInputError, "TableRange"),
    "copy to a taken name": (lambda wb: wb.copy_sheet(0, "two"), R.InvalidInputError, "DuplicateSheetName"),
    "copy a missing sheet": (lambda wb: wb.copy_sheet("Nope", "X"), R.NotFoundError, "NoSuchSheet"),
    "deflate level": (lambda wb: wb.set_deflate_level(10), R.InvalidInputError, "InvalidArgument"),
}


@pytest.mark.parametrize("name", P_REFUSALS)
def test_p_refusals_are_byte_identical(name: str):
    blob = table_book()
    call, expected, kind = P_REFUSALS[name]
    wb = R.Workbook.from_bytes(blob)
    with pytest.raises(expected or R.OoxmlError) as caught:
        call(wb)
    if kind:
        assert (caught.value.crate, caught.value.kind) == ("xlsx", kind), caught.value
    assert wb.to_bytes() == blob, "Err must leave the bytes as they were"
    assert wb.sheet_names() == ["Sheet1", "Two"], "the handle stays usable"


@pytest.mark.parametrize(
    "call",
    [
        lambda wb: wb.set_defined_names([("N",)]),
        lambda wb: wb.set_defined_names(["N"]),
        lambda wb: wb.set_tab_color(0, "red"),  # type: ignore[arg-type]
        lambda wb: wb.set_tab_color(0),  # type: ignore[call-arg]  # removing the colour takes an explicit None
    ],
)
def test_p_bad_argument_shapes_are_type_errors(call):
    wb = R.Workbook.from_bytes(table_book())
    with pytest.raises(TypeError):
        call(wb)


@pytest.mark.parametrize("call", [lambda wb: wb.set_tab_color(0, 0x1000000), lambda wb: wb.set_deflate_level(-1),
                                  lambda wb: wb.copy_sheet(0, "X", -1)])
def test_p_out_of_range_arguments_are_value_errors(call):
    wb = R.Workbook.from_bytes(table_book())
    with pytest.raises(ValueError):
        call(wb)


def test_p_ops_roll_back_in_a_transaction():
    blob = table_book()
    wb = R.Workbook.from_bytes(blob)
    with pytest.raises(RuntimeError):
        with wb.transaction():
            wb.set_defined_name("Total", "Sheet1!$A$1")
            wb.set_print_references(0, True, ["Sheet1!$1:$1"])
            wb.set_tab_color(1, 0xFF0000)
            wb.rename_table("Sales", "Revenue")
            wb.rename_table_column("Revenue", "h2", "Price")
            wb.copy_sheet(0, "Copy")
            raise RuntimeError("roll back")
    assert wb.sheet_names() == ["Sheet1", "Two"]
    assert wb.to_bytes() == blob


def test_p_deflate_level_changes_the_compression_not_the_content():
    rows = [[f"text {r} {c}" for c in range(20)] for r in range(300)]
    fast, small = R.Workbook.new(), R.Workbook.new()
    fast.set_deflate_level(0)
    for wb in (fast, small):
        wb.write_range(0, "A1", rows)
    a, b = fast.to_bytes(), small.to_bytes()
    assert len(a) > len(b)
    assert R.Workbook.from_bytes(a).read_range(0, "A1:T300") == R.Workbook.from_bytes(b).read_range(0, "A1:T300")


# ---- an empty cached <v> is no value (openpyxl writes <f>..</f><v></v>) ----


@pytest.mark.parametrize("empty_v", ["<v></v>", "<v/>"])
def test_empty_cached_value_reads_as_none(empty_v: str):
    cells = f'<row r="1">{num("A1", 2)}</row><row r="2"><c r="A2"><f>A1*2</f>{empty_v}</c><c r="B2">{empty_v}</c></row>'
    wb = R.Workbook.from_bytes(book(cells))
    assert wb.read_range(0, "A1:B2") == [[2.0, None], [None, None]]


def test_openpyxl_written_formula_reads():
    openpyxl = pytest.importorskip("openpyxl")
    src = openpyxl.Workbook()
    src.active["A1"] = 3
    src.active["A2"] = "=A1*2"
    buf = io.BytesIO()
    src.save(buf)
    assert R.Workbook.from_bytes(buf.getvalue()).read_range(0, "A1:A2") == [[3.0], [None]]

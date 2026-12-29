"""ADR-0039 M2 unit F: vendored formula utilities. Expected values come from real openpyxl 3.1.5."""

from __future__ import annotations

import pytest

from ooxml_rs.openpyxl.formula import Tokenizer
from ooxml_rs.openpyxl.formula.translate import Translator, TranslatorError
from ooxml_rs.openpyxl.utils import FORMULAE
from ooxml_rs.openpyxl.utils.formulas import validate


def test_tokenizer():
    t = Tokenizer("""=IF($A$1,"then True",MAX(DEFAULT_VAL,'Sheet 2'!B1))""")
    assert [(x.value, x.type, x.subtype) for x in t.items] == [
        ("IF(", "FUNC", "OPEN"), ("$A$1", "OPERAND", "RANGE"), (",", "SEP", "ARG"),
        ('"then True"', "OPERAND", "TEXT"), (",", "SEP", "ARG"), ("MAX(", "FUNC", "OPEN"),
        ("DEFAULT_VAL", "OPERAND", "RANGE"), (",", "SEP", "ARG"), ("'Sheet 2'!B1", "OPERAND", "RANGE"),
        (")", "FUNC", "CLOSE"), (")", "FUNC", "CLOSE"),
    ]
    assert t.render() == """=IF($A$1,"then True",MAX(DEFAULT_VAL,'Sheet 2'!B1))"""


@pytest.mark.parametrize(
    ("formula", "origin", "dest", "want"),
    [
        ("=SUM(B2:E2)", "F2", "G2", "=SUM(C2:F2)"),
        ("=A1+$B$2+Sheet1!C3+3:4+C:D", "B2", "D5", "=C4+$B$2+Sheet1!E6+6:7+E:F"),
    ],
)
def test_translator(formula, origin, dest, want):
    assert Translator(formula, origin).translate_formula(dest) == want


def test_translator_out_of_range():
    with pytest.raises(TranslatorError, match="Formula out of range"):
        Translator("=A1", "B2").translate_formula("A2")


def test_formulae_and_validate():
    assert len(FORMULAE) == 355 and "HEX2DEC" in FORMULAE
    assert validate("=SUM(1)") is None
    with pytest.raises(ValueError, match=r"Unknown function NOPE\( in =NOPE\(1\)"):
        validate("=NOPE(1)")

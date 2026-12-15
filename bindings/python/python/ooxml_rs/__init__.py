"""Lossless xlsx/docx/pptx editing for RPA hosts (ADR-0023).

Index conventions (stated once, ADR-0023 §11.4): rows and columns are
**1-based** and A1 strings are accepted wherever a coordinate or range is;
**sheets** are ``str`` (name) or ``int`` (**0-based** position in
``sheet_names()``, so ``wb.sheet_names()[i]`` and ``sheet=i`` agree).
The mixed convention is deliberate: positions in Python lists are 0-based,
spreadsheet coordinates are 1-based. A cell is an A1 string or a
``(row, column)`` tuple; a range is an A1 string (``"B2:D9"``, ``"A:C"``,
``"3:5"``) or a pair of cells. Whole columns and rows are clipped to the
stored extent of the sheet (``used_range(sheet, "stored")``) on the open axis.
"""

from ._errors import (
    InvalidInputError,
    MalformedFileError,
    NotFoundError,
    OoxmlError,
    OoxmlFileNotFoundError,
    OoxmlIOError,
    OoxmlPermissionError,
    PoisonedError,
    RefusedError,
    UnsupportedFileError,
)
from ._native import Document, Presentation, Workbook
from ._values import CLEAR, CellError, DefinedName, Formula

__all__ = [
    "CLEAR",
    "CellError",
    "DefinedName",
    "Document",
    "Formula",
    "InvalidInputError",
    "MalformedFileError",
    "NotFoundError",
    "OoxmlError",
    "OoxmlFileNotFoundError",
    "OoxmlIOError",
    "OoxmlPermissionError",
    "PoisonedError",
    "Presentation",
    "RefusedError",
    "UnsupportedFileError",
    "Workbook",
]

__version__ = "0.1.0"

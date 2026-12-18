"""ADR-0030 D1 readers of the chunked worksheet that `--example chunked_sheet` writes:
zipfile (CRC-32 of every entry), openpyxl 3.1.5, and LibreOffice's CSV export of it.

    python -I chunked.py chunked-ROWS.xlsx ROWS [libreoffice.csv]
"""

import csv
import sys
import zipfile
from pathlib import Path

from openpyxl import load_workbook


def expected(row: int, col: int) -> float:
    """Cell (row, col), 1-based row and 0-based column; the example set B2 to 0.5."""
    return 0.5 if (row, col) == (2, 1) else row * 10 + col


def check_rows(rows, count: int, reader: str) -> None:
    n = 0
    for n, values in enumerate(rows, start=1):
        got = [float(v) for v in values]
        want = [expected(n, c) for c in range(10)]
        assert got == want, f"{reader}: row {n}: {got[:3]}... != {want[:3]}..."
    assert n == count, f"{reader}: {n} rows, expected {count}"
    print(f"{reader}: {n} rows match")


def main(path: Path, count: int, csv_path: Path | None) -> None:
    with zipfile.ZipFile(path) as archive:
        bad = archive.testzip()
        assert bad is None, f"zipfile: CRC or read error in {bad}"
    print("zipfile: testzip passes")
    workbook = load_workbook(path, read_only=True)
    try:
        check_rows(workbook["Sheet1"].iter_rows(values_only=True), count, "openpyxl")
    finally:
        workbook.close()
    if csv_path is not None:
        with open(csv_path, newline="", encoding="utf-8") as f:
            check_rows(csv.reader(f), count, "LibreOffice CSV")


if __name__ == "__main__":
    main(Path(sys.argv[1]), int(sys.argv[2]), Path(sys.argv[3]) if len(sys.argv) > 3 else None)

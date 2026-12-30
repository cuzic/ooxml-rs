"""``openpyxl.cell.text`` (ADR-0039 M3 RT)."""

from .._rich import InlineFont
from ..styles import Font  # `from openpyxl.cell.text import Font` is in the upstream documentation

__all__ = ["Font", "InlineFont"]

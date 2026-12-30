"""``openpyxl.worksheet.hyperlink``: the hyperlink value of ``Cell.hyperlink`` (ADR-0039 M3 H).

A plain value object as upstream's, with its fields only; reads return a snapshot (changing it does not
change the file) and ``cell.hyperlink = obj`` writes it through one native call.
"""

from __future__ import annotations


class Hyperlink:
    def __init__(self, ref="", location=None, tooltip=None, display=None, id=None, target=None):
        self.ref = ref
        self.location = location
        self.tooltip = tooltip
        self.display = display
        self.id = id
        self.target = target

    def __repr__(self):
        return f"Hyperlink(ref={self.ref!r}, location={self.location!r}, tooltip={self.tooltip!r}, display={self.display!r}, target={self.target!r})"

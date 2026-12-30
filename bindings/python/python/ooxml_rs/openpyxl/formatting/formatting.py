"""``openpyxl.formatting.formatting`` (3.1.5): ``ConditionalFormatting`` and the worksheet's ``ConditionalFormattingList``,
ADR-0039 M3 CF (MIT, see NOTICE).

``ws.conditional_formatting`` is a live view of the sheet's standard conditional formats: ``add`` writes the rule at the
call (one native call); iterating and indexing read the file and return snapshot objects (§ 4's style reads), so
changing one does not change the file. A rule the value classes cannot express, and a sheet with an x14 rule, raise
``UnsupportedFeatureError`` at the read.
"""

from __future__ import annotations

from ..exceptions import unsupported
from ..styles._base import Color
from ..styles._read import build as _build_style
from ..styles.differential import DifferentialStyle, NumberFormat
from ..worksheet.cell_range import CellRange, MultiCellRange
from .rule import ColorScale, DataBar, FormatObject, IconSet, Rule
from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)


class ConditionalFormatting:
    tagname = "conditionalFormatting"

    def __init__(self, sqref=(), pivot=None, cfRule=(), extLst=None):
        if isinstance(sqref, str):
            sqref = MultiCellRange(CellRange(p) for p in sqref.split())
        self.sqref = sqref if isinstance(sqref, MultiCellRange) else MultiCellRange(sqref)
        self.pivot = pivot
        self.cfRule = list(cfRule)

    cells = property(lambda s: s.sqref)
    rules = property(lambda s: s.cfRule)

    def __eq__(self, other):
        return isinstance(other, ConditionalFormatting) and str(self.sqref) == str(other.sqref)

    def __hash__(self):
        return hash(str(self.sqref))

    def __repr__(self):
        return f"<ConditionalFormatting {self.sqref}>"

    def __contains__(self, coord):
        return coord in self.sqref


def _cfvo(items):
    out = []
    for kind, val, gte in items:
        if kind not in ("num", "percent", "max", "min", "formula", "percentile"):
            raise unsupported(f"a cfvo of type {kind!r}")
        if val is not None and kind != "formula":
            try:
                val = float(val)
            except ValueError:
                pass  # a cell reference stays text, as upstream's ValueDescriptor keeps it
        out.append(FormatObject(kind, val, gte))
    return out


def _colors(items):
    if any(c is None for c in items):
        raise unsupported("a conditional-format colour the Rust types cannot represent")
    return [Color._read(c) for c in items]


def _dxf(d):
    if d["other"]:
        raise unsupported("a differential format with alignment, protection or an extension")
    nf = d.get("number_format")
    return DifferentialStyle(
        font=_build_style("font", d) if "font" in d else None,
        numFmt=None if nf is None else NumberFormat(formatCode=_value(nf)),
        fill=_build_style("fill", d) if "fill" in d else None,
        border=_build_style("border", d) if "border" in d else None,
    )


def _value(v):
    if v == "not_expressible":
        raise unsupported("a differential format group the Rust types cannot represent")
    return v


def _rule(d):
    rule = Rule(
        d["type"], priority=d["priority"] or 0, stopIfTrue=d["stop_if_true"], aboveAverage=d["above_average"],
        percent=d["percent"], bottom=d["bottom"], operator=d["operator"], text=d["text"], timePeriod=d["time_period"],
        rank=d["rank"], stdDev=d["std_dev"], equalAverage=d["equal_average"], formula=d["formula"],
    )
    if d["color_scale"]:
        c = d["color_scale"]
        rule.colorScale = ColorScale(cfvo=_cfvo(c["cfvo"]), color=_colors(c["colors"]))
    if d["data_bar"]:
        b = d["data_bar"]
        rule.dataBar = DataBar(minLength=b["min_length"], maxLength=b["max_length"], showValue=b["show_value"],
                               cfvo=_cfvo(b["cfvo"]), color=None if b["color"] is None else Color._read(b["color"]))
    if d["icon_set"]:
        i = d["icon_set"]
        rule.iconSet = IconSet(iconSet=i["name"], showValue=i["show_value"], percent=i["percent"], reverse=i["reverse"],
                               cfvo=_cfvo(i["cfvo"]))
    if d["dxf"]:
        rule.dxf = _dxf(d["dxf"])
    return rule


class ConditionalFormattingList:
    """Conditional formatting rules of one worksheet (a live view)."""

    def __init__(self, ws):
        self._ws = ws

    def _read(self):  # the caller holds the lock
        ws = self._ws
        ws._check()
        read = ws._wb._native.conditional_formats(ws._name)
        if read["standalone_x14"]:
            raise unsupported("reading a worksheet that has x14 conditional formatting rules")
        for b in read["blocks"]:
            if any(r["dxf_missing"] for r in b["rules"]):  # upstream: IndexError on `_differential_styles[rule.dxfId]`
                raise unsupported("reading a conditional format whose dxfId names no differential style")
        groups = {}
        for b in read["blocks"]:
            cf = groups.setdefault(b["sqref"], ConditionalFormatting(b["sqref"], b["pivot"] or None))
            cf.cfRule.extend(_rule(r) for r in b["rules"])
        return list(groups.values()), read

    def add(self, range_string, cfRule):
        """Add a rule such as ColorScaleRule, FormulaRule or CellIsRule

        The priority will be added automatically.
        """
        if isinstance(range_string, ConditionalFormatting):
            range_string = str(range_string.sqref)
        elif not isinstance(range_string, str):
            range_string = str(range_string)
        ConditionalFormatting(range_string)  # upstream parses the range first: a bad one raises before anything is added
        if not isinstance(cfRule, Rule):
            raise ValueError("Only instances of openpyxl.formatting.rule.Rule may be added")
        ws = self._ws
        with ws._wb._state_lock:
            ws._check()
            ws._writable()
            native = ws._wb._native
            used, count = native.conditional_format_priorities(ws._name)
            taken = set(used)
            rule = cfRule
            # upstream: max_priority counts every rule of the list, loaded ones included, and is used when the rule has none
            wanted = rule.priority or count + 1
            priority = wanted
            while priority in taken:  # upstream writes the duplicate; the native refuses it (§ 10)
                priority += 1
            d, dxf = rule._native(priority)
            native.add_conditional_format(ws._name, range_string, d, dxf)
            rule.priority = priority

    def __bool__(self):
        with self._ws._wb._state_lock:
            return bool(self._read()[0])

    def __len__(self):
        with self._ws._wb._state_lock:
            return len(self._read()[0])

    def __iter__(self):
        with self._ws._wb._state_lock:
            return iter(self._read()[0])

    def __getitem__(self, key):
        """Get the rules for a cell range"""
        if not isinstance(key, ConditionalFormatting):
            key = ConditionalFormatting(sqref=key)
        with self._ws._wb._state_lock:
            for cf in self._read()[0]:
                if cf == key:
                    return cf.cfRule
        raise KeyError(key)

    def __delitem__(self, key):
        raise unsupported("ConditionalFormattingList.__delitem__")

    def __setitem__(self, key, rule):
        """Add a rule for a cell range"""
        self.add(key, rule)

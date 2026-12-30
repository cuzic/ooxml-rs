"""``openpyxl.formatting.rule`` (3.1.5): ``Rule``, its ``FormatObject``/``ColorScale``/``DataBar``/``IconSet`` parts and the
convenience factories (MIT, see NOTICE), ADR-0039 M3 CF.

The classes are plain value objects with upstream's constructors and descriptor checks. ``ws.conditional_formatting.add``
writes the rule at the call; a later change to the object does not reach the file (§ 10).
"""

from __future__ import annotations

from ..exceptions import unsupported
from ..styles._base import Color, to_color
from ..styles.differential import DifferentialStyle
from ..utils.cell import COORD_RE
from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)

_CFVO_TYPES = {"num", "percent", "max", "min", "formula", "percentile"}
_ICON_SETS = {"3Arrows", "3ArrowsGray", "3Flags", "3TrafficLights1", "3TrafficLights2", "3Signs", "3Symbols", "3Symbols2",
              "4Arrows", "4ArrowsGray", "4RedToBlack", "4Rating", "4TrafficLights", "5Arrows", "5ArrowsGray", "5Rating",
              "5Quarters"}
_RULE_TYPES = {"expression", "cellIs", "colorScale", "dataBar", "iconSet", "top10", "uniqueValues", "duplicateValues",
               "containsText", "notContainsText", "beginsWith", "endsWith", "containsBlanks", "notContainsBlanks",
               "containsErrors", "notContainsErrors", "timePeriod", "aboveAverage"}
_OPERATORS = {"lessThan", "lessThanOrEqual", "equal", "notEqual", "greaterThanOrEqual", "greaterThan", "between",
              "notBetween", "containsText", "notContains", "beginsWith", "endsWith"}
_PERIODS = {"today", "yesterday", "tomorrow", "last7Days", "thisMonth", "lastMonth", "nextMonth", "thisWeek", "lastWeek",
            "nextWeek"}


def _convert(expected, value):  # descriptors/base.py _convert
    if not isinstance(value, expected):
        try:
            value = expected(value)
        except Exception:
            raise TypeError("expected " + str(expected)) from None
    return value


def _bool(value):  # Bool(allow_none=True)
    if value is None:
        return None
    if isinstance(value, str) and value in ("false", "f", "0"):
        value = False
    return _convert(bool, value)


def _int(value):  # Integer(allow_none=True)
    return None if value is None else _convert(int, value)


def _str(value):  # String(allow_none=True)
    if value is not None and not isinstance(value, str):
        raise TypeError("expected <class 'str'>")
    return value


def _set(value, values, none=False):  # Set / NoneSet
    if none and value == "none":
        value = None
    if value not in values and not (none and value is None):
        raise ValueError(f"Value must be one of {values}")
    return value


def _sequence(value, expected, convert=None):
    if not isinstance(value, (list, tuple)):
        raise TypeError("Value must be a sequence")
    return [convert(v) if convert else _convert(expected, v) for v in value]


def _typed(cls):  # Typed(expected_type=cls, allow_none=True)
    def check(value):
        if value is not None and not isinstance(value, cls):
            raise TypeError(f"expected {cls}")
        return value

    return staticmethod(check)


class _Part:
    """Common behaviour of the small value classes: validate on every assignment, compare by fields."""

    _fields = ()

    def __setattr__(self, name, value):
        check = getattr(self, "_check_" + name, None)
        object.__setattr__(self, name, check(value) if check else value)

    def __eq__(self, other):
        return type(other) is type(self) and all(getattr(self, k) == getattr(other, k) for k in self._fields)

    __hash__ = None

    def __repr__(self):
        return type(self).__name__ + "(" + ", ".join(f"{k}={getattr(self, k)!r}" for k in self._fields if getattr(self, k) is not None) + ")"


class FormatObject(_Part):
    tagname = "cfvo"
    _fields = ("type", "val", "gte")

    def __init__(self, type, val=None, gte=None, extLst=None):
        self.type = type
        self.val = val
        self.gte = gte
        self.extLst = extLst

    _check_type = staticmethod(lambda v: _set(v, _CFVO_TYPES))
    _check_gte = staticmethod(_bool)

    def _check_val(self, value):  # ValueDescriptor: text for a formula or a cell reference, else a float
        if value is None:
            return None
        ref = isinstance(value, str) and COORD_RE.match(value)
        return _convert(str if self.type == "formula" or ref else float, value)

    def __setattr__(self, name, value):
        if name == "val" and "type" not in self.__dict__:
            raise AttributeError("type must be set before val")
        super().__setattr__(name, value)

    def _native(self):
        if self.extLst is not None or self.gte is not None:
            raise unsupported("FormatObject.gte / extLst")
        if self.type in ("min", "max"):
            if self.val is not None:
                raise unsupported(f"a {self.type} FormatObject with a val")
            return (self.type, None)
        if self.val is None:
            raise unsupported(f"a {self.type} FormatObject without a val")
        if self.type != "formula" and isinstance(self.val, str):
            raise unsupported(f"a {self.type} FormatObject whose val is a cell reference")
        return (self.type, self.val)


def _formats(value):
    return _sequence(value, FormatObject)


class IconSet(_Part):
    tagname = "iconSet"
    _fields = ("iconSet", "showValue", "percent", "reverse", "cfvo")

    def __init__(self, iconSet=None, showValue=None, percent=None, reverse=None, cfvo=None):
        self.iconSet = iconSet
        self.showValue = showValue
        self.percent = percent
        self.reverse = reverse
        self.cfvo = cfvo if cfvo is not None else []

    _check_iconSet = staticmethod(lambda v: _set(v, _ICON_SETS, True))
    _check_showValue = _check_percent = _check_reverse = staticmethod(_bool)
    _check_cfvo = staticmethod(_formats)


class DataBar(_Part):
    tagname = "dataBar"
    _fields = ("minLength", "maxLength", "showValue", "cfvo", "color")

    def __init__(self, minLength=None, maxLength=None, showValue=None, cfvo=None, color=None):
        self.minLength = minLength
        self.maxLength = maxLength
        self.showValue = showValue
        self.cfvo = cfvo if cfvo is not None else []
        self.color = color

    _check_minLength = _check_maxLength = staticmethod(_int)
    _check_showValue = staticmethod(_bool)
    _check_cfvo = staticmethod(_formats)
    _check_color = staticmethod(to_color)


class ColorScale(_Part):
    tagname = "colorScale"
    _fields = ("cfvo", "color")

    def __init__(self, cfvo=None, color=None):
        self.cfvo = cfvo if cfvo is not None else []
        self.color = color if color is not None else []

    _check_cfvo = staticmethod(_formats)
    _check_color = staticmethod(lambda v: _sequence(v, Color, lambda c: c if isinstance(c, Color) else Color(c)))


class Rule(_Part):
    tagname = "cfRule"
    _fields = ("type", "dxfId", "priority", "stopIfTrue", "aboveAverage", "percent", "bottom", "operator", "text", "timePeriod",
               "rank", "stdDev", "equalAverage", "formula", "colorScale", "dataBar", "iconSet", "dxf")

    def __init__(self, type, dxfId=None, priority=0, stopIfTrue=None, aboveAverage=None, percent=None, bottom=None,
                 operator=None, text=None, timePeriod=None, rank=None, stdDev=None, equalAverage=None, formula=(),
                 colorScale=None, dataBar=None, iconSet=None, extLst=None, dxf=None):
        self.type = type
        self.dxfId = dxfId
        self.priority = priority
        self.stopIfTrue = stopIfTrue
        self.aboveAverage = aboveAverage
        self.percent = percent
        self.bottom = bottom
        self.operator = operator
        self.text = text
        self.timePeriod = timePeriod
        self.rank = rank
        self.stdDev = stdDev
        self.equalAverage = equalAverage
        self.formula = formula
        self.colorScale = colorScale
        self.dataBar = dataBar
        self.iconSet = iconSet
        self.extLst = extLst
        self.dxf = dxf

    _check_type = staticmethod(lambda v: _set(v, _RULE_TYPES))
    _check_dxfId = _check_rank = _check_stdDev = staticmethod(_int)
    _check_stopIfTrue = _check_aboveAverage = _check_percent = _check_bottom = _check_equalAverage = staticmethod(_bool)
    _check_operator = staticmethod(lambda v: _set(v, _OPERATORS, True))
    _check_timePeriod = staticmethod(lambda v: _set(v, _PERIODS, True))
    _check_text = staticmethod(_str)
    _check_formula = staticmethod(lambda v: _sequence(v, str))

    def _check_priority(self, value):  # Integer(): not optional
        return _convert(int, value)

    _check_colorScale = _typed(ColorScale)
    _check_dataBar = _typed(DataBar)
    _check_iconSet = _typed(IconSet)
    _check_dxf = _typed(DifferentialStyle)

    # attributes (besides type, priority, stopIfTrue, formula, dxf) each rule type writes; any other value is refused
    _OWN = {
        "cellIs": {"operator"}, "expression": set(), "colorScale": {"colorScale"}, "dataBar": {"dataBar"},
        "iconSet": {"iconSet"}, "top10": {"rank", "percent", "bottom"}, "uniqueValues": set(), "duplicateValues": set(),
        "containsText": {"operator", "text"}, "notContainsText": {"operator", "text"}, "beginsWith": {"operator", "text"},
        "endsWith": {"operator", "text"}, "containsBlanks": set(), "notContainsBlanks": set(), "containsErrors": set(),
        "notContainsErrors": set(), "timePeriod": {"timePeriod"}, "aboveAverage": {"aboveAverage", "stdDev", "equalAverage"},
    }
    _TEXT_OPERATOR = {"containsText": "containsText", "notContainsText": "notContains", "beginsWith": "beginsWith",
                      "endsWith": "endsWith"}

    def _native(self, priority):
        """``(rule dict, dxf dict or None)`` for ``Worksheet.add_conditional_format``; raises for what the native cannot write."""
        if self.dxfId is not None:
            raise unsupported("Rule.dxfId (assign Rule.dxf)")
        if self.extLst is not None:
            raise unsupported("Rule.extLst")
        own = self._OWN[self.type]
        for k in ("operator", "text", "timePeriod", "rank", "stdDev", "equalAverage", "aboveAverage", "percent", "bottom",
                  "colorScale", "dataBar", "iconSet"):
            if getattr(self, k) is not None and k not in own:
                raise unsupported(f"Rule.{k} on a {self.type} rule")
        d = {"type": self.type, "priority": priority, "stop_if_true": bool(self.stopIfTrue), "formula": list(self.formula)}
        if self.stopIfTrue is False:
            raise unsupported("Rule.stopIfTrue=False")
        t = self.type
        if t == "cellIs":
            if self.operator is None:
                raise unsupported("a cellIs rule without an operator")
            d["operator"] = self.operator
        elif t == "colorScale":
            cs = self.colorScale
            if cs is None or len(cs.cfvo) != len(cs.color):
                raise unsupported("a colorScale rule without one colour per threshold")
            d["color_scale"] = {"cfvo": [f._native() for f in cs.cfvo], "colors": [c.native() for c in cs.color]}
        elif t == "dataBar":
            db = self.dataBar
            if db is None or db.color is None or len(db.cfvo) != 2:
                raise unsupported("a dataBar rule without two thresholds and a colour")
            d["data_bar"] = {"cfvo": [f._native() for f in db.cfvo], "color": db.color.native(), "show_value": db.showValue,
                             "min_length": db.minLength, "max_length": db.maxLength}
        elif t == "iconSet":
            i = self.iconSet
            if i is None or i.iconSet is None:
                raise unsupported("an iconSet rule without an icon set")
            if i.percent is not None:
                raise unsupported("IconSet.percent")
            if i.reverse is False or i.showValue is True:
                raise unsupported("IconSet.reverse=False / showValue=True (written upstream as explicit attributes)")
            d["icon_set"] = {"name": i.iconSet, "cfvo": [f._native() for f in i.cfvo], "reverse": bool(i.reverse),
                             "show_value": i.showValue is not False}
        elif t == "top10":
            if self.rank is None:
                raise unsupported("a top10 rule without a rank")
            d.update(rank=self.rank, percent=bool(self.percent), bottom=bool(self.bottom))
        elif t == "aboveAverage":
            d.update(above_average=self.aboveAverage is not False, equal_average=self.equalAverage, std_dev=self.stdDev)
        elif t == "timePeriod":
            if self.timePeriod is None:
                raise unsupported("a timePeriod rule without a period")
            d["time_period"] = self.timePeriod
        elif t in self._TEXT_OPERATOR:
            if self.operator is not None and self.operator != self._TEXT_OPERATOR[t]:
                raise unsupported(f"Rule.operator={self.operator!r} on a {t} rule")
            d.update(operator=self.operator, text=self.text)
        if t in ("containsText", "notContainsText", "beginsWith", "endsWith", "containsBlanks", "notContainsBlanks",
                 "containsErrors", "notContainsErrors") and len(d["formula"]) != 1:
            raise unsupported(f"a {t} rule without exactly one formula (the native would write its own)")
        dxf = self.dxf._native() if self.dxf is not None else None
        return d, dxf


def ColorScaleRule(start_type=None, start_value=None, start_color=None, mid_type=None, mid_value=None, mid_color=None,
                   end_type=None, end_value=None, end_color=None):
    """Backwards compatibility"""
    formats = []
    if start_type is not None:
        formats.append(FormatObject(type=start_type, val=start_value))
    if mid_type is not None:
        formats.append(FormatObject(type=mid_type, val=mid_value))
    if end_type is not None:
        formats.append(FormatObject(type=end_type, val=end_value))
    colors = []
    for v in (start_color, mid_color, end_color):
        if v is not None:
            if not isinstance(v, Color):
                v = Color(v)
            colors.append(v)
    cs = ColorScale(cfvo=formats, color=colors)
    return Rule(type="colorScale", colorScale=cs)


def FormulaRule(formula=None, stopIfTrue=None, font=None, border=None, fill=None):
    """Conditional formatting with custom differential style"""
    rule = Rule(type="expression", formula=formula, stopIfTrue=stopIfTrue)
    rule.dxf = DifferentialStyle(font=font, border=border, fill=fill)
    return rule


def CellIsRule(operator=None, formula=None, stopIfTrue=None, font=None, border=None, fill=None):
    """Conditional formatting rule based on cell contents."""
    # Excel doesn't use >, >=, etc, but allow for ease of python development
    expand = {">": "greaterThan", ">=": "greaterThanOrEqual", "<": "lessThan", "<=": "lessThanOrEqual", "=": "equal",
              "==": "equal", "!=": "notEqual"}
    operator = expand.get(operator, operator)
    rule = Rule(type="cellIs", operator=operator, formula=formula, stopIfTrue=stopIfTrue)
    rule.dxf = DifferentialStyle(font=font, border=border, fill=fill)
    return rule


def IconSetRule(icon_style=None, type=None, values=None, showValue=None, percent=None, reverse=None):
    """Convenience function for creating icon set rules"""
    cfvo = []
    for val in values:
        cfvo.append(FormatObject(type, val))
    icon_set = IconSet(iconSet=icon_style, cfvo=cfvo, showValue=showValue, percent=percent, reverse=reverse)
    return Rule(type="iconSet", iconSet=icon_set)


def DataBarRule(start_type=None, start_value=None, end_type=None, end_value=None, color=None, showValue=None,
                minLength=None, maxLength=None):
    start = FormatObject(start_type, start_value)
    end = FormatObject(end_type, end_value)
    data_bar = DataBar(cfvo=[start, end], color=color, showValue=showValue, minLength=minLength, maxLength=maxLength)
    return Rule(type="dataBar", dataBar=data_bar)

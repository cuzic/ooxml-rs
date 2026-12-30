"""``openpyxl.worksheet.datavalidation`` (3.1.5), ADR-0039 M3 DV.

``DataValidation`` follows upstream's attribute set and descriptors. One that is registered with
``ws.add_data_validation`` is live: it is written at registration (when its ``sqref`` is not empty) and rewritten
by one native call at each ``dv.add`` and each attribute assignment, so the file always holds what upstream would
write at save. A refusal leaves the object as it was. A structural edit of the sheet detaches it (a later change
raises ``UnsupportedFeatureError``). What ``ws.data_validations`` reads is a snapshot (§ 10).
"""

from __future__ import annotations

from ..exceptions import unsupported
from .cell_range import CellRange, MultiCellRange
from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)

_BOOL = ("showDropDown", "showInputMessage", "showErrorMessage", "allowBlank")
_STR = ("errorTitle", "error", "promptTitle", "prompt")
_NONE_SET = {
    "type": ("whole", "decimal", "list", "date", "time", "textLength", "custom"),
    "errorStyle": ("stop", "warning", "information"),
    "imeMode": ("noControl", "off", "on", "disabled", "hiragana", "fullKatakana", "halfKatakana", "fullAlpha",
                "halfAlpha", "fullHangul", "halfHangul"),
    "operator": ("between", "notBetween", "equal", "notEqual", "lessThan", "lessThanOrEqual", "greaterThan",
                 "greaterThanOrEqual"),
}
_ALIAS = {"cells": "sqref", "ranges": "sqref", "hide_drop_down": "showDropDown", "allow_blank": "allowBlank",
          "validation_type": "type"}
_FIELDS = ("sqref", *_BOOL, *_STR, "formula1", "formula2", *_NONE_SET)


def _sqref(value):
    if isinstance(value, str):
        return MultiCellRange(CellRange(r) for r in value.split())
    if isinstance(value, MultiCellRange):
        return MultiCellRange(value.ranges)
    if isinstance(value, (tuple, list, set, frozenset)):
        return MultiCellRange(value)
    raise TypeError("expected <class 'openpyxl.worksheet.cell_range.MultiCellRange'>")


class DataValidation:
    tagname = "dataValidation"

    def __init__(self, type=None, formula1=None, formula2=None, showErrorMessage=False, showInputMessage=False,
                 showDropDown=False, allowBlank=False, sqref=(), promptTitle=None, errorStyle=None, error=None,
                 prompt=None, errorTitle=None, imeMode=None, operator=None, allow_blank=None):
        s = object.__setattr__
        s(self, "_ws", None)  # the sheet it is live on
        s(self, "_gen", 0)  # that sheet's structure generation at the last write
        s(self, "_recorded", None)  # the sqref text the file holds for it
        if allow_blank is not None:
            allowBlank = allow_blank
        for k, v in (("sqref", sqref), ("showDropDown", showDropDown), ("imeMode", imeMode), ("operator", operator),
                     ("formula1", formula1), ("formula2", formula2), ("allowBlank", allowBlank),
                     ("showErrorMessage", showErrorMessage), ("showInputMessage", showInputMessage), ("type", type),
                     ("promptTitle", promptTitle), ("errorStyle", errorStyle), ("error", error), ("prompt", prompt),
                     ("errorTitle", errorTitle)):
            s(self, k, self._coerce(k, v))

    # -- upstream's descriptors
    @staticmethod
    def _coerce(key, value):
        if key == "sqref":
            return _sqref(value)
        if key in _BOOL:
            if isinstance(value, str) and value in ("false", "f", "0"):
                return False
            return None if value is None else bool(value)
        if key in _STR:
            if value is not None and not isinstance(value, str):
                raise TypeError(f"{key} should be <class 'str'> but value is {type(value)}")
            return value
        if key in ("formula1", "formula2"):
            if value is None or isinstance(value, str):
                return value
            if isinstance(value, (int, float)) and not isinstance(value, bool):
                return str(value)
            raise TypeError(f"{key} should be <class 'str'> but value is {type(value)}")
        values = _NONE_SET[key]
        if value == "none":
            value = None
        if value is not None and value not in values:
            raise ValueError("Value must be one of {0}".format(set(values)))
        return value

    def __getattr__(self, name):
        if name in _ALIAS:
            return getattr(self, _ALIAS[name])
        if name.startswith("__") or name.startswith("_"):
            raise AttributeError(name)
        raise unsupported(f"DataValidation.{name}")

    def __setattr__(self, name, value):
        name = _ALIAS.get(name, name)
        if name not in _FIELDS:
            raise unsupported(f"DataValidation.{name} (assignment)")
        self._change({name: self._coerce(name, value)})

    def _state(self, new):
        return {k: new.get(k, self.__dict__[k]) for k in _FIELDS}

    def _change(self, new):
        """Writes the change when the object is live, then keeps it; a refusal keeps nothing."""
        ws = self._ws
        if ws is not None and (self._recorded is not None or self.__dict__["sqref"] or new.get("sqref")):
            with ws._wb._state_lock:
                ws._check()
                if ws._sgen != self._gen:
                    raise unsupported("changing a DataValidation after a structural edit of its sheet (it is detached)")
                self._write(ws, self._state(new))
        self.__dict__.update(new)

    def _write(self, ws, st):
        """One native call: the validation as the file holds it becomes ``st`` (nothing is written for an empty sqref)."""
        sq = str(st["sqref"])
        if sq and st["imeMode"] is not None:
            raise unsupported("DataValidation.imeMode (writing)")
        t, f1, f2, op = st["type"], st["formula1"], st["formula2"], st["operator"]
        if sq and ((f1 is not None or f2 is not None or op is not None) if t is None else (
                f1 is None or f2 is not None or op is not None if t in ("list", "custom") else f1 is None)):
            raise unsupported("a DataValidation without the formulas its type needs, or with an operator or formula its type has no use for")
        ws._writable()
        ws._wb._native.replace_validation(ws._name, self._recorded, sq, {
            "type": st["type"], "operator": st["operator"], "formula1": st["formula1"], "formula2": st["formula2"],
            "allow_blank": bool(st["allowBlank"]), "hide_dropdown": bool(st["showDropDown"]),
            "show_input": bool(st["showInputMessage"]), "show_error": bool(st["showErrorMessage"]),
            "error_style": st["errorStyle"], "error_title": st["errorTitle"], "error": st["error"],
            "prompt_title": st["promptTitle"], "prompt": st["prompt"],
        })
        object.__setattr__(self, "_recorded", sq or None)

    def add(self, cell):
        """Adds a cell or cell coordinate to this validator"""
        if hasattr(cell, "coordinate"):
            cell = cell.coordinate
        sq = self.sqref
        cr = CellRange(cell)
        if cr in sq:
            return
        self._change({"sqref": MultiCellRange({*sq.ranges, cr})})

    def __contains__(self, cell):
        if hasattr(cell, "coordinate"):
            cell = cell.coordinate
        return cell in self.sqref

    def __repr__(self):
        return f"<DataValidation type={self.type!r} sqref={str(self.sqref)!r}>"


class DataValidationList:
    """What ``ws.data_validations`` reads: a snapshot of the sheet's validations."""

    tagname = "dataValidations"

    def __init__(self, dataValidation=()):
        object.__setattr__(self, "dataValidation", list(dataValidation))

    def __setattr__(self, name, value):
        raise unsupported("changing ws.data_validations (use ws.add_data_validation)")

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        raise unsupported(f"DataValidationList.{name}")

    @property
    def count(self):
        return len(self.dataValidation)

    def __len__(self):
        return len(self.dataValidation)


def _read(ws):
    """The sheet's validations as a snapshot ``DataValidationList``."""
    with ws._wb._state_lock:
        ws._check()
        rules = ws._wb._native.validations(ws._name)
    out = []
    for r in rules:
        if r["unsupported"]:
            raise unsupported(f"reading a data validation with {r['unsupported']}")
        out.append(DataValidation(
            type=r["type"], formula1=r["formula1"], formula2=r["formula2"], showErrorMessage=r["show_error"],
            showInputMessage=r["show_input"], showDropDown=r["hide_dropdown"], allowBlank=r["allow_blank"],
            sqref=r["sqref"], promptTitle=r["prompt_title"], errorStyle=r["error_style"], error=r["error"],
            prompt=r["prompt"], errorTitle=r["error_title"], operator=r["operator"],
            imeMode=r["ime_mode"]))
    return DataValidationList(out)


def _register(ws, dv):
    """``ws.add_data_validation(dv)``: written now when its sqref is not empty; ``dv`` is live afterwards."""
    if not isinstance(dv, DataValidation):
        raise TypeError("expected <class 'openpyxl.worksheet.datavalidation.DataValidation'>")
    with ws._wb._state_lock:
        ws._check()
        if dv._ws is not None:
            raise unsupported("registering a DataValidation twice")
        if dv.sqref:
            dv._write(ws, dv._state({}))
        s = object.__setattr__
        s(dv, "_ws", ws)
        s(dv, "_gen", ws._sgen)

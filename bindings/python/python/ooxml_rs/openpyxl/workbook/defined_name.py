"""``DefinedName`` and the live ``defined_names`` mappings of a workbook or worksheet (ADR-0039 M3 DN).

The ``DefinedName`` class and its read-only properties follow openpyxl 3.1.5 ``workbook/defined_name.py``
(MIT, see NOTICE). The mappings hold no names of their own: each access reads the file's names, each
write is one native call. Objects read from them are snapshots (§ 10).
"""

from __future__ import annotations

import re
from collections.abc import MutableMapping

from ..exceptions import unsupported
from ..formula import Tokenizer
from ..utils.cell import SHEETRANGE_RE
from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)

RESERVED = frozenset(["Print_Area", "Print_Titles", "Criteria", "_FilterDatabase", "Extract", "Consolidate_Area", "Sheet_Title"])
RESERVED_REGEX = re.compile(r"^_xlnm\.(?P<name>{0})".format("|".join(RESERVED)))

_STR = ("name", "comment", "customMenu", "description", "help", "statusBar", "shortcutKey")
_INT = ("localSheetId", "functionGroupId")
_BOOL = ("hidden", "function", "vbProcedure", "xlm", "publishToServer", "workbookParameter")
# attributes the native cannot write: a value other than None is refused at the write
_NOT_WRITTEN = ("customMenu", "description", "help", "statusBar", "function", "vbProcedure", "xlm", "functionGroupId",
                "shortcutKey", "publishToServer", "workbookParameter")


class DefinedName:
    tagname = "definedName"

    def __init__(self, name=None, comment=None, customMenu=None, description=None, help=None, statusBar=None,
                 localSheetId=None, hidden=None, function=None, vbProcedure=None, xlm=None, functionGroupId=None,
                 shortcutKey=None, publishToServer=None, workbookParameter=None, attr_text=None):
        self.name = name
        self.comment = comment
        self.customMenu = customMenu
        self.description = description
        self.help = help
        self.statusBar = statusBar
        self.localSheetId = localSheetId
        self.hidden = hidden
        self.function = function
        self.vbProcedure = vbProcedure
        self.xlm = xlm
        self.functionGroupId = functionGroupId
        self.shortcutKey = shortcutKey
        self.publishToServer = publishToServer
        self.workbookParameter = workbookParameter
        self.attr_text = attr_text

    def __setattr__(self, key, value):  # the descriptors of upstream (openpyxl/descriptors/base.py)
        if key in _STR:
            if not isinstance(value, str) and (key == "name" or value is not None):
                raise TypeError("expected <class 'str'>")
        elif key in _INT:
            value = None if value is None else int(value)
        elif key in _BOOL:
            if isinstance(value, str) and value in ("false", "f", "0"):
                value = False
            value = None if value is None else bool(value)
        elif key == "value":
            key = "attr_text"
        object.__setattr__(self, key, value)

    @property
    def value(self):
        return self.attr_text

    @property
    def type(self):
        tok = Tokenizer("=" + self.value)
        parsed = tok.items[0]
        if parsed.type == "OPERAND":
            return parsed.subtype
        return parsed.type

    @property
    def destinations(self):
        if self.type == "RANGE":
            tok = Tokenizer("=" + self.value)
            for part in tok.items:
                if part.subtype == "RANGE":
                    m = SHEETRANGE_RE.match(part.value)
                    sheetname = m.group("notquoted") or m.group("quoted")
                    yield sheetname, m.group("cells")

    @property
    def is_reserved(self):
        m = RESERVED_REGEX.match(self.name)
        if m:
            return m.group("name")

    @property
    def is_external(self):
        return re.compile(r"^\[\d+\].*").match(self.value) is not None

    def __repr__(self):
        return f"<DefinedName name={self.name!r} attr_text={self.attr_text!r}>"


class _NameMap(MutableMapping):
    """``wb.defined_names`` (``ws is None``) or ``ws.defined_names``: upstream's ``DefinedNameDict``, read live."""

    def __init__(self, wb, ws=None):
        self._wb, self._ws = wb, ws

    def _scope(self):
        if self._ws is not None:
            self._ws._check()
        return None if self._ws is None else self._ws._name

    def _snapshot(self):  # the caller holds the lock
        scope, native = self._scope(), self._wb._native
        sheets = native.sheet_names()
        out = {}
        for d in native.defined_names():
            if d.builtin or d.invalid_scope is not None or d.scope != scope:
                continue
            out[d.name] = DefinedName(
                name=d.name, attr_text=d.formula, comment=d.comment, hidden=True if d.hidden else None,
                localSheetId=None if scope is None else sheets.index(scope),
            )
        return out

    def __getitem__(self, key):
        with self._wb._state_lock:
            return self._snapshot()[key]

    def __iter__(self):
        with self._wb._state_lock:
            return iter(list(self._snapshot()))

    def __len__(self):
        with self._wb._state_lock:
            return len(self._snapshot())

    def __repr__(self):
        return repr(self._snapshot())

    def __setitem__(self, key, value):
        if not isinstance(value, DefinedName):
            raise TypeError("Value must be a an instance of DefinedName")
        if value.name != key:
            raise ValueError("Key must be the same as the name")
        with self._wb._state_lock:
            scope = self._scope()
            if value.name.lower().startswith("_xlnm."):
                raise unsupported(f"writing the built-in name {value.name} through defined_names")
            for attr in _NOT_WRITTEN:
                if getattr(value, attr) is not None:
                    raise unsupported(f"DefinedName.{attr} (assignment)")
            if self._ws is None and value.localSheetId is not None:
                raise unsupported("DefinedName.localSheetId on a workbook-level name (assign it to ws.defined_names)")
            if not isinstance(value.attr_text, str) or not value.attr_text:
                raise unsupported("a DefinedName without attr_text text")
            self._wb._native.replace_defined_name(
                value.name, value.attr_text, scope, value.comment, bool(value.hidden)
            )
            self._wb._clear_all()

    def __delitem__(self, key):
        with self._wb._state_lock:
            if key not in self._snapshot():
                raise KeyError(key)
            self._wb._native.remove_defined_name(key, self._scope())
            self._wb._clear_all()

    def add(self, value):
        """Add names without worrying about key and name matching."""
        self[value.name] = value

"""Module objects for upstream submodules the layer does not implement (ADR-0039 §6).

Importing them works; any attribute access raises ``UnsupportedFeatureError`` naming the upstream
attribute, so a case that needs them is classified unsupported, not failed.
"""

from __future__ import annotations

import importlib
import importlib.abc
import importlib.machinery
import sys
import types

from ._submodules import SUBMODULES
from .exceptions import unsupported

_PKG = __name__.rsplit(".", 1)[0]  # ooxml_rs.openpyxl


def module_getattr(modname: str):
    """A module ``__getattr__``: known submodules import, dunders are missing, the rest is unsupported."""
    upstream = "openpyxl" + modname[len(_PKG):]

    def __getattr__(name: str):
        if name.startswith("__"):
            raise AttributeError(name)
        sub = f"{modname}.{name}"
        if sub[len(_PKG) + 1:] in SUBMODULES:
            return importlib.import_module(sub)
        raise unsupported(f"{upstream}.{name}")

    return __getattr__


class _StubModule(types.ModuleType):
    pass


class _Finder(importlib.abc.MetaPathFinder, importlib.abc.Loader):
    def find_spec(self, fullname, path=None, target=None):
        if fullname.startswith(_PKG + ".") and fullname[len(_PKG) + 1:] in SUBMODULES:
            return importlib.machinery.ModuleSpec(fullname, self, is_package=True)
        return None

    def create_module(self, spec):
        m = _StubModule(spec.name)
        m.__getattr__ = module_getattr(spec.name)
        m.__path__ = []
        return m

    def exec_module(self, module):
        pass


def install() -> None:
    # Last, so a real module of the layer wins over a stub of the same name.
    if not any(isinstance(f, _Finder) for f in sys.meta_path):
        sys.meta_path.append(_Finder())

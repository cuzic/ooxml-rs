"""openpyxl-compatible API over ooxml-rs (ADR-0039).

``from ooxml_rs.openpyxl import load_workbook, Workbook``. Anything not implemented raises
``UnsupportedFeatureError`` at the access. The real ``openpyxl`` is never imported.
"""

from . import _stub
from ._core import Workbook, load_workbook
from ._stub import module_getattr as _module_getattr
from .exceptions import UnsupportedFeatureError

_stub.install()

__version__ = "3.1.5"  # the openpyxl release this API follows
__all__ = ["UnsupportedFeatureError", "Workbook", "load_workbook"]
__getattr__ = _module_getattr(__name__)

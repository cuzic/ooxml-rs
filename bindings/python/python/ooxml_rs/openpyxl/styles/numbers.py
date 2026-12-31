"""``openpyxl.styles.numbers`` (3.1.5): only ``NumberFormat`` (a ``DifferentialStyle`` holds one), ADR-0039 M3 CF.

Every other name raises ``UnsupportedFeatureError`` at the access.
"""

from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)


class NumberFormat:
    """``openpyxl.styles.numbers.NumberFormat``: a ``numFmtId`` and its ``formatCode``."""

    def __init__(self, numFmtId=None, formatCode=None):
        self.numFmtId = numFmtId
        self.formatCode = formatCode

    def __eq__(self, other):
        return isinstance(other, NumberFormat) and (self.numFmtId, self.formatCode) == (other.numFmtId, other.formatCode)

    def __hash__(self):
        return hash((self.numFmtId, self.formatCode))

    def __repr__(self):
        return f"NumberFormat(numFmtId={self.numFmtId!r}, formatCode={self.formatCode!r})"

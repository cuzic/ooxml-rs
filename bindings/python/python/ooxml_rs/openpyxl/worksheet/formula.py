"""``openpyxl.worksheet.formula`` (3.1.5, MIT; see NOTICE): ``ArrayFormula`` is read-only here (ADR-0039 A-read)."""

from .._stub import module_getattr

__getattr__ = module_getattr(__name__)  # DataTableFormula and the rest: UnsupportedFeatureError


class ArrayFormula:
    t = "array"

    def __init__(self, ref, text=None):
        self.ref = ref
        self.text = text

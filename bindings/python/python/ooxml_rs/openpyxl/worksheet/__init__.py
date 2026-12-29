from .._stub import module_getattr as _module_getattr

_stub_getattr = _module_getattr(__name__)


def __getattr__(name):
    if name == "Worksheet":  # lazy: _core imports worksheet.cell_range/dimensions while it is itself loading
        from .worksheet import Worksheet

        return Worksheet
    return _stub_getattr(name)

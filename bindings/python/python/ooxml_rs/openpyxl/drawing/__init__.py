from .image import Image  # ADR-0039 M3 IM
from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)

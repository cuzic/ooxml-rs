from ._base import Color
from .alignment import Alignment
from .borders import Border, Side
from .fills import Fill, GradientFill, PatternFill, Stop
from .fonts import Font
from .protection import Protection
from .named_styles import NamedStyle  # ADR-0039 N
from .._stub import module_getattr as _module_getattr

__getattr__ = _module_getattr(__name__)

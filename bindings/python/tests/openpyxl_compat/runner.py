"""python -I runner.py <real|compat> <case.py> <harness_dir>; env OUT, RECORD, INPUTS, FIXDIR.

compat: maps ``openpyxl`` and every public upstream submodule onto ``ooxml_rs.openpyxl`` in ``sys.modules``.
"""
import importlib
import runpy
import sys
from pathlib import Path

mode, case, harness_dir = sys.argv[1:4]
sys.path.insert(0, harness_dir)
if mode == "compat":
    import ooxml_rs.openpyxl as opx
    from ooxml_rs.openpyxl._submodules import SUBMODULES

    sys.modules["openpyxl"] = opx
    for n in SUBMODULES:
        sys.modules["openpyxl." + n] = importlib.import_module("ooxml_rs.openpyxl." + n)
    unsupported = opx.UnsupportedFeatureError
else:
    unsupported = ()
init = {}
if Path(case).parent.name == "upstream":  # ADR-0039 section 9: documentation examples `print`; record what they print
    from compat_harness import record

    def _print(*args, **kw):
        record("print", list(args))

    init["print"] = _print
try:
    runpy.run_path(case, init_globals=init, run_name="__main__")
except BaseException as e:  # noqa: BLE001
    if unsupported and isinstance(e, unsupported):
        print(f"UNSUPPORTED: {e}", file=sys.stderr)
        sys.exit(42)
    if mode == "compat" and type(e).__name__ == "RefusedError":
        print(f"REFUSED: {e.kind}: {e}", file=sys.stderr)
        sys.exit(43)
    import traceback

    traceback.print_exc()
    sys.exit(1)

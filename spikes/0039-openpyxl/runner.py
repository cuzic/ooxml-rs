"""python -I runner.py <real|compat> <case.py> <proto_dir> <harness_dir>; env OUT, RECORD, INPUTS, FIXDIR."""
import runpy
import sys

mode, case, proto_dir, harness_dir = sys.argv[1:5]
sys.path.insert(0, harness_dir)
if mode == "compat":
    sys.path.insert(0, proto_dir)
    import opx_proto
    opx_proto.install_shim()
    unsupported = opx_proto.UnsupportedFeatureError
else:
    unsupported = ()
try:
    runpy.run_path(case, run_name="__main__")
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

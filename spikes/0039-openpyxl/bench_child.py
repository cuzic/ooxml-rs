"""python -I bench_child.py <real|compat> <bench> <workdir> <proto_dir>: prints one JSON line {seconds, n}."""
import json
import sys
import time

mode, bench, work, proto_dir = sys.argv[1:5]
if mode == "compat":
    sys.path.insert(0, proto_dir)
    import opx_proto
    opx_proto.install_shim()
import openpyxl

if bench == "write":  # ws.cell(r, c).value = v over 10,000 cells
    wb = openpyxl.Workbook()
    ws = wb.active
    t = time.perf_counter()
    for r in range(1, 101):
        for c in range(1, 101):
            ws.cell(r, c).value = r * c
    dt = time.perf_counter() - t
    n = 10_000
elif bench == "read":  # iter_rows over 100,000 cells (file built by gen)
    wb = openpyxl.load_workbook(f"{work}/read100k.xlsx")
    ws = wb.active
    t = time.perf_counter()
    n = 0
    for row in ws.iter_rows():
        for c in row:
            if c.value is not None:
                n += 1
    dt = time.perf_counter() - t
elif bench == "rmw":  # for row in ws.iter_rows(): row[2].value = row[0].value * 2
    wb = openpyxl.load_workbook(f"{work}/rmw10k.xlsx")
    ws = wb.active
    t = time.perf_counter()
    for row in ws.iter_rows():
        row[2].value = row[0].value * 2
    dt = time.perf_counter() - t
    n = 10_000
    assert ws["C10000"].value == 20000, ws["C10000"].value
else:
    sys.exit("unknown bench")
print(json.dumps({"seconds": dt, "n": n}))

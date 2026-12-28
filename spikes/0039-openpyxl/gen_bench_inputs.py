import sys
import openpyxl

work = sys.argv[1]
wb = openpyxl.Workbook()
ws = wb.active
for r in range(1000):
    ws.append(list(range(r * 100, r * 100 + 100)))
wb.save(f"{work}/read100k.xlsx")
wb = openpyxl.Workbook()
ws = wb.active
for r in range(1, 10001):
    ws.append([r, 0, 0])
wb.save(f"{work}/rmw10k.xlsx")

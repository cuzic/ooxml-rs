"""Spike S1 item 4: raw XML attribute vs python-docx reading for the measure probes.
Usage: python3 -I measure-check.py STRINGS.docx INTS.docx   (needs python-docx, lxml)"""
import re, sys, zipfile
from docx import Document
for path in sys.argv[1:]:
    x = zipfile.ZipFile(path).read("word/document.xml").decode()
    print("==", path.rsplit("/", 1)[-1])
    print(" raw pgSz:", re.search(r"<w:pgSz[^>]*>", x).group(0))
    print(" raw pgMar:", re.search(r"<w:pgMar[^>]*>", x).group(0))
    print(" raw ind:", re.findall(r"<w:ind [^>]*>", x))
    print(" raw sz:", re.findall(r'<w:sz w:val="[^"]*"', x), " tblW/tcW:", re.findall(r"<w:t[cb]W [^>]*>", x))
    d = Document(path); s = d.sections[0]
    print(" python-docx page:", s.page_width, s.page_height, "twips", s.page_width.twips, s.page_height.twips, "margin", s.left_margin.twips)
    for p in d.paragraphs:
        f = p.paragraph_format
        print("  para %-28r left=%s first=%s" % (p.text[:26], f.left_indent and f.left_indent.twips, f.first_line_indent and f.first_line_indent.twips),
              "run size pt=", [r.font.size and r.font.size.pt for r in p.runs][:1])
    t = d.tables[0]
    for c in t.rows[0].cells:
        try: print(" cell.width twips:", c.width and c.width.twips)
        except Exception as ex: print(" cell.width ->", type(ex).__name__, ex)
    try: print(" table.columns[0].width twips:", t.columns[0].width.twips)
    except Exception as ex: print(" column width ->", type(ex).__name__, ex)

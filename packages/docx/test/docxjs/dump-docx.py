"""Normalize and dump one .docx as make-golden.py does for the upstream outputs.

Usage: python3 -I dump-docx.py FILE.docx > dump.json   (python-docx 1.2.0, lxml)
"""
import json, os, sys, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from normalize import normalize
from dump import dump

with tempfile.NamedTemporaryFile(suffix=".docx") as t:
    t.write(normalize(open(sys.argv[1], "rb").read())); t.flush()
    json.dump(dump(t.name), sys.stdout, indent=1, sort_keys=True, ensure_ascii=False)

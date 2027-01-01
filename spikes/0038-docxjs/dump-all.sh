#!/bin/bash
# Spike S1 item 6: dump every normalized upstream output with dump.py. Usage: dump-all.sh OUT
OUT="$1"; HERE="$(cd "$(dirname "$0")" && pwd)"; mkdir -p "$OUT/dumps"; ok=0; fail=0
for d in "$OUT"/norm/*/; do
  id=$(basename "$d"); f=$(ls "$d" | head -1)
  if "$OUT/venv/bin/python" -I "$HERE/../../packages/docx/test/docxjs/dump.py" "$d$f" >"$OUT/dumps/$id.json" 2>"$OUT/dumps/$id.err"; then ok=$((ok+1)); rm -f "$OUT/dumps/$id.err"; else fail=$((fail+1)); echo "FAIL $id: $(tail -1 "$OUT/dumps/$id.err")"; fi
done
echo "dump ok=$ok fail=$fail"

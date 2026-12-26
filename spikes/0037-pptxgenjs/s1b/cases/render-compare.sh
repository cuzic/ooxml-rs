#!/bin/bash
# Spike S1b (ADR-0037): render each synthetic case from both libs with S1a's
# render.sh, compare with compare.py, dump both with dump.py. Untested draft.
#
# Usage: render-compare.sh OUT VENVPYTHON   (OUT/decks from run-cases.sh;
# VENVPYTHON a python with Pillow + python-pptx==1.0.2 + lxml, e.g. S1a's)
# Verdicts use the provisional threshold: mean <= 0.01 and fraction <= 0.03.
set -euo pipefail

if [ "$#" -ne 2 ]; then
	echo "usage: render-compare.sh OUT VENVPYTHON" >&2
	exit 2
fi
S1B="$(cd "$(dirname "$0")/.." && pwd)"
SPIKE="$(dirname "$S1B")"
OUT="$1"
VPY="$2"

mkdir -p "$OUT/renders" "$OUT/compare" "$OUT/dumps"
for c in plain-text text-runs roundrect two-paragraph; do
	"$SPIKE/render.sh" "$OUT/decks/$c.upstream.pptx" "$OUT/renders/$c-upstream"
	"$SPIKE/render.sh" "$OUT/decks/$c.ours.pptx" "$OUT/renders/$c-ours"
	"$VPY" -I "$SPIKE/compare.py" "$OUT/renders/$c-upstream" "$OUT/renders/$c-ours" \
		>"$OUT/compare/$c.json"
	"$VPY" -I "$SPIKE/dump.py" "$OUT/decks/$c.upstream.pptx" >"$OUT/dumps/$c.upstream.json"
	"$VPY" -I "$SPIKE/dump.py" "$OUT/decks/$c.ours.pptx" >"$OUT/dumps/$c.ours.json"
done

"$VPY" -I - "$OUT/compare" <<'PY'
import json, sys
from pathlib import Path
for f in sorted(Path(sys.argv[1]).glob('*.json')):
	doc = json.loads(f.read_text())
	p = doc['pairs'][0]
	mean, frac = p.get('meanAbsDiff'), p.get('fracChanged')
	verdict = 'PASS' if mean is not None and mean <= 0.01 and frac <= 0.03 else 'FAIL'
	print(f'{f.stem}: mean={mean} frac={frac} {verdict}')
PY

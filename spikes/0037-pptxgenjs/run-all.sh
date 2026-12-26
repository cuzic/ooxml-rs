#!/bin/bash
# Spike S1a (ADR-0037): run steps 2-7 end to end.
#
# Usage: run-all.sh OUT   (OUT must be outside this repo)
#
# Needs: git, node, npm, python3, docker, network access. Layout under OUT:
#   upstream/  pinned PptxGenJS clone + modules copy (+ s1a-source.txt)
#   common/    cwd-relative staging for the demo's "../common/images/..." path
#   venv/      Pillow + python-pptx==1.0.2 + lxml
#   images/    generated stand-in images + manifest.json
#   decks/     <module>.pptx + <module>.calls.json
#   extra/     shadow-reuse case (item 4) + dumps
#   dumps/     semantic dumps of upstream and resaved decks
#   resaved/   LibreOffice re-saves of the upstream decks
#   renders/   <module>-a1, <module>-a2 (same file twice), <module>-b (resaved)
#   compare/   <module>-noise-a.json, <module>-noise-b.json
#
# Measures noise A (each upstream deck rendered twice, then compared) and
# noise B (upstream deck vs its LibreOffice re-save, rendered again), and
# prints max and p95 of both metrics per module.
set -euo pipefail

if [ "$#" -ne 1 ]; then
	echo "usage: run-all.sh OUT" >&2
	exit 2
fi
SPIKE_DIR="$(cd "$(dirname "$0")" && pwd)"
OUT="$1"
case "$OUT" in
	/*) ;;
	*) OUT="$(pwd)/$OUT" ;;
esac
case "$OUT" in
	"$SPIKE_DIR"|"$SPIKE_DIR"/*)
		echo "error: OUT must be outside the repo" >&2
		exit 2
		;;
esac

for cmd in git node npm python3 docker; do
	command -v "$cmd" >/dev/null 2>&1 || { echo "error: missing: $cmd" >&2; exit 1; }
done

MODULES="demo_text demo_shape demo_image"
mkdir -p "$OUT"

echo "### 1/8 fetch upstream"
"$SPIKE_DIR/fetch-upstream.sh" "$OUT/upstream"

echo "### 2/8 python venv"
python3 -m venv "$OUT/venv"
"$OUT/venv/bin/python" -I -m pip install 'Pillow' 'python-pptx==1.0.2' 'lxml'
VPY="$OUT/venv/bin/python -I"

echo "### 3/8 generated images"
mkdir -p "$OUT/images"
$VPY "$SPIKE_DIR/make-images.py" "$OUT/upstream" "$OUT/images" | tee "$OUT/images/table.txt"

echo "### 4/8 upstream decks"
(cd "$SPIKE_DIR" && npm ci --no-audit --no-fund)
(cd "$OUT/upstream" && node "$SPIKE_DIR/run-upstream.mjs" "$OUT/upstream" "$OUT/images" "$OUT/decks")

echo "### 5/8 shadow-reuse extra case (item 4) + dumps"
node "$SPIKE_DIR/extra-shadow-reuse.mjs" "$OUT/images" "$OUT/extra"
mkdir -p "$OUT/dumps"
for m in $MODULES; do
	$VPY "$SPIKE_DIR/dump.py" "$OUT/decks/$m.pptx" >"$OUT/dumps/$m.json"
done
$VPY "$SPIKE_DIR/dump.py" "$OUT/extra/shadow-reuse-1.pptx" >"$OUT/extra/dump1.json"
$VPY "$SPIKE_DIR/dump.py" "$OUT/extra/shadow-reuse-2.pptx" >"$OUT/extra/dump2.json"
echo "dumps in $OUT/dumps and $OUT/extra"

echo "### 6/8 docker image"
"$SPIKE_DIR/lo-docker.sh" --build-only

echo "### 7/8 renders and re-saves"
mkdir -p "$OUT/resaved" "$OUT/renders" "$OUT/compare"
for m in $MODULES; do
	"$SPIKE_DIR/render.sh" "$OUT/decks/$m.pptx" "$OUT/renders/$m-a1"
	"$SPIKE_DIR/render.sh" "$OUT/decks/$m.pptx" "$OUT/renders/$m-a2"
	"$SPIKE_DIR/resave.sh" "$OUT/decks/$m.pptx" "$OUT/resaved/$m.pptx"
	$VPY "$SPIKE_DIR/dump.py" "$OUT/resaved/$m.pptx" >"$OUT/dumps/$m.resaved.json"
	"$SPIKE_DIR/render.sh" "$OUT/resaved/$m.pptx" "$OUT/renders/$m-b"
	$VPY "$SPIKE_DIR/compare.py" "$OUT/renders/$m-a1" "$OUT/renders/$m-a2" \
		>"$OUT/compare/$m-noise-a.json"
	$VPY "$SPIKE_DIR/compare.py" "$OUT/renders/$m-a1" "$OUT/renders/$m-b" \
		>"$OUT/compare/$m-noise-b.json"
done

echo "### 8/8 summary"
$VPY "$SPIKE_DIR/summarize.py" "$OUT/compare"
echo "all outputs in $OUT"

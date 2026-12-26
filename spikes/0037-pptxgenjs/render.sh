#!/bin/bash
# Spike S1a (ADR-0037): render a deck to one PNG per slide.
#
# Usage: render.sh PPTX OUTDIR
#
# In Docker (see lo-docker.sh), converts headless to PDF with LibreOffice
# 25.2.7.2, then `pdftoppm -r 96 -png` to slide-1.png, slide-2.png, ...
set -euo pipefail

if [ "$#" -ne 2 ]; then
	echo "usage: render.sh PPTX OUTDIR" >&2
	exit 2
fi
SPIKE_DIR="$(cd "$(dirname "$0")" && pwd)"
PPTX="$1"
OUTDIR="$2"
case "$OUTDIR" in
	/*) ;;
	*) OUTDIR="$(pwd)/$OUTDIR" ;;
esac
case "$OUTDIR" in
	"$SPIKE_DIR"|"$SPIKE_DIR"/*)
		echo "error: OUTDIR must be outside the repo" >&2
		exit 2
		;;
esac
if [ ! -f "$PPTX" ]; then
	echo "error: not found: $PPTX" >&2
	exit 1
fi

mkdir -p "$OUTDIR"
cp "$PPTX" "$OUTDIR/input.pptx"
"$SPIKE_DIR/lo-docker.sh" "$OUTDIR" -- soffice --headless --nologo --nolockcheck \
	--convert-to pdf --outdir /work /work/input.pptx
"$SPIKE_DIR/lo-docker.sh" "$OUTDIR" -- pdftoppm -r 96 -png /work/input.pdf /work/slide

if ! ls "$OUTDIR"/slide-*.png >/dev/null 2>&1; then
	echo "error: no slide PNGs produced for $PPTX" >&2
	exit 1
fi
echo "rendered $PPTX -> $OUTDIR ($(ls "$OUTDIR"/slide-*.png | wc -l) slides)"

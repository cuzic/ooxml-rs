#!/bin/bash
# Spike S1a (ADR-0037): LibreOffice round-trip of a deck back to pptx.
#
# Usage: resave.sh PPTX OUTPPTX
#
# Converts with `soffice --convert-to pptx` in the pinned container (see
# lo-docker.sh). Used for noise B: upstream deck vs its LibreOffice re-save.
set -euo pipefail

if [ "$#" -ne 2 ]; then
	echo "usage: resave.sh PPTX OUTPPTX" >&2
	exit 2
fi
SPIKE_DIR="$(cd "$(dirname "$0")" && pwd)"
PPTX="$1"
OUTPPTX="$2"
case "$OUTPPTX" in
	/*) ;;
	*) OUTPPTX="$(pwd)/$OUTPPTX" ;;
esac
case "$OUTPPTX" in
	"$SPIKE_DIR"|"$SPIKE_DIR"/*)
		echo "error: OUTPPTX must be outside the repo" >&2
		exit 2
		;;
esac
if [ ! -f "$PPTX" ]; then
	echo "error: not found: $PPTX" >&2
	exit 1
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
# The input sits in a subdirectory: --convert-to derives the output name
# from the input basename, and overwriting the input in place fails.
mkdir -p "$WORK/src"
cp "$PPTX" "$WORK/src/in.pptx"
"$SPIKE_DIR/lo-docker.sh" "$WORK" -- soffice --headless --nologo --nolockcheck \
	--convert-to pptx --outdir /work /work/src/in.pptx
# soffice exits 0 even when the store fails, so require the output.
if [ ! -s "$WORK/in.pptx" ]; then
	echo "error: re-save produced no output for $PPTX" >&2
	exit 1
fi
mkdir -p "$(dirname "$OUTPPTX")"
mv "$WORK/in.pptx" "$OUTPPTX"
trap - EXIT
rm -rf "$WORK"
echo "resaved $PPTX -> $OUTPPTX"

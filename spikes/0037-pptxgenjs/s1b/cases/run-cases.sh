#!/bin/bash
# Spike S1b (ADR-0037): set up and build the synthetic cases with both libs.
# Untested draft (staging sandbox had no shell).
#
# Usage: cases/run-cases.sh OUT   (OUT outside the repo; cargo via heavy.sh)
set -euo pipefail

if [ "$#" -ne 1 ]; then
	echo "usage: run-cases.sh OUT" >&2
	exit 2
fi
S1B="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$S1B/../../.." && pwd)"
OUT="$1"
case "$OUT" in /*) ;; *) OUT="$(pwd)/$OUT" ;; esac
case "$OUT" in "$REPO"|"$REPO"/*) echo "error: OUT must be outside the repo" >&2; exit 2 ;; esac

npm --prefix "$REPO/packages/pptx" ci
bash "$REPO/packages/pptx/build.sh"
(cd "$S1B" && npm install --no-audit --no-fund)
(cd "$S1B" && tarball=$(npm pack "$REPO/packages/pptx" --quiet) \
	&& npm install --no-save --ignore-scripts "./$tarball" && rm -f ./*.tgz)
(cd "$S1B" && node cases/run-cases.mjs "$OUT")

#!/bin/bash
# Spike S1b (ADR-0037): Node timings from the installed tarball, following
# packages/pptx/test/ci-node.sh. Untested draft (staging sandbox had no shell).
#
# Usage: time-node.sh OUT   (OUT outside the repo; cargo steps via tools/heavy.sh)
# Reports: uptime load, import median of 10 fresh processes, write() medians
# of 5 runs for 1/10/50/200-slide decks plus plan JSON sizes, and the
# JS-vs-Wasm split of the 200-slide write().
set -euo pipefail

if [ "$#" -ne 1 ]; then
	echo "usage: time-node.sh OUT" >&2
	exit 2
fi
S1B="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$S1B/../../.." && pwd)"
OUT="$1"
case "$OUT" in /*) ;; *) OUT="$(pwd)/$OUT" ;; esac
case "$OUT" in "$REPO"|"$REPO"/*) echo "error: OUT must be outside the repo" >&2; exit 2 ;; esac

uptime

npm --prefix "$REPO/packages/pptx" ci
bash "$REPO/packages/pptx/build.sh"

work="$OUT/timenode"
mkdir -p "$work"
cd "$work"
tarball=$(npm pack "$REPO/packages/pptx" --quiet)
printf '{"private":true,"type":"module"}\n' >package.json
npm install --ignore-scripts --no-package-lock "./$tarball"
cp "$S1B/bench/"*.mjs .

echo "## import: 10 fresh processes (ms)"
for _ in $(seq 1 10); do node import.mjs; done | tee import-ms.txt
node -e '
const xs = require("node:fs").readFileSync("import-ms.txt", "utf8").trim().split("\n").map(Number).sort((a, b) => a - b);
console.log("import median ms:", xs[Math.floor(xs.length / 2)]);
'

echo "## write: 5 runs per deck"
for n in 1 10 50 200; do
	node write-bench.mjs "$n" 5 | tee "write-$n.json"
done

echo "## plan transfer cost: 200-slide deck"
node plan-cost.mjs 200 5 | tee plan-cost.json

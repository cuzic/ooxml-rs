#!/bin/bash
# Spike S1 (ADR-0038): run probe.ts twice in the no-network container -> OUT/probes/run{1,2}/
set -euo pipefail
OUT="$1"; HERE="$(cd "$(dirname "$0")" && pwd)"
for r in run1 run2; do
  rm -rf "$OUT/probes/$r"; mkdir -p "$OUT/probes/$r"
  docker run --rm --network none --read-only --tmpfs /tmp --user "$(id -u):$(id -g)" -e HOME=/tmp \
    -v "$OUT/run:/up:ro" -v "$HERE:/spike:ro" -v "$OUT/probes/$r:/w" -w /w node:26-slim \
    node /up/node_modules/tsx/dist/cli.mjs --tsconfig /up/tsconfig.json /spike/probe.mts
done

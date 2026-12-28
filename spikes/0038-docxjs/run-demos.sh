#!/bin/bash
# Spike S1 (ADR-0038): run every demo twice in a no-network container.
# Usage: run-demos.sh OUT   -> OUT/run1/, OUT/run2/ (one dir per demo)
set -euo pipefail
OUT="$1"; HERE="$(cd "$(dirname "$0")" && pwd)"
IMG=node:26-slim
for r in run1 run2; do
  rm -rf "$OUT/$r"; mkdir -p "$OUT/$r"
  docker run --rm --network none --read-only --tmpfs /tmp --user "$(id -u):$(id -g)" -e HOME=/tmp \
    -v "$OUT/run:/up:ro" -v "$HERE/in-container.sh:/in.sh:ro" -v "$OUT/$r:/out/$r" \
    "$IMG" sh /in.sh "$r"
done

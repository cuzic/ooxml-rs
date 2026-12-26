#!/bin/bash
# Spike S1a (ADR-0037): fetch the pinned PptxGenJS sources.
#
# Usage: fetch-upstream.sh OUTDIR   (OUTDIR must be outside this repo)
#
# Shallow-clones tag v4.0.1 of https://github.com/gitbrent/PptxGenJS into
# OUTDIR, checks the clone's HEAD against the tag advertised by the server,
# and copies demos/modules to OUTDIR/modules for run-upstream.mjs.
#
# The clone is untrusted input: later steps only read it and import the demo
# modules. Nothing else from it is run (no npm install inside it).
set -euo pipefail

TAG="v4.0.1"
URL="https://github.com/gitbrent/PptxGenJS"

if [ "$#" -ne 1 ]; then
	echo "usage: fetch-upstream.sh OUTDIR" >&2
	exit 2
fi

SPIKE_DIR="$(cd "$(dirname "$0")" && pwd)"
OUTDIR="$1"
case "$OUTDIR" in
	/*) ;;
	*) OUTDIR="$(pwd)/$OUTDIR" ;;
esac
case "$OUTDIR" in
	"$SPIKE_DIR"|"$SPIKE_DIR"/*)
		echo "error: OUTDIR must be outside the repo (got $OUTDIR)" >&2
		exit 2
		;;
esac
if [ -e "$OUTDIR" ] && [ -n "$(ls -A "$OUTDIR")" ]; then
	echo "error: OUTDIR exists and is not empty: $OUTDIR" >&2
	exit 2
fi

# Resolve the tag to a commit via the server (annotated tags carry a ^{} line).
TAG_COMMIT="$(git ls-remote "$URL" "refs/tags/$TAG" "refs/tags/$TAG^{}" \
	| awk '/\^\{\}$/ { peeled = $1 } { tagged = $1 } END { print (peeled != "" ? peeled : tagged) }')"
if [ -z "$TAG_COMMIT" ]; then
	echo "error: tag $TAG not found at $URL" >&2
	exit 1
fi
echo "tag $TAG resolves to $TAG_COMMIT"

rmdir "$OUTDIR" 2>/dev/null || true
git clone --depth 1 --branch "$TAG" "$URL" "$OUTDIR"

HEAD_COMMIT="$(git -C "$OUTDIR" rev-parse HEAD)"
if [ "$HEAD_COMMIT" != "$TAG_COMMIT" ]; then
	echo "error: clone HEAD $HEAD_COMMIT does not match tag $TAG ($TAG_COMMIT)" >&2
	exit 1
fi
echo "clone HEAD matches tag: $HEAD_COMMIT"

cp -r "$OUTDIR/demos/modules" "$OUTDIR/modules"
{
	echo "url: $URL"
	echo "tag: $TAG"
	echo "commit: $HEAD_COMMIT"
} >"$OUTDIR/s1a-source.txt"
echo "copied demos/modules to $OUTDIR/modules"

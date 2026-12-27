#!/bin/bash
# Spike S1 (ADR-0038): run a command in the pinned LibreOffice container.
#
# Usage: lo-docker.sh WORKDIR -- CMD [ARGS...]
#        lo-docker.sh --build-only
#
# Builds the image once (s1-0038-lo:25.2.7.2) from the Dockerfile in this
# directory, then runs CMD with WORKDIR mounted at /work. The command runs
# as root (LibreOffice refuses to start as a bare uid without a passwd
# entry), so files created under WORKDIR are root-owned.
set -euo pipefail

IMAGE="s1-0038-lo:25.2.7.2"
SPIKE_DIR="$(cd "$(dirname "$0")" && pwd)"

build_image() {
	if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
		docker build -t "$IMAGE" -f "$SPIKE_DIR/Dockerfile" "$SPIKE_DIR"
	else
		echo "image $IMAGE already present, skip build"
	fi
}

if [ "${1:-}" = "--build-only" ]; then
	build_image
	exit 0
fi

if [ "$#" -lt 3 ] || [ "$2" != "--" ]; then
	echo "usage: lo-docker.sh WORKDIR -- CMD [ARGS...]" >&2
	exit 2
fi
WORKDIR="$1"
shift 2
case "$WORKDIR" in
	/*) ;;
	*) WORKDIR="$(pwd)/$WORKDIR" ;;
esac
mkdir -p "$WORKDIR"

build_image
exec docker run --rm --network none -e HOME=/tmp -v "$WORKDIR:/work" -w /work "$IMAGE" "$@"

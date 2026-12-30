#!/usr/bin/env bash
# Runs one heavy command at a time per user on this machine, with at most
# 8 cargo jobs unless CARGO_BUILD_JOBS is already set. See AGENTS.md.
#   tools/heavy.sh cargo test --workspace --all-features
set -euo pipefail
[ "$#" -gt 0 ] || { echo "usage: tools/heavy.sh <command> [args...]" >&2; exit 2; }
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-8}"
# Already inside heavy.sh: the lock is held, so waiting would deadlock.
[ -z "${OOXML_HEAVY:-}" ] || exec "$@"
export OOXML_HEAVY=1
# A wrapper's server (sccache) started by the command would inherit fd 9 and hold the lock; start it first.
if command -v sccache >/dev/null 2>&1; then sccache --start-server >/dev/null 2>&1 || true; fi
# A fixed path, not $TMPDIR: every worktree and sandbox must share it.
lock="/tmp/ooxml-rs-heavy-$(id -u).lock"
exec 9>"$lock"
flock -n 9 || { echo "heavy.sh: waiting for another heavy command" >&2; flock 9; }
# The command inherits fd 9, so the lock lasts as long as it (and its children) run.
exec "$@"

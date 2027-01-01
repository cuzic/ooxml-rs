#!/usr/bin/env bash
# Source-mutant parity (#753 part 2): a fixed-seed sample of 150 cargo-mutants mutants of
# crates/ooxml-xlsx/src/journal/ and sheet_ops/ (test files and #[cfg(test)] excluded), each run
# against `cargo test -p ooxml-xlsx -p ooxml-xlsx-oracles --all-features --tests` (lib, integration
# tests and the ADR-0040 oracle crate; owner 2026-12-30) in PR mode, and in FULL mode if PR mode
# lets it live. The PR/FULL switch is tools/mutation-parity.sh's (part 1). Each result row ends with
# the runner version that produced it: v1 ran `--lib` only, v2 is the test set above.
#
#   tools/mutation-parity-src.sh
#
# Needs cargo-mutants on PATH (`cargo install --locked cargo-mutants`). The mutants are applied to
# a detached worktree under $MP_WORK (never to this checkout); each build and each test run goes
# through tools/heavy.sh on its own, so the lock is not held across mutants. Results are appended
# to $MP_WORK/src-results.tsv, so an interrupted run resumes; delete the file to start over.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$PWD
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-8}" CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_DEV_DEBUG=line-tables-only  # as CI
work="${MP_WORK:-${TMPDIR:-/tmp}/mutation-parity}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$work/target}"
sample=docs/testing/mutation-parity-sample.txt
out=docs/testing/mutation-parity.md
seed=753 n=150
runner=v2 tests=(-p ooxml-xlsx -p ooxml-xlsx-oracles --all-features --tests)
pr_limit="${MP_PR_TIMEOUT:-600}" full_limit="${MP_FULL_TIMEOUT:-1800}"  # seconds per test run
mkdir -p "$work"

# 1. The sample: every mutant cargo-mutants lists, sorted, shuffled with a fixed seed, first 150.
list() {
  cargo mutants --list --json --diff --package ooxml-xlsx \
    -f 'crates/ooxml-xlsx/src/journal/**' -f 'crates/ooxml-xlsx/src/sheet_ops/**' \
    -e 'crates/ooxml-xlsx/src/journal/tests/**' -e 'crates/ooxml-xlsx/src/sheet_ops/*_tests.rs'
}
list >"$work/all.json"
if [ ! -s "$sample" ]; then
  python3 -I - "$work/all.json" "$sample" "$seed" "$n" <<'PY'
import json, random, sys
names = sorted({m["name"] for m in json.load(open(sys.argv[1]))})
random.Random(int(sys.argv[3])).shuffle(names)
open(sys.argv[2], "w").write("\n".join(names[: int(sys.argv[4])]) + "\n")
print(f"{len(names)} mutants listed; sample of {sys.argv[4]} written")
PY
fi

# 2. The mutation tree: a detached worktree of HEAD (the sample and results are only valid for one crates/ tree).
tree="$work/src"
[ -d "$tree" ] || git worktree add -q --detach "$tree" HEAD
tsv="$work/src-results.tsv"
stamp="# crates tree $(git rev-parse HEAD:crates)"  # results stay valid while crates/ is unchanged
if [ -s "$tsv" ] && [ "$(head -1 "$tsv")" != "$stamp" ] && [ -z "${MP_FORCE:-}" ]; then
  echo "$tsv is from another commit ($(head -1 "$tsv")); delete it or set MP_FORCE=1" >&2; exit 1
fi
[ -s "$tsv" ] || echo "$stamp" >"$tsv"
# the whole tree: a proptest failure under a mutant persists its seed (some tests write relative to the cwd)
reset_tree() { git -C "$tree" checkout -q -- . && git -C "$tree" clean -fdq; }
load() { cut -d' ' -f1 /proc/loadavg; }

# One test run: prints "<killed|survived|timeout> <seconds> <load at start>/<load at end> <failed tests|->".
# `cargo test` runs each test binary from its crate directory (the committed proptest-regressions replay),
# with PROPTEST_RNG_SEED fixed: the mutant and the baseline draw the same cases, so a failure is the mutant's.
run() {
  local mode="$1" limit="$2" l0 t0 rc
  local -a env=(env -u OOXML_FULL_ORACLES -u OOXML_J0_CASES -u OOXML_J1_CASES -u OOXML_J2_CASES
                -u OOXML_J2B_CASES -u OOXML_J3_CASES -u OOXML_J3C_CASES -u OOXML_MUTANT
                PROPTEST_RNG_SEED="${MP_PROPTEST_SEED:-1}")  # 753 drew no accepted DynamicFormula in poi.rs (its coverage assert fails)
  [ "$mode" = full ] && env+=(OOXML_FULL_ORACLES=1)
  # the timer starts under the lock: the wait for heavy.sh is not run time
  rc=0
  tools/heavy.sh bash -c 'l0=$(cut -d" " -f1 /proc/loadavg); t0=$SECONDS
    cd "$1" && shift; "$@" >"$OUT" 2>&1; rc=$?
    echo "$rc $((SECONDS - t0)) $l0/$(cut -d" " -f1 /proc/loadavg)"' _ "$tree" \
    "${env[@]}" timeout -k 10 "$limit" cargo test "${tests[@]}" -- --test-threads="${MP_THREADS:-8}" >"$work/run.out" || rc=$?
  read -r rc s l <"$work/run.out"
  case "$rc" in 0) r=survived ;; 124|137) r=timeout ;; *) r=killed ;; esac
  # "<test target>::<test>"; awk reads to the end (head's SIGPIPE would fail the pipe)
  f=$(awk '/^ *Running /{t=$2; if (t == "unittests") t = $NF ~ /ooxml_xlsx_oracles/ ? "oracles" : "lib"
                      else { sub(/^tests\//, "", t); sub(/\.rs$/, "", t) }}
           /^test .* \.\.\. FAILED$/ && n++ < 3 {print t "::" $2}' "$OUT" | paste -sd,)
  echo "$r $s $l ${f:--}"
}
export OUT="$work/last-test.log"

baseline_done() { grep -q $'^#baseline\t' "$tsv"; }
mapfile -t todo <"$sample"
for m in "" "${todo[@]}"; do
  if [ -z "$m" ]; then baseline_done && continue; else cut -f1 "$tsv" | grep -qxF -- "$m" && continue; fi
  # stop between mutants when memory is short (an OOM kill mid-mutant leaves a mutated tree); rerun to resume
  avail=$(awk '/^MemAvailable:/{print int($2 / 1048576)}' /proc/meminfo)
  [ "$avail" -ge "${MP_MIN_MEM_GB:-10}" ] || { echo "paused: ${avail} GB available"; reset_tree; exit 3; }
  reset_tree
  if [ -n "$m" ]; then
    python3 -I - "$work/all.json" "$m" <<'PY' | git -C "$tree" apply -
import json, sys
x = next(x for x in json.load(open(sys.argv[1])) if x["name"] == sys.argv[2])
# cargo-mutants writes "+++ replace ..." as the new-file header; git apply wants the path
print(f"--- a/{x['file']}\n+++ b/{x['file']}\n" + x["diff"].split("\n", 2)[2], end="")
PY
  fi
  t0=$SECONDS
  if ! (cd "$tree" && tools/heavy.sh cargo test "${tests[@]}" --no-run) >"$work/build.log" 2>&1; then
    printf '%s\tunviable\t%s\t-\t-\t-\t-\t-\t-\t-\t-\t%s\n' "$m" "$((SECONDS - t0))" "$runner" >>"$tsv"; echo "$m: unviable"; continue
  fi
  bs=$((SECONDS - t0))
  read -r pr ps pl pt < <(run pr "$pr_limit")
  if [ -z "$m" ]; then
    [ "$pr" = survived ] || { echo "baseline does not pass: $pr (see $OUT)" >&2; exit 1; }
    read -r fr fs fl ft < <(run full "$full_limit")
    [ "$fr" = survived ] || { echo "FULL baseline does not pass: $fr (see $OUT)" >&2; exit 1; }
    printf '#baseline\tok\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t-\t-\t%s\n' "$bs" "$pr" "$ps" "$pl" "$fr" "$fs" "$fl" "$runner" >>"$tsv"
    echo "baseline: build ${bs}s, PR ${ps}s, FULL ${fs}s"; continue
  fi
  if [ "$pr" = survived ]; then read -r fr fs fl ft < <(run full "$full_limit"); else fr=- fs=- fl=- ft=-; fi
  printf '%s\tok\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$m" "$bs" "$pr" "$ps" "$pl" "$fr" "$fs" "$fl" "$pt" "$ft" "$runner" >>"$tsv"
  echo "$(grep -vc '^#' "$tsv")/${#todo[@]} $m: build ${bs}s pr=$pr(${ps}s) full=$fr(${fs}s) load=$pl"
done
reset_tree
python3 -I tools/mutation-parity-src-report.py "$tsv" "$out" "$(cargo mutants --version | cut -d' ' -f2)" \
  "$(python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1]))))' "$work/all.json")" "$(uptime)" "$pr_limit" "$full_limit"

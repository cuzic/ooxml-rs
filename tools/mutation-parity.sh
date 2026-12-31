#!/usr/bin/env bash
# Named-mutant parity: which runtime mutants (`*Mutant` enums, `mutant_hooks::Hook`) do the
# lib test suite and the Journal oracles (crates/ooxml-xlsx-oracles; ADR-0040 D4) kill in PR mode and in FULL mode? (#753, part 1; the PR/FULL switch is #739
# step 7's OOXML_FULL_ORACLES.)
#
#   tools/mutation-parity.sh [--only <Enum::Variant>]... [--out docs/testing/mutation-parity.md]
#
# Build once (opt-level 1, as in CI), list the mutants from the test binary, run PR mode for
# each, and FULL mode for the PR survivors. Every run goes through tools/heavy.sh on its own
# (the lock is not held across the loop). Results are appended to $MP_WORK/results.tsv, so an
# interrupted run resumes; delete the file to start over.
#
# Part 2 (the cargo-mutants sample of journal/ and sheet_ops/) is tools/mutation-parity-src.sh;
# it writes the report from its own heading on, and this script keeps that part.
#
# PR mode = OOXML_FULL_ORACLES unset (the test code takes 1/4 of the OOXML_J*_CASES defaults and skips the
# generator-stream coverage tests, see `full_run()` in crates/ooxml-xlsx-oracles/src/journal/mod.rs). FULL = OOXML_FULL_ORACLES=1.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-8}" CARGO_PROFILE_DEV_OPT_LEVEL=1
work="${MP_WORK:-${TMPDIR:-/tmp}/mutation-parity}"
out=docs/testing/mutation-parity.md
only=()
one=""
while [ $# -gt 0 ]; do
  case "$1" in
    --only) only+=("$2"); shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --one) one="$2"; shift 2 ;;
    *) echo "usage: $0 [--only Enum::Variant]... [--out file]" >&2; exit 2 ;;
  esac
done
# The runner resets proptest-regressions after each mutant; refuse rather than lose uncommitted seeds.
if [ -n "$(git status --porcelain -- crates/ooxml-xlsx/proptest-regressions crates/ooxml-xlsx-oracles/proptest-regressions)" ]; then
  echo "proptest-regressions has uncommitted changes; commit or move them first" >&2; exit 1
fi
mkdir -p "$work"
tsv="$work/results.tsv"
# m5: results are only valid for one commit (plus its uncommitted state); MP_FORCE=1 reuses a file anyway.
stamp="# $(git rev-parse HEAD)$(git diff --quiet HEAD -- crates tools || echo -dirty)"
if [ -s "$tsv" ] && [ "$(head -1 "$tsv")" != "$stamp" ] && [ -z "${MP_FORCE:-}" ]; then
  echo "$tsv is from another commit ($(head -1 "$tsv")); delete it or set MP_FORCE=1" >&2; exit 1
fi
[ -s "$tsv" ] || echo "$stamp" >"$tsv"
limit="${MP_TIMEOUT:-1200}"   # seconds per run; a run that hangs counts as killed

# Two test binaries (ADR-0040 D4): the library's unit tests and the Journal oracles. MP_BIN is
# "<lib bin>:<oracles bin>"; a mutant counts as killed if either binary kills it. The list of
# mutants comes from the library binary (`named_mutant!` lives in the library).
if [ -z "$one" ]; then
  cargo_out=$(tools/heavy.sh cargo test -p ooxml-xlsx -p ooxml-xlsx-oracles --all-features --lib --no-run 2>&1 | tee /dev/stderr)
  lib_bin=$(printf '%s\n' "$cargo_out" | sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))/\1/p' | grep -v oracles | tail -1)
  orc_bin=$(printf '%s\n' "$cargo_out" | grep 'ooxml_xlsx_oracles' | sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))/\1/p' | tail -1)
  [ -x "$lib_bin" ] && [ -x "$orc_bin" ] || { echo "test binaries not found ($lib_bin, $orc_bin)" >&2; exit 1; }
  export MP_BIN="$lib_bin:$orc_bin"
fi
IFS=: read -r bin orc_bin <<<"${MP_BIN:?}"
# Prints "<killed 0|1> <seconds> <load>" for one run (see the helper; it stops at the first kill).
run() {
  local b k=0 sec=0 load=0 s l
  for b in "$bin" "$orc_bin"; do
    read -r k s l < <(python3 -I tools/mutation-parity-run.py "$b" "$1" "${2:-0}" "$limit" "${MP_THREADS:-8}" "$work")
    sec=$((sec + s)); load=$l
    [ "$k" = 0 ] || break
  done
  echo "$k $sec $load"
}

# Runs one mutant (the batches below call this under the lock).
one_mutant() {
  local m="$1"
  read -r pk ps pl < <(run "$m" 1)
  if [ "$pk" = 1 ]; then fk="-"; fs="-"; fl="-"; else read -r fk fs fl < <(run "$m" 0); fi
  # 2 = abnormal exit that is no test failure (m1): an error, not a survivor
  if [ "$pk" = 2 ] || [ "$fk" = 2 ]; then echo "$m: the test binary exited abnormally (pr=$pk full=$fk)" >&2; exit 1; fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$m" "$pk" "$ps" "$pl" "$fk" "$fs" "$fl" >>"$tsv"
  echo "$m pr=$pk(${ps}s) full=$fk(${fs}s) load=$pl"
}
if [ -n "$one" ]; then one_mutant "$one"; exit 0; fi

# The list comes from the binary itself, so it cannot drift from the enums.
mapfile -t all < <("$bin" --ignored --nocapture print_list 2>/dev/null | grep -o 'MUTANT [A-Za-z]*::[A-Za-z0-9]*' | sed 's/^MUTANT //' | sort -u)
echo "${#all[@]} mutants listed"
[ "${#all[@]}" -gt 0 ] || exit 1

base=skipped
if [ -z "${MP_SKIP_BASELINE:-}" ]; then
  base=""
  for b in "$bin" "$orc_bin"; do
    r=$(env -u OOXML_MUTANT tools/heavy.sh "$b" --test-threads="${MP_THREADS:-8}" 2>&1 | tail -3; exit "${PIPESTATUS[0]}") || { echo "baseline fails: $r" >&2; exit 1; }
    base+="$r"$'\n'
  done
fi
echo "baseline: $base"


# The lock is taken per batch of MP_BATCH mutants (default 1: each run on its own, so other
# agents' heavy commands can get in between). A long queue behind other agents makes 1 slow;
# a few at a time is the compromise.
batch="${MP_BATCH:-1}"
pending=()
for m in "${all[@]}"; do
  if [ "${#only[@]}" -gt 0 ]; then
    [[ " ${only[*]} " == *" $m "* ]] || continue
  fi
  cut -f1 "$tsv" | grep -qx "$m" && continue
  pending+=("$m")
done
for ((i = 0; i < ${#pending[@]}; i += batch)); do
  tools/heavy.sh bash -c 'set -e; for m; do "$0" --one "$m"; done' "$0" "${pending[@]:i:batch}"
done

python3 -I - "$tsv" "$out" "$(uptime)" <<'PY'
import sys
PART2 = "# ソースを書き換える変異のパリティ (#753 part 2)"
rows = [l.rstrip("\n").split("\t") for l in open(sys.argv[1]) if l.strip() and not l.startswith("#")]
def yn(k): return {"1": "killed", "0": "survives", "-": "(PR kill implies FULL)"}[k]
o = ["# 名前付き変異のパリティ (#753 part 1)", "",
     "`tools/mutation-parity.sh` の出力。PR = `OOXML_FULL_ORACLES` 未設定 (件数は既定の 1/4、生成器の網羅・kill テストは skip)、FULL = `OOXML_FULL_ORACLES=1` (既定の件数、skip なし)。"
     "PR で殺した変異は FULL でも殺すとみなし、FULL は PR の生き残りにだけ回す。", "",
     "実行終了時の負荷: `%s`" % sys.argv[3], "",
     "| 変異 | PR で殺す | FULL で殺す | PR 秒 | FULL 秒 | 負荷 (1 分) |", "| --- | --- | --- | --- | --- | --- |"]
fk = 0
for m, pk, ps, pl, k, s, l in rows:
    full = pk if k == "-" else k
    fk += full == "1"
    o.append(f"| `{m}` | {yn(pk)} | {yn(k) if k != '-' else yn('1')} | {ps} | {s} | {pl} |")
pk_n = sum(r[1] == "1" for r in rows)
miss = [r[0] for r in rows if r[1] == "0" and r[4] == "1"]
o += ["", f"FULL が殺す: {fk} / {len(rows)}。PR が殺す: {pk_n} / {len(rows)}。", "",
      "## FULL は殺すが PR は取りこぼす変異", ""] + ([f"- `{m}`" for m in miss] or ["なし"]) + [
      "", "## FULL でも生き残る変異 (死んだ変異、等価変異、この道具では測れないもの)", ""]
dead = [m for m, pk, ps, pl, k, s, l in rows if (pk if k == "-" else k) == "0"]
why = {  # checked by hand, 2026-12-28; a survivor not listed here still needs a look
    "Hook::RowVmCellsKept": "この道具では測れない (盲点): 専用テスト (`row_move.rs` の `killed(...)`) が自分で hook を立てるので、`OOXML_MUTANT` 下では skip する。PR でも専用テストを残す。",
    "NarrowMutant::CensusKeepsSpill": "この道具では測れない (盲点): 専用テスト (`narrow.rs` の `with_mutant`) が自分で立てるので skip する。PR でも専用テストを残す。",
    "SaveMutant::R1SkipGroup": "`ledger.rs` が「観測できない (kills == 0)」ことを検査している等価変異。",
    "SaveMutant::RestoreKeepsDirty": "どこからも読まれない死んだ変異 (`Hook::KeepDirty` に置き換わった)。",
}
o += [f"- `{m}`: {why.get(m, '未調査')}" for m in dead] or ["なし"]
# part 2 (tools/mutation-parity-src.sh) owns everything from its heading on: keep it
try:
    tail = open(sys.argv[2]).read().partition(PART2)
except FileNotFoundError:
    tail = ("", "", "")
open(sys.argv[2], "w").write("\n".join(o) + "\n" + ("\n" + tail[1] + tail[2] if tail[1] else ""))
print(f"FULL kills {fk}/{len(rows)}; survivors: {dead}")
PY

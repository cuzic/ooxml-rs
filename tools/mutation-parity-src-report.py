#!/usr/bin/env python3
"""Writes part 2 of docs/testing/mutation-parity.md from tools/mutation-parity-src.sh's results.

usage: mutation-parity-src-report.py <src-results.tsv> <report.md> <cargo-mutants version> <listed> <uptime> <pr limit s> <full limit s>
Replaces the report from the part 2 heading on (part 1 is left as it is)."""
import sys

tsv, out, version, listed, up, pr_limit, full_limit = sys.argv[1:8]
HEAD = "# ソースを書き換える変異のパリティ (#753 part 2)"
rows, base = [], None
for l in open(tsv):
    f = l.rstrip("\n").split("\t")
    if f[0] == "#baseline":
        base = f
    elif not l.startswith("#") and l.strip():
        rows.append(f)  # name, ok|unviable, build s, pr, pr s, pr load, full, full s, full load, pr failed, full failed, runner

# Checked by hand; a row not listed here still needs a look.
why = {
}

viable = [r for r in rows if r[1] == "ok"]
unviable = [r for r in rows if r[1] == "unviable"]
def full(r): return r[3] if r[6] == "-" else r[6]  # a PR kill (or timeout) implies FULL
miss = [r for r in viable if r[3] == "survived" and r[6] in ("killed", "timeout")]
both = [r for r in viable if r[6] == "survived"]
cnt = lambda rs, k, v: sum(r[k] == v for r in rs)
secs = lambda rs, k: sum(int(r[k]) for r in rs if r[k].isdigit())
loads = [float(x) for r in viable for k in (5, 8) if r[k] != "-" for x in r[k].split("/")]

o = [HEAD, "",
     f"`tools/mutation-parity-src.sh` の出力。cargo-mutants {version} が `crates/ooxml-xlsx/src/journal/` と `sheet_ops/` に挙げる変異 "
     f"{listed} 個 (`journal/tests/`、`sheet_ops/*_tests.rs`、`#[cfg(test)]` を除く) を名前で並べ、`random.Random(753)` で並べ替えて先頭 150 個を取った "
     "(`docs/testing/mutation-parity-sample.txt`)。",
     "各変異を当てた木で `cargo test -p ooxml-xlsx -p ooxml-xlsx-oracles --all-features --tests` (CI と同じ opt-level 1、line-tables-only) を PR モード "
     "(`OOXML_FULL_ORACLES` 未設定) で回し、生き残ったものだけ FULL モード (`OOXML_FULL_ORACLES=1`) で回す (runner v2)。"
     "範囲は ooxml-xlsx の lib と `tests/` の統合テスト、ooxml-xlsx-oracles (ADR-0040) の全部 (owner 2026-12-30)。"
     "PR の CI がさらに回す doctest と逆依存のクレート (ooxml-bench、ooxml-robustness、ooxml-xlsx-wasm) は含めない。"
     "runner v1 は ooxml-xlsx の `--lib` だけを、main 取り込み前の木で回した。v1 で殺した変異は上位集合の v2 でも殺すので v1 の結果を残し、"
     "v1 で生き残った・timeout・unviable の変異とベースラインは v2 で測り直した。"
     "main の取り込みで行番号がずれた変異 (150 個中 85 個) は、同じファイル・同じ変異・同じ出現順の変異に名前を付け替えた。"
     "テストバイナリは `cargo test` がクレートのディレクトリで動かし (コミット済みの proptest-regressions が再生される)、"
     "`PROPTEST_RNG_SEED=1` で proptest の乱数を固定する (753 では `poi.rs` の網羅の assert が変異なしで落ちた)。変異なしのベースラインも同じ種で通るので、落ちたテストは変異が落としたもの。"
     "CI は種を固定しないので、ここで生き残った変異が CI の別の種で殺されることはある (逆も)。"
     f"制限時間は v2 で PR {pr_limit} 秒、FULL {full_limit} 秒 (v1 は 300 秒と 900 秒。`heavy.sh` の順番待ちを含まない)。timeout はテストが止まらないことを CI が検出するので「殺した」側に数える。"
     "ビルドが通らない変異は unviable (コンパイラが殺した) として結果から外す。", "",
     f"実行終了時の負荷: `{up}`", ""]
if base:
    o += [f"ベースライン (変異なし): ビルド {base[2]} 秒、PR {base[4]} 秒 ({base[3]})、FULL {base[7]} 秒 ({base[6]})。", ""]
o += [f"- 標本 {len(rows)} 個: ビルドできた {len(viable)}、unviable {len(unviable)}。",
      f"- PR: killed {cnt(viable, 3, 'killed')}、timeout {cnt(viable, 3, 'timeout')}、survived {cnt(viable, 3, 'survived')}。",
      f"- FULL (PR の生き残りだけ): killed {cnt(viable, 6, 'killed')}、timeout {cnt(viable, 6, 'timeout')}、survived {cnt(viable, 6, 'survived')}。",
      f"- **取りこぼし (FULL が殺し PR が殺さない): {len(miss)} 件**。両方で生き残った: {len(both)} 件。",
      f"- 時間 (順番待ちを除く): ビルド {secs(rows, 2)} 秒、PR {secs(viable, 4)} 秒、FULL {secs(viable, 7)} 秒。"
      + (f"負荷平均 (1 分、各回の開始と終了) は {min(loads):.2f} から {max(loads):.2f}。" if loads else ""), "",
      "## 取りこぼし (FULL は殺すが PR は殺さない)", ""]
o += [f"- `{r[0]}` (FULL で落ちたテスト: `{r[10]}`): {why.get(r[0], '未調査')}" for r in miss] or ["なし"]
integ = [r for r in viable if r[11] == "v2" and r[3] == "killed"
         and not any(t.startswith(("lib::", "oracles::")) for t in r[9].split(","))]
o += ["", "## 統合テスト (`tests/`) だけが殺した変異 (runner v2、PR モード)", "",
      "lib のテストは落ちず、`tests/` の統合テストが落ちた変異。v1 (`--lib` だけ) では生き残った側に入る。"
      "`cargo test` は lib、統合テスト、ooxml-xlsx-oracles の順に回し、最初に落ちたテストバイナリで止まるので、oracles でも殺せたかは見ていない。落ちたテストは最大 3 件まで。", ""]
o += [f"- `{r[0]}` (`{r[9]}`)" for r in integ] or ["なし"]
o += ["", "## 両方で生き残った変異 (テストの穴、または等価変異)", ""]
o += [f"- `{r[0]}`" + (f": {why[r[0]]}" if r[0] in why else "") for r in both] or ["なし"]
o += ["", "## 変異ごとの結果", "",
      "負荷は 1 分の負荷平均で、テスト実行の開始/終了。FULL の `-` は PR で殺したので回していないもの。", "",
      "| 変異 | PR | FULL | ビルド秒 | PR 秒 | FULL 秒 | 負荷 PR | 負荷 FULL | runner |", "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"]
for r in sorted(rows):
    if r[1] == "unviable":
        o.append(f"| `{r[0]}` | unviable | unviable | {r[2]} | - | - | - | - | {r[11]} |")
    else:
        o.append(f"| `{r[0]}` | {r[3]} | {full(r) if r[6] == '-' else r[6]}{' (PR から)' if r[6] == '-' else ''} | {r[2]} | {r[4]} | {r[7]} | {r[5]} | {r[8]} | {r[11]} |")

try:
    head = open(out).read().partition(HEAD)[0].rstrip("\n")
except FileNotFoundError:
    head = ""
open(out, "w").write((head + "\n\n" if head else "") + "\n".join(o) + "\n")
print(f"{len(rows)} rows; missed {len(miss)}; both survive {len(both)}; unviable {len(unviable)}")

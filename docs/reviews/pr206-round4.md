# PR #206 レビュー（Opus, round 4）

対象: impl/xlsx-ej-j1b @ 8c9bc67d5e736c651522064b80fe4e19121ba321（f4c93a65 以降: `2f00424b` main 取り込み（#218）、`dcaaa79c` M1、`8c9bc67d` clippy 用の型別名）

## 結論（先に）
round 3 の M1 は挙動で解消を確かめた。style seed は、sequential 側でその呼び出しの前に作った plan の report が
「セルが存在し、内容・style・ノードとも今のまま」と言う target を除いて記録される。Journal の R1 判定（`accept_decided`）や
`style_seqs` は読まない。依頼された変種（変えてから戻す、style の後に値を書く、no-op → 変更 → 戻す → 消す）は両側とも oracle を通った。
#218 の `add_table` の扱いも妥当。Blocker/Major は無い。**converged: yes**。

## 前ラウンドの解消状況
- M1（R1 skip された style 呼び出しを seed に数える）: 解消。`fixed_63`（round 3 の再現手順）が通り、Journal は B1 の `<v>` を残し flag を立てない。
  `SideRecord::style_targets` の doc comment と ADR の J1b note も「セルを変えた呼び出し」に直った。

## 「変えた」の判定と循環
`plan_targets` は sequential 側の Workbook で plan を作り、`TargetReport` の `exists && state_same && node_same` を「変えない」とする。
読むのは sequential の状態だけで、Journal の op リストや R1 の結論は読まない。ただし `state_same` は R1 (c) と同じ
`content_style_same` の出力なので、判定の実装は製品と共有している（m1）。実害は小さい: その関数が「同じ」と誤れば
Journal は呼び出しを skip し、sequential は適用するので、両側のセル状態の比較で落ちる。style 呼び出しは単一セルなので、
R1 の「呼び出し単位」と oracle の「target 単位」の差も出ない（hand-off の新 master は `state_same: false`）。

## プローブ（コミットしない。`saved.rs` に一時的に足した。`styled_row_workbook()`: `B1 = CELL("color",A2)`、行 2 は `s="1"`）
- `StyleIndex(2)` → `StyleIndex(1)`（A2 は Base に無く、存在が差分）: 両側 B1 を strip、Journal も flag。通る。
- `StyleIndex(2)` → `num(A2,5)`（style の後に値の書き込み）: 両側 strip。通る。
- `num` → `StyleIndex(2)` → `StyleIndex(1)` → `ClearValue`: 2 つの style 呼び出しはセルを変えたので seed、A2 は Base に無いので差分。両側 strip、flag。通る。
- `num` → `StyleIndex(1)`（no-op、seed にならない）→ `StyleIndex(2)` → `StyleIndex(1)` → `ClearValue`: 同上。通る。
- `StyleIndex(2)` → `num` → `ClearValue`（空で `s="2"` が残る）: 両側 strip。通る。
- 変えてから戻す（既存セル、正味で差分なし）は round 3 で確認済み。今回の filter はその経路を変えない（seed は Base との差分も要る）。

## #218 の `add_table`
`barrier_cells` が `Table::write_candidates`（書く候補の上位集合）を targets にし、`unwritten_strip` を new table で立てる。
製品の `plan_cell_writes` は `new_table` で必ず `needs_calc` になるので合っている。上位集合は記録を緩める方向（targets・content_written が広い）で、
Journal の誤りを見逃す方向ではない。regression 行（`Barrier(Table { kind: 0, r: 3 })`）が 1 行増えた。

## Findings

### m1（Minor）: 「セルを変えた」の判定が製品の planner（`content_style_same`）を共有している
- 根拠: `tests/mod.rs` の `plan_targets` の `unchanged`。round 3 の修正案は sequential の呼び出し前後の状態の比較だった。上のとおり、
  現状の入力では誤りは両側のセル比較で捕まるので Major ではない。
- 修正案: follow-up で、`holds` と同じく sequential の呼び出し前後に target の §4.4 状態（存在、`s`、内容）を読んで比べる形にする。

### n1（nit）: `plan_targets` の doc comment が `type Planned` に付いている
- 根拠: `tests/mod.rs:185-190`。型別名の 1 行が既存の doc の後ろに続き、`fn plan_targets` 自体には doc が無い。
- 修正案: 型別名を doc の前へ移す。

## 実行
- journal の lib テスト（`--all-features`）: 221 ok / 6 ignored。
- `OOXML_J0_CASES=1000` の oracle1: 4 ok（281 s）。`git status` は空（regression 行は増えていない）。
- `cargo clippy -p ooxml-xlsx --all-targets --all-features -- -D warnings`: 警告なし。
- CI（head 8c9bc67d）: Rust 1.99 job（test・clippy・codegen --check）を含め全緑。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

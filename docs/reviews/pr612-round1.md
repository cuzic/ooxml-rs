# PR #612 レビュー（Opus, round 1）

対象: perf/xlsx-rows-dependents @ f4c737df557e6cd6d235f3ec0f6f387349342be2

## 結論（先に）
`dependents_of_seeds_in` の seed 重複検査を線形探索から census id 上の `Vec<bool>` に替えた変更は、旧実装と要素・順序とも同じ list を返す。
id は `Census::push` が振る内部の連番（`cells.len()`）で入力ファイル由来ではなく、`Vec<bool>` の大きさは walk が既に毎回確保している
`seen`（`graph.rs` の `vec![false; census.cells.len()]`）と同じなので、新しい巨大確保の経路はない。converged: yes（Blocker/Major 0）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- **同一性**: 旧条件は「生きている ∧ walk の list に無い ∧ 先に push していない」（`d.formulas` は push で伸びるので後二つは一つの `contains`）。
  新実装は walk の formula に先に印を付け、seed は `census.get(fid).is_some()` で短絡した後に `mem::replace` で印を見て付ける。条件も
  push の順序も同じ。walk は seed ループの前に終わっており、後から同じ id を足す経路はない（`d.results` も同じ分岐の中で push）。
- **添字の範囲**: walk の formula は `Graph::dependents` が `census.get(f).is_some()` で絞った生きている id（`< cells.len()`）。
  seed は短絡で生きている id だけが `found[fid]` に届く。census は縮まない（`remove` は `None` にするだけ）。範囲外になる入力は
  旧実装でも後段の `expect("alive")` で panic する不変条件違反で、挙動の差はない。
- **巨大確保**: id は内部の連番で、確保は census の長さ（これまでに push した formula 数）に比例。walk の `seen` と同じ大きさで、
  巨大な id を入力から作る経路はない。
- **計時**: `tick`/`prof` は既存のもので、非テストでは `Tick` が unit struct、`prof` は本体が `#[cfg(test)]`。ライブラリに
  `Instant::now`/`SystemTime::now` は増えていない（`wasm_guard` も通過）。`VERIFY_SEED_DEDUP` は `#[cfg(test)]`。
- **手元**: `cargo test -p ooxml-xlsx --all-features`（lib 1210 passed、他も全通過）、
  `cargo clippy -p ooxml-xlsx --all-targets --all-features -- -D warnings` 警告なし。
- **手書き変異**（`--lib -- seed_dedup sheet_ops structural`、verify on）:
  - Y: `found` の大きさを `cells.len() - 1` に → 101 件 FAILED（index out of bounds）。killed。
  - X: seed を id 順に並べてから足す → `seed_dedup` が FAILED（`[1, 4]` != `[4, 1]`）。killed。
  - Z: seed ループから `census.get(fid).is_some()` の短絡を外す → 全通過（survived。n2）。
- 他の open PR（#497 docx、#196 ADR）とファイルの重なりなし。

## Findings
### n1（nit）: seed が無い呼び出しでも census 長の `Vec<bool>` を確保する
- 根拠: `compute_dependents`（セル書き込みごと、`edit.rs` の dependents (union)）や `structural_hit_cells` 系は `fids` が空。
  新コードは毎回 `vec![false; census.cells.len()]` を確保する。walk 自身も同じ大きさの `seen` を確保しているので計算量は変わらず、
  `alloc_zeroed` なので実害は小さい。
- 修正案: `if !fids.is_empty()` の中で確保する（または不要なら現状のままでよい）。

### n2（nit）: 死んだ seed を渡すテストが無い（既存の穴）
- 根拠: 変異 Z が生き残る。死んだ id が `fids` に入ると `expect("alive")` で panic するはずだが、どのテストも死んだ seed を渡さない。
  現在の呼び出し元（`plan_formulas`、`invalidate`）は生きている id しか渡さないので、挙動は正しい。この PR 以前からの穴。
- 修正案: `seed_dedup.rs` に、`census.remove` 済みの id を seed に混ぜても list に入らないケースを 1 つ足す（任意）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）

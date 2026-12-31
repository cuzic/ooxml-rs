# PR #882 レビュー（Opus, round 3）

対象: impl/opx-m3-hyperlinks @ 1d3a7dec（diff 737f34ea..1d3a7dec）

## 結論（先に）
B1-r2 の前提は誤りだった。`CellRef::formula()`（`worksheet.rs` L128–131）は `<f>` があれば `t` に関係なく `Some` を返す。
round 2 が読んだ `t` の判定は隣の `ordinary_formula()` のもので、共有数式のセルは round 2 の時点でも守られていた。
新しい判定（`<f>` 要素の有無）はこれと同じ意味で、共有 master・member、配列 anchor、dataTable、動的配列 anchor（`cm` 付きでも `<f>` を持つ）を
すべて「空でない」とする。m1 は、作者の結論（「空の結果セルは埋められ、native も受け付ける」）が誤り。ただし実際の挙動は安全側の拒否で、
配列・spill も metadata も壊さない。converged: yes。

## 前ラウンドの解消状況
- B1-r2: 不具合は無かった（round 2 の読み違い）。`<f>` の判定に変えたのは無害で、新テスト `shared_and_array_formula_cells_are_not_filled`
  が master・member・array anchor の数式と保存後の `<f>` を確かめる。
- m1: 挙動は安全。結論の文と § 10 は下の m1-r3。
- n1: 直った（`"#"` と `"#Sheet 2!A1"` は `InvalidInputError`、byte-identical のテストあり、§ 10 に行あり）。

## Findings

### m1-r3（Minor）: 空の配列・spill 結果セルへのリンクは「埋めて受け付ける」のではなく `ArrayResultCell` で拒否される
- 根拠: 結果セル（例: テストの fixture の D2。`<c>` が無い）は `<f>` も値も無いので「空」となり、`fill` の text が入る。
  text は `set_hyperlink_inner`（`hyperlink.rs`）→ `plan_cell_write` → `plan_writes` を通り、`edit.rs` L1089–1095 の
  `census.result_anchor` の検査で `Error::ArrayResultCell` になる（`result_anchor` は static 配列の `result_range` と `dynamic` の `range`
  の両方を見る。`census.rs` L188–194）。`multi_op_call` で巻き戻るので出力は変わらず、配列・spill と `cm`/metadata も壊れない。
  コミットメッセージの「the native accepts it」は誤りで、upstream（値を書いてリンクを付ける）との差になる。
  ADR § 10 L622 の汎用行（`ArrayResultCell` は harness で fail）が覆うので文書は足りているが、この経路のテストが無い。
- 修正案: 既存の fixture で `set_hyperlink(D2)` が `ArrayResultCell` を返し `to_bytes` が変わらないテストを 1 つ足す（follow-up でよい）。

## 確認したこと（問題なし）
- `formula()` は `view.cell_formula().map(text)` で、`t` を見ない。新判定は `formula().is_some()` と等価で、どちらに書いても B1 系の穴は無い。
- 配列 anchor（`<v>` 無し）は今回「空でない」になり、text を書かずリンクだけ付く（upstream と同じ。round 2 の m1 の anchor 側が直った）。
- CI（`gh pr checks 882`）はレビュー時点で pending（Rust・Python とも）。マージ前に緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

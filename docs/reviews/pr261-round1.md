# PR #261 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j2a @ ead743e2958e0c532ca094bf66ec65f059426616

## 結論（先に）
converged: no。ベクトル・新しい id・replay・拒否・fault 回復はプローブでも崩れなかった。ただし carried mark が
**内容の seed しか運ばない**ため、style-sensitive なブックで epoch 0 のスタイル書き込みの style seed が構造操作で消える。
その結果、save に古い `CELL("format",…)` のキャッシュが残り、逐次側はそれを strip している（Major 1）。
ほかは Minor 1 件。

## 前ラウンドの解消状況
（round 1 なので無し）

## 確かめて問題がなかったこと（手元のプローブ。コミットしていない）
- Pair（逐次と Journal）の proptest 400 ケース、`Sa`/`Sb` の 2 シート（シート間の式、`MATCH(…,Sb!A:A)`、`SUM(C1:C9)`、
  共有でない式の列）。混ぜた操作: 数値と式の書き込み（Base 値への書き戻しを含む）、両軸・両シートの insert/delete、
  merge（id で固定した範囲）、生の座標を持つ barrier（`AddRowBreak`、`FreezePanes`）、save、rebuild。毎ステップで
  P(逐次) == P(shadow)、拒否は `Pair::step` の不変チェック、rebuild でベクトル・carried・shadow のバイトが一致、
  save の出力は開き直せて P(逐次) と一致した（キャッシュとフラグは P の外。J2b の範囲）。
- 移動したセルへの Base 値の書き戻し（`C1=9`、`insert_rows(0,1)`、`C2=5`、`C2=9`）: restore のあとも
  carried mark で changed set（`dimension`、C7）に残る（§4.4）。
- 拒否（`ShiftOffSheet`、`ArrayFormulaSplit`、count 0、範囲外、存在しないシート）では、ログ・ベクトル・キー索引・
  shadow・カウンタが変わらない（PR のテストで確認。`dying_formula_changed` の読み取りが拒否の前に走っても fp は同じ）。
- `recover` と `save` の失敗経路は `mark_maps` から replay する。`mark_maps` は save の最後（失敗しない部分）でだけ
  入れ替わる。replay はログに残った `fresh` を使い、カウンタからは引かない。
- `oracle1.rs` と `allowed.rs` に足した腕は、生成器が構造操作を出さない現状では到達しない。`index_of_key` は、
  恒等ベクトルのもとで以前と同じ答えを返す。既存のオラクルは弱まっていない。

## Findings

### M1（Major）: carried mark が style seed を運ばない。構造操作をまたぐと、style-sensitive な依存先の古いキャッシュが save に残る
- 根拠: `Carry` が持つのは `content_seq` と `base_formula` だけで、`calc_inputs`（`commit.rs`）は
  `style_seeds` を `tracked` の `style_seqs` からしか作らない。`close_epoch` が `tracked` を空にすると、
  epoch 0 のスタイル書き込みの seed が消える。§7.1 R3 では、seed は内容が変わったセル「plus the style-only changed
  cells when the workbook is style-sensitive」で、changed set は carried mark を含む（§4.4）。
  プローブ: `normalized::sensitive_workbook()`（`E1 = CELL("format",A1)`、キャッシュ `"G"`）に
  `c1("A1", Font(bold))` → `insert_rows(0, 50, 1)`（E1 が読むセルは動かない）→ `save()`。
  `calc_inputs().style_seeds` は insert の前が `[(0, A1, 1)]`、後が `[]`。Journal の出力では E1 の値が `"G"` のまま残る。
  逐次側（同じ 2 操作を `StripDependentCaches` で実行）は E1 が空。値が古いままの黙った誤りで、oracle 1 (iv) の
  「読んでいるセルが内容で違う（style-sensitive ならスタイルの違いも数える）ならキャッシュを残さない」に反する。
  J2b の `StructuralCalc` では埋まらない（この insert の ADR-0018 §3.7 の strip 集合に E1 は入らない）。
- 修正案: `Carry` に style seed（`style_seqs`。少なくとも最後の seq）を持たせ、`close_epoch` で引き継ぐ。
  `calc_inputs` で carried セルからも `style_seeds` を出す。上のケースを固定テストにし、
  「close で style seed を落とす」変異で落ちることを確かめる。

### m1（Minor）: テスト用の `changed_cells()` と `journal_record().changed` が carried mark を含まない
- 根拠: `mod.rs` の `changed_cells` は `tracked` の `differs` だけを返す。`journal_record` の `rec.changed` は、
  predicates の局所性チェック（`predicates.rs` L738 付近）に使われる。J2b で oracle 1 に構造操作が入ると、
  carried だけのセル（restore 済み）が「changed でないのに Base と違う」と誤って報告される（安全側の偽陽性。
  今は生成器が構造操作を出さないので表に出ない）。
- 修正案: `changed_cells` に carried のキーを足す。J2h/J2b のハーネスと合わせる場合は、その旨を PR 本文に書く。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）

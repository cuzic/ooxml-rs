# PR #546 レビュー（Opus, round 1）

対象: perf/xlsx-ej-rebase-c6h @ a823555d2950b8b021b2d5ab6bf7e9b6c8533be0

## 結論（先に）
「コメント系の簿記は毎回の rebase でリセットされる」という主張は、コードでも挙動でも確認できた。
`comment_guids`/`comment_guids_scanned`/`vml_block_high`/`ObjectState`（`known_shapes`、`scanned_note_shapes`、
`shape_high_water`、media index）は fresh open の既定値に戻り、part 名と rId の割り当ては core の rebase がクリアする。
census、registries、graph、indexes、`SheetContext` はコメント関連の part を読まない。
`state_diff` はこれらのフィールドをすべて厳密に比較している。どのプローブでも、Reopen とのバイト差も
white-box 差も出なかった。converged: yes（Minor 1、nit 1）。

## 前ラウンドの解消状況
初回ラウンドのため該当なし。

## プローブ（コミットしていない。いずれも Rebase の出力が全ステップで Reopen とバイト一致し、各保存後の `check_out`（white-box と oracle 13 の compare）も通過）
- 2 シートで交互に（11 保存、11 rebase）: s0 にノート追加、s1 にノート追加、s0 に 2 件目、s0 のノートを全削除（VML part が消える）、s1、
  s0 に再追加（idmap block と part 名を再利用）、s1 を全削除、両シートを 1 回の保存で、ノート文の差し替えと s0 への `insert_rows`、
  移動したアンカーの削除、追加。最終的に vmlDrawing1 は idmap 1 / `_x0000_s1025`、vmlDrawing2 は 2 / `_x0000_s2049` で、Reopen と同一。
- 同じ VML にフォームコントロール（チェックボックス `_x0000_s1100`）がある Base（6 保存、6 rebase）: ノート追加、文言変更、
  ノート全削除（チェックボックスは残る）、再追加、別シートにノート。
- ヘッダー/フッターの VML（`legacyDrawingHF` → 2 つ目の `vmlDrawing` rel、idmap 5）（5 保存、5 rebase）: HF の VML part も保証対象になる。
  それを読む派生状態は無く、出力も一致した。
- 2 シートで共有した VML: 両 policy とも `PartNotEditable`（"part ownership is ambiguous"）で同じく拒否された。
- スレッドコメント付きの Base（6 保存、6 rebase）: ノート、別シートへのノート、`RemoveCommentThread`、同じセルへのノート、削除、追加。
- 名前の付いた変異 3 つと C6g の any-sheet-rels 変異: すべて kill される。`RebaseKeepsCommentState` は `state_diff` の
  "comment guids" / "object bookkeeping" で検出される。
- 他の open PR との干渉: `rebase.rs`、`journal/rebase.rs`、`journal/tests/rebase.rs`、`state_diff.rs` に触る PR は無い。

## Findings

### m1（Minor）: `comment_parts` は relationship の型だけで part を保証し、part の content type を確かめていない
- 根拠: `comment_parts`（`crates/ooxml-xlsx/src/rebase.rs`）は、ワークシートの `comments`/`vmlDrawing`/`threadedComment`
  relationship（とワークブックの `person` relationship）が指す part を、その part が何であっても保証する。
  プローブとして、`table_base()` のシート rels に `comments` → `../tables/table1.xml`（rId90）と
  `threadedComment` → `../drawings/drawing1.xml`（rId91）を足した入力を作った。すると `SetTableStyle`、`SetTableFilterButton`、
  ヘッダーセルの書き換え、画像の追加の 4 保存が rebase された。C6h 以前と、PR 本文の規則（「Drawings, tables ... stay unvouched」）では、
  これらは reopen に落ちるはず。今日は apply ステップが `SheetContext` を保守し、`table_*`/`objects` もリセットされるので、
  出力と white-box 状態は Reopen と一致する（誤りは観測されなかった）。ただ、規則の安全性が「派生状態がそこを読まない」ことではなく、
  たまたま両側に成り立っている性質に依存している。（敵対的な、または壊れた）第三者ファイルは信頼しない入力である。
- 修正案: 名前を挙げた part を、期待する content type（comments、`application/vnd.openxmlformats-officedocument.vmlDrawing`、
  threadedComments、person）のときだけ保証する。上記の別名付けを入れた入力が reopen に落ちることをテストで固定する。

### n1（nit）: 変異フック `VOUCH_EVERY_VML_DRAWING` の名前と、ルールテストの doc コメント
- 根拠: このフックは `xl/drawings/` と `xl/tables/` のすべてを保証するので、名前の "VML" は合っていない。また
  `comment_parts_are_vouched_and_other_object_parts_are_not` の doc とコメント（"a drawing's image: not vouched for"）に反し、
  テストが確かめているのはテーブルだけ。drawings の半分を kill しているのは C6f の `VOUCH_EVERY_DRAWING` テストである。
- 修正案: `VOUCH_EVERY_OBJECT_PART` に改名し、コメントを直すか、画像だけの保存も assert する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

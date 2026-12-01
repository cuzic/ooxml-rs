# PR #216 レビュー（Opus, round 3）

対象: impl/xlsx-ej-j1e @ f43b38954042e1f649011f94431b8f211eabe881

## 結論（先に）
round 2 の M1（row/col/バリア op の正しい出力を oracle 4 が拒否する）と m1（strip の許可が広い・cache の追加が通る）は、PR の head 上では挙動として直っている。
しかし (1) main（#218 の J1c2 バリア op）を取り込むと `expected()` の `BarrierCall` の match が網羅的でなくなりコンパイルできない（CI の test ジョブもこのエラーで赤）。
(2) F に入ったバリア op が後続の書き込みを拒否させるのを variant 2 の生成器が知らず、oracle 11 が正しい出力で落ちる（2000 ケースで再現、CI の 256 ケースでも 8 回中 1 回）。
(3) `cols`・`conditionalFormatting`・`dataValidations` の行が `Subtree` で、op が触っていない Base の要素の書き換え・削除が通る。converged: no。

## 前ラウンドの解消状況
- M1: PR の head では解消。`locality_accepts_row_column_and_barrier_ops` の 15 ケースは green。row 2 の高さ op の出力で、行 3 の属性と行 2 のセルを書き換えたものは落ちる。
  ただし main との合流後は M1（新）のとおりコンパイルできず、#218 の op（sparkline、note、image、table、break、pane、view、protection）は `expected()` にも生成器（`barrier_op` は `kind % 11` で #199 の 11 種だけ）にも無い。PR 本文はこれらを除外すると書いていない。
- m1: 解消。strip は seeds の依存（`wb.dependents`）と named セルに絞られた。D3 書き込みでの A5 の strip、`merge("E1:F1")` での A5 の strip、`merge_clearing("B2:C3")` での A5 と C1（どちらも依存ではない）の strip は、どれも「許可外のバイト差」で落ちる。cache の追加と cache 値の変更も落ちる（固定テストどおり）。

## 確認したこと
- journal テスト（release）: PR の範囲のテストはすべて green。`barrier::mutant_replay_canonical_range_is_killed` が release で落ちるが、PR が触っていない `barrier.rs`（#199）の話なので、ここでは指摘にしない。
- 厳しすぎないか: `OOXML_J1_CASES=2000` で row/col/バリア op を含む正しい出力の大半は通る。落ちたのは M2 の生成器の問題だけ。
- 緩すぎないか（Journal の出力を手で書き換えて `locality` に渡す）。round 1 と round 2 の書き換えはすべて落ちる。新しく試したもの:

| op | 書き換え | 結果 |
| --- | --- | --- |
| `merge("E1:F1")` | `mergeCells` に無関係な属性、`count` を 7 に、余分な `mergeCell`、新しい `mergeCell` の ref を変える | すべて通る |
| `cf("A1:A3")` | 属性を足す、`sqref`・`formula` を変える、余分なブロック | すべて通る |
| `cf("E1:E2")`（Base に `A1:A3` の CF がある） | **Base の** `A1:A3` ブロックの `sqref` を書き換える | **通る** |
| `validation("A1:A3")` | 属性を足す、`sqref` を変える、余分な `dataValidation` | すべて通る |
| `remove_validation("C1:C2")`（Base に `A1:A3` の DV がある） | 触っていない **Base の** `A1:A3` の DV を書き換える | **通る** |
| `link("E1", Url)` | rel の Target を変える、`hyperlink` の ref を変える、余分な `hyperlink` | すべて通る |
| `Cols { 4..=4, Width }` | 触っていない **Base の** B 列の width を変える／B 列の `col` を消す、E 列の width を変える、余分な `col` | すべて通る |
| `merge("E1:F1")`（cols op なし） | B 列の width を変える | 落ちる |

  op が作った新しい要素の中身の誤り（ref や Target）は oracle 1（J1b）の守備範囲で、ADR-0014 の行も `Create` の粒度なので指摘にしない。
  Base の要素を書き換え・削除しても通る点は局所性の穴なので M3 にする。

## Findings

### M1（Major）: main（#218）と合流するとコンパイルできない。#218 のバリア op は oracle 4/11 の対象外で、そのことがどこにも書かれていない
- 根拠: クローンで `origin/main` を merge すると、テキストの衝突は無いが `allowed.rs:242` の `match call` が `error[E0004]: non-exhaustive patterns: AddSparklines, AddNote, SetNoteText and 25 more`。
  PR の CI（run 46583543956 の `test, clippy, codegen --check`）も同じエラーで fail。`barrier_op` は `kind % 11` で #199 の 11 種しか出さない。
- 修正案: main を取り込み、#218 の op を (a) `expected()` で扱う（ADR-0014 の行、`tests/allowed_diff.rs` の `PANES`/`VIEW_ATTRS`/`BREAKS`/`PROTECT_*` など）か、(b) `_ =>` で oracle 4 のテストを止め（`panic!("oracle 4 does not cover {call:?}")` など）、生成器からも外して PR 本文と ADR の note に follow-up として名前を挙げて書く。

### M2（Major）: variant 2 の前置書き込みが、F の先行バリア op で拒否されるようになったセルにも入り、oracle 11 が正しい出力で落ちる（CI でも不定期に落ちる）
- 根拠: `OOXML_J1_CASES=2000` で失敗。縮小後のケースは `f: [Barrier(MergeClearing "B2:C3"), Write([D2=0, C2=0])]`、variant 2。
  L 側は `Pre(D2="pre")` と `Pre(C2="pre")` を書いてから `write_cells` に進むが、C2 は先行の merge で隠れたセルなのでバッチ全体が拒否され、D2 が `"pre"` のまま残る。F 側の D2 は Base の `"il"` なので P が一致しない。
  ガードの `case.fx.refuses(a1)` は fixture の静的な拒否しか見ない（`history.rs` の `plan`、Single と Write の両方）。
  既定の 256 ケースを 8 回回すと 1 回落ちた（proptest のシードはランダム。落ちると regression ファイルに書かれ、その後は常に落ちる）。
  別の 2000 ケースの実行で、`SetHyperlink` の後にノイズが来る形の失敗も 1 回見えたが、再現できなかった。
- 修正案: `plan` で、F の先行 op が merge/merge_clearing ならその範囲の非アンカーのセル（と、既に `touched` として計算しているセル）を動的な拒否集合に入れ、前置書き込みのガードに使う。縮小したケースは固定ケースにする。

### M3（Major）: `cols`・`conditionalFormatting`・`dataValidations`（remove）の行が `Subtree` なので、op が触っていない Base の要素の書き換えや削除が oracle 4 を通る
- 根拠: 上の表の太字の 3 行。B 列（Base、どの op も触っていない）の `col` を消した出力が `Ok`。CF を 1 つ足しただけの出力で、Base の別のブロックの `sqref` を書き換えても `Ok`。
  §9.1 は「ADR-0014 §2 のデータ表の行」の和だと言っている。その行は `tests/allowed_diff.rs` にあり、もっと細かい（`COLUMNS` は `cols/col` を `Create` と特定属性の `EditAttrs` だけ、つまり削除はできない。`ADD_CF` は `conditionalFormatting` の `Create` だけで、priority の変更は `ADD_CF_FIRST` だけ）。
  oracle 1（J1b）が入るまでは、Base に対する局所性を検査するのは oracle 4 だけなので、列の範囲を分ける処理で隣の列を落とすようなバグは検出されない。
- 修正案: `expected()` の行を `allowed_diff.rs` の ADR-0014 の定数から組み立てる（共有モジュールに移す）。`Subtree` は op 種ごとの `Create`/`Remove`/`EditAttrs` に置き換える。
  上の 3 つのプローブ（Base の `col` の削除、Base の CF ブロックの書き換え、remove の後に Base の DV を書き換え）を `locality(..).is_err()` の固定ケースにする。

## 判定
converged: no（Blocker 0 / Major 3 / Minor 0 / nit 0）

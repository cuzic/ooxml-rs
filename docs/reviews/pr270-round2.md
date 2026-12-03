# PR #270 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j2e @ d6bf0c71d6b2715e9e039d16edf4a2d2f3fd247a

## 結論（先に）
round 1 以降の差分は main の取り込み 8 回（手書きの衝突解消なし）と、oracle 13 の第 2 セッションで sheet op を走らせる
テストのみのコミット 1 つ。Blocker/Major は無し。sheet 名・順序が古いままの変異は oracle 13 で落ちる。
PR #285（J3a）との合成は衝突なしで、journal テストも全部通った。残りは Minor 2 件。converged: yes。

## 前ラウンドの解消状況
round 1 の m1〜m4、n1、n2 は Minor/nit で、今回の範囲（main の取り込みと d6bf0c71）では触っていない。follow-up のまま。

## 確認したこと（findings ではない）
- **マージ**: 3610e6e3..d6bf0c71 の first-parent マージ 8 個は、`git show --remerge-diff` がすべて空。
- **引き方**: `resolve` は live の sheet 一覧から一度だけ引き、同じ `OpInput` を両側に渡す。L2 の前後の `compare` は
  `__index_fingerprint` で sheet の名前・part・種類・順序を比べる。拒否は sheet step も `{e:?}` の文字列全体で比べる。
- **手書きの変異**（`save` の reopen 直後に live 側だけへ入れた。proptest 各 256 件 + 固定ケース + coverage テスト）:

  | 変異 | 結果 |
  | --- | --- |
  | 名前が保存前の Base のまま | 3 テストが落ちる（fingerprint） |
  | 同上、fingerprint 比較を無効化 | 3 テストが落ちる（`Add` の `DuplicateSheetName` の食い違い） |
  | 末尾 2 sheet の順序が逆 | 3 テストが落ちる（used range。fingerprint 無効でも落ちる） |
  | `removed_sheet_ids` を保存後も持ち越す（古い sheetId） | 2 回の実行で 1 回だけ落ちた（m5） |
  | Journal の `sheets`（`SheetId` の列）を逆順にする | 生き残る（m6） |

- **no-op の割合**（coverage テスト、決定的 runner、120 ケース、sheet の引き 58 回）: 呼び出しなし（`None`）12 回 = 21%
  （`structural=false` は 16 回中 3 回、`true` は 42 回中 9 回）。受理 35、拒否 11。受理のうち 2 回は log に残らない同名 rename。
  `None` の step は両側とも何もしない。片側だけ飛ばす経路は無い。
- **coverage の主張**: 受理は `apply` の `Ok` だけを数え、生成器ごとに 1 以上、全体で 6 以上を要求する。
  同名 rename も数えるが、実測で log に残った受理は `structural=false` で 8、`true` で 25（増分）。空の主張ではない。
- **ほかの `unreachable`**: `Resolver::resolve` を呼ぶのは `drive` と `oracle1::steps_of` だけで、どちらも先に
  `SheetOp`/`Structural` を分ける。truncate・normalized・view・ledger・ledger_j2 は `drive` 経由。poi と history は自前の生成器。
- **変異なしの oracle 13**: d6bf0c71 で 8 pass（プローブの env を設定しない実行）。

## PR #285（J3a）との干渉
- d6bf0c71 に origin/impl/xlsx-ej-j3a @ 5003a201 を使い捨てブランチでマージ。テキスト衝突なし。
- `cargo test -p ooxml-xlsx --all-features --lib journal`（debug）: 対象 457 件（ほかに ignored 16 件）が全部 pass、失敗 0。
  ただし 1 回の実行では完走していない。最初の実行は 590 秒の手元の制限で打ち切られ、456 件 pass の時点で
  `poi::sequential_equals_shadow_on_the_poi_fixtures` だけが残った。これを同じマージ結果から別 target で作り直した
  バイナリで単独実行し、既定の件数で pass（415 秒、ほかの負荷あり）。compaction のテストと oracle 13 は最初の実行で pass。
- 合成結果の clippy と workspace 全体のテストは回していない（CI に任せる）。

## Findings

### m5（Minor）: 削除した sheet の sheetId を保存後も持ち越す変異が、oracle 13 で確実には落ちない
- 根拠: `commit.rs` の reopen 後に古い `removed_sheet_ids` を戻す変異は、256 件の 2 回の実行のうち 1 回しか落ちなかった
  （落ちた側は `bisimulation_after_a_save` の「next outputs differ in P at xl/workbook.xml」。もう 1 回は fingerprint 比較が
  有効かどうかの違いだけで、この状態は fingerprint に入らない）。「L1 で追加して削除、L2 で追加」の組が要り、
  coverage テストの L2 でも受理された delete は 120 ケースで 2 回だけ。現状は shadow を開き直す（A′）ので挙動は正しい。
- 修正案: 固定ケース（L1: add, delete。L2: add）を足し、この変異で落ちることを確かめる。shadow を残す C6 の前に入れる。

### m6（Minor）: oracle 13 は Journal の `SheetId` の列を見ていない
- 根拠: 保存後に `self.sheets` を逆順にしても 8 テストが全部通る。J2 は id を振り直すので id そのものは比べられず、
  oracle 13 では名前の付け替えとして見えない。保存をまたぐ sheet の同一性はこの oracle の外にある。
  ほかのテストがこの変異を殺すかは確認できていない（絞り込んだ実行が時間切れ）。
- 修正案: 保存前に取った sheet id が、add/delete/rename と保存の後も同じ sheet を指す固定テストがあるか確認し、無ければ足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0。round 1 の Minor 4 / nit 2 は follow-up のまま）

この時点で CI の「test, clippy, codegen --check」は実行中だった。マージ前に緑を確認すること。

# PR #218 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1c2 @ b55623132da77dcd35eab3adbb45f88599d861be

## 結論（先に）
J1c1（#199）の型をそのまま広げた変更で、各 op の Journal（shadow）と逐次の P 一致、拒否の同値、
replay、save 後の P 一致はプローブでも保たれていた（表の header/totals/計算列の target と R3 の seed、
表範囲への keyed write と R2 の書き戻し、構造化参照を読む cache の strip、画像・note・thread 削除の
part/rId、active sheet の hidden、salt 付きパスワード）。ただし `protect_workbook` に空パスワードを
渡すと OS の salt を引くのに `replayable()` が真を返し、受け付けた op の replay が別のバイトを作る（M1）。
converged: no。

## 前ラウンドの解消状況
（round 1）

## Findings

### M1（Major）: 空パスワードの `protect_workbook` が受け付けられ、replay で別の hash になる
- 根拠: `SheetProtection::password("")` は `None` にするが（protect.rs:121）、
  `WorkbookProtection::password("")` は `Some("")` を持つ（protect.rs:351）。`attributes()` は
  空でも `sha_attributes(pw, None, …)` を呼び、`getrandom` で salt を引く（protect.rs:290–296）。
  一方 `WorkbookProtection::replayable()`（protect.rs:382）は `p.is_empty()` を決定的と見なすので、
  `accept_inner` の Unsupported 判定を通る。プローブ: `oracle_workbook("A1:C5")` に
  `append(ProtectWorkbook(WorkbookProtection::default().password("")))` → `Ok`、
  `rebuild()` 前後で shadow の `to_bytes()` が異なる（`workbookSaltValue`/`workbookHashValue`）。
  §3.2（replay がバイト単位で同じ shadow を作る）に反し、poison 後の replay や truncate で
  利用者が見た状態と違う出力になる。c12 は空パスワードを sheet 側でしか試していない。
- 修正案: `WorkbookProtection::replayable()` から `p.is_empty()` を外し（sheet 側は `None` 化されるので
  この節は不要）、c12 に workbook の空パスワード（salt なし → Unsupported、`with_salt` 付き → 受理と replay）を足す。

### m1（Minor）: `remove_comment_thread` の受理経路がどこでも試されていない
- 根拠: fixture に thread が無く、c03 と生成器の `BGen::Thread` は `NoSuchNote` の拒否しか作らない
  （`the_generator_accepts_every_part_two_barrier_kind` の必須リストにも無い）。プローブ
  （逐次の `add_comment` で thread と note を持たせた Base に `remove_comment_thread("B2")` →
  `set_note_text` → save → `remove_note` → save）では Pair・replay・両 save ともバイト一致で、挙動は正しい。
- 修正案: thread を持つ Base を fixture に足し、受理・replay・save の固定ケースを 1 つ入れる。

### m2（Minor）: 生成器の網羅チェックが弱くなった
- 根拠: 固定シードの `the_generator_hits_every_op_family_and_some_refusals` の tally で、
  `remove_hyperlink`/`remove_validation` は受理 0 件になった（必須リストから外したのはこのため）。
  同じ混在ストリームで part 2 の `remove_image` `remove_note` `set_note_text` `remove_table`
  `table_style` `table_filter_button` `view_selection` も 0 件、`freeze`/`rtl` は 1 件。
  新テスト `the_generator_accepts_every_part_two_barrier_kind` は bgen2 だけのストリーム
  （keyed op・fault なし）なので、part 2 の削除・変更系と keyed op / fault との交差は固定シードでは保証されない。
  CI の 256 ケースは乱数シードなので実害は小さいが、ガードとしては後退。
- 修正案: 削除系の範囲を直前の追加と同じ候補から引く（または重みを上げる）か、混在ストリームに
  bgen2 を keyed op と交ぜた固定シードの tally を足し、削除系を必須に戻す。

### m3（Minor）: `add_table` の `fullCalcOnLoad` が逐次側だけ立つ（ADR の述語に節が無い）
- 根拠: 逐次の `add_table` は `new_table` で `needs_calc` を無条件に真にする（edit.rs:1071）。
  式が 1 つも影響を受けない場合（例: `E1:E3` に `Col::new("Amount")`）、逐次は
  `fullCalcOnLoad="1"` を書き、Journal は書かない。構造化参照 `SUM(Sales[x])` の cache を持つ Base
  では、header を書かない場合（既存 header、`metadata_only`）も含め両側とも cache を外し flag を立てた
  （プローブで一致）ので、Journal 側の欠落による stale cache は見つからなかった。
  ただし ADR の「`fullCalcOnLoad` in both directions」の逐次側の条件に「表の追加」が無く、
  J1b の述語を barrier 込みの生成器に繋ぐと逐次側で落ちる。
- 修正案: ADR-0024 の post-acceptance note（または J1b の述語）に逐次側の `new_table` 条件を書く。

### 観察（指摘ではない）
- save 後の 2 セッション目は、メモリ上で続けた逐次とは id の high-water がずれる
  （`remove_table` 後の `add_table` は表 id と part 名、`remove_image` 後の `insert_image` は shape id）。
  (A′) の reopen と oracle 13（基準は出力を開き直した Journal）どおりで、J1e の比較基準を
  逐次の継続にしないこと。
- `protect_sheet` で spin count が上限超えかつ salt なしのとき、逐次は `InvalidSpinCount`、Journal は
  `Unsupported` を返す（どちらも無変更の拒否。種類が違うだけ）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 0）

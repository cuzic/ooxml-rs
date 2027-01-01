# PR #943 レビュー（Opus, round 1）

対象: fix/journal-939-oracle-flakes @ 0a57c746e4258ea485eb2d22b2acbe8469fc5210

## 結論（先に）
4 つの原因のうち 1（id と位置の取り違え）と 2（安定シート番号と位置の取り違え）はオラクルの誤りで、修正は正しい。
3（move の書き換え）は、ADR-0041 の記述とは理由が違うが、除外すること自体は妥当である。
4（コピーの配列）には 2 つの問題がある。新しい `copy_array_anchors` 自体に、原因 2 と同じ種類のシート番号の取り違えがある。
PR 自身の回帰ケースでコピー先の位置だけを変えると、#939 と同じ失敗がまだ出る。
また、この PR が緩めた「コピーの `dimension` が配列の角まで届く」という下限は、製品側の実際の差を隠している。
converged: no（Major 2）。

## 前ラウンドの解消状況
初回。

## 原因ごとの判定

1. **id と位置（配列結果の除外）**: オラクルの誤り。`array_anchor_after_a_column_insert…` で確かめた。
   列の挿入後、id `D2` のセル（Base ではインライン文字列）は位置 `E2` にある。
   これは、id `C2` に置いた配列（位置 `D2:E2`）の結果セルである。
   結果セルは anchor を通じて扱われる（ADR-0024 A-write (i)）ので、changed set に入っていなくてよい。
   修正前のコードは、id と位置の範囲を比べていた。
2. **安定シート番号と位置**: `Doc::id` が受け取るのはシートの位置なので、`out.id((position, *a))` が正しい。オラクルの誤り。
3. **move_range による式の書き換え**: 除外は妥当だが、理由の書き方が間違っている（m1）。
   プローブで見たところ、失敗していたセル `D3` は shared group のメンバーだった。
   テキストは `$A3+D$1` から `$A3+#REF!` に変わっていたが、この変化は master の書き換えを平行移動したことによる。
   メンバーの XML のバイトは変わらないので、`MoveReport::rewritten` に載らない（載ったのは E3, C2, D2, C3）。
   除外されるのは、式テキストと式の形の比較だけである。値、raw、スタイル、式かどうか、セルの有無は、引き続き比べる。
   対象も、どの呼び出しも書いていないセルに限られる（`content_written` で判定）。
   製品に変異を入れて確かめた。`move_range.rs` で、書き換えたセルへの印付けを全部飛ばす変異である。
   この変異は、PR の前も後も oracle1 の縮小版では検出されない。
   一方で、`journal::move_range::the_changed_set_is_the_cells_of_s_and_d_and_the_rewritten_formulas` と
   `a_rewritten_cell_the_session_wrote_back_is_in_the_changed_set` の 2 件が落ちる。
   したがって、この除外によって ADR-0041 の契約を守る唯一の検査が消えるわけではない。
4. **シートコピーの配列**: 下の M1 と M2。

## Findings

### M1（Major）: `copy_array_anchors` が、コピー後のシート位置をコピー前のモデルで読んでいる。コピーが元シートより前に入ると、#939 の失敗がまだ出る
- 根拠: `mod.rs` の追加部分は `journal_record_in(&self.j, m)` を呼ぶ。ここで `m` はコピー前のモデル、`self.j` はコピー後の Journal である。
  `log_test_id` は `model.sheet_id(j.sheet_index_of(sheet))` を返す。
  このため、コピー後の位置をコピー前のモデルで id に変換することになる。
  コピー先が元シート以前の位置に入ると、anchor が 1 つずれたシートのものとして扱われる。
  その結果、本物の anchor を取りこぼし、別のシートのコピーには偽の anchor が付く。
  - プローブ 1（Oracle fixture）: 配列を書いてから `SheetG { kind: 8, which: 1, name: 0 }`（Sheet2 を先頭にコピー）を実行した。
    配列が無い Sheet2 のコピーに `copy_anchors {(1001, …)}` が付いた。
    `which: 0`（Sheet1 を先頭にコピー）では、結果範囲 `D2:E2` を持つコピーの `copy_anchors` が空だった。
  - プローブ 2: PR の `array_result_cell_on_a_sheet_copy_is_in_the_changed_set` と同じ op 列で、`SheetG.name` だけを 140〜144 に変えた。
    name 141 と 144 で `Journal side: [dimension] dimension: sheet 1001: FVYKQ2097154 differs from the Base but is not in the changed set` が出た。
    #939 と同じ失敗で、main の CI ではランダムに引いたケースでまた落ちる。
- 修正案: コピー後のモデルで読み、コピー後の位置を使う。
  `journal_record_in(&self.j, &self.model)`、`.filter(|c| c.0 == source_id)`、`.filter_map(|c| self.model.pos_of(c))`、`self.model.id_of((position, at))` とする。
  この形で name 140〜144 がすべて通り、`journal::oracle1::` の縮小版も全件通った（86 passed）。
  コピー先の位置を変えた回帰テストも追加すること。

### M2（Major）: コピーの `dimension` の下限を外したのはオラクルの誤りではない。Journal のコピーは逐次版のコピーと違い、ADR の規則から外れている
- 根拠: Oracle fixture で、`Content(Hot(h), Array("X1:X3+1", 0, 1))` の後に Sheet1 のコピーを実行し、コピーのシート（id 1001）を両側で比べた。

  | ケース | 逐次版 | Journal |
  | --- | --- | --- |
  | hot 8（anchor D2、範囲 D2:E2） | `A1:E5` | `A1:D5` |
  | hot 1（C3:D3） | `A1:D5` | `A1:C5` |
  | hot 4 | `A1:E7` | `A1:D7` |
  | hot 7 | `A1:E5` | `A1:D5` |

  元シート側では、Journal も角まで `dimension` を広げている（`A1:E5`）。
  ADR-0024 の A-write (i) は「C5 は、このセッションの配列書き込みが内容を変えた anchor の `result_range()` まで `dimension` を広げる（逐次版の呼び出しが `range.last` まで広げるのと同じ）」と定めている。
  ADR-0031 §6.2 は「コピーは元シートの保留中の Commit 作業を引き継ぐ」と定め、逐次版との違いを認めるのは書き込みを戻した場合だけである。
  Journal のコピーは、changed set の印（anchor）だけを引き継ぎ、角まで広げる分を引き継いでいない。
  このため、保存したコピーの `dimension` には、実在する結果セル（例: E2）が入らない。
  openpyxl の read-only モードのように `<dimension>` を信じる読み手は、その列を読み落とす。
  PR 本文の「product is right」「that lower bound failed on the copy in a trial」は、この差を説明しないまま除外として固定している。
- 修正案: 製品を直すか ADR に書くかを決める Issue を立てる（製品を直すなら、コピーに anchor の角まで広げる分を引き継がせる。ADR に書くなら、ADR-0031 §6.2 に例外として追記する）。
  `SideRecord::copy_array_anchors` のコメントと PR 本文では、この下限の緩和を「既知の製品差（#NNN）」と書く。
  上の表の最小ケースを、`#[ignore = "#NNN"]` の付いたテストとして残す。
  この PR の範囲で製品を直す必要はない。ただし、「オラクルの誤り」として記録しないこと。

### m1（Minor）: 原因 3 の説明が ADR-0041 と食い違っている
- 根拠: PR 本文と `SideRecord::moved_ranges` のコメントは、「move は書き込みなしで式テキストを書き換える（構造 op と同じ）」「a move's formula rewrites are not writes」と書いている。
  一方、ADR-0041 Delivery 3 の note には「`MoveReport::rewritten` のセルは content mark 付きで changed set に入る」とある。
  除外が本当に必要なのは、テキストを持たない shared メンバーで、master の書き換えによって実際の式が変わるセル（`D3` など）である。
- 修正案: コメントと本文を上の理由に直す。除外の対象を `group` のメンバーに絞れるなら、そのほうが強い。絞らない場合は、`journal::move_range` の 2 つのテストが書き換えの印付けを守っていることをコメントに書く。

### m2（Minor）: Journal 側の `content_written` に、コピーで書かれたセルとバリアで書かれたセルが入っていない
- 根拠: 逐次側の `seq_rec.content_written` にはコピー先の書き込み済みセルが足されるが、`journal_record_in` には足されない。
  そのため、move の後、コピー上で書き込まれたセルの式テキストも比較から外れる。値の比較は残るので、影響は式テキストだけである。
- 修正案: `journal_side_record` で、コピーに写した `content_written` も Journal 側に足す（任意）。

## 手元で回したもの
- `journal::oracle1::`（縮小版）: PR の head で 85 passed。
- 製品への変異（move で書き換えたセルに印を付けない）: oracle1 は PR の前も後も検出しない。`journal::move_range::` の 2 件が落ちる。
- 修正 1〜3 をそれぞれ元に戻すと、対応する回帰テストが落ちる（作者の報告どおり）。
- full mode（`OOXML_FULL_ORACLES=1`、`journal::oracle1::`、`--include-ignored`、`--test-threads=2`）: PR の head で 1 回実行し、88 passed（1495 秒）。
  ランダムに引いたケースでは M1 の配置に当たらなかった。M1 は決め打ちのケースで再現する。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 0）

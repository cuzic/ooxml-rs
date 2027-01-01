# PR #943 レビュー（Opus, round 2）

対象: fix/journal-939-oracle-flakes @ 72da8ec259ff8b93c4924ee6ec5422ac0829ed34（差分 `d7f8c483..72da8ec2`）

## 結論（先に）
round 1 の Major 2 件は解消した。
M1 は、コピー後のモデルで読む形に直り、コピー先の位置を変えた回帰テストが付いた。
M2 は、緩和が配列の角（#944）だけに限られていることを、製品に変異を入れて確かめた。
残りは Minor 2 件である。1 件目は、`#[ignore = "#944"]` の再現テストが、AGENTS.md の手順（`--include-ignored`）で full mode を回すと必ず落ちる。
2 件目は、full mode の `oracle1_20k` が、コピーの `dimension` の上限の節で落ちる。main でも同じように落ち、この PR が入れたものではない。
converged: yes。

## 前ラウンドの解消状況
- **M1（解消）**: `journal_record_in(&self.j, &self.model)` と `self.model.pos_of` に変わった。
  round 1 で落ちた name 141 と 144 を含む 140〜144 が `array_result_cell_on_a_sheet_copy_is_in_the_changed_set` に入った。
  `array_result_cell_on_a_copy_at_every_position` も加わった（Oracle fixture、コピー先は元シートの前・同じ位置・後）。
  縮小版でどちらも通る。
- **M2（解消）**: 差を #944 として記録し、`SideRecord::copy_array_anchors` のコメントにも書いた。
  再現テスト `the_copy_dimension_reaches_the_array_corner` を `--ignored` で回すと、`left: Some("A1:D5")`、`right: Some("A1:E5")` で落ちる。
  round 1 の表と一致し、再現になっている。
  緩和の範囲も確かめた。緩和とは、コピーの anchor を `corners` の下限に入れないことだけで、元シートの `array_anchors` の角は引き続き検査される。
  製品に変異を入れて試した。`journal/copy.rs` の `copy_inputs` で `no_inherit` を常に真にする変異で、コピーが changed set を引き継がなくなり、配列と関係なく `dimension` が広がらない。
  この変異を入れると、縮小版の `journal::oracle1::` で 19 件が落ちる。
  その中には、配列と関係のない下限違反（`dimension: sheet 1001: FVYKQ2097154 is outside Some("A1")`）と、
  `sequential_equals_shadow`、`the_copy_writes_land_on_the_copy`、`full_calc_after_a_copy::*` が含まれる。
  配列以外のコピーの `dimension` の差は、引き続き捕まる。
- **m1（解消）**: `moved_ranges` のコメントが、shared メンバー（XML のバイトは変わらず、master が ADR-0041 Delivery 3 で印を受ける）を理由にする形に直った。
  書き換えたセルの印は `journal::move_range` が守っている、とも書かれた。
- **m2（解消。バリアについての判断は妥当）**: コピーが書き込み済みとして受け取ったセルを、Journal 側の `content_written` に足した（`copy_written`）。
  作者は、バリアの対象を足さないと判断した。この判断は妥当である。
  `journal_record_in` では、バリアの対象は `tracked_differs` から入る。これは追跡しているセル全体で、書き込んだセルだけではない。
  round 1 の `D3` も、Link バリアが追跡した shared メンバーである。
  これを「書いた」と数えると、`D3` の式テキストがまた比べられ、#939 と同じ誤検出に戻る。
  バリアで書いたセルでも、値、raw、スタイル、式かどうかは引き続き比べるので、見えなくなるのは move の後の式テキストだけである。

## Findings

### m1（Minor）: `#[ignore = "#944"]` のテストが、AGENTS.md と #939 の full mode の手順では必ず落ちる
- 根拠: AGENTS.md の手順とレビュー手順は、full mode を `-- --include-ignored` で回す。この PR の head で回すと、
  `journal::oracle1::the_copy_dimension_reaches_the_array_corner --- FAILED` になる（下の「手元で回したもの」を参照）。
  CI は `--include-ignored` を使わないので、CI は赤くならない。
  ただ、手元の full mode の結果が毎回赤くなり、本物の失敗と見分けにくい。
- 修正案（任意）: 現在の（誤った）値 `A1:D5` を固定して確かめる形にし、「#944 が直ったら反転する」とコメントを付ける。
  あるいは、`--include-ignored` で拾われない仕掛けにする（例: 環境変数で有効にする）。follow-up でよい。

### m2（Minor、この PR が入れたものではない）: full mode の `oracle1_20k` が、コピーの `dimension` の上限で落ちる。main でも同じように落ちる
- 根拠: `Journal side: [dimension] dimension: sheet 1001: A1:F6 is larger than the Base's A1:C5 grown by the changed set (A1:E6)`。
  最小ケース（proptest の seed `cc 463f1b0421e2873a6a175c3d0281a11331be848ffa8b5e2835704bd8b97d9e25`）は次のとおり。
  `Case { fx: Oracle("A1:C5"), ops: [TwoHalf(Grid(5, 4), 0), Move(MoveG { sheet: 0, kind: 88, r: 20, c: 48, h: 83, w: 1, dr: 46, dc: 1, translate: false }), Structural(SGen { sheet: 0, row: true, insert: false, at: 6, count: 1 }), SheetOp(SheetG { kind: 48, which: 14, name: 0 })], fault: None }`
  これを決め打ちのテストにして回すと、72da8ec2、d7f8c483、origin/main（オラクルの src を差し替えたもの）の 3 つとも同じ文言で落ちる。
  したがって、この PR の変更で生じた失敗ではない。
  検査しているのは上限の節で、#939 item 1 の「changed set に無い」とは別の節である。
  元シートは構造 op で `structural_sheets` に入っている。ところが、その後に作ったコピーは上限の検査から外れない。製品とオラクルのどちらが違っているかは、まだ見ていない。
- 修正案: 別の Issue にするか、#939 に追記し、seed を付ける。この PR を止める理由にはしない。
  ただし、この PR をマージしても、main の full mode がこの種類の失敗で赤くなることは残る。PR 本文の「item 1 fixed」と一緒に、そのことも書いておく。

## 手元で回したもの
- 縮小版の `journal::oracle1::`（72da8ec2）: 86 passed, 4 ignored。
- `the_copy_dimension_reaches_the_array_corner -- --ignored`: 想定どおり失敗した（`A1:D5` と `A1:E5`）。
- 製品への変異（`copy_inputs` の `no_inherit` を常に真にする）: 19 件が落ちた（上を参照）。
- full mode（`OOXML_FULL_ORACLES=1`、`--test-threads=2 --include-ignored`、MemoryMax=6G）: 90 件中 88 passed、2 failed（1520 秒）。
  1 件は、想定どおり `#[ignore = "#944"]` のテスト（m1）。もう 1 件は `oracle1_20k` で、下の m2 のとおり main にもある別の失敗である。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

# PR #263 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j2h @ b6914806104fd75652bff3f83532230aee37bae9

## 結論（先に）
テスト側のナイーブなベクタモデルは Journal のコード（`journal::ids`・ステップマップ・run）を共有しておらず、
手計算のケース（同じ位置での削除→挿入、シート端での複数行挿入・削除、列の端）でも正しい。
id キーにした述語は、既存（非構造）スイートで判定が変わらない（ledger の変異 kill テストを含め xlsx lib 655 passed）。
PR 本文の 5 つの変異はすべて落ちる。ただし、**構造方向の節（M6）が Journal 側にまったく配線されておらず**、
しかも **逐次側の記録が ADR の「white-box」記録より弱い**。この 2 件は STRUCTURAL_OPS を入れた時点で
oracle 1 を黙って弱める。converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: `Pair::finish` が Journal 側の記録に逐次側の構造記録を渡しておらず、Journal 出力に構造方向が効かない
- 根拠: `crates/ooxml-xlsx/src/journal/tests/mod.rs:649-660`。`rec = journal_record(&j)` の後に設定されるのは
  `structural_ops` と `probe_strips`/`probe_refused` だけで、`rec.structural_strips` は空のまま
  （`grep structural_strips` で代入は `note_structural` と saved.rs の手組みレコードだけ）。
  `p_cache` の `cache/structural`（predicates.rs:970）は `rec.structural_strips` を回すので、Journal 側では常に空集合を検査する。
  ADR Test oracle 1 は「checked by id against the sequential reference's own record ... every such cell that is alive and
  holds `f` in the **Journal's output** has no cached value there」と、まさに Journal 出力に対する節として書いている。
  `the_structural_direction_fails_a_cell_the_sequential_op_stripped` は逐次側の出力を手で変異させて逐次側の記録で検査しているだけで、
  `finish` の配線を通らない。逐次側では記録が自分の出力の差分から作られるので節は恒真に近く、M6 の対象（Journal が
  構造 strip を漏らす）を捕まえる経路が無い。
  同様に、Journal 側の `structural_calc_chain` / `structural_full_calc` も未設定（ADR では「of the side」なので J2b で Journal の
  `StructuralCalc` から入れる想定でよいが、その旨がコードにも PR 本文にも無い）。calcChain は by id の formula set が
  移動では変わらないため、Journal 側で `false` のままだと「移動した数式があるのに calcChain を残す」を見逃す。
- 修正案: `finish` で `rec.structural_strips = self.seq_rec.structural_strips.clone()` を入れ、
  手で Journal 出力を変異させた（構造 strip された id に Base の `<v>` を戻した）ケースを `finish` 経由（または同じレコード組み立て関数経由）で
  落とすテストを足す。Journal 側の calcChain / fullCalcOnLoad 条件をどこから取るか（J2b で `take_structural_calc()`）を
  `journal_structural` スタブの隣に TODO と PR 本文で明記する。

### M2（Major）: 逐次側の構造記録（差分ベース）は ADR の white-box 記録より狭く、`<v>` を先に失ったセルを落とす
- 根拠: `SideRecord::note_structural`（predicates.rs:87）は `strips(before, after)`、すなわち「op 直前に `f` と `<v>` を持ち、
  直後に `<v>` を失ったセル」だけを記録する。ADR は「the cells that op's ADR strips there (ADR-0018 §3.7 or ADR-0009 §12,
  white-box, by id)」で、`<v>` が既に無いセルも含む。プローブ（コミットしていない）:
  `position_workbook_flat()` で `set_number(A1, 7)`、`set_number(A1, 1)`（戻し）、`insert_rows(Sheet1, 1, 1)`。
  逐次側の記録は `{B2, C2, C3, C4, Sheet2!A1}` で、`C1`・`B3`・`B4`・`B5`・`B6` が無い（A1 の書き込みで既に strip 済み）。
  プローブは `C1`・`B3..B6` を含む。ここで `B5 = OFFSET(A1,2,0)` は B6 に移動し、式の文字列は変わらず、値は 3 → 2 に変わる。
  Journal は A1 を正味で戻すので B5 の Base `<v>` を保持しうる。構造 op でそれを strip し損ねても、
  `cache/structural`（記録に無い）、`cache/probe`（B5 は log op の target でない）、`cache/own`/`cache/deps`（式の文字列も入力も等しい）の
  いずれも捕まえない。これはまさに M6 の対象（`OFFSET`/`INDIRECT` with text）。生成器では書き込みが 4/5 を占め、volatile なセルは
  最初の書き込みで逐次側から strip されるので、この穴は生成ケースの大半で開く。
  （プローブが差分を使うことは本ラウンドの対象外。プローブは Base（キャッシュが全部ある状態）から始まるので、差分と white-box は一致する。
  問題は逐次側の記録の方。）
- 修正案: C3c の `Workbook::take_structural_calc()` が入ったら、逐次側の記録はそれ（`strips` を op 前のモデルで id に写したもの）から取り、
  差分は相互チェックに回す。それまでは、この制限を `note_structural` の doc と PR 本文に書き、J2b のタスク仕様の受け入れ条件に
  上のケース（書き込み→戻し→構造 op で、手で戻した Base `<v>` が落ちること）を入れる。

### m1（Minor）: `PROBE_SKIPPED` は数えるだけで、どこにも出力も検査もされない
- 根拠: mod.rs:197, 658。ADR は「such cases are counted」。数は数えているが、tally や 20k 実行の報告に出ないので、
  プローブの拒否で節がほとんど無効になっていても誰も気付けない（3-D フィクスチャはほとんどの op を拒否する。J2h-2 を参照）。
- 修正案: J2b で STRUCTURAL_OPS を入れるときに、Tally か 20k 実行の出力に載せ、上限（例: 構造 op を含むケースの X% 未満）を設ける。

### m2（Minor）: #261（J2a）も `crates/ooxml-xlsx/src/journal/tests/structural.rs` を追加しており、add/add 衝突になる
- 根拠: `gh pr view 261 --json files`。両方が `mod structural;` を宣言している（#261 は `pub(crate) mod structural;`）。
- 修正案: 後からマージする方がファイル名を変える（例: このファイルを `by_id.rs` にする）。

### n1（nit）: `Doc::id` は存在しないセルについて位置をそのまま返す
- 根拠: predicates.rs の `fn id`。`fwd` には存在するセルしか入らないので、恒等でないモデルで存在しない位置を引くと、
  id ではなく位置が返る。今の呼び出し元（依存先は数式セルなので必ず存在する）では起きない。`self.model.as_ref().map_or(pos, |m| m.id_of(pos))` の方が安全。

## 確認したこと（指摘なし）
- モデルの独立性: `model.rs` が使うのは `CellIndex` と `Workbook` の公開 API だけ。`journal::ids` もステップマップも使わない。
- モデルの正しさ（コミットしないプローブテスト）: 4 行目で 2 行削除してから 4 行目に 2 行挿入（生き残りは id を保ち、新しい id は
  fresh、消えた id は `pos_of = None`）、先頭に 3 行挿入（最後の 3 行が消え、1048573 行目が 1048576 行目に移る）、
  最後の 2 行を削除（末尾が fresh）、列 XFD への挿入、1 行目に 2 行挿入してから先頭 3 行を削除。いずれも期待どおり。
- 節の文言: プローブ節（「a log op targeted」「holds `f` and a `<v>`」「the probe stripped」「拒否したら skip して数える」）は
  ADR round 9 M1 と一致する。構造方向の節は、述語の形は ADR と一致するが、入力（M1・M2）が一致しない。
- 弱めていないこと: 恒等モデルでは `Doc::pos`/`raw`/`all_cells` は以前と同じ。`p_dimension` で式の文字列を外すのは
  `structural_ops` のときだけ（ADR rev 8 M3 は常に外すので、それより厳しい）。ledger の Journal 変異 kill テストを含む xlsx lib は
  655 passed / 15 ignored。
- 5 つの変異: model の splice を `at+1` にする（5 件落ちる）、`note_structural` が strip を落とす（3 件）、プローブ節を無効にする（1 件）、
  `of_model` がモデルを無視する（3 件）、`probe_strips` が何も記録しない（3 件）。すべて kill。
- フィクスチャ: 値は手計算と一致する（`SUM(A:A)`=19、`SUM(MyRange)`=9 など）。flat 版では、構造 op がほぼすべての
  位置依存セルを strip する（先頭への行挿入で `ROW()`、先頭への列挿入で `COLUMN()` も）。J2h-2: 3-D 版は Sheet1 の
  5 行目より上と D 列より左では拒否するが、5 行目以降・D 列以降では受け付け、strip の集合も flat と同じなので、拒否の一致（oracle 1 (i)）と
  3-D 参照を書き換えない経路の両方に役立つ。残してよい。生成器で 3-D 版から構造 op を引くかどうかは J2b で決める（m1 の数と合わせて）。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 1）

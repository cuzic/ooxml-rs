# PR #514 レビュー（Opus, round 1）

対象: impl/0023-u4b2-journal-range-writes @ 43c6df41489a0f20d3f0d7d0553f5f077feb3736

## 結論（先に）
骨格（`plan_changed` の共有、`groups` の replay/truncate への引き継ぎ、全 drop で何も残さない経路、Err ⇒ Journal 不変）はプローブで崩せなかった。
ただし owner が「直す」と答えた Open question 1・2 がこの head では未修正で、どちらも再現した。
加えて、`WriteValue::DateTime`/`Duration` が書式を変えるのに Journal が style の書き込みとして扱わず、style に依存する数式（`CELL("format",…)`）の古いキャッシュを残す（sequential は strip して `fullCalcOnLoad` を立てる）。
双子テストの比較（`Twin::finish` = oracle 1 の P）は数式キャッシュを除外しており、上の 3 件はどれも既存テストで検出されない。converged: no。

## 前ラウンドの解消状況
round 1 のため無し。

## Findings

### M1（Major）: Base と同じ数式テキストで別のキャッシュを持つ `FormulaWithResult` が、保存時に Base の古いキャッシュへ戻る（Open question 1、未修正）
- 根拠: `oracle_workbook` の `C1`（`A1*2`、キャッシュ 2）に `write_changed_cells([(C1, FormulaWithResult("A1*2", Number(99)))])` → 両者 `Ok(1)`。
  sequential の保存は `<c r="C1" t="n"><f>A1*2</f><v>99</v></c>`、Journal の保存は `<c r="C1"><f>A1*2</f><v>2</v></c>`。
  `write_back`（`journal/mod.rs`）の `cur == t.state` / `cur.content == t.state.content` の比較が数式キャッシュを見ないため R2 が snapshot に戻す。書いた値が黙って消える。
  入力の編集で strip が保留中のセル（`A1` の後に `C1` へ同じテキストの FWR）も同じ経路を通る。
  生成器（`wval_all_s`）は Base の数式テキストを避けているので、oracle 1 はこの経路を引かない。
- 修正案: owner の回答どおり、`FormulaWithResult` を書いたセルについては、R2 と echo の比較で数式テキストに加えてキャッシュ（型と値）も状態として扱い、違えば Base に戻さない。Base のテキストを使うテストを足し、生成器の制限を外す。

### M2（Major）: Journal の `clear_range` が、strip 保留中のセルの古い `<v>` を解読して、sequential が `Ok` を返す入力で `Err` になる（Open question 2、未修正）
- 根拠: `A1=1`、`B1 = <f>A1*2</f><v>abc</v>`。`num("A1", 5)` を両方に適用してから `clear_range("B1:B1")` を呼ぶと、
  sequential は `Ok(1)`、Journal は `Err(InvalidValue { cell: "B1", message: "\"abc\" is not a number" })` になる（双子の拒否の不一致）。
  原因: `clear_targets` → `has_extent_content` が `<v>` を検証するが、Journal はマスクを渡さない。
  なお `write_changed_cells` 側は同じ入力で一致した（`reads_equal` のマスク判定がキャッシュの解読より前にある）。
- 修正案: owner の回答どおり、保留中の strip があるセルでは古い `<v>` を解読しない（数式セルは数式だけで内容ありとする）。読めない古い `<v>` を持つセルで sequential と一致するテストを足す。

### M3（Major）: `WriteValue::DateTime`/`Duration` による書式だけの変化が、R3 (c) の style seed にならない（style 依存の数式の古いキャッシュが残る）
- 根拠: `A1=45293`（書式なし）、`B1 = <f>CELL("format",A1)</f>`（t="str"、キャッシュ `G`）。
  `write_changed_cells([(A1, DateTime(2024-01-02, Date))])` は `s` だけが変わるので drop されず、両者 `Ok(1)`。
  - sequential: `B1` のキャッシュを strip し、`calcPr fullCalcOnLoad="1"` を立てる。
  - Journal: `<c r="B1" t="str">…<v>G</v></c>` を残し、`fullCalcOnLoad` も立てない。
  - 同じ書き込みを `CellCall::DateTime` で append すると Journal も strip する。`write_cells(&[("A1", Duration(0.5))])`（groups なし）も同じく Journal だけキャッシュが残る。

  原因: `check_edit_cell` の `style_sensitive` と `r2` の `style_written` が `OpKind::Cell` の `fields(call)` しか見ず、`keys_of(Op::WriteCells)` も `Field::Content` しか出さない。
  この PR より前は `WriteCells` が `s` を変えられなかったので問題にならなかったが、`WriteValue` を広げたことで、R3 (c) と DATE フィールドのキー・echo の扱いが `CellCall::DateTime` と食い違った。
  `Twin::finish` は通る（P が数式キャッシュを除外するため。M4 を参照）。
- 修正案: `WriteCells` の要素ごとに `CellCall` の `fields` と同じ表（`DateTime`/`Duration` は `DATE`）を引き、style sensitivity の判定、`style_written`、`keys_of` に反映する。上の 2 入力のテスト（Journal と sequential の `<v>` と calcPr が一致すること）を足す。

### M4（Major）: 双子テストと oracle 1 が数式キャッシュを比べず、`FormulaWithResult` のキャッシュの正しさを検証する経路が無い
- 根拠: `Twin::finish` は `project()` の差分だけを見るが、P は数式セルのキャッシュを除外する（`journal/project.rs`）。
  M1 の入力でも `finish` は通る（プローブで確認）。M3 も通る。
  oracle 1 の `p_cache` は `cache_written` のセルを half1・own・dependency・structural・probe の各節から外すので、書いたキャッシュが残ったか、Base のものに戻ったか、strip されたかを、どの述語も確かめない。
  手で入れた変異（`write_supplies_cache` が常に false を返し、R3 が FWR の書いたキャッシュを毎回 strip する）で `range_writes` と `oracle1` を回したところ、
  `range_writes` の PR のテストは全部通り、落ちたのは `sequential_equals_shadow_on_the_position_fixture` だけだった（縮約された反例の最後の op は `Groups([(Sheet2(0, 1), FormulaResult("A1*7", 2.0))])`。
  P 以外の副作用から間接的に見つかったもので、主 fixture と chart-sheet の変種は通った）。
  M1 と M3 はどのテストでも落ちない。
  また `cache_written` はセルについて恒久的な免除で、その後に定数や数式を書いたり、入力を編集して strip されるべき状態になったりしても免除が続く。
- 修正案: `Twin::finish` に、両方の保存の数式セルの `t` と `<v>` の比較（あるいは、`<c/>` の綴りを正規化したうえでのバイト比較）を足す。
  `p_cache` では、`cache_written` を免除ではなく「最後の内容書き込みが FWR で、その後に strip する入力が無いセルは、書いた値を `<v>` に持つ」という肯定の検査に変える。

### m1（Minor）: `write_supplies_cache` の splice 分岐が `any` で判定している
- 根拠: `steps.iter().any(|s| matches!(s, SpliceStep::Write { .. } if item(cells)))`。今は `Write` ステップが 1 つしかないので（`echo_at` の `find_map` と同じ前提）挙動は正しいが、その前提がコメントにも assert にも無い。
- 修正案: `find_map` で最初の `Write` ステップを取って揃えるか、`debug_assert!` で前提を書く。

## 確認して問題が無かったこと（プローブ。コミットしない）
- 共有グループを `write_changed_cells` で丸ごと数式に置き換えた後、メンバーまたはマスターを Base のテキストに書き戻す（R2 によるぶら下がり `si` の復元）→ 一致した。clear の後に丸ごと書き戻した場合も一致した。
- FWR の後に入力を編集、入力の編集の後に FWR、FWR の後に行を挿入、行挿入 → FWR → 後続の op を truncate、FWR → 保存 → FWR（文字列・真偽値・エラー・Empty のキャッシュ）→ いずれも P と `Ok` の値が一致した。
- `groups` の op → 行挿入 → truncate（replay）、`clear_range` の後の 1 セル書き込みの truncate（fast path）→ 一致した。
- 日付の値が等しく全部 drop される場合 → `Ok(0)` で Journal の状態（bytes、log、`next_seq`）は不変だった。
- 他の open PR: #513（`journal/truncate.rs`、`tests/predicates.rs`）、#491（`journal/{commit,mod,replay}.rs`、`worksheet.rs`）、#507（`tests/mod.rs`）がファイルで重なる。`WriteCells`/`WriteValue` に触る差分は無く、意味上の干渉は見当たらない。マージ順による文面の衝突だけ注意。

## 判定
converged: no（Blocker 0 / Major 4 / Minor 1 / nit 0）

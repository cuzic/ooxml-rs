# PR #514 レビュー（Opus, round 2）

対象: impl/0023-u4b2-journal-range-writes @ d242e267819aeeedf62746241a74ae8cd5246ffb
（round 1 の head 43c6df41 からの差分 = コミット d242e267）

## 結論（先に）
round 1 の M1〜M4 と m1 は、round 1 の再現をそのまま流して挙動で解消を確かめた。
ただし `FormulaWithResult`（FWR）で書いたキャッシュの扱いに 2 つ穴が残る。
(1) Open question 2 のとおり、R2 の免除は FWR の書き込みそのものだけなので、後のスタイルだけの書き込みでセルのスタイルが Base に戻ると、R2 が snapshot に戻して書いた値を Base のキャッシュで黙って置き換える（oracle 1 の新しい `cache/written` 節がこの head で実際に落とす）。
(2) R3 の正味規則が Base との比較のままなので、FWR の後に入力を書いて Base に戻すと、Journal は書いたキャッシュ（古い値）を `fullCalcOnLoad` なしで残す。sequential は strip する。
作者の Open question 1 で sequential に `<v>` が無かったのは (2) と同じ「FWR の後に入力が書かれた」ケースで、sequential の strip は意図した挙動（オラクル側の見落とし）。
加えて、この head で oracle 1 の 2 テスト（うち 1 つは固定シード）が落ちる。converged: no。

## 前ラウンドの解消状況
- M1: 書き込み直後は解消（後の op で戻る経路が残る。今回の M1）。`C1`（`A1*2`、Base キャッシュ 2）へ `FormulaWithResult("A1*2", 99)` → 両者 `<v>99</v>`、`fullCalcOnLoad` も一致（プローブ）。入力編集の後の同テキスト FWR も一致。
- M2: 解消。`A1=1`、`B1=<f>A1*2</f><v>abc</v>`、`num(A1,5)` の後の `clear_range("B1:B1")` → 両者 `Ok(1)`、保存も一致。
- M3: 解消。`DateTime`/`Duration` の `write_changed_cells` と `write_cells`（groups なし）で、`CELL("format",A1)` の strip と `fullCalcOnLoad` が sequential と一致（PR のテストと同じ入力をプローブでも確認）。数値と日付を混ぜた 1 バッチ、日付 → 数値の書き戻しも一致。
- M4: 一部解消。`Twin::finish` が数式セルの `t`/`<v>` を比べるようになった。oracle 1 の `cache_written` の免除はセル自身への次の内容書き込みで終わるようになったが、**入力への書き込みでは終わらない**ため、下の M1 を検出できない（M2 を参照）。
- m1: 解消（`find_map` と `debug_assert!`）。

## Findings

### M1（Major）: FWR の後のスタイルだけの書き込みでスタイルが Base に戻ると、R2 が書いた値を Base のキャッシュに戻す（Open question 2）
- 根拠（プローブ。`oracle_workbook`、`C1 = A1*2`、Base キャッシュ 2、`s` なし）:
  `c1("C1", Font(bold))` → `write_changed_cells([(C1, FormulaWithResult("A1*2", Number(7)))])` → `c1("C1", StyleIndex(0))`。
  sequential は `<v>7</v>`、Journal は `<v>2</v>`（両者 `fullCalcOnLoad` なし、P は等しい）。FWR → `Font` → `StyleIndex(0)` の順でも同じ。
  最後の `StyleIndex(0)` が無ければ一致する。
  原因: `write_back` の `new_cache` は**その op が** FWR を書いたかどうか（`cache_written_cells(input)`）だけを見る。後の `Cell` op では `false` になり、状態（キャッシュを含まない）が snapshot と等しいので R2 が `RestoreStyle::Snapshot` で丸ごと戻す。呼び出し側が与えた値が黙って消え、Journal と sequential の保存内容が違う。
  oracle 1 の `oracle1_with_chart_sheets` がこの head でこれを落とす（`Journal side: [cache/written] cache: sheet 0 C1: kept <v> "2", a write gave 7`。縮約後の op 列に `WriteCells{[(B5, 1), (C1, FWR("A1*2", 7))], groups}` → `C1` に `StyleIndex(0)` がある）。
- 修正案: FWR がキャッシュを与えたことを `Tracked` に持たせ（次の非 FWR の内容書き込みで消す）、それがある間は R2 の「snapshot に戻す」（全体・内容とも）をしない。上の 2 順序を `Twin::finish` のテストにする。

### M2（Major）: FWR の後に入力が書かれて Base に戻ると、Journal は書いたキャッシュ（古い値）を残す
- 根拠（プローブ。`oracle_workbook`、`C1 = A1*2`、Base の `A1 = 1`）:
  `write_changed_cells([(A1, Number(5))])` → `write_changed_cells([(C1, FormulaWithResult("A1*2", Number(10)))])`（この時点では正しい値）→ `write_changed_cells([(A1, Number(1))])`。
  - sequential: `C1` の `<v>` を strip し、`fullCalcOnLoad="1"`。
  - Journal: `<c r="C1"><f>A1*2</f><v>10</v></c>` を残し、`fullCalcOnLoad` も立てない。`A1 = 1` なので正しい値は 2。読み手には 10 が見える。
  - `CellCall` の `num` で同じ順に書いても同じ。最後に行挿入を置くと両者のキャッシュは一致する。
  - `C2`（`SUM(A1:A3)`）と `Sheet2!A1` の Base キャッシュが残るのは owner 決定（PR #278 M1）で許された差で、問題ではない。問題は FWR で書いた `C1` だけ。
- 原因: R3 は seed を「Base と比べて正味で内容が変わったセル」で決める。Base のキャッシュはこれで正しい（Base の入力に対して計算された値なので）が、FWR のキャッシュは FWR を書いた時点の入力に対して与えられた値であり、Base の入力に対する値ではない。
  `A1` は Base に戻ったので seed にならず、`content_seq` = FWR の seq の `C1` はそのまま残る。
  ADR-0023 の U4b-2 note は「R3 then keeps that cache **unless a later input is written** (the rule `finish_calc` already had for it)」と書いており、`finish_calc` のテスト `written_cache_survives_unless_an_input_was_written_later`（「cached write first: the later input strips it」）もそうなっている。Journal はこの note に違反している。
- Open question 1 との関係: 作者の肯定の検査で sequential 側に `<v>` が無かったのは、FWR の後でそのセルの入力が書かれたケース（または構造 op の後）で、sequential の strip は上の規則どおり。オラクル側の見落とし（後の入力書き込みを除外していない）であって sequential のバグではない。ただし、そのうち入力が Base に戻ったケースでは、Journal が上の古いキャッシュを残す。
- 修正案: `calc_inputs` の `cached` に入るセル（最後の内容書き込みが FWR）について、その FWR の seq より後に**内容を書き込んだ**入力があれば、正味の比較によらず seed として扱う（sequential と同じ「後の入力書き込みで strip」。Journal の strip ⊆ sequential の strip は保たれる）。上の 3 呼び出しを、`Twin::finish`（キャッシュ比較あり）のテストにする。

### M3（Major）: この head で oracle 1 の 2 テストが落ちる（CI の test ジョブが赤になる）
- 根拠: `cargo test -p ooxml-xlsx --lib journal::tests::oracle1::` を 2 回流して 2 回とも:
  - `oracle1_with_chart_sheets`: 上の M1（`cache/written` 節）。ランダムなシードなので毎回ではないかもしれないが、2 回とも落ちた。
  - `the_generator_hits_every_op_family_and_some_refusals`（`TestRunner::deterministic()` の固定シード）: `full restores {"formula": 6, "value": 28, "shared": 35}` で `n("inline") >= 1` を満たさない（oracle1.rs:1597）。
    この差分で生成器（`wval_all_s` の FWR のテキストと値）が変わり、固定シードのストリームが変わったためとみられる（inline 文字列の全体 restore が 0）。固定シードなので CI でも落ちる。既知の `[dimension]` フレーク（#505）とは別物。
- 修正案: M1 を直す。生成器のテストは、inline の全体 restore を引く op を足すか、ストリームの変化に強い形にする（下限を下げるのではなく）。`test result:` の行をすべて確かめる。

### M4（Major）: oracle 1 が M2 を検出できない（`cache_written` の免除と、今回広げたチャートの許容）
- 根拠:
  - `p_cache` の `cache/dependency` 節と、それに続く 2 つの節は、`rec.cache_written` のセルを免除したまま。免除が終わるのは（round 1 の修正で）そのセル自身への非 FWR の内容書き込みだけで、入力への書き込みでは終わらない。新しい `cache/written` 節は「残った `<v>` が書いた値に等しい」しか見ないので、M2 の古い 10 も通る。
  - `chart_output_allowance` は `written` に入ったセルの点を、書いた値なら無条件に許す。owner 決定（PR #278 M1、ADR-0024 の J3e-a の note）で許されたのは「**内容と入力が Base に戻ったセルの Base キャッシュ**」だけで、書いたキャッシュは対象外。
    新しいテスト `a_chart_over_a_written_cache_whose_input_came_back_to_base_is_allowed` の入力（FWR の後に `A2` を書いて戻す）は、まさに sequential が「後の入力書き込み」で strip するケースで、M2 を直せば Journal も strip して許容が要らなくなる。今の形では、FWR 時に入力が Base と違っていた M2 の古い点も同じ許容で通ってしまう。ADR に裏付けの無い許容。
- 修正案: `cache_written` の免除（と `cache_values`）を、そのセルの入力（グラフ上の前件）に内容書き込みがあった時点でも終わらせ、`cache/dependency` で strip を求める。M2 を直したうえで、チャートの許容の `written` 分岐を外す（外せないなら、FWR 時の入力が最終と等しい場合に限る根拠を ADR の note に書いて owner に確認する）。
  Open question 1 の肯定の検査は、「最後の内容書き込みが FWR で、その後にそのセルの入力への内容書き込みも構造 op も無いセルは、両側とも書いた値を `<v>` に持つ」に条件を絞れば、決定的に入れられるはず。

### m1（Minor）: ADR-0023 の U4b-2 note の「Known edge」が古い
- 根拠: note は「a pre-drop `clear_range` reads a formula cell with a pending strip through its stale `<v>` … errs in the Journal」と書いているが、round 1 M2 の修正（`clear_targets` の mask）で解消した。R2 の FWR 免除（FWR を書いたセルは snapshot に戻さない）も note に無い（PR 本文にはある）。
- 修正案: note を更新し、R2 の FWR 免除（M1 の修正後の形）と M2 の規則を書く。

### m2（Minor）: FWR の後の同テキストの `set_formula` は R1 で skip され、書いたキャッシュが残る（sequential は消す）
- 根拠: `C1` に `FormulaWithResult("A1*2", 99)` → `formula("C1", "A1*2")`。sequential は `<v>` なし、Journal は `<v>99</v>`（`fullCalcOnLoad` は両者なし）。R1 の状態比較がキャッシュを含まないため（Base のキャッシュについて J1a (a) が認めた振る舞いと同じ）。
  入力が変わっていなければ値は呼び出し側が与えたものなので、データの誤りではない。M2 を直せば、入力が変わったケースは R3 が strip する。
- 修正案: 意図した差として note に書く（または、FWR を書いたセルでは R1 の比較にキャッシュを含める）。P は等しく、oracle に影響しない。

## 確認して問題が無かったこと（プローブ。コミットしない）
- Open question 2 の内容書き込みの側（スタイルは M1）: FWR(99) → 数値 → Base と同じテキストの数式（`write_changed_cells`、`CellCall`、`write_cells` のどれでも）→ Journal は Base の `<v>2</v>` に戻す（`A1 = 1` なので正しい。J1a (a) で認められた R2 の挙動）。入力を変えた後に同じ順で書くと、両者 strip で一致。書いた値が黙って消える経路や、古い Base キャッシュが入力の変わった後に残る経路は見つからなかった。FWR(99) → FWR(Base と同じ 2) も一致。
- FWR の後に入力を変えたまま、FWR と入力を同じバッチ（両方の順序）、自己参照の FWR（`A1 = A1*2`、`A2 = SUM(A1:A3)`）、依存元を持つセルへの FWR、FWR の後の行挿入、FWR の後のスタイルだけの書き込み → キャッシュと `fullCalcOnLoad` が一致。
- truncate: FWR → 入力 → `truncate(1)`、FWR → 値 → 数式 → `truncate(1)`、FWR → 行挿入 → `truncate(1)`（replay）、M1 の入力の最後を `truncate(2)` で切る → いずれも、前置き部分だけを適用した sequential と一致。
- Err ⇒ Journal 不変: `Twin::same` が全呼び出しで確認（M2 の mask 経路を含む）。`clear_targets` の mask 付きでも、エラーを返すセルの順序は行優先のまま。
- splice の値の `DateTime`/`Duration`: `OpKind::Splice` を組み立てるのは Journal 内部（`splice_input`）とテストだけで、公開 API からは届かない。PR 本文の「Not done」として follow-up でよい。
- `journal::tests::range_writes`（PR のテスト 26 件）は通った。`journal::tests::oracle1::` の結果は M3。
- 他の open PR: #515（`journal/mod.rs`、`journal/tests/{mod,oracle1}.rs`）がファイルで重なる。意味上の干渉は見当たらない。マージ順による文面の衝突に注意。#513・#491・#507 は round 1 のとおり。

## 判定
converged: no（Blocker 0 / Major 4 / Minor 2 / nit 0）

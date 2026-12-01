# PR #206 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1b @ 55c26ea6d0cd23be8ea4eba7d335b99b8111b5a3

## 結論（先に）
`commit.rs` の新しいガード（seed も style seed も formula-set change もなければ `finish_calc` を飛ばす）は R3 どおり。
style seed だけのとき、formula-set change、R2 の restore、merge_clearing、テキスト付き hyperlink のそれぞれで
`finish_calc` が走り、行・列プロパティだけのときは走らないことをプローブで確かめた。どの場合も sequential の結果と R3 に合っている。
各述語は ADR の記述から弱められておらず、手で入れた変異 10 個をすべて検出した。
ただし Journal 側の `fullCalcOnLoad` 述語は、R3 どおりの出力を拒否する入力がある（M1）。
また main（#199 J1c1）との衝突は機械的に解けない（M2）。**converged: no**。

## 前ラウンドの解消状況
（round 1 なので対象なし）

## 検証したこと
- ガード（merge した木で、J1c1 のバリア op も入れて確認）: Journal と sequential の strip と flag を並べて比べた。
  - 行の高さ、列幅: どちらも strip なし・flag なし・calcChain あり。
  - `set_font(A1)`（style-sensitive）: style seed で `finish_calc` が走る。B1/C1/E1 を strip し flag を立てる。sequential と同じ。
  - 書いて元に戻す（R2）: Journal は何も strip しない。sequential は 3 つ strip する（安全側の差）。
  - 元に戻したあとに別セルへ style 書き込み: Journal は C1/E1 を strip する（sequential の部分集合）。
  - 新しい式: calcChain を削除し flag を立てる。
  - `merge_clearing("B3:C3")`: D3/E1 を strip し flag を立てる。テキスト付き hyperlink: seed になる。テキストなし: 何もしない。
  - ガードの変異（`style_seeds.is_empty()` の条件を外す）は cache 述語で検出できる。ただし既存のテストでは落ちない（m1）。
- 述語の変異（Journal の出力を手で書き換え、`check_side` にかけた）。以下はすべて検出した。
  - 依存先 C1 に古い `<v>` を残す、`Sheet2!A1` に古い `<v>` を残す
  - `fullCalcOnLoad` を落とす（依存先があるケースと、formula-set change だけのケースの両方）
  - sst の `@count` を誤らせる、`@uniqueCount` を誤らせる
  - 参照されない session xf を足す
  - `dimension` を変更セルより小さくする
  - 変更セルの無い Sheet2 で `dimension` を広げる
  - A5 から `f` を消しても calcChain を残す
  - 無関係な A5 を余計に strip する（`p_strip_subset` で検出）
- 循環性: キャッシュの両半分、sst、indices、calcChain の期待値は Base と出力のバイトから計算しており、循環していない。
  `dimension` は Journal 自身の changed set に依存する（m2）。
- Generator: PR head で `OOXML_J0_CASES=1000` の oracle1 は 2 tests ok（193 s）。journal の全テストは 159 ok。
- proptest の regression 行: この PR は oracle1.txt に 5 行、poi.txt に 21 行を足し、既存の行は消していない。
  ただし main 側（#199 以降）にある `23e32ebc…`（oracle1）と `ca7af95f…`（poi）がこのブランチにはまだ無い（M2）。

## Findings

### M1（Major）: Journal 側の `fullCalcOnLoad` 述語が、R3 どおりの出力を拒否する
- 根拠: Base は `A1=1, C1=A1*2 <v>2</v>`。ops は `set_number(C1,5)`、`set_number(A1,9)`、`set_formula(C1,"A1*2")`。
  順序を入れ替えた `A1, C1, C1` も同じ結果になる。
  C1 は R2 でスナップショットに戻り、`content_seq` は None になる。A1 が seed なので `finish_calc` は C1 を strip し、
  flag を立てる（`stripped` / `others` による。R3 の「strip set has a cell」に当たる）。sequential の flag も立つ。
  ところが `Pair::finish` は `Journal side: fullCalcOnLoad: true in the output, expected false` で panic する。
  原因は `p_cache` の Journal 腕が、`beyond` と strip の判定で `rec.content_written` を除外していること。
  この集合はログが**狙った**セルで、最後に Base へ戻ったセルも含む。R3 の「written」は `finish_calc` の `written_keys`、
  つまり正味で内容が変わったセルである。同じ理由で、Base で `<v>` を持たない依存先が戻された場合
  （strip は無く、`others` だけが立つ）も誤って拒否する。
  このまま残すと、オラクルに合わせて Journal の flag を落とす「修正」を招く。R3 違反の方向である。
- 修正案: Journal 側の「written」を正味で内容が変わったセル（`content_differs(base, out, c, false)`）にし、strip は条件なしで数える。
  上の 2 つの順序を fixed case にする。

### M2（Major）: main（#199 J1c1）との衝突は機械的に解けない。merge 後に述語が成り立たない
- 根拠: PR は CONFLICTING。regression ファイル 2 つを和集合で解いても、
  `tests/mod.rs` の `plan_targets`（`OpKind::Barrier`）と `journal_record`（`Op::Barrier`）が非網羅 match でコンパイルできない。
  試しにバリアの targets を記録する仮実装で merge したところ、`unreferenced: dxfs entry 0 (a session item)` で次が落ちた。
  - `barrier::b11_add_dxf_reuses_an_equal_dxf_and_takes_no_sheet`
  - oracle1 の 2 つの generator
  `add_differential_format` は呼び出し側が index を受け取る明示的な追加である。R4 が回収する session item ではない。
- 修正案: main を取り込む。両方の regression 行を残す（`23e32ebc…` と `ca7af95f…` を含める）。
  2 つの record で、バリアの targets（テキスト付き hyperlink の anchor、merge_clearing で隠れるセルのうち値のあるもの）を
  `targets` と `content_written` に入れる。unreferenced 述語では AddDxf で足した dxf を除外する。
  merge 後のコミットで、バリア op を含めた generator を通すこと。

### m1（Minor）: ガードの style seed の分岐を落とす fixed case が無い
- 根拠: ガードを `seeds.is_empty() && !formula_set_changed` に変えても、journal の fixed / saved / r2 / commit テストは
  すべて通る（変異とは別の理由で落ちる b11 を除く）。落とせたのはレビュー用のプローブだけだった
  （`CELL("color",A1)` を含むブックへの `set_font(A1)`）。
- 修正案: そのプローブを fixed case にする。Journal が依存先を strip して flag を立てることを assert する。

### m2（Minor）: `p_dimension` の Journal 規則が、Journal 自身の changed set に頼っている
- 根拠: `journal_record` の `rec.changed = j.changed_cells()`。Journal が restore したセルを changed のまま残すと、
  規則 2（変更セルの無いシートは Base の `dimension`）が緩む。J1 のテストは 1 セッションなので、バイトから計算できる。
- 修正案: Journal の changed set と、バイトから計算した差分の和集合を使う。少なくとも assert で照合する。

### m3（Minor）: waiver の粒度が粗い。依存関係の `Err` を黙って捨てている
- 根拠: `check_docs` は、Base が述語全体を満たさないとき述語全体を免除する。
  例えば `uniqueCount` が古いサードパーティの Base では、Journal の `@count` 規則まで消える。
  Base の `s` が範囲外なら「unreferenced session item」も消える。
  また `p_cache` と `p_strip_subset` は `dependents(..).unwrap_or_default()` で、`Err` のとき half 2 が黙って空になる。
- 修正案: 免除は条項ごとにする。`dependents` の `Err` は panic させるか、免除したことを記録する。

### m4（Minor）: oracle 1 が保存するのは、fault から回復した Journal ではない
- 根拠: `Pair::finish` は fresh な Journal に replay して保存する。fault 注入や recover を経た Journal の `save` は、
  oracle 1 の述語にかからない。
- 修正案: PR 本文と ADR note に明記する。または、テストがその後に Journal を調べないケースでは、テスト対象の Journal を保存する。

### n1（nit）: 古い文言が残っている
- PR タイトル「Journal side awaits J1a」。
- ADR note の「behind `JOURNAL_SAVE_ENABLED` until `Journal::save` (J1a)」と「(open question for J1a)」。
- `saved.rs` の module doc（「joins once `JOURNAL_SAVE_ENABLED`」）。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 4 / nit 1）

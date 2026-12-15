# PR #278 レビュー（Opus, round 1）

対象: fix/xlsx-ej-chart-after-structural @ 5c236ee2656ba7825841c7ddb791c2f5e50c2b22

## 結論（先に）
構造操作後・キー付き書き込み後のグラフシートは P で一致するようになり、逐次経路は変わらない（`chart_strip` が `None` なら `would_strip_here` は副作用なしで `false`）。
ただし二つの Major がある。(1) 書いて元に戻した入力の後にグラフを足すと、P がまだ `xl/charts/chart1.xml` で食い違う。
(2) セルごとに `would_strip` を呼ぶので、範囲の大きさに対して二乗で遅くなる（20k セルで 163 s。逐次では 0.12 s）。
converged: no。

## 前ラウンドの解消状況
（round 1）

## 確認した点（問題なし）
- 逐次（Journal 外）: `chart_strip` を設定するのは `journal/sheets.rs` の `accept_sheet` だけ。`Workbook::clone` も `new` も `None` で初期化する。`read_range` は `value()` と `formula()` を同じ順で読むので、逐次のグラフ出力は main とバイト単位で同じ（コードで確認。既存の chart テストも通る）。
- `ChartSheet::prepare` は `add_sheet_part` の中で、どの変更よりも前に呼ばれる。シート挿入前の添字で範囲を読むので、`calc_inputs` の添字と合っている（position 0 のグラフシートでも確認）。
- 再実行: `replay_log` → `accept` → `accept_sheet` は同じ経路を通る。`calc_inputs` はその時点の tracked と carried から作るので、追記時と同じ入力になる。構造操作 → グラフ → 書き込み → グラフ → `rebuild` のプローブで P が一致した。
- 以下のプローブで P が一致した: グラフの後に依存元へ書き込む（グラフのキャッシュは両側とも残る）、スタイルに依存するブックで A1 を太字にしてから `C1:E1` のグラフを足す、数式を書いてから `A1:C5` のグラフを足す、保存（epoch の境界）の後にグラフを足す。
- ワークシート上のグラフ（`Worksheet::insert_chart`）は Journal の op に無い（`op.rs` に `InsertChart` が無い）。今は同じ対処は要らない。
- 他の PR との干渉: #279（`refresh_chart_caches`）も `read_range` を使う。逐次では `chart_strip` が `None` なので影響しない。refresh を Journal の op にするときは、同じように `chart_strip` の設定が要る（下の m2）。

## Findings
### M1（Major）: 書いて元に戻した入力の後のグラフシートは、P がまだ一致しない
- 根拠: `oracle_workbook("A1:C5")` に `num("A1",5.0)`、`num("A1",1.0)`（Base の値）、`AddChart(Sheet1!$C$1:$C$3)` を適用し、`Pair::finish` を呼ぶ。結果は `P differs at xl/charts/chart1.xml: 1571 bytes vs 1805 bytes` で、Journal 側だけが C1 と C2 の値を持つ。
  スタイルでも同じことが起きる。`sensitive_workbook()` に `Font(bold)` と `StyleIndex(0)` を適用してから `C1:E1` のグラフを足すと、`chart1.xml` が 1542 bytes と 1707 bytes で食い違う。
  逐次側は最初の書き込みの時点でキャッシュを消している。Journal 側の `would_strip` は R3 の正味の規則（§4.4、§7.1 R3 の (c)「Style seeds are net」）に従うので、元に戻したセルを seed にしない。
  シートの `<v>` では「Journal 側の削除は逐次側より少ない」が §9.1 の許される差だが、グラフのキャッシュはその値をコピーしたもので、P では等号で比べられる。PR が言う「Journal のグラフ = 逐次のグラフ」は、正味の規則と逐次の規則が一致する場合にしか成り立たない。
- 修正案: 二つのどちらかを owner が決める。(a) グラフが読む値を「逐次側が消したもの」（呼び出しごとの seed の和）に合わせる。(b) §9.1 の許される差に「グラフキャッシュの点が、Journal 側で保持された有効な `<v>` と等しい」を加え、P の射影でそう扱う。
  (b) のほうが R3 の趣旨（Journal はより少なく消す）と整合する。決まるまでは、このケースを ignored テストとして Open question に残す。

### M2（Major）: 範囲のセルごとに `would_strip` を呼ぶため、二乗の計算量になる
- 根拠: `large_workbook(n)`（`K = A*2` の数式列）に対し、Journal で `insert_cols(11,1)` を行ってから `AddChart(Sheet1!$K$1:$K$n)` を足す。release ビルドで n=2000 が 0.51 s、n=4000 が 2.08 s、n=20000 が 163 s。逐次の同じ操作は 0.12 s。
  `would_strip` は呼ぶたびに cone と `calc_strip_deps` を作り直し、削除される各セルについて `plan_strip` がシートの `sheetData` を 1 回走査する（`edit.rs` の `would_strip` / `plan_strip`）。1 列 2 万行のグラフは普通の入力で、実際には固まったように見える。
- 修正案: `read_range` の呼び出し（または AddChart 1 回）ごとに `pending_strips(&inputs)` を 1 回計算して `HashSet` で引く。`pending_strips` が別シートの理由で `Err` を返すときだけ、セルごとの `would_strip` に戻る。
  大きな範囲の時間に上限を置く回帰テスト（または `measure.rs` の計測）を付ける。

### m1（Minor）: `chart_strip` のリセットが panic のときに走らない
- 根拠: `journal/sheets.rs` の `self.shadow.chart_strip = None;` は `apply_seq` が戻ったときにしか実行されない。`apply_seq` の中で panic すると、shadow に `Some` が残る。
  今のところ `read_range` を通るのは AddChart だけで、次の AddChart が値を上書きするので、出力は変わらない。
  ただし #279 の refresh や、ワークシート上のグラフが Journal の op になると、古い入力のまま正規化された読み取りが起きる。
- 修正案: drop guard（`scopeguard` 風の小さな構造体）でリセットする。または `apply_seq` を包む関数の中で `take()` する。

### m2（Minor）: `would_strip` の `Err` が AddChart の拒否になり、逐次側と分類がずれる
- 根拠: `would_strip_here` の `?` で、strip の妥当性エラー（`plan_strip` の OutOfOrder など）が `read_range` の `Err` になり、`JournalError::Op` として返る。逐次側はこの呼び出しを受け付けるので、`Pair::step` の「片方だけ拒否」に当たる。
  既定の方針では、逐次側が先行の書き込みを拒否するので起きにくい。この経路は試験されていない。
- 修正案: `would_strip` の `Err` は「削除なし」と扱わず、Internal か Unsupported に分類する。M2 の `pending_strips` を使う形にするなら、そのフォールバックで同じ扱いにする。あわせて文書に書く。

### 参考（このPRの指摘ではない）
`oracle_workbook` に `num("A1",5.0)` を適用してから `SheetCall::Add`（position 1）を行うと、グラフ無しでも `sequential side: [calcChain] calcChain: kept although the formula-cell set changed` で落ちる（シート追加の後のハーネス側の述語）。グラフを足した場合も同じ。J2e (#270) で確認するとよい。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 0）

# PR #278 レビュー（Opus, round 4）

対象: fix/xlsx-ej-chart-after-structural @ a214847746a98374129b156c094605eddd998225
（origin/main に対する製品コードの差分全体を独立に見直した）

## 結論（先に）
製品コードに Blocker/Major は見つからなかった。round 1 の M2、m1、m2 は解消している。
ただし、M1 の許容を判定するテスト側の比較が owner 決定 (1) の条件を満たさない。「セルの内容と入力が Base に戻っている」ことを見ておらず、
この PR が直した元の不具合（戻していない入力の古いキャッシュ）を受け入れる。
converged: no（Major 1。修正はテストだけで済む）。

## 前ラウンドの解消状況
- M1（round 1）: owner 決定 (1) により差は許容。比較の正確さは下の M3。
- M2（round 1）: 解消。`large_workbook(20000)` の `K1:K20000`、release ビルド:

  | 直前の操作 | 逐次 | Journal |
  | --- | --- | --- |
  | `insert_cols(11,1)` | 0.121 s | 0.243 s（round 1 は 163 s） |
  | A1 への書き込み 1 件 | 0.110 s | 0.133 s |
  | A 列への書き込み 2,000 件 | （直前の操作なしで計測） | 0.116 s |

- m1（round 1）: 解消（コードで確認）。入力は操作ローカルの引数で、Workbook に状態は無い。panic は注入していない。
- m2（round 1）: 解消。投影の失敗は `Internal`。失敗後の shadow は byte-identical で、続けて書き込み、AddChart、`rebuild`、`save` が通るのをプローブで確認した。
- m3（round 2）: 解消。

## 確認した点
- live と replay: 書き込み → （戻す／戻さない）→ グラフ → 後続の書き込み、数式、行挿入 → `rebuild` で、ブック全体がバイト単位で一致。
- Journal 外のグラフ経路: 入力は `None` で、`CacheMask::None` は `value()`、`formula()` を main と同じ順に読む。コードで確認した。main のビルドとの出力比較はしていない。
- 101 の件: `cargo test -p ooxml-xlsx --lib chart` を既定 feature で 3 回（各 15 passed）、`--all-features` で 3 回（各 16 passed）。6 回とも exit 0。以前の 101 は再現せず、原因は不明のまま。
- head の CI: 確認時点で `test, clippy, codegen --check` は pending、ほかは pass。
- `charts` / `journal` / `sheet_ops` / `edit` に触る open PR: #270 #276 #285 #288 #294。中身の衝突は調べていない。

### `noise_overlapping_a_chart_source_is_net_zero_in_both_outputs` への変異
空のテストではない。手書きの変異 3 個（debug、既定 feature）の結果:

| 変異 | このテスト | `chart_` の他のテスト |
| --- | --- | --- |
| A: グラフの入力で、元に戻したセルも seed にする（履歴依存） | 落ちる | 2 件落ちる |
| D: 戻したときに `content_seq` を消さない | 落ちる | 1 件落ちる |
| B: キャッシュをマスクしない | **通る** | 7 件落ちる |

B が通るのは、グラフの時点で noise が必ず正味ゼロだから。B は他のテストが捕まえる。

## Findings
### M3（Major）: 許容の比較が、Base に戻っていないセルの古い値を受け入れる
- 根拠: `journal/tests/sheets.rs` の `chart_cache_allowed` と `finish_allowing_chart_caches`。`lookup` は Base のキャッシュを返すだけで、セルと入力が戻ったかを見ない。
  `SheetMutant::ChartReadsStaleCache` で `num("A1",5.0)`（戻さない）→ `AddChart(Sheet1!$C$1:$C$3)` → `finish_allowing_chart_caches` とすると **受理される**。
  Journal のグラフは古い 2 と 6 を持ち、これは J2e の元の不具合そのもの。owner 決定 (1) の条件と、ADR の「accepts exactly the case above」に反する。
- 影響の範囲: 今の呼び出しは入力を戻す 2 テストだけで、製品の誤りを隠してはいない。等級は owner 決定の受け入れ条件が未実装であることによる。生成テスト（J3e）で再利用すると不具合を隠す。
- 修正案: 参照セルとその（推移的な）入力の内容と関連スタイルを Base と比べ、戻っているときだけ `Some` を返す。上の変異ケースを `should fail` として加える。

### m4（Minor）: 許容の比較が `numCache` の点を正確に比べない
- 根拠: 次の差が、どれも `chart_cache_allowed` で `Ok(())` になる。
  - Journal 側だけに同じ `idx` の 2 つ目の点（値 99）がある
  - 最後の点の後ろに別の要素（`extLst`）がある
  - `c:pt` に `formatCode` 属性がある（逐次側と点が一致していても見ない）
  - 点の順序が違う
- 拒否されるもの: 数式参照の違い、別の part の違い、Base と違う値、逐次側の値と違う値または欠落。
- 修正案: Journal の XML から許容する点の要素だけを取り除き、残りを逐次側とバイト単位で比べる。

### m5（Minor）: グラフをまたぐ noise の固定順テストが無い
- 根拠: テストの noise は、書き込みと復元が両方ともグラフの前か、両方とも後。`A1=9` → グラフ → `A1=1` では F と L の P が `xl/charts/chart1.xml` だけで食い違う（プローブ）。決定 (2) で等号を外した本来のケースだが、挙動が固定されていない。
- 修正案: この順を 1 件加え、差がグラフのキャッシュだけであることを確かめる。

### n1（nit）: セルごとのフォールバックは線形より遅い
- 根拠: 別シートの順序違反で全体の plan が失敗する入力を `add_chart_sheet_with_inputs` に直接渡すと、release で 1k/2k/4k/8k セルが 6.7/13/36/104 ms（いずれも `Ok`）。伸びは線形を超えるが、round 1 の規模ではない。20k は測っていない。
  Journal からは、先行の書き込みと行挿入が同じ理由で拒否され、この経路に届かなかった（`out_of_order_dependent_workbook`）。

### n2（nit）: ADR の note に古い文が残る
- 根拠: 「Sequential parity across normalized net-zero writes and chart-input overlap in across-epoch oracle noise remains open」が、直後の owner 決定と矛盾する。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 2）

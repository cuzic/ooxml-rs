# PR #278 レビュー（Opus, round 5）

対象: fix/xlsx-ej-chart-after-structural @ 6ae8e24c2286501d147f79b51bb26268bbf7fc6d
（round 4 の head a2148477 からの差分と、main の取り込み 2 件）

## 結論（先に）
製品コードに新しい変更は無く、Blocker/Major も見つからなかった。
ただし許容の比較は、round 4 のプローブは拒否するようになったが、まだ 2 つの形で J2e の元の不具合を受け入れる（M4）。どちらもテスト側の修正で済む。
m5 の F と L の差は実在する。作者のテストは逐次と Journal を比べており、比べる相手が違う。
converged: no（Major 1）。

## 前ラウンドの解消状況
- M3: 一部解消。round 4 のプローブ（stale-cache 変異、`A1=5` を戻さない）は拒否される。残りは M4。
- m4: round 4 に挙げた 4 例は解消。Journal のグラフ XML を書き換えて `chart_allowance` 全体を通し、`idx` の重複（同値、異値）、`extLst`、`c:pt` の `formatCode` 属性（共有点も）、順序、`ptCount`、`formatCode`、違う値がどれも拒否された。残りは m6。
- m5: 未解消（下の m5）。
- n1: 変更なし（follow-up）。n2: 解消。

## 確認した点
- 製品コード: `origin/main` との merge-base からの製品差分（`crates/`、パスに tests を含むものを除く）は a2148477 と head で行数が同じ 425 行、`crates/*/src` の +/- 行は完全に一致。5fd25b91 が触るのは `journal/tests/` の 2 ファイルと ADR だけ。
- 取り込み 3560b028 と 6ae8e24c: `git show --remerge-diff` は両方とも空（手書きの衝突解消なし）。
- stale-cache 変異で、戻していない入力。次はどれも拒否される: 直接（`C1=A1*2`）、2 段と 3 段の推移（`F1=C1+1`、`F2=F1+1`）、範囲（`SUM(A1:A3)` の A3）、列全体、定義名（`SUM(MyRange)`）、別シート（`Sheet2!A1` と、それを読む `Sheet1!F3`）、内容のある A1 の太字。
- 逆側: 製品のまま `A1=5 → A1=1 → グラフ → A1=5` は、最終出力の A1 が Base と違うので拒否される。許容より厳しい側で、今のテストには影響しない。
- panic テスト `a_panic_in_add_chart_leaves_the_journal_as_if_never_attempted` は意味がある（`--all-features`、手書きの変異）:

  | 変異 | 結果 |
  | --- | --- |
  | 復旧で replay せず、poison を消す | 落ちる |
  | 復旧のあとに AddChart がログに残る | 落ちる |
  | グラフ適用後に panic し、replay しない（shadow にグラフが残る） | 落ちる |
  | グラフ適用後に panic し、復旧は正常 | 通る（製品の復旧が正しい） |
- 変異なしの `cargo test -p ooxml-xlsx --lib --all-features chart`（プローブ込みのビルド）: 19 passed、1 ignored。
- `journal` のテスト全件は debug で 5 分を超えたので止めた（結果なし）。
- 実行しなかったもの: workspace 全体のテスト、clippy、`codegen --check`（CI に任せた）。PR 本文の「58 fixture で main とバイト一致」は再実行していない。
- CI: 確認時点で `test, clippy, codegen --check` は pending、ほかに失敗は無い。
- 同じファイルに触る open PR: #270 #276 #285 #288。中身の衝突は調べていない。

## Findings
### M4（Major）: 許容の比較が、まだ 2 つの形で戻っていない入力の古いキャッシュを受け入れる（M3 の残り）
どちらも `SheetMutant::ChartReadsStaleCache` を付けて `chart_allowance` が `Ok(1)` を返す。

- (a) **Base に無いセルのスタイル。** 生 XML の Base に `C5=CELL("format",B9)`（8）、`D5=C5+1`（9）を置く（B9 は存在しない）。
  `B9` を太字か `0.00` にして（戻さない）→ `AddChart(Sheet1!$C$5:$F$5)` は受理される。変異なしなら逐次と Journal は一致するので、受理された差は不具合そのもの。
  原因: `source_back_to_base` が使う `content_differs_in` は、片側にだけあるセルが空（値も数式も無い）ならスタイルを見ずに「同じ」とする。
  owner 決定 (1) の「style-sensitive な入力も含めてすべて Base に戻っている」に反する。
- (b) **グラフの後に戻した入力。** `A1=5` → `AddChart(Sheet1!$C$1:$C$3)` → `A1=1` は受理され、Journal のグラフは古い 2 と 6 を持つ。
  スタイル版（`A1` 太字 → グラフ → `StyleIndex(0)`）も同じ。
  原因: 比較が最終出力だけを見て、グラフを追加した時点の状態を見ない。ADR の note は「written and reverted **before the chart**」と書いている。
  同じ操作列の `a_write_straddling_…` は、正しいキャッシュを C3 だけと固定している。許容はそれと矛盾する値を通す。
- 影響の範囲: 今の呼び出しは製品の誤りを隠していない。等級は round 4 の M3 と同じ理由による（受け入れ条件が未実装で、J3e で再利用すると元の不具合を隠す）。
  (b) だけなら、owner 決定を「最終出力で戻っていればよい」と読めば Minor。(a) はどちらの読みでも条件に反する。
- 修正案: (a) 片側だけにある空セルは、もう片側の実効スタイル（行、列、既定）と比べる。(b) グラフを追加した直後の Journal 出力を `Pair` から取って `source_back_to_base` に渡す。両方を `the_chart_allowance_needs_the_cell_and_its_inputs_back_to_base` に加える。

### m5（Minor、継続）: グラフをまたぐ noise の F と L の差は実在し、テストが無い
- 根拠: round 4 のプローブを `history.rs` の `drive`（F は noise なし、L は noise あり）で再実行した。3 例とも `f_results` は等しく、P の差は `xl/charts/chart1.xml` だけ。

  | noise → グラフ `C1:C3` → noise | F のキャッシュ | L のキャッシュ |
  | --- | --- | --- |
  | `A1=9` … `A1=1` | 2, 6, 7 | –, –, 7 |
  | `A3=9` … `A3=3` | 2, 6, 7 | 2, –, 7 |
  | `C1=9` … `C1==A1*2` | 2, 6, 7 | 9, 6, 7 |

- 作者が再現できなかったのは、`Pair`（逐次と Journal）で比べたため。その 2 つは確かに等しく、両側とも C3 = 7 だけという値も正しい。
  stale-cache 変異でこの新しいテストは落ちるので、テスト自体は有効。ただし round 4 の指摘（F と L）とは別のもの。
- 許されるか: 決定 (2) の範囲内（グラフの入力と重なる noise では F と L の等号を求めない）。製品の不具合ではない。
  決定 (1) の許容では説明できない。それは逐次と Journal の比較で、3 行目は L の値 9 が F の 2 と違う。
- 修正案: F と L の固定順テストを加え、差がこの 1 part だけであることと、両側のキャッシュを上の表の値で固定する。
  `A1` と `A3` の例は stale-cache 変異で F と L が等しくなるので、この変異を殺す。PR 本文の「not reproduced」も直す。

### m6（Minor）: 範囲の外の `idx` を持つ点を受け入れる
- 根拠: `lookup` が `idx` を範囲の長さで制限しない。グラフ `Sheet1!$C$1:$C$2`（`ptCount` 2）の Journal 側に `<c:pt idx="2"><c:v>7</c:v></c:pt>`（範囲外の C3 の値）を足すと `Ok(1)`。
- 修正案: `idx` が参照範囲の長さ（`ptCount`）以上なら拒否し、負例を加える。

### n3（nit）: `idx` の字面を比べない
- 根拠: `strict_point` は `idx` を `usize` に変換するので、許容される点の `idx="00"` を受け入れる。
- 修正案: `idx.to_string()` と元の字面の一致も見る。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）

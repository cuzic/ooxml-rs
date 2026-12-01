# PR #197 レビュー（Opus, round 1）

対象: core/xlsx-ej-c3b @ 2c679424f7807e1d5731a637eed64dd7ac067874

## 結論（先に）
`plan_calc_strips` への切り出しは純粋な移動で、`finish_calc` の挙動は変わっていない（既存 44 テスト緑、ランダム照合で `pending_strips == finish_calc が実際に消した集合`）。
ただし `would_strip` は「R3 の strip 集合への所属」と一致しない入力がある（style seed が自分の依存になる配列 anchor の結果セル）。
また `would_strip` 1 回の費用が formula 数に対して 2 乗で、2 万式の鎖では集合全体の計算の 160 倍かかり、§6.1 が per-cell を選んだ理由（費用）と逆になる。
converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## プローブの概要（コミットしていない）
- ランダム照合（ライブセッション）: 1〜2 シート、4×4 に数値・式（`+`、`SUM` 範囲、別シート参照、`INDIRECT`、`NOW()`、`CELL`、自己参照、解析できない `1+`）、
  静的/動的配列、共有式グループを置いた Base を作り、Deferred のセッションで 1〜5 個の書き込み（値・キャッシュ付き式・キャッシュ無し式・書式）を行い、
  Journal と同じ規則で seeds / written / cached / style_seeds（追記時の `style_sensitive()`）を組み立てる。グラフの事前構築あり/なしを半々。
  各 seed について、ライブの `would_strip`（全セル）・`pending_strips`・新規に開いた同じバイト列での `pending_strips`・`finish_calc` が実際に消した集合の 4 つを比較し、
  プローブ前後の `to_bytes()` 一致と、Err のときの byte-identical を確認。5,300 seed、不一致 0（うち 4,485 は strip 集合が空でない）。
- fixture 照合: `reference/fixtures/xlsx`（synthetic を含む 28 個、`o1_everything_*`、`o1_shared*`、`o1_arrays` など）で、
  ランダムな seeds / cached / style_seeds（自己セルを含む）20 通りずつ、計 560 回。不一致 0、Err の組は両方 Err で byte-identical。
- 既存の `finish_calc_tests` と `pending_strips_tests` は 44 件すべて緑。`finish_calc` の差分は判断部分の移動と `plan.cells` の追加だけで、apply 側の順序は同じ。

## Findings

### M1（Major）: style seed が自分自身の依存になる配列 anchor では、`would_strip` が `pending_strips` / `finish_calc` と食い違う
- 根拠: `plan_calc_strips` は style seed ごとの walk から自分の formula id と自分のセルだけを除き、`d.results` に残った自分の結果 rect は
  そのまま strip に回す（「results stay」）。一方 `would_strip` の結果セル側（`anchors_covering` → `dependent_of_inputs`）は、
  anchor の位置が style seed と同じなら `(sh, at) != target` で style seed を丸ごと飛ばすので、その anchor は依存でないと判断される。
  再現（`pending_strips_tests` の `check` に追加して確認）: `o1_arrays.xlsx` の B1 を `<f t="array" ref="B1:B3">A1:A3*2+C1</f>`、
  C1 を `<f>B1+1</f>`、G1 を `<f>CELL("row",A1)</f>` に書き換え、seeds 無し、`style_seeds = [(0, B1, 1)]`。
  `finish_calc` と `pending_strips` は C1 と B1:B3 を消すが、`would_strip(B1)` / `(B2)` / `(B3)` は `false`
  （`would_strip(sheet 0, B1)` で left false / right true）。§6.1 の「`would_strip` は R3 の strip 集合への所属で、独自の条件を持たない」（round 8 m2）に反し、
  J1 の normalized read が、保存後に消えるキャッシュを読ませる。2 セル以上の循環（anchor → 他のセル → anchor）でも同じで、
  循環参照を含むブックは実在する（ADR が自己循環と style seed を扱っているのもそのため）。
- 修正案: 結果セル側の判定では style seed の自己除外をかけない（anchor が自分の style seed から `reaches` で到達できるなら依存とする）。
  自己除外は formula 側だけに残し、上の再現をテストに加える。

### M2（Major）: `would_strip` 1 回の費用が formula 数の 2 乗で、集合全体の計算より桁違いに遅い
- 根拠: `reaches` は呼び出しごとに census 全体から `by_si` を作り直し、訪れた式の precedent rect ごとに `census.alive()` を全走査する
  （`edit.rs` の `reaches` 内 `for (fid2, c2) in self.census.alive()`）。さらに `dependent_of_inputs` / `strip_later_cell` は style seed ごとに `reaches` を回す。
  計測（release、A1 に値、A2..An に `A{k-1}+1` の鎖、seed は A1）: n=3,000 で `pending_strips` 3.2 ms / `would_strip(末尾)` 103 ms、
  n=20,000 で `pending_strips` 28 ms / `would_strip(末尾)` 4.56 s（1 セルの判定が集合全体の約 160 倍）。
  §6.1 が per-cell を選んだのは、集合全体を getter ごとに計算する費用（1,500 組で約 8 s）を避けるためで、この実装では 1 回の getter が
  それを上回る。doc コメントは費用を書いているが、ADR の前提（per-cell は集合全体より安い）と逆になる。
- 修正案: 位置からの逆引きを毎回の全走査にしない（`by_si` と、sheet・行ごとの formula 位置・結果 rect の索引を 1 度作って使う。
  もしくは既存の `Graph` の bucket 索引を逆向きにも持つ）。最低でも `by_si` と precedents のメモをセッションで共有し、
  鎖 2 万式での `would_strip` を `pending_strips` 以下に収める計測を PR 本文に載せる。

### m1（Minor）: `pending_strips` が `Err` の入力で、`would_strip` は他シートのセルに `Ok` を返す
- 根拠: `pending_and_would_err_byte_identical` 自身が示すとおり、strip の正当性エラーは `plan_strip` が触ったシートでしか起きないので、
  `would_strip(0, A1)` は `Ok(false)`、`pending_strips` は `Err`。バイトは変わらない（確認済み）が、「所属」と言えるのは集合が定義できるときだけ。
- 修正案: doc コメントに「集合が Err のとき、`would_strip` は対象セルのシートが関係しない限り Ok を返す」と書くか、J1 の View がどちらを正とするかを ADR の note に書く。

### m2（Minor）: 他の open PR との衝突の可能性
- 根拠: #182 と #187 も `crates/ooxml-xlsx/src/edit.rs` / `graph.rs` に触る。挙動の干渉は見ていない。
- 修正案: 先にマージされた側に合わせて main を取り込む（Codex）。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 2 / nit 0）

# PR #286 レビュー（Opus, round 3）

対象: impl/0023-u4a-read-range @ e6cb7442c0825c6dbb89288d7eff69611141a434

## 結論（先に）

converged: yes。Blocker と Major は 0。§5.2〜§5.6 の規則はソースの確認とプローブで満たしていた。
残りは census 停止時の端のケース、テストの穴、悪意ある入力での計算量で、follow-up でよい。
レビュー時点で CI の `test, clippy, codegen --check`、Python binding（ubuntu / windows）、`libreoffice` は pending。
**マージ前に全緑を確かめること**。

このレビューは round 1 として 281abf55 で始めた。途中で head が進み、別の Opus レビューが round 1 / 2 の名前で入ったため、
上書きせず round 3 とした。指摘 ID は続き番号。

実行したもの（debug ビルド）:
- e6cb7442: `--test read_range` 16 件が通過。merge の計算量プローブ（m7）。
- 46de1940: `--test read_range` 15 件、lib の read_range 2 件、手書きプローブ 6 件、変異 5 個。
  46de1940 から e6cb7442 の差分はテスト 1 件、ADR の note、レビューファイルだけで、`src/` は同じ。
- workspace 全体のテスト、clippy、codegen は手元で回していない（CI に任せた）。

## 前ラウンドの解消状況

- round 1 M1: 解消。`load_context` を外す変異で `same_handle_reads_after_a_grid_edit_on_the_second_sheet` が
  `worksheet.rs:717` の panic で落ちる。
- round 1 m1: 寿命とエラー伝播は解消。フックは 1 か所にあり、逐次経路は `None` を渡す。候補の選び方は m4。
- round 1 m2: 挙げられたケースは追加済み。残りは m6。
- round 1 m3 / n1 / n2、round 2 n3: 解消。
- round 2 m4: 未解消（U4c の課題として ADR の note にある）。U4a にフックの呼び出し元は無いので Minor に同意する。

## 依頼された判断

- **oracle 1 の比較方法は正当**。`tests/package.rs` の `pkg1_zero_edit_passthrough`（P0-PKG-1）は無編集の保存を
  `assert_l1_except` で比べる。ADR-0001 も、raw copy でも zip コンテナはバイト単位で同一にならないと書く。
  U3 の `extent_reads_preserve_fixture_bytes` も、読み取り前後の保存と L1 を比べる。
  この PR はそれに加えて generation と dirty part も見る。読み取りが原因の差を見逃す穴ではない。
  ADR-0023 oracle 1 と #281 の「入力とバイト単位で同一」は文言が強すぎる（n4）。
- **性能の形（§5.7）**: 行と列の index を範囲で切り、1 回だけ走査する。`DateKind` は style ごとに memo、
  shared string は generation つき index を使い、セルごとの census 走査は無い。1M セルの計測は U4c の範囲で、していない。

## Findings

### m5（Minor）: census が止まったとき、`ref` つきで本文が空の shared cell が `Text("")` を返す
- 根拠: プローブ。`<f t='shared' si='4' ref='A1:B1'></f>` と、未知の `cm` を持つセルのあるシートで `Text("")`。
  census が止まっていなければ `Unavailable("no shared master")`。census は本文が空なら master としない（`census.rs` の `finish_cell`）が、
  `read_range.rs` の `missing_census` の分岐は `ref` の有無だけを見る。§5.3 は member 自身の空の `f` を返すことを禁じる。
- 修正案: `ref` が無いか、本文が空なら `Unavailable("census incomplete")` にし、テストを足す。

### m6（Minor）: 次の 2 つの変異がテストで落ちない（挙動はプローブで正しい）
- 根拠:
  - `Elapsed` の `value >= 0.0` を外しても 15 件すべて通る。§5.2 の「負の Elapsed は `Number`」に assert が無い。
  - `Formats::kind` の registry が有効な側を `None` にしても 15 件すべて通る。style の書き込み後に日付を読むテストが無い。
  - 参考: Time の腕を外す変異と、`date1904` を false に固定する変異は落ちる。
- 加えて、oracle 5 の「依存セルを持つ**値**を書いた後」のケースが無い（あるのは数式の書き込みだけ）。
  プローブでは依存セルが `Blank` になり、`v` は増えなかった。
- 修正案: 3 ケースを足す。registry のテストは、有効化の前後で同じセルの `RangeCell` が一致することを見る。

### m7（Minor）: 重なった merge で計算量が merge 数 × 面積になる
- 根拠: 同じ `A1:CV1000`（100,000 セル）の `mergeCell` を並べたファイルを読むと、1 個 11.5 ms、50 個 128 ms、200 個 482 ms。
  ほぼ線形に増え、件数の上限は無い。ファイルは信頼しない入力で、`max_cells` ではこれを抑えられない。
  `result.assign` を使う array の範囲も同じ形（こちらはソースを読んだだけ）。重なりの無い正常なファイルでは面積が上限になる。
- 修正案: 重なりを検出したら役割を `None` にし、`roles_incomplete` を立てる。または塗った総数に上限を置く。

### m8（Minor）: `Workbook::read_range` はシートを解決してから面積を判定する
- 根拠: `worksheet_ref` → `worksheet_at` → `load_context` が、未読み込みのシートの part を解析してから `RangeTooLarge` を返す。
  結果の `Vec` の確保、style、shared string はすべて判定の後で、`Worksheet::read_range` の判定は先頭にある。
  §5.5 の「before any allocation」を結果の確保と読めば満たす。
- 修正案: 判定を関数に分けて Workbook 版の先頭でも呼ぶ（`NoSuchSheet` との優先順が変わる）か、今の順序を note に書く。

### m9（Minor）: LibreOffice で固定した shared formula の fixture は、今の main の仕組みを土台に作れる
- 根拠: `.github/workflows/libreoffice-check.yml` は LibreOffice 25.2.7.2 を SHA256 で固定して入れ、`tools/lo-check/check.py` が
  `manual-check` の出力を変換して再計算を照合する。今の照合は値と数式の有無が中心で、member の数式文字列は比べていない。
  この job で shared group を変換し、member の数式を取り出せば oracle 5 の期待値になり得る（LO の出力形式は確かめていない）。
- 修正案: U4c か別の Issue で fixture を作る。U4a のマージ条件にはしない。

### n4（nit）: U4a の note の位置と、未決のままの oracle 1
- 根拠: note は文書の末尾（Review response の後）にあり、`## Post-acceptance notes` の U1〜U9 と離れている。
  「whole-input archive equality is open」とあるが、上の判断のとおり既存の L1 の基準で足りる。
- 修正案: U3 の節の後へ移し、oracle 1 を L1 と読み取り前後の一致として書く（owner が確認する）。

## 他の PR との干渉

#289（U3b）も `worksheet.rs` と ADR-0023 を触る。46de1940 との `git merge-tree` では衝突は出なかった。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 6 / nit 1。Minor は新規 m5〜m9 と、持ち越しの m4）

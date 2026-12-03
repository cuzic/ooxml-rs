# PR #278 レビュー（Opus, round 6）

対象: fix/xlsx-ej-chart-after-structural @ 5a655306ae7b11292af4621fdfe72ddc65c3412b
（round 5 の head 6ae8e24c からの差分: 5a655306 と、main の取り込み 862c6c18）

## 結論（先に）
Blocker/Major は無い。`save(prefix)` の上に作る素のグラフとの厳密比較は、round 5 の M4 (a)(b) をどちらも拒否する。
比較の両側が同じ不具合で誤る場合も、`save(prefix)` 自体が `Pair::finish` の述語で検査されるので落ちる（下の変異の表）。
converged: yes（Minor 1 は follow-up でよい）。

## 前ラウンドの解消状況
- M4: 解消。round 4 のプローブ、(b) の値とスタイル、(a) の B9 は stale-cache 変異で「plain chart と違う」として落ちる。同じ操作列は、(b) の値を除き、変異なしで通ることもテストにある。(b) の値の変異なしは下の総当たりで通った。
- m5: 解消。F と L の両方のキャッシュが round 5 の表の値で固定されている。変異は意図した assert（1 行目の L が 2, 6, 7 になる）で落ちる。3 行目はこの変異では落ちない（ドキュメントコメントのとおり）。
- m6: 解消。範囲の判定を外すと `the_chart_allowance_is_exact` が落ちる。
- n3: 解消。字面の判定を外すと同じテストが落ちる。
- n1: 変更なし（follow-up）。

## 確認した点
- 製品コード: 5a655306 が触るのは `journal/tests/` の 3 ファイルと ADR-0024 だけ。製品の差分は main の取り込みから来る `charts/refresh.rs` と `charts/source.rs` だけ。
- 取り込み 862c6c18: `git show --remerge-diff` は空。main の `read_range` の変更（`checked_mul`）は、この PR の `read_range_masked` に入っている。
- 独立性: 素のグラフは `save(prefix)` を開き直した `Workbook` の逐次 API で作り、`inputs` なしなので strip の計算を通らない。
  ただし `save(prefix)` は `plan_calc_strips` と `calc_inputs_before` をグラフと共有する。共有部分の誤りは `Pair::finish` の cache 述語（Journal 側）が捕まえる。
  述語は製品の依存グラフ（`Workbook::dependents`）を使うので、グラフ自体の誤りはこの比較の対象外。
- 手書きの変異。「prefix」は `the_stale_cache_mutant_fails_the_prefix_comparison`、「chart」は名前に chart を含む既存テスト 20 件（prefix のテストは名前が合わず、含まれない）。

  | 変異 | prefix | chart |
  | --- | --- | --- |
  | `would_strip` が常に false | 通る | 落ちる（1） |
  | `pending_strips` が空 | 落ちる | 落ちる（10） |
  | 共有の計画でスタイル seed を無視 | 落ちる（cache 述語） | 通る |
  | 共有の計画で内容 seed を無視 | 落ちる（cache 述語） | 落ちる（8） |
  | 共有の計画で構造の strip を無視 | 通る | 落ちる（3） |
  | 入力のスタイル seed を空に（保存とグラフ） | 落ちる（cache 述語） | 通る |
  | 同（グラフだけ） | 落ちる（比較） | 通る |
  | 入力の内容 seed を空に（保存とグラフ） | 落ちる（cache 述語） | 落ちる（7） |
  | 同（グラフだけ） | 落ちる（比較） | 落ちる（6） |
  | 9 行目のスタイル seed だけ落とす（保存とグラフ） | 落ちる（cache 述語） | 通る |
  | 同（グラフだけ） | 落ちる（比較） | 通る |
  | 構造の入力を空に（グラフだけ） | 通る | 落ちる（2） |
  | 戻したセルも seed にする（グラフだけ） | 落ちる（比較） | 落ちる（3） |

  14 回の実行（変異なし 1、変異 13）で、どの変異も少なくとも片方で落ちる。変異なしは両方通る。
- 総当たりのプローブ（コミットしない）: 3 つの workbook × 9 操作の 2 個の列 × グラフの位置 2 通り = 486 例を、変異なしで prefix の比較に通した。486 例すべて `Ok`。操作は A1、A3 の値、C1 の数式、A1 と B9 のスタイルで、書いて戻す列も、グラフをまたぐ列も含む。構造編集と保存の後の Journal は含まない。
- 適用範囲: prefix の比較を呼ぶのは上のテスト 1 つだけ。書いて戻す形でないグラフのテストは、逐次と Journal の P またはグラフの part を厳密に比べるので、prefix の比較より弱くない。この branch の生成オラクルはグラフシートを生成しない（`SheetCall::AddChart` を作るのは固定のテストだけ）。
- テスト（変異もプローブも無い head、debug、`--all-features`）: `--lib journal` は 459 passed、14 ignored。`--test charts` は 48 passed、3 ignored。
  `Cargo.lock` は追跡されていないので、`--offline` で解決するためにメインの checkout のものをクローンにコピーした。
- CI（head 5a655306）: 8 ジョブが pass。`test, clippy, codegen --check` は確認時点で pending。マージ前に緑を確認すること。
- 実行しなかったもの: workspace 全体のテスト、clippy、`codegen --check`。
- 同じファイル（`journal/tests/{sheets,history,predicates}.rs`、`charts/source.rs`）に触る open PR: #270 #302。中身の衝突は調べていない。

## Findings
### m7（Minor）: prefix の比較が、許容を使う 2 つのテストと構造編集に掛かっていない
- 根拠: `a_chart_after_an_input_written_and_reverted_…` と `a_chart_after_a_style_written_and_reverted_…` は `finish_allowing_chart_caches`（許容だけ）で終わる。値の版は prefix のテストに同じ列があるが、「スタイルを書いて戻し、その後でグラフ」は無い。
  ヘルパは `OpInput` の列だけを取り、`step_structural` の操作を渡せない。「構造編集と、書いて戻す入力の後のグラフ」のテストは無い。
- 影響: 今の製品は正しい（スタイルの版は上の 486 例に含まれる）。構造編集だけの列は厳密な逐次比較が守る。
- 修正案: 2 つのテストを prefix のヘルパに通す。構造編集を渡せるようにするのは、生成オラクルにグラフを入れる J3e と一緒でよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

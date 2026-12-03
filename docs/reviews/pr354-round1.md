# PR #354 レビュー（Opus, round 1）

対象: impl/0023-u4c-read-range-journal @ a0907bfa2ba90a940a859cb70c98fe7a27ebf7fc

## 結論（先に）

converged: no。Major 1。値の誤りは見つからなかったが、`Journal::read_range` は保留中の変更があると数式や配列結果の数の 2 乗で遅くなる。
10,000 行の配列結果で 14.4 秒、4,000 行の累計列で 6.8 秒かかる（同じ strip 集合を 1 回で求めると約 2 ms）。
PR の bench は数式が 1 つのシートしか測っておらず、これが見えない。

実行したもの（release、`tools/heavy.sh` 経由、`ooxml-xlsx` の lib の一部だけ）:
- 性能プローブ（M1）。load average はビルド前 12.1、計測直後 5.5。1 回ずつの計測。
- この PR のテスト 5 件、手書き変異 7 個、追加プローブ 2 件。
- 双子の oracle を 3,000 ケース、Reload law の oracle を 2,000 ケースで 1 回ずつ。どちらも通過。
- crate 全体と workspace のテスト、clippy、codegen は回していない。レビュー時点で CI の `test, clippy, codegen --check` は pending、ほかは pass。
  **マージ前に全緑を確かめること**。

## 前ラウンドの解消状況

この PR の初回ラウンド。#286 round 3 の持ち越しは次のとおり。
- m4: 解消。strip の候補は `anchor_result_rects` で決まり、`would_strip` の開始点（セルの数式か、それを覆う anchor）をすべて含む。
  候補を `result_range()` を持つ anchor に限る変異は `range_read_strips_spill_results_even_without_display_roles` で落ちる。
  `#SPILL!` の矩形、その中の普通の値と rich text、配列の役割が不完全な場合が入っている。
- m7・m8・m9・m10: タスク仕様で範囲外。

## 確かめた挙動

| 項目 | 結果 |
| --- | --- |
| broken → `settle()` → `refresh_inputs()` 1 回 → 共有の読み取り本体、の順 | ソースで確認 |
| `apply_steps` の途中で panic した直後の範囲読み取り | panic 前の値を返す（プローブ） |
| style だけの変更で `CELL("format",A1)` と依存セルが `Blank` になる | なる（プローブ） |
| R2 で戻したセルの cache が残り、その後の入力の変更で消える | 固定テストで確認 |
| `RangeTooLarge` / `OutOfRange` / `Broken` の後の Commit が、読まない場合と同一 | 固定テストで確認 |

| 変異 | 結果 |
| --- | --- |
| `would_strip` を常に false | 4 件で落ちる |
| `refresh_inputs()` を初回だけにする | 2 件で落ちる |
| 構造操作の strip を渡さない | Reload law の oracle で落ちる |
| 候補を `result_range()` のある anchor に限る | 1 件で落ちる |
| strip しても `rich_text` を残す | 1 件で落ちる |
| `settle()` を飛ばす | **落ちない**（m1） |
| `style_seeds` を渡さない | **落ちない**（m2） |

## Findings

### M1（Major）: 範囲読み取りがセルごとに strip 計算を組み立て直し、2 乗で遅くなる
- 根拠: `journal/read_range.rs` の hook が、cache を持つ候補セルごとに `Workbook::would_strip` を呼ぶ。1 回の呼び出しが次の仕事をする。
  - `Graph::cone` が census 全体の長さの `Vec<bool>` を確保し、後ろ向きの cone を数式の解析からやり直す。
  - `calc_strip_deps` が全 seed の `HashMap` / `HashSet` / `Vec` を作り直し、style seed ごとに 1 回歩く。
  - `strip_positions` が、そのセルを覆う結果の矩形を**全セル**走査する。
- 計測（「集合 1 回」は同じ inputs での `pending_strips` 1 回。「shadow」は mask なしの読み取り）:

  | シート | 保留中の書き込み | shadow | 集合 1 回 | `Journal::read_range` |
  | --- | ---: | ---: | ---: | ---: |
  | 独立した `K=A*2` が 10,000 個（110,000 セル） | 1 | 25 ms | 0.03 ms | 44 ms |
  | 同上 | 1,500 | 25 ms | 3.1 ms | 1,858 ms |
  | 累計列 `A(n)=A(n-1)+1`、1,000 行 | 1 | 0.3 ms | 0.5 ms | 431 ms |
  | 同、2,000 行 | 1 | 0.6 ms | 1.0 ms | 1,718 ms |
  | 同、4,000 行 | 1 | 1.0 ms | 2.0 ms | 6,844 ms |
  | 配列結果 `B1:B2500` | 1 | 1.1 ms | 0.6 ms | 920 ms |
  | 同 `B1:B5000` | 1 | 2.3 ms | 1.0 ms | 3,592 ms |
  | 同 `B1:B10000` | 1 | 4.7 ms | 2.0 ms | 14,385 ms |

  行数を 2 倍にすると 4 倍になる。外挿では、10,000 行の累計列で約 43 秒、100,000 行の配列結果で約 24 分（計測していない）。
  どれも普通のファイルで、`max_cells` の既定値よりずっと小さい。
- 規則: Issue #281 の U4c 1 は「判定をセルごとに組み立て直さない」とする。`refresh_inputs()` は 1 回だが、判定は組み立て直している。
  §5.7 も 1 回の走査と、呼び出しごとの前計算を求める。ADR-0024 §6.1 が集合全体を避けるのは、setter と getter が交互に来る
  単一セルの読み取りのためで、1 回の呼び出しで多くのセルを読む場合には当てはまらない。
- 修正案: `charts/source.rs` の `CacheMask` と同じ形にする。seed・style seed・structural がすべて空なら何も消さない。
  そうでなければ `pending_strips` を 1 回呼んで集合で判定する。`Err`（ほかのシートの strip 不能）のときだけ、今の `would_strip` に戻す。
  値の意味は変わらない（`would_strip` は `cell ∈ pending_strips` と定義されている）。
  bench に、累計列、配列結果、多数の保留中の書き込みのケースを足し、PR 本文の Journal の数値を差し替える。
  仕様の「`would_strip`」という文言から離れる点は、ADR-0023 の U4c note に書く。

### m1（Minor）: `settle()` を飛ばす変異がテストで落ちない
- 根拠: `settle()` を外しても、この PR の 5 件はすべて通る。Issue #281 が変異の例に挙げている。挙動は正しい（上の表のプローブ）。
- 修正案: `a_read_after_a_panicked_write_is_the_pre_panic_read` と同じ注入（`ApplyStep::LaterTarget` の panic）で、
  直後の `read_range("A1:A3")` が panic 前の値を返すテストを足す。

### m2（Minor）: `style_seeds` を渡さない変異がテストで落ちない
- 根拠: `inputs.style_seeds = &[]` でも 5 件すべて通る。双子の oracle は内容の書き込みだけを引き、
  Reload law の fixture には style に依存する数式が無い。挙動は正しい（上の表のプローブ）。
- 修正案: `sensitive_workbook()` の `A1` に font を書き、`read_range("A1:E1")` の `C1` と `E1` が `Blank` になるテストを足す。M1 の修正後も残す。

### n1（nit）: Reload law の oracle のケース数は `OOXML_J1_CASES` で決まる
- 根拠: `journal/tests/normalized.rs` の `cases()` は `OOXML_J1_CASES`、双子の oracle は `OOXML_J0_CASES` を読む。PR 本文は変数名に触れていない。
- 修正案: PR 本文に、増やすときの変数名を 2 つ書く。

## 依頼範囲のほかの判断

- 双子の oracle が「Base の内容を変える書き込みを、座標ごとに 1 回だけ」に絞るのは妥当。逐次経路は書き込みごとに strip し、R3 は正味の変更を見るので、
  上書きや復元では両者が正しく食い違う。上書き、clear、構造操作、style は Reload law の oracle が引く。
- bench: 3 つの入力とも open 以下。shared string の 2.49 倍は目標の 2 倍を超えるが、gate ではなく、原因と案が書いてある。再計測はしていない。
- style index の扱いは Open questions にあり、仕様どおり。

## 他の PR との干渉

- #336 は `graph.rs`（テスト用の `dump` の追加だけ）と `journal/tests/oracle1.rs` を触る。`git merge-tree` では `oracle1.rs` が衝突し、
  これは main とだけ合わせたときには出ない（`journal/tests/mod.rs` と `predicates.rs` の衝突は main とだけでも出る）。後から入る側が解く。
- #322 は `journal/mod.rs` を触る。`git merge-tree` で衝突は出ない。R3 の style seed を変える PR なので、m2 のテストは後から入る側で確かめる。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）

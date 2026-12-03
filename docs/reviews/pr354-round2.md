# PR #354 レビュー（Opus, round 2）

対象: impl/0023-u4c-read-range-journal @ 68d09af6cd89d1c91fdd29fb4bae2a395ad03e31

## 結論（先に）

converged: yes。round 1 の M1・m1・m2・n1 はすべて解消した。試した入力では、読み取り値とエラーは修正前の経路（セルごとの `would_strip`）と同じで、グラフ側の挙動も変わっていない。
新しい指摘は Minor 1（小さい範囲の読み取りが、変更の影響を受ける数式の総数に比例して遅くなった）で、follow-up でよい。

見たのは a0907bfa からの差分（修正 e82ac536 と、main bfce1b0b の取り込み）。実行したもの（release、`tools/heavy.sh` 経由、`ooxml-xlsx` の lib の一部だけ）:
- 使い捨てのプローブ 4 件と、PR の計測テスト `journal_range_read_many_caches_cost` を 1 回。
- 名前に `range_read` / `refused_range` / `chart_sheet` を含むテスト。変異なしで 20 件通過、3 件は ignored。2 つの oracle は既定のケース数。
- 手書き変異 6 個。
- crate 全体と workspace のテスト、clippy、codegen は回していない。レビュー時点で CI の `test, clippy, codegen --check` と `libreoffice` は pending、ほかの 7 ジョブは pass。
  **マージ前に全緑を確かめること**。

## 前ラウンドの解消状況

- M1: 解消。1 回の計測で、累計列は 2,000 行 2.01 ms / 4,000 行 4.03 ms、配列結果は 5,000 行 3.21 ms / 10,000 行 6.43 ms。どちらも 2 倍のサイズで 2.0 倍
  （load average は計測の前後とも 7.43 / 7.49 / 11.28）。PR 本文の 1.62 / 3.33 / 2.32 / 4.67 ms より遅いが、倍率は同じ。
  `pending_strips` が `Err` の経路に残る 2 乗は、ADR-0023 の U4c note に条件と上限が書かれている。
- m1: 解消。`settle()` を飛ばす変異は `range_read_settles_a_panicked_write` で落ちる。
- m2: 解消。`style_seeds` を渡さない変異は `range_read_masks_style_sensitive_caches` で落ちる。
- n1: 解消。PR 本文に `OOXML_J0_CASES` と `OOXML_J1_CASES` がある。

## 確かめた挙動

| 項目 | 結果 |
| --- | --- |
| グラフ: inputs が無いとき | `PendingCacheMask::None`。以前の `read_range` も `read_range_masked` を `None` で呼んでいたので、同じ経路（ソース） |
| グラフ: `projection_failed` | 立つのは以前と同じく `would_strip` が `Err` を返したときだけ。`None` と `Planned` は `Err` を返さない（ソース）。`chart_sheet_limits_strip_errors_to_source_cells` も通る |
| Journal: `None` のとき | 3 種の seed が空なら strip の候補が無く、`would_strip` は常に false。保留なし、R2 で戻した直後（seed 0 件）、保存直後で、値と `rich_text` と `has_formula` が以前の経路と同じ（プローブ） |
| Journal: `pending_strips` が `Err` | Sheet2 の行が順序違いの入力で、Sheet1 は影響するセルだけ `Blank`（数式、配列の anchor と結果）、Sheet2 は `OutOfOrder`。どちらも以前の経路と同じ。shadow の `to_bytes()` は読み取りの前後で同一（プローブ） |
| 存在しないシート | plan を先に作るが、エラーは以前と同じ `NoSuchSheet` |
| #340（`numFmtId=" 14 "`） | styles registry の有効化の前後で `RangeRead` が同一（`Date`）。保存して開き直した値も同じ（プローブ） |
| #344（関係の走査で完全な XML を要求） | `RegistryPlan` と関係の削除だけの変更で、範囲読み取りは通らない（ソース） |
| 取り込みコミット | `git show --remerge-diff` は空。手での解消は無い |

`Err` の入力は、Journal の `append` が先に同じ `OutOfOrder` で拒否したので、`calc_cache` の inputs を直接差し替えて作った。
この経路は、試した書き込みでは普通の操作からは届かない。

| 変異 | 結果 |
| --- | --- |
| `None` の判定で `style_seeds` を見ない | 1 件で落ちる |
| `None` の判定で `structural` を見ない | 5 件で落ちる（グラフ 4、Reload law の oracle 1） |
| `pending_strips` の `Err` を `None` にする | グラフのテスト 1 件で落ちる（Journal の範囲読み取りのテストでは落ちないが、判定は共有） |
| 集合を引くシートを常に 0 にする | 3 件で落ちる（グラフ 1、oracle 2） |
| `settle()` を飛ばす | 1 件で落ちる |
| `style_seeds` を渡さない | 1 件で落ちる |

## Findings

### m1（Minor）: 小さい範囲の読み取りも、毎回ブック全体の strip 集合を作る
- 根拠: `Journal::read_range` は、範囲の大きさや候補の有無に関係なく、呼び出しごとに `pending_strips` を呼ぶ。
  `B(n)=$A$1+1` が並ぶシートで `A1` に保留中の書き込みを 1 つ置き、1 セルを読んだ時間（5 回の平均。load average は実行後に 8.25 / 7.70 / 11.63）:

  | 数式の数 | 読むセル | セルごとの `would_strip`（以前の経路） | 今の `Journal::read_range` |
  | ---: | --- | ---: | ---: |
  | 約 25,000 | `C1`（数式なし） | 0.35 ms | 12.4 ms |
  | 約 25,000 | `B2` | 0.40 ms | 12.8 ms |
  | 約 100,000 | `C1`（数式なし） | 1.4 ms | 60.2 ms |
  | 約 100,000 | `B2` | 1.6 ms | 61.8 ms |

  値は正しい。round 1 の修正案どおりの実装で、その案が見落としていた面。今の入口は crate 内だけなので、利用者への影響はまだ無い。
  公開する U8 では、小さい範囲を繰り返し読むループや、書き込みと交互に読む使い方で効く（ADR-0024 §6.1 が単一セルの読み取りで避けている費用）。
- 修正案: 候補セルが 1 つ以上あるときだけ plan を作る。さらに plan を `calc_cache` と同じ generation で持ち回るか、候補が少ないときは `would_strip` を使う。U8 の前の follow-up でよい。

## 他の PR との干渉

`git merge-tree` で確かめた。
- main（f0391904）: 衝突なし。
- #336: `journal/tests/` の `mod.rs`・`oracle1.rs`・`predicates.rs` が衝突する（round 1 と同じファイル）。後から入る側が解く。
- #322: 衝突なし。style seed を変える PR なので、後から入る側で `range_read_masks_style_sensitive_caches` を確かめる。
- #276: `docs/adr/0018-…` だけが衝突する。この PR が触るファイルではない。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

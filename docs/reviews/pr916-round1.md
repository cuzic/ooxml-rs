# PR #916 レビュー（Opus, round 1）

対象: fix/oracle-move-window @ b73237157472b5930ce18c7c2fc6b788384c3a3a

## 結論（先に）
#910 の panic は直っている。行窓を作るのは `Model::apply`（行の構造 op）と `apply_sheet` の Copy だけで、
列は窓が `MAX_COLS` 全幅なので起きない。model を使う経路はすべて `oracle1::drive` を通るので、塞ぎ漏れは見つからなかった。
ただし、フラグを立てる条件が広すぎる。スキップされる op の約 4 分の 3 は、実際には窓の外にセルを置かない move が原因で、
whole-column move と、そのあとの同じシートへの行 op やコピーの組み合わせは、生成器のカバーから完全に外れる（m1）。
挙動は正しいので converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと
- 窓を作る箇所: `model.rs` の `apply`（`Axis::Row` のときだけ `ROW_WINDOW` に切り詰める）と、`apply_sheet` の
  `SheetCall::Copy`（コピー先の行軸を `ROW_WINDOW` で作る）。列軸は `MAX_COLS` 全体なので列方向の panic は起きない。
  Add・Move・Delete のシート op は軸を作らない。
- model を持つ `Pair` に生成器の op を流すのは `oracle1::drive` だけ（compaction・fast・truncate・bisim の L1・normalized・
  view・ledger_j2・twenty_k はどれも `drive` を経由する）。bisim の L2（`steps_of`）、fast/truncate の replay、
  history.rs と splice.rs の独自の `drive` は Journal どうしの比較で、model を使わない。poi.rs の `r.resolve` は
  Structural と SheetOp で `unreachable!` になるので、窓を作る op が来ない。sheets.rs、ledger.rs、by_id.rs、copy.rs は
  固定の op 列で、move を含まない。
- fault 経路: `reachable(MoveRange)` は `[]` なので、move は必ず `p.step` を通り、フラグが立ち漏れることはない。
- seed: 3 件とも Issue の通りに compaction.txt、fast.txt、truncate.txt に入っている。
- `OOXML_FULL_ORACLES=1`、テスト名で絞り、1 スレッドで、#910 の 3 テストと
  `move_range::the_move_generator_logs_moves_and_each_case_replays` を、下の m1 の狭い条件に差し替えて回した。
  4 件とも緑（seed は panic しない）。

## Findings
### m1（Minor）: `past_window_cell` を立てる条件が広く、窓の外にセルを置かない move でも行の構造 op とコピーを捨てる
- 根拠: 条件は `range.last.row + rows.max(0) >= ROW_WINDOW` で、次の 2 種類の move でもフラグが立つ。
  - `MoveG` の kind 6（whole column、`last.row = 1_048_575`、`rows = 0`）。セルのある行は変わらず、窓の外にセルは行かない。
  - kind 4 のうち `dr` が偶数のもの（最終行の 1 つ先へ動かす move）。`OutOfSheet` で拒否されるので何も動かない。
  
  生成器だけを 480 ケース引いたプローブ（drive なし、`TestRunner::deterministic`）の結果は次の通り。
  行の構造 op とコピーを合わせた数のうち、PR の条件で捨てるものと、
  `rows > 0 && last.row + rows >= ROW_WINDOW && last.row + rows <= 1_048_575` の場合に捨てるものを比べた。

  | 生成器 | 窓を作る op | PR で捨てる | 狭い条件で捨てる |
  | --- | --- | --- | --- |
  | `structural_case_s` | 534 | 29 | 4 |
  | `focused_case_s(Move)` | 466 | 109 | 31 |
  | `focused_case_s(Structural)` | 933 | 41 | 8 |

  既存の `past_model_window` は、行軸ができた後の kind 4 と kind 6 の move をすでに捨てている。
  そのため、この PR のあとは、whole-column move と同じシートの行 insert/delete、または whole-column move のあとのコピーが、
  どちらの順でも生成されたケースで走らない。move_range.rs にも、この組み合わせを扱う固定テストは無い。
  `Pair::past_window_cell` の doc comment（「A move put a cell past …」）とも食い違う。
- 修正案: 条件を `*rows > 0 && end >= ROW_WINDOW && end <= 1_048_575`（`end = last.row + rows`）に狭めるか、
  move を受け入れたときだけフラグを立てる。上の狭い条件で #910 の seed 3 件と move 生成器のテストが通ることは確認した。
  fixture には `ROW_WINDOW` より下の行にセルが無いので、窓の外へセルを出すのは `rows > 0` の move だけになる。
  一度窓の外に出たセルを後の move がさらに動かすときは、フラグはもう立っている。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

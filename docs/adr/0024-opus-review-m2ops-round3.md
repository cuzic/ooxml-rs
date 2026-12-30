# ADR-0024 post-acceptance note「Three ops for ADR-0039 M2」レビュー（Opus, round 3）

対象: `docs/adr-0024-m2-ops` @ `b74f5421`（PR #844）。round 2 からの差分は `docs/adr/0024-xlsx-edit-journal.md` の 10 行だけで、ほかのファイルは変わっていない。

## 結論（先に）

round 2 の M1、m1、n1、n2 はすべて解消した。差分が新しい Blocker や Major を持ち込んでいないことも確かめた。
**converged: yes**（Blocker 0 / Major 0）。

## 前ラウンドの解消状況

- M1: 解消。拒否条件は「`cellStyleXfs` か `cellStyles` の表が無い、または読める項目が無い（`count="0"` を含む）」になった。
  registry が既定スタイルを `cellXfs[0]` から取るのは `csx.count == 0` のとき（`registry/styles.rs` L1374–1377）なので、この条件はそれと同じ範囲を覆う。
  空の表に対する Err ⇒ byte-identical の固定ケースもある。`cellStyles` が空なだけの Base も拒否するのは安全側に倒した過剰拒否で、許容範囲。
  項目がすべて `mc:AlternateContent` の中にある表は、既存の「registry が追加できない表」の拒否に当たる。
- m1: 解消。oracle 1 の cache 述語の変更は、静的配列（とデータテーブル）の anchor だけが対象になった。R3 の seed 規則（`result_range()`、`census.rs` L90–95）と同じ範囲で、動的配列は #845 に残る。
- n1: 解消。`dimension` を広げる対象は「この session の配列書き込みで content が変わった anchor」になった。
- n2: 解消。R3 の 2 つの walk（strip set と strip-later）が同じ helper を使うと書かれた。

## Findings

なし。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

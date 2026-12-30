# PR #879 レビュー（Opus, round 2）

対象: impl/opx-m3-comments @ eb62e9caf25903c16fc21c69fc7efa4ceabc7c15（round 1 の修正 ecd0d26c..eb62e9ca を中心に確認）

## 結論（先に）
M1 は直っている。終点がグリッドを超えるときは始点を左（上）へずらし、箱の大きさを保ったまま終点を最後の列・行の内側に収める。
サイズの無い note の出力は変わらない。m1・m2・n1 も直っている。修正コミットで新しい Blocker/Major は入っていない。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`vml.rs` L288–297 で始点を `min(start, MAX*unit - 1 - size)` に丸める（計算は下記）。端のセルのテスト
  `the_anchor_end_stays_inside_the_grid_at_the_edges`（XFD1、A1048576、XFD1048576、XFC1048575 に 100000×100000）が付いた。
- m1: 解消。`remove_comment` は、note がある merged の非 anchor セルを `MergedCell` で拒否する。note が無ければ no-op のまま。
  Python のテストで拒否後のバイト同一を確かめている。読み出しが note を返す点は § 10 の c85 の行に書き足された。
- m2: 解消。§ 10 に threaded のセルへの書き込みと `= None` の行が足され、c84 に記録と known-differences の expect が足された。
- n1: 解消。`#[expect(…)]` になった。

## 確認したこと（問題なし）
- **終点の計算**: `MAX_COLS = 16384`、`MAX_ROWS = 1048576`。始点の px は `MAX_COLS*64 - 1 - w` 以下なので、
  終点の px は `MAX_COLS*64 - 1` 以下になり、`end_col` は 16383 以下、`end_x` は 63 以下になる。行も同じで、`end_row` は 1048575 以下。
  - XFD1・300×79: 端の分岐で始点は (16380, 49)。px にすると 1048369 で、上限 1048575 - 300 = 1048275 を超えるため、
    (16379, 51) へずれる。終点は (16384*64 - 1) から (16383, 63) になる。
  - A1048576・144×300: 始点の行は `MAX_ROWS - 5`、オフセット 14。px の上限 20971519 - 300 で丸められ、終点の行は 1048575。
  - XFD1048576・300×100: 列と行の両方が丸められる。
  - **100000 px の上限**: 列は `1048575 - 100000 = 948575 > 0`、行は `20971519 - 100000 > 0` なので、`saturating_sub` が 0 で止まる場合は無い。
    始点が A1 より前に出ることはなく、幅も削られない。u32 の範囲（最大 20971520）にも収まる。
- **サイズの無い note はバイト同一のまま**: 既定の 128×74 では、どの分岐の始点も上限を超えない。列の端は最大 1048369 で、上限は 1048447。
  最終行の始点は `MAX*20 - 86` で、上限は `MAX*20 - 75`。2・3 行前と `_` の分岐はそれより小さい。
  そのため丸めは効かず、`margin-left`/`margin-top` も含めて旧出力と同じになる。
- **後からの行・列の挿入（`comments/grid.rs`）**: `plan_note_grid` は Anchor の 2 つの角に `band.after` を通す。
  `ShiftRule::after`（`formula/structural.rs` L148–164）は、`next >= limit` なら `ShiftOffSheet` を返す。
  そのため、挿入で終点がグリッドの外に押し出される場合は拒否になり、範囲外の index は書かれない。これは修正前からの挙動である。
  削除の band が終点だけを含む場合も、`note anchor deletion` で拒否する（これも修正前から）。大きい箱ほど拒否に当たりやすくなるが、
  安全側の拒否であり、この PR で入ったものではない。
- **m1 の修正**: `stored_note` を先に評価するので、threaded のセルは従来どおり `ThreadedComment` になる。
  anchor セル（`m.first == at`）は従来どおり削除できる。拒否は op を積む前に返る。
- **c84**: threaded のセルへの代入で出る `RefusedError` は記録され、C2 の内容は元のまま（expect にフォールバックの本文がある）。
  scoreboard の集計は変わっていない（pass=73、known=38）。
- CI（eb62e9ca）: このレビュー時点で、types と changes 以外は pending だった。マージ前に全緑を確かめる。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

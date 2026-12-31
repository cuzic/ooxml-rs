# PR #870 review — round 1

Fixes #855. 対象 head は 39c79c86。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

## 確認したこと

- **直し方は #855 の調査コメントと ADR-0024 J2 の注記の規則どおり。** `It::Pre` が F の添字を持つ。L は、F 単独の実行で `f_results[i]` が `None`（受理）だった操作の前でだけ `Pre` を流す。oracle 4 の `ops_of(all)` も同じ条件で `Pre` を外す。
- **添字の整合。** 各 `FOp` は `f_plan_of` でちょうど 1 つの `It::F(i, ..)` になる（464/481/492/500/522 行）。`f_results` も F の順に 1 件ずつ積まれる。既存コードがすでに `fo.f_results[*i]` を同じ添字で引いている（792・800 行）ので、新しい `f_ok[*i]` も同じ前提に乗っている。
- **F の実行を変えていない。** F 側は `f_ok = &[]` で回り、`with_noise = false` のため `Pre` の腕に入らない。F の出力は変わらない。L で `Pre` を飛ばす範囲は、F で拒否された操作の直前の書き込みに限られる。拒否された操作は何も上書きしないので、ここに `Pre` を入れると L だけに値が残る。#855 はこの形だった。
- **固定テストと手元の結果（作者の報告）。** `no_pre_write_before_an_op_f_refuses` は調査コメントの最小ケースそのまま。`drive_journal` の `f_ok` 条件を外す変異で、Issue と同じ `table1.xml` の 369 対 368 バイトで落ちる。history の 39 件と clippy が通った。
- **範囲。** ライブラリ本体には触れていない。`across.rs` は形を合わせる 1 行だけ。

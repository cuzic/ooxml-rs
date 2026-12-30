# PR #899 review round 1

対象: fix/xlsx-898-chart-cache-allowance @ d0f6b6a07724035ebee232de95509ac8143f26df
converged: yes。

テストの oracle だけの変更（製品コードは変えていない）。#898 の判断（案 2）どおりになっている。

- `chart_cache_allowed` が sequential の点の欠けを許すのは、`stripped(f, idx)` が真の点だけ。
  `stripped` は、sequential の出力でその点の元のセルが `is_array_result_cell` かどうかを見る。
  これは、シートの part の P がキャッシュとして扱うセルと同じ分類で、新しい規則は作っていない。
- 値が変わった点（`pt(0,"5")`）と、strip されないセルの欠けは、これまでどおり拒否する（`the_chart_allowance_is_exact` に追加）。
- 変異: 欠けを無条件に許すと `the_chart_allowance_is_exact` が落ちる。欠けをまったく許さない（元の挙動）と、固定した回帰 Case が落ちる。
- Blocker/Major: 無し。Minor/nit: 無し。

# PR #289 レビュー（Opus, round 1）

対象: impl/0023-u3b-workbook-extent @ a343a7fb8fe8ec4476e1a9a55d5d30964d607e36

## 結論（先に）
`Workbook::used_range` / `first_free_row` は `worksheet_ref` で 1 回だけ解決して Worksheet 版へ委ねるだけで、
#223 の follow-up（m3・m4・n2）も揃っている。Blocker/Major なし。converged: yes。

## 前ラウンドの解消状況（PR #227 round 1 からの持ち越し）
- m3（Stored の列指定とシート全体の差）: テストで固定済み（`stored_append_row_counts_content_merges_only_with_a_column`）。
- m4（足りない変異）: 4 つ + Workbook 委譲の 2 つ、いずれもテストで落ちることを PR 本文に記録。
- n2（`declared_*` の出典）: 4 関数の表に `dimension/@ref` を明記。

## Open question への回答（設計者）
- 「列指定の Stored もマージを除くべきか」: **除かない（現状のまま）**。ADR-0023 §4 は `column: Some(c)` を
  mode によらず「列 c に内容のあるセルがある行、または列 c を覆う内容つきマージの行」と定め、`column: None` は
  `used_range(mode)` の 1 つ後と定めている。Stored の `used_range` は §3 で `stored_extent()` そのもの（マージを広げない）なので、
  二つが違うのは ADR の文言どおり。U3 の post-acceptance note の記述（「Stored は whole sheet ではマージで広げない」）とも合う。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

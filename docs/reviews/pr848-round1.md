# PR #848 レビュー（Opus, round 1）— ADR-0039 M2 D 行・列スタイル

対象: `016938ab`。ADR-0024 post-acceptance note「Three ops for ADR-0039 M2」(a) と照合した。

## 結論

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

- `LineStyle` は 1 グループの patch で、index を取らず返さない（F12）。`set_row_style` / `set_column_style` は現在の xf に対して計画し、既存セルは塗り直さない。note どおり。
- Journal: `RowCall::Style` / `ColCall::Style`、key は `RowProp::Style(group)` / `ColProp::Style(group)`。`apply_seq` は Part A を呼ぶので shadow・replay・oracle 1 が同じ経路を通る。
- 読み取り `row_style` / `column_style` は解決済みのグループを返す。

## Findings

### m1（Minor）: 列範囲が複数の run に分かれるとき、2 本目以降の `set_columns` の失敗で部分適用になりうる

`set_column_style` は run ごとに `set_columns` を呼び、1 本目の成功後にスタイルの計画を適用する。`set_columns` の失敗条件（`check_editable`、範囲、`AmbiguousColumns`）は同じ文書に対して 1 本目で先に出るので、現状では 2 本目だけが失敗する入力は作れない。今後 `set_columns` に run ごとの失敗条件が加わったら、計画を先に検証してから適用する形に直す。コードに shortcut コメントを付けるのは次の修正の機会でよい。

### n1（nit）: `column_style` は style が明示的に 0 の列も `None` を返す

Python 側では未設定の列と同じく `cellXfs[0]` として読まれるので、利用者から見た違いはない。

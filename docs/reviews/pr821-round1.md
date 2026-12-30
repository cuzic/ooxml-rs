# PR #821 レビュー（Opus, round 1）

対象: impl/opx-c3 @ ad8bc2e1dc879eca20d54f7a8d23562b84351b43

## 結論（先に）
merge/unmerge・列幅/行高・freeze_panes の配線は ADR-0039 § 5 に沿い、拒否はどれも書き込みの前に出る（byte-identical テストあり）。
Rust 側の追加は読み取り 1 本（`sheet_view_ids`）だけで、Journal の書き込み経路には触れていない。converged: yes。

## 前ラウンドの解消状況
（初回）

## Findings
### m1（Minor）: `cell.coordinate in ws.merged_cells` を拒否する
- 根拠: `worksheet/cell_range.py` `MultiCellRange.__contains__` が常に `UnsupportedFeatureError`。upstream（`cell_range.py` MultiCellRange.__contains__）は座標文字列か CellRange を受け、「このセルは結合範囲の中か」を調べるよくある書き方。安全側の過剰拒否。
- 修正案: `any(r.min_row <= row <= r.max_row and r.min_col <= col <= r.max_col for r in self.ranges)` で実装する（範囲文字列なら包含判定）。

### m2（Minor）: 最初の sheetView が view 0 でないとき、unfreeze も拒否する
- 根拠: `_core.py` `_set_freeze_panes` は `ids[0] != 0` を値によらず拒否する。凍結のない最初の view に `freeze_panes = None` を書く場合、upstream も何も変えないので、拒否の必要はない。安全側。
- 修正案: unfreeze かつ `pane()` が None なら何もせず戻る（follow-up でよい）。

### n1（nit）: `RowDimension._write` が `_stored()` を 2 回呼ぶ
- 根拠: `dimensions.py` の height=None の分岐。native の読み取りが 2 回走る。

## Open questions への意見
1. c46（merge 後の append が覆われたセルに当たる）: 拒否して何も変えないので、§ 6（fail closed）の既存の分類どおり known difference でよい。
2. 読み取りだけで `<col>` を作らないのは、ooxml-rs の局所性（T1）と一致するのでこのままでよい。
3. 最初の sheetView に書く案は、実際のコーパスに該当するファイルが出てから決める。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

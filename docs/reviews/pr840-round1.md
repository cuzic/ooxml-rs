# PR #840 レビュー（Opus, round 1）

対象: impl/opx-m2-cv @ 2600261e57dfd0cdd78019d6e558f08fa6b779f3

## 結論（先に）
Rust の op は変えず、binding の `color_arg` と `set_declared_font` の引数を広げただけで、色の theme/indexed/auto と Excel 製フォントのフィールドが書けるようになった。残る拒否（`outline`/`shadow`、明示の `False`）は書き込み前で byte-identical テストがある。#824 と n1 も入っている。converged: yes（Minor は main 取り込みのときに直す）。

## 前ラウンドの解消状況
（初回）

## Findings
### m1（Minor）: スナップショットの差が § 10 にもコーパスにも無く、note の「owner-chosen rule」は誤り
- 根拠: ADR の M2 C/V note。upstream では `cell.font = ft; ft.name = "x"` がセルに届く（エージェントが 3.1.5 で確認）が、ここでは届かない。これは既知の差なのに、c57 からその行を外して比較から消している。また、この規則は owner の決定ではなく、line lead が ADR #834 の単位 3b で決めたもの。
- 修正案: § 10 に 1 行（upstream は代入後の変更がセルに届く、こちらは届かない）、その動作を確かめる own ケースを known-differences の pinned expect 付きで足す。note の「the owner-chosen rule」を「the rule of § "M2 scope" 3b (line lead)」に直す。

### m2（Minor）: own ケース番号 c57 が PR #839 の c57_page_setup_fixture と重なる
- 修正案: 後にマージする側を c58 にする。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

# PR #837 レビュー（Opus, round 1）

対象: impl/opx-m2-sr @ b439b28b00ee6dfb1d3c8b3dc2a8b8f6b9a78093

## 結論（先に）
`cell.font/.fill/.border/.alignment` の読み取りは G-R1 の dict から作り、`not_expressible` と gradient は読み取りで拒否、theme/indexed/auto の色の書き戻しは書き込み前に拒否（byte-identical テストあり）。Rust の追加は読み取り 1 本（`default_cell_style`、`cellXfs[0]`）で、Journal の書き込み経路には触れていない。converged: yes。

## 前ラウンドの解消状況
（初回）

## Findings
### m1（Minor）: Excel が作ったフォント（family/scheme/charset を持つ）を別のセルに代入すると拒否される
- 根拠: `fonts.py` `_NO_NATIVE`。読み取りが返す Font にはこれらが入るので、`ws["B1"].font = ws["A1"].font` がよくある入力で拒否になる。拒否は書き込み前で安全側。
- 修正案: M2 の単位 C か V で、native の declared font にこれらのフィールドの書き込みを足す（#835 に追記）。

### n1（nit）: `Color` のコンストラクタがユーザーの `Color(theme=…)` を受けるようになった（単位 C の構築部分が先に入った）
- 根拠: `_base.py` `Color.__init__`。書き込みは `native_rgb` で拒否されるので害はない。#835 の単位 C の範囲を「theme/indexed/auto の書き込み」に絞ってよい。

## Open questions への意見
1. 結合範囲の左上以外のセルが保存されたスタイルを読む点: 拒否でも黙った誤りでもなく、ファイルの中身を返している。§10 の既知の差として記録でよい（follow-up）。
2. 無い辺を `Side()` で読む: upstream の `Border()` の既定も `Side()` なので、ほとんどの比較で同じ。このままでよい。
3. m1 と同じ。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

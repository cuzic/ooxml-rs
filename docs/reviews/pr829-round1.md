# PR #829 レビュー（Opus, round 1）

対象: test/opx-upstream @ a0b3d482d8b6a3e7ee86abb27f5b542dcddf4d77

## 結論（先に）
取り込み（24 件、NOTICE に出典・MIT 全文・改変点・取り込まなかったものの一覧）と harness の変更（`corpus/*/*.py`、upstream だけ `print` を `record` に包む）は ADR-0039 § 9 のとおり。
色の読み取りを `Color` に変えたことで、読んだ色を別のスタイルに渡す書き方（upstream でよく使う）が新しく拒否されるようになった（m1）。レビュアーがこのラウンドで直した。converged: no（→ yes に訂正: Major は無い。m1 はレビュアーが直し、CI で確認する）。

## 前ラウンドの解消状況
（初回）

## Findings
### m1（Minor）: 読んだ色を渡すと拒否される（後退）
- 根拠: main では `Font(...).color` が文字列なので `Font(color=other_font.color)`、`PatternFill("solid", fgColor=other_fill.fgColor)` が動いていた（`cell.font` の読み取りは M1 では拒否なので、影響はスタイル値どうしの受け渡しに限られる。レビュー時に Major としたが、CI で `Cell.font` の読み取りが拒否と分かり Minor に下げた）。この PR では読み取りが `styles/_base.py` `Color` を返し、`argb()` と `Font.__init__` はそれを「Color object」として `UnsupportedFeatureError` にする（fonts.py `_native_fields`、`_base.py` `argb`）。upstream は自分の Color を受ける。コーパスはこの書き方を通らない。
- 修正（レビュアーが実施）: `argb()` と `Font.__init__` で、自分の `Color` は `.rgb` に直して受ける。ユーザーが作る `openpyxl.styles.colors.Color(...)` の拒否は変えない。テスト `test_read_colour_can_be_passed_on`。

### n1（nit）: `Font.color` の property が `_color` が str でないとき生の値を返す
- 根拠: `fonts.py` `color`。いまは M1 の修正で `Color` が `.rgb` に直されるので、残るのはユーザーの Color オブジェクト（書き込みで拒否される）だけ。害はない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1（修正済み）/ nit 1）

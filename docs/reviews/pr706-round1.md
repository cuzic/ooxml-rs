# PR #706 レビュー（Opus, round 1）

対象: impl/pptx-presentation-rtl @ e1cab0e3

## 結論（先に）
`Presentation::rtl` / `set_rtl` は Issue #702 のとおり。`rtl()` は `Package::read_part`（現在の内容を返す）で読むので、同じセッション内の変更後も正しい。`set_rtl` は同じ値なら何も計画せず、属性の綴りを保って `p:presentation` の lens で 1 属性だけを変え、presentation.xml だけを stage する。スライドの一覧に影響しないので `rescan` を省いても問題ない。テストは、既存デッキと新規デッキ、同じセッション内の切り替え、同じ値の設定のバイト同一、`rtl="true"` の読み取りを覆う。converged: yes。

## Findings
### n1（nit）: `rtl()` は呼ぶたびに presentation.xml を読み直してパースする。
- 根拠: crates/ooxml-pptx/src/slides.rs の `rtl`。`set_rtl` からも呼ぶ。
- 修正案: 必要になったらキャッシュした木を使う。互換層の呼び出し回数では問題にならない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

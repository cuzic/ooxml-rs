# PR #779 レビュー（Opus, round 3）

対象: impl/opx-gw5 @ 298104b3e9d6555a9b32f34d7413d5f40dacb0a0

## 結論（先に）
round 2 の M1 は直った。normalized read は、`Format` で表せない `xf` を Base かセッションかを問わず内容で比べる
（`NormStyle::Resolved` と `Workbook::xf_resolved`）。保存による番号の付け直しや、Reopen でセッションの xf が Base に移っても、
キーは変わらない。新しい Blocker/Major は無い。converged: yes（CI 緑が条件）。

## 前ラウンドの解消状況
- M1: 解消。最初の案（セッション範囲だけ `XfContent` に置き換える）では足りなかった。保存後はその xf が Base の範囲に入り、
  `XfContent` も `Part::Session` から `Part::Base` に変わる。そこで、NotExpressible の xf はすべて、要素の内容で比べるようにした。
  内容は、id 属性を除いた `xf`、数値書式のコード、font/fill/border の要素（名前、ソートした属性、子要素、葉のテキスト）。
  固定テスト `an_xf_outside_format_reads_by_content`（Sensitive の最小ケース）があり、変異 `NormMutant::KeepIndex` で Reload 則が落ちることを確かめている。
  ADR-0024 の Post-acceptance note に記載あり。
- n1: 対応不要のまま。

## 確認したこと
- `read_normalized` は crate 内のテストと oracle だけが使う（`extent.rs`・`read_range.rs` のテストを含む）。公開 API と性能への影響は無い。
- `xf_resolved` は読むだけで拒否しない。ぶら下がった id は `dangling` を返す。AC・extLst は要素の内容としてキーに入る。
  拒否の経路を新しく足していないので、`Err ⇒ byte-identical` に関わる変化は無い。
- main（#781）の取り込みはテキスト上の衝突なし（`044c5f8f`）。決定的なストリームが動いたため、
  `the_structural_generator_accepts_and_refuses_structural_ops` のケース数を 180→240 に上げた。下限は変えていない。

## Findings

### n1（nit）: `xf_resolved` のフォールバック（AC・extLst・ぶら下がり）に単体テストが無い
- 根拠: normalized の oracle が通るのは、宣言だけのフォントの経路だけ。
- 修正案: 必要になったら追加する。今は対応不要（normalized read はテスト用の比較キーで、誤っても出力は変わらない）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

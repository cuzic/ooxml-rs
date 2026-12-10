# PR #566 レビュー（Opus, round 1）

対象: impl/pptx-template-t3 @ 2450cbc1f41573ca455b265f7f63ddf8d94299de

## 結論（先に）
`Template::render` は ADR-0028 §2〜§4・§6 のとおりに動いた。一度きりの走査、分割タグの書式の引き継ぎ、改行の `a:br` 化、
入れ子の段落セクションと inline セクション、ノートの directive 削除、スライドの組み立てを、壊しにいくプローブで確かめたが、
Blocker と Major は見つからなかった。converged: yes。残りは PR の範囲外の性能の Minor 1 件だけ。

## 前ラウンドの解消状況
初回のため無し。

## 確かめたこと（プローブ。コミットしない）
- **Err ⇒ 無変更**: 入力は `&[u8]` で読むだけで、編集は非公開の `Presentation` の中で行われる。`InvalidData`（validate と同じ一覧）、
  `TemplateMismatch`（別のバイト列、`from_info_json` で作った Template）、k 枚目の複製の後の失敗注入で、入力は変わらない。
- **一度きりの走査**: 値が `{{tail}}`、`{{/tags}}`、`{{#x}}`、`layout: x` のとき、inline セクションの item の中でもそのまま文字として出る
  （`A{{#items}}[{{name}}:{{#tags}}{{.}},{{/tags}}]{{/items}}B{{tail}}` で、3 item・空リスト・改行入りの値）。
- **エスケープ**: `& < > " '`、`_x0041_`、`]]>`、タブ、先頭と末尾の空白は書いたとおりに読み戻る。ノートでも同じ。
- **分割 inline セクション**: `{{#ta` / `gs}}{{.` / `}}、{{/` / `tags}}end` を別書式の 4 run に分け、0・1・3 回で描画した。
  `{{.}}` は開始 run（`i="1"`）の書式、`、` は `u="sng"` の run の書式を引き継ぎ、タグだけの run は消える。
- **段落セクション**: ブロック 2 つ（ObjectList と Bool）を 0 回・複数回で描画し、本文が空になるときは空の `a:p` が 1 つ残る。
  ノートでは、セクションの中にある directive（`c: desc`）と外の `layout:` が消え、`{{^c}}` のブロックも正しく切り替わる。
  `{{/}}` で閉じる入れ子のブロック、同じ TextList を 2 か所で使う場合、外側の item を読む入れ子も期待どおり。
- **表・グループ・mc:AlternateContent**: 表のセル（値タグ、`a:br` を含む段落を繰り返すブロック）、グループの中の図形、
  リンク付き run の値タグ（空文字でリンク付きの空 run が残る）を描画した。タグの無い `mc:AlternateContent` の図形はバイト単位で同じ。
  `a:fld` の隣の値タグ（改行入り）でも、フィールドの id はそのまま。
- **スライドの組み立て**: 2 レイアウトを `B, A, A, B` の順に使い、非表示のテンプレートスライドを複製した。出力は 4 枚で `show` が無く、
  `HiddenSlides` は 0、`Slides`/`Notes` の数は 4、ノートは複製ごとに別の part で、directive だけのノートは空段落 1 つになる。
  入力と出力で変わった part は `[Content_Types].xml`、`docProps/app.xml`、`presentation.xml` とその rels、スライドとノートとその rels だけ。
  マスター、レイアウト、テーマ、`viewProps.xml`、`presProps.xml`（slide range が無いとき）、`docProps/core.xml` はバイト単位で同じ。
- **パニックの探索**: `{{^x}}` の中の `{{.}}` は解析エラー（`CurrentItemOutsideList`）、`{{#t}}{{^x}}{{.}}{{/x}}{{/t}}` は
  `ListTypeConflict` で、`expect("validated …")` に届く入力は見つからなかった。

## Findings
### m1（Minor、PR の範囲外）: スライド数に対して描画時間が 2 乗で伸びる
- 根拠: release ビルドで、2 本文と 5 item のレイアウトを n 枚描画すると、n=100 で 0.77 秒、200 で 2.7 秒、400 で 10.7 秒
  （負荷平均 3.7〜5.4 のマシン）。`duplicate_slide` を n 回呼ぶだけでも 100 で 0.72 秒、200 で 2.6 秒、400 で 10.4 秒で、
  時間のほとんどは既存の `duplicate_slide` の 1 回あたりのコストにある。この PR の描画処理が原因ではない。
  Wasm（spike では native の 1.5〜1.7 倍）だと 400 枚で 15 秒を超える見込み。
- 修正案: この PR では直さない。T4 の前に、`duplicate_slide` の 1 回あたりの処理（検査や登録の計画が既存スライド全体を
  走査していないか）を調べる follow-up Issue を立てる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

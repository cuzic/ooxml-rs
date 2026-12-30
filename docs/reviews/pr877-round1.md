# PR #877 レビュー（Opus, round 1）

対象: loop-m2u2 @ 58d411afefb457446b818238fc8897d98b296628

## 結論（先に）
defineSlideMaster の plan（`layouts[]`、`layout: { defined }`）、名前セレクタの Rust 側解決、
idx の JS ミラー（master 0 の idx を避けて 10 から）、slideNumber の継承・上書き・null は
仕様どおりに動き、既存テストの削除・弱化も無い。ただし layout 側のスライド番号 placeholder が
フィールドも書式も持たない（M1）。converged: no。

## 前ラウンドの解消状況
初回。

## Findings

### M1（Major）: layout の slideNumber placeholder が空段落のままで、`a:fld type="slidenum"` も run 書式も書かれない
- 根拠: `layouts[0].slideNumber` に `run: { sz: 1400, b: true, color: 123456, font: Arial }` を入れて
  build したプローブで、`slideLayout12.xml` の sldNum は
  `<a:p><a:pPr algn="ctr"/></a:p>` だけ（同じ plan のスライド側は fld と rPr を持つ）。
  `deck.rs` の `create_layouts` が `add_placeholder(SlideNumber, …, None, None)` で空段落を作り、
  `format_number` の `format_range(0, 0, …)` が何も書かないため。上流 4.0.1 は layout にも
  `slideObjectToXml` で `<a:fld type="slidenum">` と `a:defRPr`（sz/色/書体）を書く
  （dist `slideObjectToXml` の `_slideNumberProps` 分岐、`src/gen-xml.ts:698` 付近）。
  `Ok` のまま要求された書式が layout から黙って落ち、PowerPoint でこの layout から新しく
  スライドを作ったり「スライド番号」を挿入したりすると番号が出ないか既定書式になる。
  e2e は layout に `sldNum` の文字列があるかしか見ていない。
- 修正案: layout の sldNum に slidenum フィールド（または段落の既定 run 書式 `a:pPr/a:defRPr`、
  上流と同じ位置）を入れてから書式を当て、layout XML の fld と sz/b/色/書体を Rust テストで確かめる。
  ooxml-pptx の公開 API で足りなければ PR の Open questions に書いて止める。

### m1（Minor）: master の無い loaded deck で defineSlideMaster が TypeError
- 根拠: `index.mjs` の `defineSlideMaster` が `deck.masters[0].placeholderIndices` を直接読む。
  PptxGenJSCompatError ではない。
- 修正案: 記録前に `deck.masters.length === 0` を `NOT_FOUND`（または `UNSUPPORTED_API`）で拒否し、テストを付ける。

### m2（Minor）: placeholder の `type` 省略時の既定 `body` が上流と違うのに既知の差として書かれていない
- 根拠: 上流 `genXmlPlaceholder` は `type` 省略時に `p:ph@type` を書かない（= `obj`）。
  本 PR は `kind: "body"` を書く。ADR note は「type (default body)」とだけある。
- 修正案: post-acceptance note の既知の差に追記する（pic/tbl の型落ちは既存の Output quirks に記載済み）。

### m3（Minor）: defineSlideMaster と blank deck の addSlide の受け付けキーが option-contracts モジュールを通らない
- 根拠: `normalize.mjs` / `index.mjs` が `['title','objects','background','slideNumber']` などを
  インライン配列で渡す。ADR §5 は契約を `pptxgenjs-option-contracts.mjs` に一元化する前提。
- 修正案: `pres.defineSlideMaster`、その objects/placeholder、`pres.addSlide.defined` を契約モジュールに移す。

### nit
- `defineSlideMaster({})` が `UNSUPPORTED_API` を返すのは歴史的経緯で、上流（title 無しで throw）に
  合わせるなら `INVALID_VALUE`（`title`）の方が自然。ADR note に理由はあるので任意。

## 確認したこと（問題なし）
- 既存テストの assert 削除・弱化なし、Rust `#[test]` 減少なし（diff は追加のみ）。
- 拒否は build 前（JS）または build の Err（出力なし）。JS の拒否後に plan が不変なことを model テストが確認。
- 名前セレクタは defined layout のみ、type/idx との混在拒否、未知名は `PlaceholderNotFound`（テストあり）。
- idx ミラー: プローブで title=なし、pic=10、body=11、sldNum=12 と JS の割り当て規則が一致。
- loaded deck では変わる part が ADR §4 の許可リスト内（e2e が他 part のバイト一致を確認）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）

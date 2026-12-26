# ADR-0035 レビュー（Opus, round 1）

対象: PR #684 `plan/pptx-size-and-layouts` @ `41e5a15b`（ADR 本文のみ）。基準は main `99a6b626`。

## 結論（先に）

内蔵テンプレートを生成時に拡縮する案は、テンプレートの中身については閉じた問題として成り立つ（master と 11 layout が
位置を持つのは `a:off`/`a:ext` だけ）。ただし **notes master の `sldImg` を拡縮の対象から外しており、ADR-0016 §8 の
「`sldImg` は `p:sldSz` に合わせる」に反する**（M1）。4:3・16:10 で作ると、どのスライドのノートページでも
スライド画像の枠が 16:9 のまま残る。`set_slide_size` は `p:sldSz` の属性だけを書く局所的な編集で、副作用は見つからない。
**converged: no**。

## 確かめたこと

- テンプレート（`crates/ooxml-pptx/template/template.pptx`）の master と layout 1〜11: `a:bodyPr` はすべて属性なし、
  `lstStyle` の字下げなし、`p:grpSp`・`p:pic`・`p:graphicFrame`・`a:custGeom`・`a:ln`・`srcRect` なし。
  位置は `a:off`/`a:ext` だけで、「フォント・線幅・inset は拡縮しない」は書き残しにならない。
  右端が最も大きい箱は 838200+10515600 = 11353800 < 12192000 なので、off と ext を別々に丸めても枠の外には出ない。
- 範囲 914,400..=51,206,400 は `pml.xsd:993`（`ST_SlideSizeCoordinate`）と一致する。`@type` の既定は `custom`。
- PptxGenJS 4.0.1（npm tarball の `dist/pptxgen.es.js`、実行せずに読んだ）: `LAYOUT_16x9` = 9144000×5143500、
  `LAYOUT_WIDE` = 12192000×6858000、`LAYOUT_4x3` = 9144000×6858000、`LAYOUT_16x10` = 9144000×5715000（7085–7088 行）。
  `p:sldSz` は `cx`/`cy` だけで `@type` を書かない（6708 行）。ADR の記述と合う。
- `set_slide_size`: `p:sldSz` の 1 要素の属性の書き換えと `@type` の削除だけで、ADR-0001 の局所性を満たす。
  拒否は書く前に判定するので Err ⇒ byte-identical も成り立つ。`slide_size` を読むのは `deck.rs:289` と
  `slides/notes.rs:309`（notes master を作るときの `sldImg` 合わせ）だけで、キャッシュはない。

## Findings

### M1（Major）: `new_with` の拡縮が notes master の `sldImg` を合わせない（ADR-0016 §8 違反）
- 根拠: テンプレートの `ppt/notesMasters/notesMaster1.xml` の `sldImg` は `a:ext cx="5486400" cy="3086100"`（16:9）。
  ADR-0016 は m2/N5（41・64 行）と §8 で「`sldImg` は `p:sldSz` に合わせる」と決め、`slides/notes.rs` の
  `scaled_master`/`fit` がそれを実装している。ただしこれは notes master を新しく**作るとき**だけ動く。
  テンプレートには notes master が最初からあるので、`ensure_notes_slide` は既存の master を使う。
  ADR-0035 §1 は「`p:notesSz` は変えない」とだけ書いて `sldImg` に触れていない。このため 4:3・16:10 のデッキでは、
  ノートスライドの `sldImg`（`spPr` は空で、master から継承する）が 16:9 の枠のままになる。結果は `Ok` で、内容が黙って誤る。
- 修正案: §1 の拡縮の対象に「テンプレートの notes master の `sldImg` を `notes.rs` の `fit` で新しい `p:sldSz` に合わせる」を加え、
  16:9 以外のサイズでそれを確かめるテストを受け入れ条件にする。

### m1（Minor）: 「`a:chOff`/`a:chExt` はテンプレートに無い」は事実と違う
- 根拠: master と 11 layout の `p:spTree/p:grpSpPr` には、どれも `<a:xfrm><a:off 0 0/><a:ext 0 0/><a:chOff 0 0/><a:chExt 0 0/></a:xfrm>` がある。
  値が 0 なので拡縮しても変わらないが、仕様のとおりに実装すると、off/ext を探す走査がこれを拾うかどうかが曖昧になる。
- 修正案: 「spTree のグループの xfrm（すべて 0）を含め、すべての `a:off`/`a:ext`/`a:chOff`/`a:chExt` を拡縮する（0 は 0 のまま）」と書く。

### m2（Minor）: `docProps/app.xml` の `PresentationFormat` が `Widescreen` のまま残る
- 根拠: テンプレートの `app.xml` は `<PresentationFormat>Widescreen</PresentationFormat>`。ADR-0012 §7 が更新するのは個数だけで、
  `new_with` で 4:3 を作っても、`set_slide_size` を呼んでも、表示名は古いまま残る。
- 修正案: 生成時に書き換えるか（`On-screen Show (4:3)` などの対応表）、古いまま残すことを §1・§2 に明記する。

### m3（Minor）: `NewOptions` にフィールドを足すと公開 API が壊れる
- 根拠: `NewOptions` は網羅的な `pub struct`（`new_deck.rs:20`）で、構造体リテラルで作っている呼び出し元がある
  （`examples/manual_check.rs:812`、`examples/structure_cases.rs:55`、`tests/new_deck.rs:22`）。
- 修正案: 呼び出し元を `..Default::default()` に直す。あわせて `#[non_exhaustive]` を付けるかどうかを決め、API の変更として記録する。

### m4（Minor）: `p:sldSz` が無いデッキを拒否するのは過剰。API の形も現状と合わない
- 根拠: `CT_Presentation` の `sldSz` は `minOccurs="0"`（`pml.xsd:1060`）なので、無いのは正しいファイル。
  また、既存の `slide_size` は `DeckRead` にあって `Option<(i64, i64)>` を返す（`deck.rs:289`）。
  §2 の `Presentation::slide_size(&self) -> (i64, i64)` とは形が違う。
- 修正案: 無ければ `p:notesSz` の前に挿入する（あるいは拒否する理由を書く）。読み取りの API は既存の形に合わせる。

### nit
- §2 の doc comment に、notes master と既存のノートスライドの `sldImg` も古い縦横比のまま残ることを含める。
  `set_slide_size` の後に初めて notes master を作る場合だけは、新しいサイズに合う（`notes.rs:309`）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 4 / nit 1）

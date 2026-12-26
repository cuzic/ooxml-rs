# ADR-0036 レビュー（Opus, round 1）

対象: PR #684 `plan/pptx-size-and-layouts` @ `41e5a15b`（ADR 本文のみ）。基準は main `99a6b626`。

## 結論（先に）

part の追加（`RegistryPlan` を 1 本、id 空間、`p:sldLayoutIdLst`）と、`add_slide` が新しいレイアウトから placeholder を複製する経路は、
今のコードのままで成り立つ。成り立たないのは 2 点。
(1)「`ShapeMut` の setter はスライドと同じようにレイアウトでも動く」という前提が実装上成り立たない。継承に依存する setter は、
レイアウトをスライドとして解決するので、`Ok` のまま誤った出力を書く（M1）。
(2) idx の割り当て `max + 1` が、PptxGenJS が実際に書く `idx="4294967295"` で桁あふれする（M2）。
**converged: no**。

## 確かめたこと

- `layouts()` は、呼ぶたびに master の `p:sldLayoutIdLst` から作り直す（`slides.rs:171`）。新しいレイアウトは、
  `add_slide` の `LayoutNotFound` の判定（`slides.rs:467`）からもすぐ見える。
- `new_slide_xml`（`slides.rs:1202`）は、spTree の直下の `p:sp` placeholder を `type/orient/sz/idx` だけで複製し、`spPr` は空にする。
  `add_placeholder` が直下に置く placeholder は、idx（Title は type）でレイアウトに一致し、位置もそこから継承する。
  `dt/ftr/sldNum` は複製しない（Q5 と一致）。
- id は `ST_SlideLayoutId`/`ST_SlideMasterId` の両方が `unsignedInt` で、2147483648 以上（`pml.xsd:885,1479`）。上限の `u32::MAX` も型と合う。
  PptxGenJS も master に 2147483648、レイアウトに 2147483649 以降を使う（`dist/pptxgen.es.js:44,6547,6696`）。
- `delete_slide` は、どの part からであれ入ってくる関係があれば拒否する（`slides.rs` の `plan_delete`、`incoming_relationships`）。
  レイアウトからスライドへのリンクがぶら下がることはない。
- `add_layout` は 1 つの `RegistryPlan` で行うので、Err ⇒ byte-identical は core の保証がそのまま効く。
  master への `sldLayoutId` の追加は span 局所の挿入。
- PptxGenJS の `makeXmlLayout` は `preserve="1"` だけを書き、`userDrawn` は書かない（6535 行）。

## Findings

### M1（Major）: 「`ShapeMut` の setter はレイアウトの shape でもスライドと同じく動く」は、今の実装では成り立たない
- 根拠: `ShapeMut` は `slide_id: u32` を持つ（`write.rs:681`）。`inherited_xfrm`（`write/shape_properties.rs:374–416`）は
  `entries = [(self.slide_id, name)]` で part を**スライドとして**読み込み（`deck::load`）、`deck.slide(0)` から解決する。
  `deck.rs:170` は part の `slideLayout` 関係を探すが、レイアウトの part には `slideMaster` 関係しかない。
  そのため `ChainLink::Layout` で解決に失敗し、`inherited` は `None` になる。
  その結果、`xfrm` を持たないレイアウトの placeholder（`clear_rect` の後など）に `set_rotation`/`set_flip_*`/`set_slide_rect` を呼ぶと、
  master の箱を写さずに `xfrm` を書いて `Ok` を返す。正しい解決は ADR-0008 §1.7 の `SheetKind::Layout`（family で master に一致）。
  リンク（`write/links.rs` の `LinkTarget` と `EditPart::Package { slides }`）も、リンク元がスライドであることを前提にしている。
  §2 の「the shape-tree code takes a part name, not a slide」は `add_text_box` には当てはまるが、`ShapeMut` には当てはまらない。
- 修正案: `LayoutMut`/レイアウトの `ShapeMut` に出す操作を列挙する。継承に依存する操作（xfrm の具体化、スライドへのリンク）は、
  `SheetKind::Layout` で解決するとここに定めるか、レイアウトでは拒否する。どちらの場合も、レイアウトの placeholder で
  `clear_rect` → `set_rotation` を行うテストを受け入れ条件にする。

### M2（Major）: idx = `max(このレイアウトと master の idx) + 1` が実際の入力で桁あふれする
- 根拠: PptxGenJS 4.0.1 は、slideNumber を持つ master・レイアウト・スライドに必ず
  `<p:ph type="sldNum" sz="quarter" idx="4294967295"/>` を書く（`dist/pptxgen.es.js:5665`、master も `slideObjectToXml` を通る）。
  互換ラインの主な場面は「既存のデッキを開く」なので、PptxGenJS が作ったデッキはありうる入力。
  その master に対して `add_placeholder` を呼ぶと `u32::MAX + 1` になる。§4 の拒否の表にこの場合は無い。
  wrap すると idx 0 になり、`idx` を省いた placeholder（title・obj の既定値 0）とぶつかる。
- 修正案: 「10 以上で、このレイアウトと master のどちらでも使われていない最小の idx」とする（または `u32::MAX` 未満の値だけで max を取る）。
  `idx="4294967295"` を含む master のテストを付ける。

### m1（Minor）: Context と Sources の PptxGenJS についての記述が実物と違う
- 根拠: PptxGenJS は、レイアウトの placeholder をすべてテキストの shape（`p:txBody` あり）として書き、idx は title も含めて `100 + n`
  （`pptxgen.es.js:1598–1606`、"only text is supported now"）。`type` は `PLACEHOLDER_TYPES` を値で引くので、
  実際に出るのは `title`/`body` だけで、pic/chart/tbl/media は `type` なし（= obj）になる（6304–6314 行）。
  ADR の「none for pic/chart/tbl/media, as PowerPoint writes them」とは異なる。
  PowerPoint のレイアウトの画像 placeholder がプロンプトの `p:txBody` を持つかどうかは、手元では未確認。
- 修正案: 出典の記述を直す。txBody の有無を PowerPoint の実物で決めるか、全種類に空の txBody を付ける（スキーマ上は任意）。

### m2（Minor）: `placeholder.text`（独自のプロンプト）を表せない
- 根拠: PptxGenJS は `text` があると `hasCustomPrompt="1"` を付ける（6314 行）。`add_placeholder` にはこれを指定する手段がない。
  `ShapeMut::set_text` で文字を入れるだけでは、PowerPoint は既定のプロンプトを出す。
  また、`new_slide_xml` は名前を作り直す（`slides.rs:1257`）ので、PptxGenJS の `placeholder: 'name'` による参照は、
  レイアウトの名前から idx を引く必要がある。
- 修正案: `add_placeholder` に prompt（`hasCustomPrompt`）の引数を足すか、互換 ADR に回すと明記する。

### m3（Minor）: 1 つのレイアウトに Title を 2 つ置くと一致が曖昧になる
- 根拠: Title には idx を付けない（= 0）ので、2 つ目もスライド側では `type="title"` の一致になり、`first_canon` が先頭を選ぶ
  （`resolve.rs:360`、`ambiguous`）。
- 修正案: 2 つ目の Title を拒否するか、2 つ目以降には idx を付ける。

### m4（Minor）: `sldLayoutIdLst` を作るときの位置と、複数 master のときの id
- 根拠: `CT_SlideMaster` の順序は cSld, clrMap, sldLayoutIdLst, transition, timing, hf, txStyles, extLst（`pml.xsd:1499–1506`）。
  無いときに作る位置を書いていない。また、全体の max + 1 を取ると、master 0 のレイアウトの id が master 1 の id より大きくなる。
  ECMA はこれを許すが、PowerPoint が修復を求めないかどうかは未確認。
- 修正案: slot の順序に従って挿入すると書く。master が 2 つのデッキの master 0 にレイアウトを足すケースを、owner の手動確認に加える。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 4 / nit 0）

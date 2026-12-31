# PR #877 レビュー（Opus, round 2）

対象: loop-m2u2 @ 90cf8d6c33d341585cbe0b741c1c7b2c49527650

## 結論（先に）
M1 は新 API `LayoutMut::add_slide_number` で直り、layout の sldNum が `a:fld type="slidenum"` と
要求された sz/b/色/書体を持つ（Rust テストで確認）。Err ⇒ byte-identical、局所性、field id の決定性も問題なし。
`add_placeholder(SlideNumber, .., Some(prompt))` が `Ok` から `FieldInParagraph` の拒否に変わった点（m4）と、
書式の置き場所が上流と違う点（m5）は Minor。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。layout XML に `<a:fld id="{…}" type="slidenum"><a:rPr …/><a:t>‹#›</a:t></a:fld>`、
  wasm テスト `defined_layout_slide_number_field_and_formatting` が algn/sz/b/色/latin/ea/cs を確認。
- m1: 解消（master の無い loaded deck は `NOT_FOUND`、テストあり）。
- m2: ADR-0037 note に既知の差として記録。
- m3: 解消（受け付けキーを `pptxgenjs-option-contracts.mjs` へ移動、compat table 再生成）。

## Findings

### m4（Minor）: `add_placeholder(PlaceholderKind::SlideNumber, .., Some(prompt))` が `Ok` から `Err(FieldInParagraph)` に変わった
- 根拠: プローブで `add_placeholder(SlideNumber, rect, None, Some("Pg"))` が
  `FieldInParagraph { paragraph: 0 }` を返す（変更前は prompt 文字列の段落で `Ok`）。fill が field を
  入れた後に prompt の `set_text` が field 入り段落を拒否するため。拒否は byte-identical（プローブで確認）。
  リポジトリ内の呼び出し元（`create_layouts`、oracle `creation_case.rs`、テスト）はどれも prompt=None なので
  壊れるものは無い。ADR-0036 note は「`add_placeholder(SlideNumber, ..)` writes the same field」とだけあり、
  この拒否も新しい拒否のテストも無い。
- 修正案: prompt があるときは field を入れない（従来どおり prompt の段落）か、拒否として note に書いて
  Err ⇒ byte-identical のテストを付ける。

### m5（Minor）: 書式の置き場所が上流 4.0.1 と違うことが note に無い
- 根拠: 上流 `slideObjectToXml`（dist `pptxgen.cjs.js` の STEP 4）は sz/色/書体を
  `a:lstStyle/a:lvl1pPr/a:defRPr`（sz は指定が無ければ 1200）に、bold を `a:fld/a:rPr b="0|1"` に書き、
  `a:endParaRPr lang="en-US"` を付ける。本 PR は `format_number`（スライド側と共通）で全部を
  `a:fld/a:rPr` に書く。表示は同じだが、PowerPoint でこの layout から作った新しいスライドの番号は
  layout の `lstStyle` しか継承しないので既定書式になりうる。ADR-0037 note は
  「holds an `a:fld` with the requested size, bold, colour and font」と書くだけ。
- 修正案: note の既知の差に 1 行足す（必要なら follow-up で layout だけ `lstStyle` の `defRPr` に書く）。

## 確認したこと（問題なし）
- `add_slide_number` の `SlideNumberExists` 拒否は byte-identical（`layout_add_slide_number_writes_a_slidenum_field`）。
- 局所性: 同テストで layout part 以外の全 entry がバイト一致、entry 数不変。
- field id: `slide_number::field_id(layout part 名, shape id, 既存 field id)` の SHA-256 で決定的、
  同じ part 内の既存 field と衝突したら再試行。field id は part 単位で一意であればよく、スライドとの照合は不要。
- `add_placeholder(SlideNumber)` の全呼び出し元（`deck.rs` は `add_slide_number` に置換、oracle
  `creation_case.rs:59`、python-pptx `check.py` は位置と種類だけを見る）に影響なし。bindings からは未公開。
- テストの削除・弱化なし（両コミットとも追加のみ）。`cargo test -p ooxml-pptx --test layout_creation`、
  `cargo test -p ooxml-pptx-wasm --test background_slide_number` が通る。
- 同じファイルに触る他の open PR は無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

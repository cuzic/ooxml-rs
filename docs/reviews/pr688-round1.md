# PR #688 レビュー（Opus, round 1）

対象: impl/pptx-doc-props @ 82b912302ad025d3c1e0c33eee74eedb114b6d64

## 結論（先に）
xlsx からの移設はロジックが同じで（キー表・`set_core_field`/`set_app_field`・part 追加の手順を旧コードと突き合わせた）、
xlsx の公開 API・エラー型・出力は変わっていない。pptx の新 API は既存 part の自分の要素だけを変え、
`Slides`/`Notes`/`HiddenSlides` は保たれ、拒否はすべて変更前に起きる。Blocker/Major は無し。
**converged: yes**。下の Minor は follow-up でよい。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- `tools/heavy.sh cargo test -p ooxml-core -p ooxml-xlsx -p ooxml-pptx --all-features`: 全通過。
- プローブ（コミットしない）で poi/sample.pptx と `Presentation::new()` に対して:
  - `created` の書き換えで `xsi:type="dcterms:W3CDTF"` が保たれ、既存の `xmlns:dcterms`/`xmlns:xsi` を再利用（宣言の重複なし）。
    `core.xml` が無いときの `modified` も宣言つきで作られる。
  - `app.xml` の `Manager`/`Company` は末尾に入る（CT_Properties は `xsd:all` なので順序は問題ない）。
    `Slides`/`Notes`/`HiddenSlides`/`HeadingPairs`/`TitlesOfParts` は不変。`&` `<` `"` はエスケープされる。
  - `docProps/core.xml` が関係なしで存在するとき、`docProps/core1.xml` が content type と関係つきで作られ、読み戻せる。
  - `app.xml` の root が別要素のとき、読み書きとも `Core(WrongElement)` で、出力はバイト単位で同一。
- xlsx: `check_editable` は従来どおり最初。`set_core_text_property` の既存 part 経路は従来どおり `set_part`。
  ADR-0031 の表で両メソッドは journal の op 無し（変更前と同じ扱い）。
- CI: Rust ジョブ（test/clippy/codegen）はレビュー時点で pending、それ以外は緑。

## Findings

### m1（Minor）: xlsx の app 書き込みと part 追加が `apply_registry_edit` を通らなくなった
- 根拠: 旧 `core_props.rs` は app の既存 part 更新と `add_metadata_part`（core/app の新規作成）を
  `Workbook::apply_registry_edit` で適用していた。新コードは `ooxml_core::doc_props` 内で `pkg.apply(plan)` を直接呼ぶ。
  通常ビルドでの結果は同じ（`apply_registry_edit` は `StalePlan` 時に poison を戻すだけ）だが、
  `fault-injection` の `ApplyStepHook::Registry` / `StaleRegistryPlan` がこの 2 メソッドで発火しなくなる。
  PR 本文と ADR-0012 note の「write mechanics unchanged」と食い違う。
- 修正案: note に「fault hook の対象から外れた」と書くか、core 側を「plan（または doc）を返す関数」に分けて xlsx は従来どおり `apply_registry_edit` で適用する。

### m2（Minor）: xlsx で未知キーの判定が part の読み込みより前に移り、壊れた part のときのエラー種別が変わる
- 根拠: 旧コードは part を読み・parse・`lens_mut` した後にキーを判定していた。新コードは `check_editable` → 不正文字 → キー → part の順。
  未知キー + root が別要素の `core.xml` では `Core(WrongElement)`（または parse エラー）が `InvalidSetting` に変わる。安全側の変化で、出力は不変。
- 修正案: ADR-0001 note か PR 本文に順序の変化を 1 行記録する。

### m3（Minor）: pptx のテストに dcterms と別名 part の経路が無い
- 根拠: `crates/ooxml-pptx/tests/doc_props.rs` は title/subject/creator/revision/company だけを書く。
  `created`/`modified` の `xsi:type` と名前空間宣言、関係なしの `docProps/core.xml` があるときの `core1.xml` 作成は未検証
  （プローブでは正しく動いた）。
- 修正案: この 2 ケースのテストを足す（xsi:type 付与を消す変異で落ちること）。

### m4（Minor）: core の公開 API が「`core_property_tag` から来た `QName`」という口約束に頼っている
- 根拠: `set_core_field`/`set_app_field`/`core_text_property`/`set_core_text_property` などは任意の `QName` を受け、
  契約違反は `NotAllowed`（書き込み）か黙って `None`（読み込み）になる。`set_*_field` と `empty_core_document` は
  xlsx の `encode_document_properties` のためだけに公開されている。core の他の面は `ElementSpec` 型で縛る慣例。
- 修正案: キーを `pub enum CoreProperty`/`AppProperty`（または newtype）にして `from_key(&str) -> Option<Self>` を持たせ、
  関数はそれを受ける。公開面を固める前なら今が安い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 0）

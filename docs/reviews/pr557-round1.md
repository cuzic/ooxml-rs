# PR #557 レビュー（Opus, round 1）

対象: impl/pptx-template-t1 @ b476a6087636f8c825d11b4b52cd51602c162c98

## 結論（先に）
`duplicate_paragraph` / `check_duplicate_paragraph` は同じ `plan_paragraph_copy` を通り、
`duplicate_slide` / `delete_slide` も `plan_duplicate` / `plan_delete` を共有するので、check と本体の判定はずれない。
plan の中で `self` の状態（slide id の high water、comment id、creation id）は変わらず、それらの更新は `finish` の後に残っている。
コピー拒否は ADR-0005 §9 の detach 規則（`mc:AlternateContent`、関係 id 属性、`a:rPr@smtId` を含む `ParagraphProperties::UNIQUE_ATTRS`、`extLst`）に乗っている。
Blocker/Major はない。converged: yes。

## 前ラウンドの解消状況
（round 1）

## Findings

### m1（Minor）: `check_duplicate` / `check_delete` の「読み取り失敗は `Err`」が core のエラーにしか効かない
- 根拠: `slides.rs` の `slide_edit_refusal` は `ooxml_core::Error` の I/O・XML・サイズ系だけを `Err` にする。
  `DanglingSlide`、`BrokenChain`、`NotAPresentation` のような pptx 側の「パッケージが壊れている」エラーは `Ok(Some(_))`（拒否）として返る。
  ADR の note は「read failures as `Err(error)`」と書いている。
- 修正案: note とドキュメントの文言を「core の読み取り・解析エラーは `Err`、それ以外は拒否として `Some`」に直す
  （T2a の解析はどちらでも Problem にできるので、分類は変えなくてよい）。

### m2（Minor）: 既存テスト `animations` の SYNTHETIC 入力を書き換えている
- 根拠: `refusals.rs` の `p:charRg` のケースに `build="p"` → `build="whole"` の置換を足した。
  これで `p:charRg` と `build="p"` が共存する入力での `add_run` → `AnimatedCharacters` は検査されなくなった。
- 修正案: 元の入力のケースを残し、`duplicate_refusal` 用の入力は別に作る。

### n1（nit / T2a への申し送り）: ハイパーリンクを含む段落はコピーできない
- `a:hlinkClick@r:id` は `DetachRefusal::RelationshipAttribute` で拒否され、`FormatNotCopyable("a:p")` になる。
  ADR §2.1 の「ADR-0005 §9 がコピーできない書式」に当たるので仕様どおり。
  ただし、リンク付きの箇条書きを段落セクションで繰り返すテンプレートは解析エラーになる。
  T2a の Problem のメッセージで、原因がリンクだとわかるようにするとよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

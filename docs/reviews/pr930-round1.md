# PR #930 レビュー（Opus, round 1）

対象: loop-du4 @ 0ccfc1310d5d4876a2ebad3df233040541341fb2

## 結論（先に）
converged: yes。各オプションの対応付けを upstream 9.21.0 と突き合わせた。単位（half-point・twip・eighth-point・point）、
shading・border・thematicBreak・tabs の順序（right → tabStops → left）・bidi 時の左右入れ替え・szCs・caps と smallCaps の排他は、
いずれも upstream の `src/` と一致した。`BorderStyle`（27 値）と `ShadingType`（37 値）は upstream と完全に一致する。
契約外のオプションは UNSUPPORTED_OPTION で拒否され、Rust 側で拒否されたときはバイト列が返らない。
手で入れた変異 17 個は、すべていずれかのテストで落ちた。指摘は Minor 4 件と nit 1 件だけ。

main との衝突: 無し（`git merge-tree` は clean。分岐点 a80a6f8b 以降の main は、この PR のファイルに触れていない）。

## 前ラウンドの解消状況
（round 1 のため無し）

## 手元で確かめたこと
- `cargo test -p ooxml-docx-wasm --all-features`: 通過（plan テスト 25 件）。
- `bash packages/docx/build.sh` の後に `node --test packages/docx/test/docxjs-*.test.mjs`: 40/40 通過（python-docx 1.2.0）。
  `gen-contracts.mjs --check` も通過。
- 変異（すべて落ちた）:
  - JS（model テスト）: tabs の順序、thematicBreak の sz、sizeComplexScript の値の無視、bidi の入れ替えの削除、caps/smallCaps の非排他化、
    `kern: 0` を書く、shading の fill/color の取り違え。
  - JS（e2e テストのみで実行）: tabs の順序、thematicBreak の sz、bidi の入れ替えの削除、szCs を書かない、caps を落とす、lang を落とす。
  - Rust（`tests/plan.rs`）: bdr の sz/space の取り違え、tab の leader を落とす、空の pBdr を受け付ける、言語タグの検査を外す。

## Findings

### m1（Minor）: `bold`/`italics` が `w:bCs`/`w:iCs` を書かないまま、`size` だけ upstream に合わせて `w:szCs` を書くようになった
- 根拠: upstream の `run/properties.ts:313-323` は、`boldComplexScript ?? bold` と `italicsComplexScript ?? italics` で `w:bCs`/`w:iCs` を書く。
  この PR は同じ形の `szCs`（:395-399）を取り込んだ。一方で `bCs`/`iCs` は、du2 の known difference（「Rust に従う」）のまま残っている。
  `boldComplexScript` を渡すと UNSUPPORTED_OPTION になる（プローブで確認）。du4 のスコープは「G2 の RunFormat 全部」で、
  `RunFormat` には `bold_cs`/`italic_cs` がある。complex script（アラビア語など）の太字・斜体が upstream と違う結果になる。
- 修正案: follow-up で `bCs`/`iCs` を plan に足し、`bold`/`italics` から同じ規則で書く。あるいは ADR note の known differences に、
  szCs との違いを明記する。

### m2（Minor）: `thematicBreak: true` と一緒に渡した `border.bottom` を検査して拒否する（upstream はその値を読まない）
- 根拠: `normalize.mjs` の `paragraphFormat` は、すべての側を `borderLine` で検査してから bottom を上書きする。
  `new Paragraph({ thematicBreak: true, border: { bottom: { style: 'wavy' } } })` は UNSUPPORTED_OPTION `border.bottom.style` になる。
  upstream の `properties.ts:467-471` は `ThematicBreak(options.border)` で bottom を置き換えるので、bottom の値は読まれない。
  安全側の過剰拒否。
- 修正案: `thematic` のときは bottom を飛ばす。あるいは known differences に書く。

### m3（Minor）: JS が受け付けた値を、Packer の時点で Rust が拒否する経路が known differences に全部は書かれていない
- 根拠: `kern: 0.5` は真なので記録され、`kern: 0` に切り捨てられる。Rust の範囲は 1..=3276 なので `ValueOutOfRange` になる
  （upstream は `w:kern w:val="0"` を書く）。`language.value: 'en_US'` も同じく Packer で `InvalidPlan` になる。
  `bdr.sz` 96 は ADR note にあるが、kern と言語タグの文字種は書かれていない。挙動は安全側（Err でバイト列は返らない）。
- 修正案: ADR note の Known differences に、この 2 つを足す。

### m4（Minor）: PR 本文に Open questions と変異の結果が無い（du-common の「Tests and records」）
- 根拠: `contextualSpacing` と `indent.start`/`indent.end` に ooxml-docx の API が無いこと（ParagraphFormat で確認、事実として正しい）は、
  ADR note にしか書かれていない。du-common は、これを PR の Open questions に書くこと、手で入れた変異の結果を PR 本文に載せることを求める。
- 修正案: PR 本文に Open questions（2 件）と、上の変異の結果を書く。ooxml-docx への API 追加は別 Issue にする。

### n1（nit）: 並行している du 系 PR と衝突する
- #911（du5）、#913（du6）、#917（du12）、#931（du10）は、どれも `plan.rs`・`plan.schema.json`・ADR-0038 の note・`normalize.mjs`・テストの
  末尾追記で、この PR と衝突する（`git merge-tree` で確認）。main とは衝突しない。マージは 1 本ずつにし、後に続く PR に main を取り込ませる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 1）

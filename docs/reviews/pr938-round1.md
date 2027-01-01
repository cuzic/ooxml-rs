# PR #938 レビュー（Opus, round 1）

対象: loop-du11 @ a276aeeee03b0ce239ccd9b03b55214697412fbd

## 結論（先に）
upstream 9.21.0 との対応（key→id、区切り注 -1/0、参照 run と注の mark の `FootnoteReference`/`EndnoteReference`、
注の本文段落にスタイルを付けないこと、blank に既定スタイルがあること）は正しく、拒否と e2e は手書きの変異で効いている。
ただしブランチは du4/du5/du6/du10/du12 より前の main の上にあり、13 ファイルで main と衝突していて CI が走らない。
main の `doc.rs`/`plan.rs` は Item モデル（hyperlink・field・bookmark）、TOC、リストに変わっており、取り込みは機械的に済まない（M1）。
converged: no。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと（指摘なし）
- **key → id**: upstream は `for...in` の順に `parseFloat(key)` を `w:id` にする（`src/file/file.ts:340-352`、`footnotes.ts:135-141`）。
  PR は参照順に 1, 2, … を Rust が割り当てる。Word の表示番号は参照順なので同じ。ADR note に既知の差として記録済み。
  参照されない注と 2 つ目の参照の拒否は、owner 決定（2026-12-31、`docs/tasks/du11.md`）どおり。
- **区切り注**: blank（upstream の出力）の `footnotes.xml`/`endnotes.xml` に id -1/0 の separator・continuationSeparator がある。
  Rust は既存 id の最大値 + 1 から割り当てるので、最初の注は 1 になり衝突しない。separator 段落にも
  `footnoteRef` の mark run があるのは upstream と同じ（`Footnote` のコンストラクタが separator にも `withNoteMark` を通す）。
- **スタイル**: 本文の参照 run は `<w:rStyle w:val="FootnoteReference"/>`/`EndnoteReference`（`reference-run.ts` の
  `super({ style: "FootnoteReference" })`、endnote は `:49`）。注の中の mark run も同じスタイルで、最初の段落の pPr の直後に置かれる
  （`note-paragraph.ts`）。注の本文段落には pStyle を付けない（upstream も `FootnoteText` を付けない）。プローブの XML で確認した。
- **既定スタイル**: blank の styles.xml に `FootnoteReference` `FootnoteText` `FootnoteTextChar` `EndnoteReference` `EndnoteText`
  `EndnoteTextChar` がある。`named_annotation_style` は名前で既存を見つけるので、新しいスタイルは足されない。
- **重複・ぶら下がり・未知の key**: Rust は注を参照と一緒に書くのでぶら下がりは起きない。未知の key は `UnknownFootnote`/`UnknownEndnote`
  （参照の path）、他の種類の key も未知扱い、重複 key は `InvalidPlan`、JS は `"1"`/`"01"` を `INVALID_VALUE`、0・-1・小数・2^31 を拒否。
- **Err ⇒ 出力なし**: Rust の拒否テストは `refused` で bytes が無いことと base が変わらないことを両方確かめている。注の書き込み中の
  失敗（例: 2 つ目の注の `UnknownStyle`）も `Err` で、`to_bytes` に届かない。
- **テストと変異**（手元: `cargo test -p ooxml-docx-wasm --all-features` 緑、build.sh 後の `node --test packages/docx/test/docxjs-*.test.mjs` 36/36）:
  - JS: 2 つ目の参照の検査を外す・未参照の検査を外す・注の中の参照の検査を外す・`"01"` 重複の検査を外す・id 0 を許す → いずれも model テストが落ちる。
  - Rust/e2e: 参照の後ろの run を書かない（E1）、注の段落の pPr を捨てる（E2）→ どちらも e2e が 1 件落ち、Rust の
    `notes_are_written_where_they_are_referenced` も落ちる。

## Findings

### M1（Major）: main と 13 ファイルで衝突し、取り込みには設計のやり直しが要る
- 根拠: `git merge-tree --write-tree origin/main HEAD`（main = d1da5adb）で `plan.schema.json` `doc.rs` `plan.rs` `tests/plan.rs`
  ADR-0038、`docxjs-option-contracts.mjs` `docxjs.d.ts` `contract.mjs` `index.mjs` `normalize.mjs`、e2e・model・readback のテストが衝突。
  GitHub 上も CONFLICTING で、AGENTS.md のとおり CI が走らない。main 側の変化のうち、この PR の作りとぶつかる点:
  1. main の `Paragraph::new_paragraph(path, names)` は `(NewParagraph, Option<Vec<Item>>)` を返し、hyperlink・field・bookmark の段落は
     Item ごとに書く（one-by-one 経路）。PR の `runs_before`（「参照以外の inline はちょうど 1 run」）はこの前提が崩れる。
     参照は `Item` の 1 種として main のモデルに入れる必要がある。
  2. 注の段落に hyperlink・field・bookmark があると、`prepare_notes` は Item を受け取らずに捨てる（黙った欠落）。書くか拒否するかを決め、テストを付ける。
  3. `set_lists` は section の段落だけに `numPr` を付ける。注の段落の `pPr.numbering` は黙って落ちるので、拒否か対応が要る。
  4. main の `Block` には `Toc` がある。`Note.blocks` の `let plan::Block::Paragraph(p) = block;` はコンパイルが通らず、注の中の TOC は拒否が要る。
  5. main の `LATER_FIELDS`/`LATER_KINDS` には `footnotes`/`footnoteRef` が残っている。外すことと、main 側の「later unit」テストの更新が要る。
  6. du5 で利用者が `FootnoteReference` を別名で置き換えると、`named_annotation_style` は名前で探すので `FootnoteReference1` を足して
     そちらを使う（upstream は id `FootnoteReference` を使う）。差が出るなら known difference に書く。
- 修正案: main を取り込み、参照を main の Item モデルに載せ直す。上の 2〜4 の場合に、拒否と `Err ⇒ 無出力` のテストを足す。
  取り込みのマージコミットに解き方を書く。

### m1（Minor）: 注の数に対して build が二乗になる（ADR に記録が無い）
- 根拠: `add_note` は呼ぶたびに全 part の子孫を走査して最大 id を求め、document.xml を複製し、story を reindex する。
  プローブ（Node、Wasm、1 段落 1 脚注、各 1 回）では脚注 100: 110 ms（同じ本文で脚注なし 6 ms）、400: 978 ms（16 ms）、
  1600: 14.1 s（51 ms）。ADR-0038 の #859 note は build を線形にしたことを記録しているが、この経路は書いていない。
- 修正案: ADR の du11 note に計測値と二乗であることを書き、ooxml-docx の一括の注 API を Open question / follow-up Issue にする
  （du の規則で ooxml-docx は触らない）。

### n1（nit）: `docxjs-readback.py` が `word/footnotes.xml`/`endnotes.xml` を無条件に読む
- 根拠: blank には両方あるので今は通るが、注の part が無い base（du13 の load）を読み返すと `KeyError` になる。
- 修正案: part が無ければ空のリストを返す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）

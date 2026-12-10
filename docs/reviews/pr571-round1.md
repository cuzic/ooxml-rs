# PR #571 レビュー（Opus, round 1）

対象: impl/pptx-template-t5 @ 6508c9822bb2d6ee0b9e694261ae763a98533224

## 結論（先に）
fixture の §1 文法への書き換えは最小限で、PowerPoint の lang/altLang/dirty の run 分割はそのまま残っている。
テストは分割 run への記入を run 単位（テキストと proofing 属性）で確かめており、manual-check のケースは Issue #561 の §8 項目をすべて含む。
ただし、コミットした fixture の `docProps/core.xml` に実在の個人名が入っており、manual-check の出力 2 件にもそのまま引き継がれる。
converged: no（Major 1）。

## 前ラウンドの解消状況
初回のため無し。

## 確認したこと
- **fixture の差分**: 元の `probe1.pptx`（README の SHA-256 と一致）と part ごとに比べた。違いは次の 2 つだけで、ほかの part はバイト単位で同一。
  - `ppt/slides/slide2.xml`: `{{#`/`bull`/`ets`/`}}` 段落と `固定の行` 段落の間に、`{{.}}` と `{{/bullets}}` の段落（各 1 run、`lang="en-US"`）を挿入。
  - `ppt/notesSlides/notesSlide2.xml`: `タイトル: 20字以内の見出し` の段落を挿入。
  ADR の「PowerPoint check」節の観察（`{{title}}` が 1 run、`提案：{{タイトル}}` が 4 run、`{{#bullets}}` が `altLang`・`dirty` だけ違う 4 run、ノートの `title: 20`/`字以内の見出し` の分割と `a:fld type="slidenum"`）と一致する。
- **メタデータ**: `app.xml` の `Company` は空、custom props は無い、`presProps`/`viewProps` にパスは無い。サムネイル（`docProps/thumbnail.jpeg`）はスライド 1 の `{{title}}`/`{{subtitle}}` だけ。`app.xml` の `TitlesOfParts` にはタグ文字列だけ。問題は `core.xml` だけ（M1）。
- **分割 run への記入**: `powerpoint_probe_renders_proofing_split_tags` は、記入前の run 列（テキスト・`lang`・`altLang`・`dirty`）と、記入後のタイトル段落の run 列が `[提案：(ja-JP/en-US), 次の一手(en-US/ja-JP)]` のちょうど 2 run であることを確かめている。値が `{{` の run の `a:rPr` を取り、覆われた run が消えることを run 単位で検査しており、ADR の記述（日本語の値が `lang="en-US" altLang="ja-JP"` を受け取る）とも一致する。ノートの指示行が消え、slidenum フィールドが残ることも検査している。
- **manual-check のケース**: 分割タグ（タイトル・`{{#bullets}}`）、日本語の名前（`タイトル`）、入れ子の段落セクション（`topics`/`details`、`details` が空の要素を含む）、inline セクション（`urgent`/`owners`）、フラグの on/off、空のリスト（3 枚目の `bullets` と `owners`）、ノートのタグ（`{{note}}`）、表のセル（`{{status}}`）をすべて含む。自己検査はスライド数 3、各段落のテキスト、`lvl`、`buChar`、太字・斜体、ノートを読み戻しており、フラグ off のスライドを消すと枚数で落ち、空リストの値を変えると本文の比較で落ちる。手元でも `cargo test -p ooxml-pptx --all-features --test template`（59 件）と `pptx_manual_check` example が通り、生成された slide XML を目視で確認した。
- **CHECKLIST.md**: PowerPoint と Google スライドそれぞれについて、修復・インポート警告、枚数、スライドごとの文言、箇条書きのレベル、太字・斜体、ノートが書かれている。
- **expected.json**: 値は自己検査と同じ文字列で、`tools/lo-check/check.py` は `str.split()` で空白を正規化する（U+3000 も空白として扱う）ため、`担当：佐藤 鈴木` は自己検査の `担当：佐藤　鈴木　` と同じ内容を表す。LibreOffice の出力をそのまま写したのではなく、自己検査と食い違う値は無い。
- 同じファイルに触る open PR は無い。

## Findings
### M1（Major）: コミットした fixture の `docProps/core.xml` に実在の個人名が入っている
- 根拠: `reference/fixtures/pptx/template/powerpoint-probe.pptx` の `docProps/core.xml` が `<dc:creator>` と `<cp:lastModifiedBy>` に PowerPoint のユーザー名（作成者の実名）を持つ。元の `probe1.pptx` から引き継がれたもので、`reference/fixtures/` のほかのファイルには無い。manual-check の `template-before.pptx`・`template-filled.pptx` もこの part をそのまま持つので、owner に渡す zip と LibreOffice CI の成果物にも出る。AGENTS.md はコミットにマシン固有・個人の情報を入れないことを求めている。
- 修正案: `core.xml` の `dc:creator` と `cp:lastModifiedBy` を空にする（または `ooxml-rs` などの汎用名にする）。ほかの part は変えない。README の「変更点」にこの書き換えを足し、元ファイルの SHA-256 の記載はそのまま残す。テストは run と本文しか見ないので影響しない。

### m1（Minor）: 既存の pptx CHECKLIST の見出しが template ケースと Google スライドを含まない
- 根拠: `manual_check.rs` の `md` の 1 行目は「1–35 と SA1–SA4 … manual check in Microsoft 365 PowerPoint」のままで、新しい 2 件（ADR-0028 T5）と Google スライドでの確認に触れていない。各項目の本文には書かれているので、確認作業は成り立つ。
- 修正案: 見出しに「template (ADR-0028 T5, PowerPoint and Google Slides)」を足す。

### n1（nit）: CHECKLIST の担当者の行が、実際の出力の末尾の全角空白を書いていない
- 根拠: 出力は `担当：佐藤　鈴木　`（inline セクションの区切りが最後の要素の後にも付く。docxtemplater の挙動と同じ）だが、CHECKLIST は `担当：佐藤　鈴木` と書く。見た目では区別できないので、owner が混乱することはまず無い。
- 修正案: 必要なら「末尾の区切りの空白は仕様どおり」と一言足す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）

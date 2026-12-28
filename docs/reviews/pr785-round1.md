# PR #785 レビュー（Opus, round 1）

対象: loop-dg2b @ 03560cb93f3bafb2c9309204b3f9d2bd15499452

## 結論（先に）
`insert_paragraph_with` と `insert_runs` の本体は正しい。生成する `w:pPr`・`w:rPr` の子の順、`w:br`（type なし・page・column）と
`w:tab` の位置、エスケープ、`xml:space="preserve"`、XML で書けない文字の拒否、深さの上限（ちょうど境界）、返り値の段落番号と run 番号は
プローブで確かめて問題なかった。python-docx 1.2.0 のオラクル（`phase2_registries.py`）も手元で通った。
ただし新しい manual_check ファイルが `tools/lo-check/expected.json` に無く、CI の libreoffice ジョブが落ちる。
また PR は main と衝突していて CI が一度も走っていない。converged: no（Major 2）。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: `55-formatted-runs.docx` が `tools/lo-check/expected.json` に無い
- 根拠: `tools/lo-check/check.py` の `main` は、バンドル内のファイル一覧と manifest のキーが一致することを `require` する
  （`manifest coverage: missing=[...]`）。PR は `crates/ooxml-docx/examples/manual_check.rs` に `55-formatted-runs.docx` を足したが
  `expected.json` には項目が無い。CI の libreoffice ジョブが必ず落ちる。
- 修正案: `"docx/55-formatted-runs.docx": {"text": ["Bold\tItalic", "Next"]}` のような項目を足す（LibreOffice の段落テキストの区切りは
  既存の `07-whitespace-tab-break` を参考に、実際の出力に合わせる）。main には既に `55-created-table.docx` があるので、
  番号を 56 にすると一覧が読みやすい（nit）。

### M2（Major）: main と衝突していて CI が走っていない
- 根拠: `gh pr view 785` は `mergeable: CONFLICTING`、`gh pr checks 785` は「no checks reported」。
  `git merge-tree HEAD origin/main` の衝突は `crates/ooxml-docx/tests/oracle/phase2_registries.py` と
  `docs/adr/0011-docx-phase2-structure.md`（どちらも dg3a が末尾に足した分との衝突）。完了の定義（CI で 3 つが緑）を満たせない。
- 修正案: main を merge で取り込み（両方の追記を残す）、M1 と一緒に push して CI を緑にする。

### m1（Minor）: 書式付き run の深さ検査の境界にテストが無い
- 根拠: `check_new_content` の `let extra = if formatted || … { 3 }` を `2` にする変異は、PR のテスト（`--test structure rich`）を
  すべて通る。この変異の下では、ヘッダーに表を 84 段入れた段落へ太字の run を入れると `Err(TooDeep)` が書き込みの途中で返り、
  出力が入力と変わる（Err ⇒ byte-identical 違反）。正しいコードでは同じ入力で `Err` かつバイト同一、83 段では `Ok` で再読込できる
  ことをプローブで確かめた。`rich_refusals` の深さテストは本文に 84 段で、そこでは装飾なしの段落も拒否されるため境界を区別しない。
- 修正案: 深さが 1 段ずつ変わる容器（`w:hdr` 直下は本文より 1 段浅い）で、「装飾なしは Ok、書式付き（`w:rPr`・`w:rStyle`・
  `w:tabs`）は Err でバイト同一」の組を 1 つ足す。

## 確かめたこと（指摘なし）
- 順序: `pPr` = pStyle, keepNext, pageBreakBefore, tabs, spacing, jc, sectPr（最後の本文段落の後ろで sectPr が移る場合も）。
  `rPr` = rStyle, rFonts, b, caps, color, sz, highlight, vertAlign。スキーマ順どおり。
- テキスト: `" a "` は `xml:space="preserve"`、`<&">` はエスケープ、`\t` `\n` は `w:tab` `w:br` に分かれる。
  `\u{0}` `\u{1}` `\u{B}` `\u{FFFE}` `\u{FFFF}` は両 API とも `InvalidXmlChar` でバイト同一（2 つ目の run にあっても）。
- 位置: `w:bookmarkStart`・`w:proofErr` を挟む段落で `After(run 0/1)` が正しい位置に入り、返り値の run 番号も合う。
  `w:ins` の中の run の後ろは `UnsupportedContext`。脚注・本文の `Before`/`After`（sectPr の移動を含む）の返り値の段落番号は正しい。
- 変異: `insert_runs` の gate を常に Text にする変異は `rich_gates` が、空テキストの検査を外す変異は `rich_refusals` が落とす。
- 他の open PR とのファイルの重なりは無い（#784 は pptx、#781/#779/#783/#777 は xlsx）。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 1 / nit 1）

# PR #1004 レビュー（Opus, round 1）

対象: test/docxjs-966-dump @ 8d86838edd1ce2dc7a9c3dfb795c3ceb5865bd7d

## 結論（先に）
15 件の golden は、main の golden と比べて、番号付けのレベルの形が変わっただけである。旧 `pPr`/`rPr` は新しい `lvl.pPr._`/`lvl.rPr._` と一致し、`fmt`/`text`/`start` も `lvl` の値と一致する。それ以外の値の変化や `styles_used` の増減は無い。残りの 167 件はバイト単位で同一。
自分たちの出力の番号付けを書き換えるプローブ（`lvlJc` の変更、`suff` の追加）は、harness の `compare()` で差分として検出された。classify.py の assert も正しい。
Blocker と Major は無いので converged: yes。Minor 1（本文のテキストボックスなどにある表のスタイルが `styles_used` から漏れる、既存 golden への影響は無い）と nit 1。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと
- golden の完全性: 15 件の golden ごとに、新しい dump を旧い形（`lvl` → `pPr`/`rPr`、`_` を外す）に戻して main の golden と突き合わせた。差分は 0 件。`lvl` が持つ子要素は `lvlJc lvlText numFmt pPr rPr start` のみ。追加行に人名、メールアドレス、電話番号のような値は無い（番号書式、記号、フォント名、インデントだけ）。
- 両側で同じ処理をしているか: scoreboard.mjs は、upstream（golden は make-golden.py）と自分たちの両方で normalize.py と dump.py を通し、`compare()` の `normalizeSpellings` も両側に適用する。`EXCLUDED` は header/footer reference の id だけ。`lvl` 以下を消す正規化や既知の差分は無い。
- 変異: `--keep` で残した自分たちの出力（M1 の `lists__multi-level-number-text` と `lists__numbering-instances-and-starting-number`）の numbering.xml を書き換え、dump-docx.py と `compare()` にかけた。`lvlJc` を left から right に変えると 9 件と 6 件の差分、`suff` を追加しても 9 件と 6 件の差分が出た。書き換えない出力は 0 件。
- `w:lvl` の属性: `tentative` を消しても差分は 0 件（nit n1）。
- 信頼しない入力としての扱い: dump.py は変わらず `python3 -I` で呼ばれる（scoreboard.mjs、make-golden.py、dump-docx.py）。新しい経路はどちらも、python-docx が解析済みの要素を読むだけで、外部への関係は辿らない。note の part は従来どおり DOCTYPE を読み飛ばし、`resolve_entities=False` で解析する。Ctx を共有するようにしたが、持つ状態は `tbl_styles` だけ。
- classify.py: `missing` は `p[0]` の節に `p[1]` が無いとき終了する。`stale` より先に判定するので、改名しても黙って通らない。単体テストは class の削除と nested key の削除の両方を確かめている。
- テスト: 手元で `bash packages/docx/build.sh` と、node --test（`packages/docx/test/*.test.mjs packages/docx/test/docxjs/*.test.mjs`）を実行し、162 件すべて通った。`scoreboard.mjs --check` も rc 0 で、M1 は 43 of 43、全体は 46 of 182。CI は、docx package、docx-JS harness、Rust の各ジョブが緑で、libreoffice は実行中。
- 他の PR との干渉: #1002 も ADR-0038 に触れるが、`git merge-tree` で衝突は無い。main とも衝突しない。

## Findings
### m1（Minor）: `styles_used` の表スタイルが、`block()` が辿る表に限られ、本文の XPath より狭くなった
- 根拠: 旧コードは `X(d.element.body, ".//w:tblStyle/@w:val")` で、本文の中にある `w:tblStyle` をすべて集めていた。新しいコードは `block()` が訪れた表（本文、セル、ブロックの sdt、header/footer、note）だけを `ctx.tbl_styles` に入れる（dump.py:182、270）。このため、run の中のテキストボックス（`w:drawing`/`mc:AlternateContent` の `w:txbxContent`）、`w:customXml` など `block()` が `other` として扱う要素の中の表、`w:tblPrChange` の `w:tblStyle` は、本文にあっても拾われなくなった。今の 182 件の golden では `styles_used` の増減が 0 件なので、影響は無い。
- 修正案: `used |= ctx.tbl_styles | set(X(d.element.body, ".//w:tblStyle/@w:val"))` として、旧い集め方の範囲も残す。または、狭めたことを ADR-0038 の note に書く。

### n1（nit）: `w:lvl` の属性（`tentative`、`tplc`）は dump されない
- 根拠: `props(lvl[0])` は子要素しか読まない。docx 9.21.0 が `w:tentative="1"` を書くのは既定の箇条書きの abstractNum だけで（src/file/numbering/numbering.ts）、`tplc` は書かない。自分たちの出力も同じレベルに `tentative="1"` を書いている。`tentative` は Word の UI 向けのヒントで、描画は変わらない。そのため、M1 の差分は隠れていない。
- 修正案: ADR note の「all children of `w:lvl`」の後に「attributes of `w:lvl` are not dumped」と一文を加える（任意）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

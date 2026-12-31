# PR #940 レビュー（Opus, round 1）

対象: loop-du7 @ 4ae11cdd432d60aff1c756664c7997bc2954a795

## 結論（先に）

生成される表の構造は正しい。グリッドの列数、vMerge continue の位置、各セル末尾の `w:p` は、
横・縦・両方の結合と入れ子でプローブを通した。拒否で出力が出る経路も見つからなかった。
ただしブランチは du4/du5/du6/du10/du12 より前の main（a80a6f8b）から分かれていて、13 ファイルで衝突する。
`write_blocks` は main の番号付け（`NewParagraph.list`）、ハイパーリンク・ブックマーク・フィールドの item、
TOC の位置計算を通らない。この統合は設計の判断を含むので M1 とした。
もう 1 つ、表の書式フィールドを Rust 側で黙って落としても、どのテストも落ちない（M2）。
converged: no。

## 前ラウンドの解消状況

前ラウンドの `docs/reviews` は無い。ループの最後の Codex レビュー
（99be1c4b、2026-12-31T20:39Z、その前は 14c76a68）の指摘を挙動で確かめた。

- 14c76a68 P1（拒否の `e.value` から内部レコードを書き換えられる）: **解消**。
  値はスカラー（`col`、`rowSpan`）になった。`e.value` は `number 1` で、先に作った文書の plan も変わらない。
- 14c76a68 P2 / 99be1c4b P1（百分率を五十分率に丸めてからグリッドを計算する）: **未解消** → m1。
- 99be1c4b P2（深い入れ子で `RangeError`）: **未解消** → m2。

## Findings

### M1（Major）: main と 13 ファイルで衝突する。du6/du10/du12 の経路が表のある本文に届かない

- 根拠: `git merge-tree --write-tree origin/main HEAD`（origin/main = d1da5adb）で、次の 13 ファイルが CONFLICT になる。
  - `crates/ooxml-docx-wasm/{plan.schema.json, src/doc.rs, src/plan.rs, tests/plan.rs}`
  - `docs/adr/0038-docxjs-compatible-api.md`
  - `packages/docx/{docxjs-option-contracts.mjs, src/docxjs.d.ts}`
  - `packages/docx/src/docxjs/{contract,index,normalize}.mjs`
  - `packages/docx/test/{docxjs-e2e.test.mjs, docxjs-model.test.mjs, docxjs-readback.py}`

  衝突の解消を超えて、意味の統合が要る:
  - **du6**: main の `append_one_by_one` は `paragraph.list` を `apply_list` で書く。PR の `fill` は style・pPr・runs だけを書く。
    `set_lists` は本文直下の段落だけを `zip` するので、セル内の番号付き段落には `numPr` が付かない。
  - **du10**: main の `apply_items`/`apply_later` は段落の index（`Later.p`）を保持し、ビルドの最後に適用する。
    `write_blocks` が表を挿入すると、その後ろの段落の index がずれる。また、セル内の段落の item はどこからも呼ばれない。
  - **du12**: TOC の位置は `doc.paragraph_count() - (count - offset)` で求める。これは本文が段落だけであることを前提にしている。
    表を含む本文と TOC が同じ節にあると、位置がずれる。
  - **du4**: `LATER_FIELDS` から `shading` を外す変更と `STRING_FIELDS` の追加が、main 側の変更と同じ行で衝突する。
- 修正案: main を取り込む。そのうえで `write_blocks` の段落を main の一段落ずつの経路（list・item・
  `Later` の index の補正）と共有する。TOC は、表を含む節でも位置が正しくなるようにする。
  次の 3 つを e2e か Rust のテストで足す。
  - 表の前後とセル内に、番号付き段落とハイパーリンク付き段落を置く
  - 表の後ろに TOC を置く
  - セル内の段落に `heading` スタイルを付ける

### M2（Major）: 表・行・セルの書式の Rust 側の写像に、落ちるテストが無い

- 根拠: `crates/ooxml-docx-wasm/src/table.rs` に手書きの変異を 1 つずつ入れた。`cargo test -p ooxml-docx-wasm` と
  `node --test packages/docx/test/docxjs-*.test.mjs`（wasm を再ビルドしたもの）の結果は次のとおり。
  | 変異 | cargo | node |
  | --- | --- | --- |
  | `c.v_align` を消す | 通る | 通る |
  | セルの `shading` を捨てる | 通る | 通る |
  | `r.height` を捨てる | 通る | 通る |
  | `t.layout` / `t.alignment` / `t.indent` を消す | 通る | 通る |
  | `c.margins` を消す | 通る | 通る |
  | `t.borders` を捨てる | 通る | 通る |
  | `c.width` を消す（cell の tcW） | 通る | 通る |
  | `check_restarts` を消す | **落ちる** | 通る |
  | anchor のずれ補正を消す | 通る | **落ちる** |
  | 先頭の空段落を消す | 通る | **落ちる** |

  JS のモデルテストは plan の JSON までしか見ない。e2e は `tblW`、grid、span、文字列、bold だけを読む。
  Rust のテストは `w:tblHeader`/`w:cantSplit`/`w:gridSpan`/`w:vMerge` が文字列として含まれることだけを確かめる。
  du-common の「新しいチェックごとに落ちる変異を 1 つ以上」を満たしていない。
  なお、現時点の挙動は正しい。全フィールドを使ったプローブで、`tcBorders`・`shd`・`tcMar`・`vAlign`・`trHeight hRule`・
  `jc`・`tblInd`・`tblLayout` が XML に出ることを確かめた。
- 修正案: `tests/plan.rs` に、全フィールドを指定した表を 1 つ足す。`word/document.xml` の `tblPr`、`trPr`、`tcPr` の
  属性値を assert する（continuation セルが書式を写していることも含める）。あるいは readback.py でこれらを読み、e2e で比べる。

### m1（Minor）: 百分率を五十分率に丸めてからグリッドを計算するので、upstream と数 twip ずれる

- 根拠: `normalize.mjs` の `width()` は、`Math.round(n * 50)` の結果だけを `preferred()` に渡す。
  upstream の `column-widths.ts` の `resolvePreferredWidth` は、元の割合で計算して、最後に丸める。
  既定のページで、1 列目が `'33.33%'`、2 列目が指定なしの 2 列の表を作ると、結果は次のとおり。
  - PR: `[3009, 6017]`
  - upstream の式: `[3008, 6018]`
  幅 10000 dxa で `'0.009%'` を指定すると、`size` は 0 になり、グリッドは `[5000, 5000]` になる（upstream は `[1, 9999]`）。
  wire の `w:w` を五十分率の整数で書くのは upstream と同じ（`table-width.ts` の `Math.round(value * 50)`）。
- 修正案: 正規化したレコードに元の割合を（plan には出さずに）持たせる。`preferred()` はその割合を使い、
  wire の size だけを丸める。

### m2（Minor）: 深い入れ子で `toPlan` が `RangeError` を投げる

- 根拠: 空の 1 セルの表を 2000 段入れ子にすると、`toPlan` は `RangeError: Maximum call stack size exceeded` を投げる
  （`countBreaks` の `cost`/`sum` の再帰）。`DocxJSCompatError` ではない。150 段なら Rust が `InvalidPlan`
  （serde の recursion limit）で拒否する。いずれもバイト列は出ない。
- 修正案: Rust の JSON 深さに合わせた上限を `table()` か `children()` で検査する。超えたら `INVALID_VALUE` を返し、
  テストを足す。

### m3（Minor）: 表だけの新しい本文の先頭の空段落は、owner 決定の前提と違い、API を足さずに消せる

- 根拠: `doc.rs` の `if base.is_none() && … all(Table) { append_paragraph("") }` を消して wasm を再ビルドした。
  - `[table]` → `['tbl','p','sectPr']`
  - `[table, table]` → `['tbl','tbl','p','sectPr']`
  - `[table, paragraph]` → `['tbl','p','sectPr']`

  いずれもエラーにならない。`write_blocks` が自分で anchor 段落を追加するので、G3 の配置の基準は揃っている。
  ADR note の「G3 needs a paragraph for relative placement and the caller supplies none」は成り立たない。
  末尾の空段落（G3 の規則）は残るので、「Word も表の隣に段落を置く」も末尾の段落で満たされる。
- 修正案: 決定の前提が違ったので、owner に再確認する。先頭の段落を消すなら、known-differences.json の
  `table-only-leading-paragraph`、ADR note、e2e の `body` の期待値を直す。

### m4（Minor）: JS のグリッドとセルの書き込み順の規則に、落ちるテストが無い

- 根拠:
  - `grid()` の `widths[col] ??= size` を `=` に変えても（上の行ではなく、後の行の単一列幅が勝つ）、
    モデルテスト 29 件はすべて通る。
  - `write_blocks` の `table.cells().rev()` を順方向に変えても、cargo と node の両方が通る。
    複数ブロックのセルが最後の 1 つしかないので、後ろのセルの index がずれる状況をどのテストも作らない。
- 修正案: 次の 2 つのケースを足す。
  - 同じ列に違う dxa 幅の単一列セルが 2 行ある
  - 先頭のセルに段落 2 つと入れ子の表があり、後ろのセルに文字列がある（readback で位置を確かめる）

### m5（Minor）: upstream が受け付ける入力のうち、拒否するものの一部が ADR note に無い

- 根拠:
  - 負の `indent`（`twips` は unsigned で、Rust の `Twips` は 0..）は `INVALID_VALUE` になる。
  - 明示した border で `size` を省くと `w:sz="4"` を書く。upstream は属性を省く。
  - auto/nil の `tblW` は `w:w="0"` になる。upstream は既定で `{ size: 100 }` を書く。

  後の 2 つは note にある。負の indent は note に無い。
- 修正案: note の拒否の一覧に、負の indent を追記する。

## 確認したこと（問題なし）

- 構造: 次の 3 種類を `word/document.xml` で検査した。いずれも各行の span の合計がグリッドの列数と等しく、
  continue は上の行の同じ列・同じ span の restart か continue の下にあり、全セルが `w:p` で終わる。
  - 横 2 × 縦 3 の結合と縦 2 の結合が同じ表にあるもの
  - 入れ子の表の中で縦に結合したもの
  - 表だけの本文
- continuation セルは width・borders・shading・margins・vAlign・span を写す。最後の段落の jc も写す
  （upstream `table.ts:147-178`）。最後の子が表のときは段落を持たず、G3 の空段落になる（upstream の `prepForXml` と同じ）。
- 再利用した行（同じ `TableRow` を 2 つの表に入れる）は、2 回目も同じ展開になる（upstream は行を書き換える）。
- 次の入力は Rust が `ValueOutOfRange` で拒否し、バイト列は出ない。
  - `pct` が 1e12
  - `columnWidths` が 1e9
- テスト（手元）:
  - `cargo test -p ooxml-docx-wasm --all-features`: 全件通過
  - `node --test packages/docx/test/docxjs-*.test.mjs`: 36/36
  - `gen-contracts --check`: 通過
- JS の変異（モデルテストで落ちる）: 書式の写しを外す、scale を外す、`* 50` を `* 100` にする、
  continuation を行末に置く、jc を写さない、入れ子の available を親にする、Table の既定 border を外す。
- 他の open PR: #937（du9）、#938（du11）、#941（du8）は、同じ `doc.rs`・`plan.rs`・`normalize.mjs`・
  `contract.mjs` に触る。後からマージされる PR は、`write_blocks` との統合が必要になる。

## 判定

converged: no（Blocker 0 / Major 2 / Minor 5 / nit 0）

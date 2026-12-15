# PR #594 レビュー（Opus, round 1）

対象: fix/xlsx-journal-minor-followups @ 20a2e9a1d1f1716ee06eddc4fa2ed54c50ecb2c1

## 結論（先に）
5 件の修正は、いずれも元の指摘を挙動の上で塞いでいる。元のプローブ以外の変形も試したが（接頭辞付きの入れ子 `<x:c>`、別名前空間の入れ子、行の中での結合（`delete_cols`）、`mergeCells` の中での結合、worksheet 直下での結合、空白だけの `sheetData`）、registry はスキャンと一致し、後続の書き込みのバイト列も再オープンと一致した。
wasm guard には、今回の深さ規則で新しく生じた読み飛ばしが残る。`)`/`]` で深さが負になっても item が終わらない。ただし実ファイルには該当箇所がなく、Minor とした。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
- 575-m1: 解消。`lower_stripped_caches` を消すと `a_formula_stripped_by_position_…` が落ちる（`apply_steps` 側で確認。H2 で `has_cache: true != false`）。strip は位置で決まり、他に strip する経路は `invalidate`（`sheet_ops/mod.rs` の 697 行付近）と grid delete の 2 つ。どちらも part を stage するので、narrow は touched の part を読み直す。census を手で持ち越す経路ではない。
- 575-m2: 一部解消。報告された 2 形と、末尾の `,` が無いフィールドは塞がった。残りは m1。
- 574-m1: 解消。part を消す経路を grep した。grid delete と `delete_sheet` で消える part は、calcChain 以外はすでに `add_part` されていた。`apply_writes_with_insertion` の calcChain 削除はセル書き込みの経路で、Keep 判定の対象ではない。
- 574-m2: 解消。`style_tags` は `<` で区切り、名前の終わりを空白・`/`・`>` で判定する。属性値には生の `<` が入らないので、数え漏れは起きない。誤って多く数えるのはコメントや CDATA、別名前空間の場合だけで、そのときは exact walk に回るので安全側。`x:c` 接頭辞のプローブは drop し、`urn:foo` の入れ子 `c s="9"` のプローブは kept: true で、どちらもスキャンと一致した。
- 574-m3: 解消。結合して `numFmtId='9000'` になるには、gap の両側が非空白のテキストでなければならない。`max_attr` では、`=` の直後に引用符、値は数字と空白だけ、という形が要る。コメント・CDATA・PI は `-->`・`]]>`・`?>` で終わるので、こうした断片を作れない。`&apos;` のような参照も、生テキストの上では引用符にならない。worksheet 直下のコンテナが丸ごと消える場合は、root の frame の `gone` で `add_container(root)` が呼ばれる（プローブで確認）。

## Findings

### m1（Minor）: wasm guard で、`)`/`]` によって深さが負になっても item が終わらない。新しい読み飛ばしが残る
- 根拠: `library_lines` は、`}` で深さが負になったときだけ item を終える。`(`/`[` を深さに数えるようにしたため、`#[cfg(test)]` の付いた最後の要素が `)`/`]` で閉じられると、深さ -1 のまま読み飛ばしが続く。
  旧版と新版の `library_lines` を手元のスクラッチ crate で比べた結果:
  - `struct S(\n    #[cfg(test)] u8\n);\nfn g() {\n    let t = Instant::now();\n}`: 新版はライブラリの 4–5 行目を落とす。main の版は見ていた（**退行**）。
  - 配列の最後の要素 `let v = [\n 1,\n #[cfg(test)]\n 2\n ];\n let t = Instant::now();`: 新版は 7–8 行目を落とす（**退行**）。
  - 関数の最後の引数 `fn f(\n #[cfg(test)] a: u8\n) {\n let t = Instant::now();\n}`: 新旧とも 4 行目を落とす。

  実ファイル（`crates/ooxml-xlsx/src` の全ファイル）でも新旧を比べた。新版で新たに落ちる行は 9 箇所あり、すべて `#[cfg(test)]` item の中身だった（`[u32; 7]` の `;` で旧版が早く終えていた箇所など）。違反は無い。
- 修正案: `')' | ']' => { depth -= 1; if depth < 0 { done = true } }` にする。上の 3 形を `the_guard_sees_what_it_must` に加える。

### m2（Minor）: 行と features コンテナの `add_container` を殺すテストが無い
- 根拠: 手書きの変異で確かめた。`grid.rs` の `plan.deleted_uses.add_container(row)` と `features.rs` の `self.edits.removed.add_container(node)` をコメントアウトしても、`journal::tests::keep`（31 件）はすべて通る。PR のテストが見ているのは `sheetData` での結合だけである。
  手元で次のプローブを足すと、行の変異はこれで落ちる。修正を戻すと 6 件とも通る。
  - `<row r="1"><c r="A1"/>numFmtId='<c r="B1">…</c>9000'<c r="C1"/></row>` に `delete_cols(1,1)`
  - `<mergeCells count="2">numFmtId='<mergeCell ref="A1:B1"/>9000'<mergeCell ref="A3:B3"/></mergeCells>` に `delete_rows(0,1)`
- 修正案: この 2 件を `style_cases` に `kept: false` で加える。

### n1（nit）: `text_ids` の doc コメントが `style_tags` に付いている
- `registry/styles.rs`: `/// The largest numFmtId and the largest dxfId/DxfId value in text, …` の行が、`style_tags` の doc の先頭に来ている。そのため `text_ids` には doc が無い。この行を `fn text_ids` の直前に戻す。

### n2（nit）: `finish_calc_with` 側の `lower_stripped_caches` は、どのテストからも観測されない
- 根拠: `edit.rs` 1675 行の呼び出しだけを外しても、`narrow` の 15 件は通る（`apply_steps` 側を外した場合は落ちる）。R3 のあとはパッケージを読み直して rebase するので、観測できないのはおそらく正しい。
- 修正案: なし。PR 本文の「両方の箇所を外した変異」という記述は正しい。片方だけでは落ちない、と覚えておけばよい。

## その他の確認
- 正常な入力で余計に drop しないか: `rows below the maximum` などの既存の kept ケースは通る。手元で足した、空白だけの `sheetData` と別名前空間の入れ子のケースも kept: true で通った。`style_tags` と `add_container` の追加コストは、削除するノードの長さと `sheetData` の子の数に比例する。読む量は、すでに読んでいる量と同じ程度である。
- `Err ⇒ byte-identical`: 新しい拒否は無い。diff の中の `Instant::now`/`SystemTime::now` は、guard のテスト入力の文字列だけ。
- 干渉: open PR（#497 docx、#276 copy_worksheet、#196 ADR）のうち、#276 は `edit.rs` と `sheet_ops/mod.rs` に触れる。この PR が変えたのは、`edit.rs` の 2 行と helper、`delete_sheet` の 4 行だけ（古い PR なので、衝突はそちらの取り込みで解く）。
- CI: レビューした時点で Rust の主ジョブと Windows の Python ジョブは pending、それ以外は緑。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）

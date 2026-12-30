# PR #814 レビュー（Opus, round 1）

対象: loop-dg10a @ 46cdd6448f456d1e443c81062f9111dbd4bcdef6

## 結論（先に）
形（sdtPr/docPartObj、begin/instr/separate/end の配置、スイッチの順と引用、clear/right タブ、`IndexLink`、
`xml:space`）は docx 9.21.0 の `table-of-contents.ts` / `field-instruction.ts` / `sdt-properties.ts` と一致し、
拒否は byte-identical、main 以外の part と挿入点の外の span は変わらない。ただし、本文が段落の `w:pPr/w:sectPr`
で終わる文書で最後の段落の後に挿入すると、TOC が最後のセクションの外に `Ok` で書かれる（M1）。converged: no。

## 前ラウンドの解消状況
（round 1）

## Findings
### M1（Major）: 本文が段落の sectPr で終わる文書で `Place::After(最後の段落)` に挿入すると、TOC が最後のセクションの外に出る
- 根拠: body に body 直下の `w:sectPr` が無く、最後の段落が `<w:pPr><w:sectPr><w:pgSz w:w='5000' w:h='8000'/></w:sectPr></w:pPr>`
  を持つ文書（`ends_with_section_break` が真になる形）で `insert_table_of_contents(Place::After(p1), ..)` が `Ok` を返し、
  `<w:p><w:pPr><w:sectPr>…</w:sectPr></w:pPr></w:p><w:sdt>…</w:sdt></w:body>` を書く（プローブで確認）。
  sdt はどのセクションにも属さず、Word は既定のページ設定の新しいセクションとして扱う（レイアウトが黙って変わる）。
  同じ入力で `insert_paragraph` は `append_moving_section` で sectPr を新しい段落へ移す（`structure.rs` の `move_section`、
  ADR-0004 A2 / ADR-0011 §6）。仕様の「body の `w:sectPr` は動かさない」は body 直下の sectPr の場合しか想定していない。
- 修正案: この形（`ends_with_section_break` かつ After(最後の段落)）は `Error::SectionBreakAtEnd` で拒否し（byte-identical の
  テスト付き）、ADR-0015 の note に書く。sectPr を移す対応は SDT の中の段落に sectPr を置けないので採らない。

### m1（Minor）: `\t` の名前をそのまま `w:pStyle` の id にするため、名前と id が違うスタイルは正しく使えない
- 根拠: `styles_with_levels = [("heading 1", 1)]`（Word の `\t` が取るのはスタイル名）は、id `Heading1` / name `heading 1`
  のスタイルがあっても `UnknownStyle { id: "heading 1" }` で拒否される。`("Heading1", 1)` なら通るが、命令は
  `\t "Heading1,1"` になり、Word は名前で照合するので該当スタイルを拾わない可能性がある。仕様（「pStyle は stylesWithLevels
  で指定されていればそれ」）どおりの実装で、upstream も同じ文字列を両方に使う。
- 修正案: dg10b か follow-up で、`\t` の名前を `style_ids_by_name` で id に解決して pStyle に書く（命令には名前のまま）。
  今の挙動（id と名前が同じスタイルだけ実用になる）を ADR-0015 の note に 1 文足す。

### m2（Minor）: PR 本文に手書きの変異とその結果が無い
- 根拠: 仕様の受け入れ条件「テストが落ちることを PR 本文に書く」。レビュー側で 4 つ確認し、すべて落ちた:
  範囲の `first > last` 検査を外す（`invalid_arguments`）、clear タブを `9025 -` にする（`upstream_shapes_and_locality`）、
  ブックマーク名の上限を 41 にする（`invalid_arguments`）、`begin_dirty: Some(false)` の `StaleFieldRisk` 検査を外す（`gates_and_context`）。
- 修正案: PR 本文に変異の一覧と落ちるテストを書く。

### n1（nit）: ブックマーク名の検査が `add_bookmark`（`bookmarks.rs`）の式の複製
- 修正案: `pub(crate) fn valid_bookmark_name` に括り出して両方から呼ぶ（規則の食い違いを防ぐ）。

### n2（nit）: `IndexLink` の有無を id の完全一致だけで見ており、文字スタイルかどうかを見ない
- 修正案: `resolve_style("IndexLink", StyleKind::Character).is_ok()` にする。

## 確認したこと（問題なし）
- upstream 9.21.0 の `table-of-contents.ts:118-176,197-242`、`sdt-properties.ts`、`field-instruction.ts:52-104` と要素ごとに一致
  （0 / 1 / 3 件の end の置き場所、1 件以下での end 段落、`beginDirtyWithoutPageNumbers` の `w:dirty="true"`、`Some(false)` の
  `w:dirty="false"`、`w:hyperlink w:anchor w:history="1"`、Text の `xml:space="default"`）。upstream は sdt に `w:id` を書かないので、
  既存の sdt id との重複は起きない。
- 命令文字列: 引数は `quote()`（`"`、`\`、制御文字、空白のみを拒否）、`\t` は結合後にも `quote()`、`instrText` は
  `xml:space="preserve"` で `set_text` がエスケープ。範囲 1..=9 と `first <= last`。
- 拒否はすべて clone の前か clone の上で起き、`stage_part` は 1 回。`refuse()` のテストが byte-identical を確認している。
- ゲート: `write_gate_for(Structure)`（W1/W3/W2）、`Some(false)` は session opt-in と `updateFields=true` の両方が要る
  （dg12 の `insert_field` と同じ条件）。保存して開き直すと W2 が `TOC` を返す。
- 置き場所: 表のセル、block sdt の中、ヘッダー、脚注は `UnsupportedContext`。前後の段落のフィールドは
  `check_structure_neighbour`（`starts_in_field` / `in_field`）で拒否される。
- allowlist の追加 3 件に重複なし。manual_check は触っていない（expected.json の追加は不要）。
- `git merge-tree --write-tree origin/main HEAD`: 衝突なし。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 2）

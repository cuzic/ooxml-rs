# ADR-0038 レビュー（Opus, round 3）

対象: `plan/0038-docxjs-compat` @ `ae538ced`（PR #727, draft 3）

`docx` は tag `9.21.0` の `src/file/table-of-contents/table-of-contents.ts`、`src/file/styles/styles.ts`、
`src/file/styles/factory.ts`、`src/file/paragraph/properties.ts` をデータとして読んだ（実行も install もしていない。読んだ後に削除）。
ooxml-docx は同じ head の `insert_field.rs`、`fields.rs`、`document.rs`（write gate）、`styles.rs`、`structure.rs` を読んだ。

## 結論（先に）

**converged: no**（Blocker 0 / Major 1）。round 2 の N1・N2 と m1–m4 は解消。N3 は `pgNumType/@w:start` については
解消したが、同じ段落の行番号と脚注の規則が `insert_section_break` の実際の挙動と食い違い、文言どおりに実装すると
行番号が黙ってページごとの振り直しに変わる（N4）。G12 と § 3 / § 4 のスタイル規則に新しい Major は無い。

## 前ラウンドの解消状況

- N1（dirty フィールドと `updateFields`）: **解消**。G12 で「dirty で書き、`settings` は変えない」モードを足し、
  白紙・load とも `settings.xml` は `features.updateFields` のときだけ変わる。上流と同じ出力になり、局所性の一覧（§ 4）とも合う。
  `write_gate_for(Operation::Text)` は G12 のモードでも先に走るので、base の stale field は従来どおり拒否される
  （`insert_field.rs:138` → `:144-150` の順）。根拠の弱さは m1。
- N2（latent の組み込みスタイル）: **解消**。G7 に組み込みスタイルの追加（latent 名を許す、`customStyle` なし、参照は組み込み名で解決）、
  § 4 に解決規則、条件 12 に id `a` の Normal と latent だけの `List Paragraph` を持つ fixture。
- N3（振り直し設定の継承）: **部分的**。`pgNumType/@w:start` を継承しないこと、条件 12 の `start` 付き base は正しい。
  行番号と脚注の扱いは N4。
- m1（上流のスタイル置き換え規則）: **解消**。(a) は `styles.ts` `prepForXml` の `isDefaultTableOfContentsStyle` /
  `otherNames` と一致（段落スタイルに限る点も合う）。(b) も `DEFAULT_STYLE_IDS` の扱いと一致。同名別 id は
  `DUPLICATE_STYLE_NAME` で拒否し既知の差分とした。
- m2（名前解決の範囲と曖昧さ）: **解消**（上流の組み込み id だけ名前で、ほかは id で。複数・型違いは `STYLE_AMBIGUOUS`）。
- m3（段落で終わらない追記 section）: **解消**（§ 4 規則 2、条件 12）。
- m4（最も厳しい gate）: **解消**（§ 4 に明記）。

## Findings

### N4（Major）: § 4 規則 3 の行番号・脚注の「振り直し設定は継承しない」が `insert_section_break` と食い違い、文言どおりだと行番号がページごとに振り直される
- 根拠:
  - § 4 規則 3 は「`w:lnNumType` restart of `newSection` … are dropped (line numbering continues), as
    `insert_section_break` does for its later half」とする。しかし ECMA-376 Part 1 §17.6.8 で `w:lnNumType/@w:restart`
    の既定値は `newPage` なので、属性を落とすと行番号は**ページごとに振り直し**になり、「continues」にならない。
    `insert_section_break` は落とさず `continuous` に**書き換える**（`structure.rs:391-399` の doc）。
  - 同じ文は脚注・文末脚注の `w:numRestart`/`w:numStart` も「`insert_section_break` と同じく落とす」とするが、
    `insert_section_break` は「footnote numbering restarts (`numRestart`) apply to both *(u)*」で、後半にも残す。
    § 4 は「Appending therefore works as `insert_section_break` does」と書くので、`insert_section_break` で実装すると
    脚注の振り直しは残り、ADR の規則と逆になる。どちらを正とするかが決まっていない。
  - いずれも `Ok` のまま行番号・脚注番号が黙って変わる。条件 12 は `pgNumType/@w:start` の base しか試さない。
- 修正案: 行番号は「`restart="newSection"` を `continuous` に書き換える（要素は残す）」と書く。脚注・文末脚注は
  `insert_section_break` と同じく残す（`eachSect` は「section ごと」の指定で、追記した section にも及ぶのが自然）か、
  落とすならそれが `insert_section_break` と違うことと理由を書く。条件 12 に `lnNumType restart="newSection"` と
  `footnotePr/numRestart` を持つ base を足す。

### m1（Minor）: G12 の根拠「Word は dirty なフィールドを開くときに再計算する」は ADR-0015 §7 では未検証 *(u)* のまま
- 根拠: ADR-0015 §7 は「Word's handling of `w:dirty` alone is unverified」として `updateFields` との併用を決め、
  ADR-0007 Alternatives 7 も同じ理由で dirty 単独を退けている。上流の `table-of-contents.ts:91` のコメント
  （"written dirty, so Word updates the table when it opens the document, after asking to"）は裏付けになるが、ADR には引かれていない。
  白紙では上流と同じ出力なので挙動の差は無い。load で追記した `PAGEREF` は、Word が dirty を無視するなら `?` のまま残る。
  また G12 で書いた文書を ooxml-docx で開き直すと W2 が残りの編集を拒否する（scan は dirty を区別しない）。これは安全側。
- 修正案: 上流のコメントを出典に足し、条件 9 の手動確認に「dirty だけの TOC と PAGEREF を Word が開くときに更新する（確認の後）」を入れ、
  結果を ADR-0015 の note に書く。

### m2（Minor）: § 4 の組み込み id の一覧に、上流の既定スタイルの `Caption`・`Bibliography`・`LineNumber` が無い
- 根拠: `factory.ts:221-233` の既定スタイルにある。一覧に無い id は id だけで引くので、id が localize された base で
  `style: "Caption"` は `UNKNOWN_STYLE` で拒否される。安全側。
- 修正案: 一覧に足すか、既知の差分として書く。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）

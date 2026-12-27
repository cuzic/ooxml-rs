# ADR-0038 レビュー（Opus, round 2）

対象: `plan/0038-docxjs-compat` @ `fc842a11`（PR #727, draft 2）

`docx` は tag `9.21.0` の該当ファイル（`src/file/document/body/body.ts`、`table-of-contents/heading-entries.ts`、
`table-of-contents/table-of-contents.ts`、`file.ts`、`styles/styles.ts`、`styles/factory.ts`、`numbering/numbering.ts`、
`settings/settings.ts`、`paragraph/properties.ts`）をデータとして読んだ（実行も install もしていない。読んだ後に削除）。
ooxml-docx は同じ head の `crates/ooxml-docx/src` を読んだ。

## 結論（先に）

**converged: no**（Blocker 0 / Major 3）。round 1 の 7 件のうち 5 件は解消、2 件（M1, M3）は方針は書かれたが、
ooxml-docx の既存 API ではその方針どおりに実装できず、G にもその穴が無い。
新しい Major は、§ 4 の「省略したフィールドは base の値を継承」がページ番号の `start` にも及び、追記した section で
ページ番号が黙って振り直される点。

## 前ラウンドの解消状況

- M1（目次の中身）: **部分的**。§ 1b と G10 で上流の生成（`_Toc<n>` の命名、`toc N` を名前で探して無ければ `TOC<N>`、
  `InternalHyperlink` + `PAGEREF`）を再現すると決めたのは上流と合う。ただし ooxml-docx は TOC/PAGEREF を
  `updateFields` の opt-in なしでは書けない（N1）。
- M2（section の向き）: **解消**。向き（本文直下の `w:sectPr` が最後の section）、表・SDT で終わる base の空段落、
  `w:sectPr` の無い base の拒否が書かれ、`append_paragraph`（`document.rs:664`、body 直下の `w:sectPr` の前に足す）と
  `insert_section_break`（`structure.rs:411`）の組み合わせで実行できる。上流の `Body.addSection` も表や空の section には
  空段落を足す（`body.ts` `addSection`）。継承規則の中身には新しい問題がある（N3）。
- M3（暗黙のスタイル参照）: **部分的**。組み込み名で探す規則は書かれたが、「無ければ上流の定義を足す」は
  `add_style` では実行できない（N2）。
- M4（既定スタイルの置き換え）: **解消**（白紙は `styles.replace`、load は `STYLE_EXISTS`、G7 に置き換えを追加）。
  上流の置き換え規則の細部の取りこぼしは m1。
- M5（instance/restart の w:num）: **解消**。plan の `nums` は上流の `createConcreteNumberingInstance`
  （`numbering.ts:404-447`、`listKey(reference, instance, restartedListId)` ごとに 1 つ、設定した全レベルに
  `startOverride = start ?? 1`）と同じ形で、G6 が API を持つ。段落内定義は M1 の外と明記された。
- M6（write gate）: **解消**（§ 4 に W1/W3 の拒否、W2 は `features.updateFields` で opt-in、fixture に目次付き Word 文書）。
  ただし、追記する側のフィールドにも opt-in が要る点が抜けている（N1）。
- M7（デモの分類）: **解消**（クラスとオプションの両方を生成表で判定し、S1 で一覧を記録）。
- m1–m5: 解消（m1 は条件 11 と § 4、m2 は M1 外、m3 は G11 と `EVEN_HEADERS_OFF`、m4 は S1 項目 4、m5 は G3/G8 の文言）。

## Findings

### N1（Major）: ooxml-docx は TOC・PAGEREF・SEQ・REF を `updateFields` の opt-in なしでは書けないが、上流は opt-in なしで書く
- 根拠: `insert_field.rs:76-84` の `dirty_code` は `Ref`/`PageRef`/`Seq`/`Toc` を返し、`insert_field_impl`
  （同 `:144-150`）は `fields_opt_in && update_fields_on_open() == Some(true)` でなければ `StaleFieldRisk` で拒否する。
  つまり、これらを書くには `enable_update_fields_on_open`（`settings.xml` に `w:updateFields="true"`）が先に要る。
  上流は `w:updateFields` を `features.updateFields` を渡したときだけ書き（`file.ts:279`、`settings.ts:353`）、
  目次は `beginDirty` 未指定なら dirty な `fldChar` で書くだけ（`table-of-contents.ts:91-113`、`heading-entries.ts` `beginOf`）。
  `PageReference` と `SequentialIdentifier` も M1 のクラス。
  - 白紙: § 1b は「`updateFields` is set as upstream sets it」とするが、その通りにすると `TableOfContents`（G10 の
    項目の `PAGEREF` を含む）、`PageReference`、`SequentialIdentifier` を使うデモはすべて `StaleFieldRisk` で失敗する。
    逆に常に opt-in すると、出力の `settings.xml` が上流と変わり、Word は開くたびにフィールド更新を尋ねる。
    どちらにするかが ADR に無く、§ "Rust gaps" の「page/numPages/pageRef/seq fields … exist」はこの制約を見落としている。
  - load: § 1b は目次を足すと `updateFields` を立てるとするが、§ 4 の write gate は「base に stale field があるときだけ、
    `features.updateFields` を渡せば立てる」としか書いておらず、追記側の `TableOfContents`/`PageReference`/`SEQ` で
    立てるのか、拒否するのかが決まっていない。立てるなら § 4 の局所性の一覧（`settings.xml` は「`updateFields` が
    set のとき」）と条件 12 にその場合を入れる必要がある。
- 修正案: G10（または新しい G）に「白紙の文書（自分で作った base）では opt-in なしで dirty なフィールドを書く」API か、
  `insert_field` に上流と同じ「dirty にするだけで `settings` は変えない」モードを足すと書く。load では、追記側が
  これらのフィールドを含むとき `updateFields` を立てるか拒否するかを決め、§ 4 と条件 12 に入れる。

### N2（Major）: load で「base に無い組み込みスタイルを上流の定義で足す」は `add_style` では実行できず、G7 に無い
- 根拠: `add_style`（`styles.rs:341-`）は、
  1. 名前が `w:latentStyles/w:lsdException` にある場合 `BuiltInStyleName` で拒否する（`styles.rs:370-374`）。Word が保存した
     文書は使っていない組み込みスタイル（`List Paragraph`、`toc 1`–`toc 9`、`footnote reference`、`Hyperlink`）を
     `w:style` として持たず、latent にだけ持つのが普通なので、§ 4 が「足す」場面はほぼ必ずこれに当たる。
  2. `w:customStyle="1"` と `w:qFormat` を常に書く（`styles.rs:409, 417`）。組み込みスタイルに `customStyle` を付けると
     Word では別のユーザー定義スタイルとして扱われる。
  3. `based_on`/`next` を id で `resolve_style` する（`styles.rs:376-377`）。上流の定義は `basedOn="Normal"` だが、
     日本語版 Word の base では標準スタイルの id は `a` などで、`Normal` が無いと `UnknownStyle` で拒否される。
     § 4 が想定する「id が localize された base」こそこの形。
  G7 の範囲は「docDefaults、新規スタイルの pPr/rPr、`next`/`link`/`quickFormat`、既存スタイルの置き換え」で、
  latent の組み込みスタイルを実体化する API、`basedOn`/`next`/`link` を組み込み名で解決し直す規則が無い。
  結果、多くの Word 製 base で `bullet`・番号付き段落・脚注参照・ハイパーリンク・目次を含む追記がすべて拒否される
  （ぶら下がりではないので安全側だが、§ 4 の主要な経路が実行できない）。
- 修正案: G7 に「組み込みスタイルを足す」（`customStyle` なし、latent 名を許す、`basedOn`/`next`/`link` を base の
  組み込み名で解決し、解決できなければ省くか拒否）を加え、§ 4 にその解決規則を書く。条件 12 の「localized base」の
  テストに、latent にしか無い `List Paragraph` と id `a` の Normal を持つ fixture を指定する。

### N3（Major）: § 4 の「省略したフィールドは base の最後の section の値」が `pgNumType/@w:start` にも及び、追記した section でページ番号が振り直される
- 根拠: § 4 規則 3 は「An appended section's omitted fields take the base's last-section values」。plan の
  `pageNumbers: { "start": … }` を省略すると、base の `w:pgNumType/@w:start`（例: 本文を 1 から始める報告書）が
  追記した section にも入り、付録のページ番号が 1 からやり直しになる。§ 4 が「works as `insert_section_break` does」
  とする `insert_section_break` は、後半から `w:pgNumType/@w:start` を外し、`w:lnNumType/@w:restart="newSection"` を
  `continuous` にする（`structure.rs:391-399` の doc）。上流も `pageNumbers.start` 未指定なら `start` を書かない
  （継続）。footnote の `numRestart` も同じ問題を持つ。`Ok` で黙ってページ番号が変わる。
- 修正案: 継承の対象から「振り直し」の設定（`pgNumType/@w:start`、`lnNumType` の `newSection`、脚注・文末脚注の
  `numStart`/`numRestart`）を除き、`insert_section_break` の後半と同じ扱いにすると § 4 に書く。条件 12 に
  `start` を持つ base を入れる。

### m1（Minor）: 上流のスタイル置き換え規則のうち 2 つが § 3 に無い
- 根拠: `styles.ts:163-204` の `prepForXml` は、id の重複を後勝ちにするほか、(a) `toc N` の名前を持つ別 id の段落スタイルが
  あれば上流の `TOC1`–`TOC9` を消す、(b) 既定に印の無い型では `Normal`/`DefaultParagraphFont`/`TableNormal` に
  `w:default="1"` を付ける。(a) を `styles.add` で表すと、白紙 base の `TOC1`（名前 `toc 1`）と名前が重なり
  `add_style` が `DuplicateStyleName` で拒否する。同じ名前で別 id の `paragraphStyles` も同じ（上流は両方書く）。
- 修正案: § 3 の precedence に (a)(b) と「同名別 id」を足し、plan で削除か拒否かを決める（S1 項目 1 の一覧で数を確かめる）。

### m2（Minor）: 組み込み名での解決の曖昧さと、明示の `style` id との優先順位が書かれていない
- 根拠: `style_ids_by_name` は型を問わず複数の id を返しうる（`styles.rs:104-107`）。§ 4 は「Every reference is resolved
  … by Word's built-in style name」とするが、ユーザーの `style: 'MyStyle'`（組み込みでない id）や、base に id `Heading1`
  （名前は別）と名前 `heading 1`（id `1`）が両方ある場合にどちらを使うかが無い。
- 修正案: 「上流の組み込み id（`Heading1`…、`ListParagraph`、`TOC<n>`…）だけを名前で引き、それ以外は id で引く。
  名前で 2 つ以上、または型違いが当たれば拒否」と書く。

### m3（Minor）: 追記する section が段落で終わらない（表で終わる、`children: []`）場合の空段落が § 4 に無い
- 根拠: § 4 は base 側の空段落だけを書く。`insert_section_break` は後半に段落が要り（`AlreadySectionEnd`）、上流は
  段落で終わらない section・空の section に空段落を足す（`body.ts` `addSection`/`createSectionParagraph`）。
- 修正案: § 4 規則 2 に「段落で終わらない・空の追記 section には空段落を足す（上流と同じ）」を加える。

### m4（Minor）: 追記だけなら許される stale field でも一律に拒否する
- 根拠: `fields.rs:779-786` で `Operation::Append` は `SEQ`/`NOTEREF`/`LISTNUM` などを許すが、§ 4 は stale-field
  リスクがあれば一律に `STALE_FIELDS`。ただしスタイルや番号を足す（`Operation::Style`/`Structure`）なら厳しい方が要る。
- 修正案: 安全側なので現状でよいが、「plan が使う操作のうち最も厳しい gate で判定する」と書いておく。

## 判定

converged: no（Blocker 0 / Major 3 / Minor 4 / nit 0）

# ADR-0038 レビュー（Opus, round 1）

対象: `plan/0038-docxjs-compat` @ `3beb929b1b14d824806f180480c2a8d9f24d5827`（PR #727, draft 1）

`docx` は tag `9.21.0` の `src/` と `demo/` を読んで確かめた（実行も install もしていない）。
ooxml-docx は同じ head の `crates/ooxml-docx/src` を読んだ。

## 結論（先に）

**converged: no**（Blocker 0 / Major 7）。方針（JS で記録、Rust で一度に build、公開 API のみ）は ADR-0037 と同じで妥当。
問題は、上流 9.21.0 が pack 時に行う暗黙の処理（目次の中身の生成、暗黙のスタイル参照、既定スタイルの置き換え、
番号の instance ごとの w:num）を ADR が拾えておらず、G1–G10 と plan にそれを実装する場所がないこと。
§ 4 は section の向きの書き方が逆に読め、ooxml-docx の write gate（stale field・変更履歴・保護）に触れていない。
受け入れ条件 5 は ADR-0037 round 2/3 と同じ形で、デモの分類が契約と合わない。

## Findings

### M1（Major）: 9.21.0 の `TableOfContents` は pack 時に見出しから中身を埋め、見出しに bookmark を足す。G10 にも plan にも無い
- 根拠: `src/file/document/body/body.ts` の `prepForXml` が毎回 `fillTablesOfContents` を呼ぶ。
  `src/file/table-of-contents/heading-entries.ts:1-12, 505-` によると、`cachedEntries`/`contentChildren` の無い目次は、
  switch が含む見出しから項目を作る。各見出しに bookmark（名前は見出しの位置から、本文の既存名を避ける）を付け、
  項目は `InternalHyperlink` と `PAGEREF` になる。番号付きの見出しは番号から始まる（`pageNumbers` があるとき）。
  ADR の G10 は「SDT wrapper, `\h \z \u`, range, `updateFields`」だけで、plan の `{ "kind": "toc", … }` も空の目次を前提にしている。
  python-docx のダンプでは、上流側にだけ TOC 1..n の段落、hyperlink、見出し上の bookmark が出る。
  `TableOfContents` を使う M1 クラスだけのデモは 17 本ある（末尾の「集計の方法」）。known-differences で消すと、比較の意味が無くなる。
  `Document.load` では、base の見出しにも bookmark を足すことになり、§ 4 の局所性（base の span は変えない）と衝突する。
- 修正案: 目次の中身の生成（見出しの収集、bookmark の付与と命名、項目の形）を G10 に入れ、plan に「埋めるか、空で
  `updateFields` に任せるか」を持たせる。load では base の見出しを数えるかどうかを決め、数えるなら局所性の例外として § 4 に書く。
  埋めないなら、その差を known-differences に入れる根拠と、M1 から外すデモを明記する。

### M2（Major）: § 4 の section の規則が逆に読め、plan では「継承」を表せず、base の終わり方によっては実行できない
- 根拠:
  1. 「the base's final body `w:sectPr` stays the properties of its last section」は、本文直下の `w:sectPr` が文書の
     **最後の** section（追記後は追記した最後の section）を表すという規則と逆に読める。ooxml-docx の
     `insert_section_break`（`structure.rs:384-`）は、元の `w:sectPr`（S）を**後半**とし、前半（base）には S の複製を
     段落の `pPr` に入れる。つまり本文直下の要素は追記した section のものになる。
  2. その後半には base の `headerReference`/`footerReference`、`w:titlePg`、`w:cols`、`w:pgNumType/@w:fmt` などが残る
     （同関数のドキュメント「`w:titlePg` stays on both halves」）。plan の section は `"titlePage": false`、`"type": "nextPage"`、
     `"columns": { "count": 1 }`、`"pageNumbers": { "fmt": "decimal" }` と既定値の入った形で、「指定なし＝base から継承」と
     「明示した false」を区別できない。§ 4 の「properties の無い section は base の最後の section の設定を使う」
     「省いた header/footer は継承」は、この plan では表せない。
  3. `insert_section_break` は body 直下の段落にしか置けない（`UnsupportedContext`）、後半に段落が要る（`AlreadySectionEnd`）、
     本文直下の `w:sectPr` が無い文書は `NoSectionProperties`。base が表や block-level SDT で終わる文書（よくある）、
     `w:sectPr` の無い文書の扱いが § 4 に無い。上流の `Body.addSection` は、段落で終わらない section には空の段落を足す。
- 修正案: § 4 を「base の最後の section の設定は、base の最後の段落（無ければ足す空段落）の `pPr/sectPr` に複製し、本文直下の
  `w:sectPr` は追記した最後の section の設定に置き換える」と向きを明記して書き直す。plan の section の各フィールドを
  省略可能（省略＝base の値）にし、header/footer/`titlePg` の継承と打ち消しの規則を書く。表・SDT で終わる base、`w:sectPr`
  の無い base の扱い（空段落を足すか拒否か）を決め、条件 3/7 の拒否テストに入れる。

### M3（Major）: 上流の暗黙のスタイル参照と既定の bullet 番号が、`Document.load` では解決できない
- 根拠: 上流はユーザーが名前を書かなくてもスタイル id を参照する。`bullet`/`numbering` の段落は `ListParagraph`
  （`src/file/paragraph/properties.ts:415`）、`FootnoteReferenceRun` は `FootnoteReference`
  （`src/file/footnotes/footnote/run/footnote-ref-run.ts:24`）、`EndnoteReferenceRun` は `EndnoteReference`、
  目次の項目は `TOC1`–`TOC9` を使う。`bullet` は、上流が常に入れる既定の bullet 番号（`src/file/numbering/numbering.ts:221-`）を参照する。
  § 4 は「上流の既定スタイルは入れない」「参照するスタイルは base にあるか同じ呼び出しで足す」とするが、ユーザーは
  これらを足す手段を持たない（`styles.paragraphStyles` で `ListParagraph` を足すと、base にあれば `STYLE_EXISTS`）。
  結果は、多くの base で M1 の `bullet`・脚注・目次がすべて拒否されるか、存在しない style id へのぶら下がり参照になる。
- 修正案: 暗黙に参照する id ごとに、load での解決規則を書く（base の組み込み名 `List Paragraph`/`footnote reference`/`toc N`
  で探す、無ければ上流の定義を足す、または拒否）。既定の bullet 番号は、`bullet` を使ったときだけ新しい abstractNum/num として
  足すと決める。各規則に条件 3 の拒否テストか、条件 7 の fixture を付ける。

### M4（Major）: 白紙での `styles.default.*` と、既定の id を持つ `paragraphStyles` は「既存スタイルの置き換え」だが、G7 に無い
- 根拠: 上流は「A style replaces an earlier one with its id」（`src/file/file.ts:297-319`）で、`styles.default.heading1` などは
  既定スタイルの定義を差し替え、`paragraphStyles: [{ id: "Heading1", … }]` も既定の `Heading1` を置き換える。
  § 3 は「これらは ooxml-docx の API で適用する編集として plan に載せる」とするが、ooxml-docx には `add_style`
  （同じ id は拒否）しかなく、既存スタイルの pPr/rPr を変える公開 API は無い（`styles.rs` の公開関数は `styles`、
  `style_ids_by_name`、`set_paragraph_style`、`set_run_style`、`enable_update_fields_on_open`、`add_style`）。
  G7 は docDefaults と新規スタイルだけ。`demo/` で既定スタイル（`heading1..6`/`title`/`listParagraph`/`hyperlink`）を上書きするのは
  24 本、`Heading1` などの id を `paragraphStyles` で書くのは 3 本。
- 修正案: G7 に「既存スタイルの置き換え（または指定プロパティの上書き）」を足し、上流の優先順位（external → default →
  styles.default → paragraph/character）を plan でどう表すかを § 3 に書く。load では同じ操作を `STYLE_EXISTS` で拒否するのか
  （§ 4）と整合させる。

### M5（Major）: 番号の `instance`/`restart`/段落内の定義は、レベルごとの `startOverride` を持つ w:num を要るが、G6 と plan に無い
- 根拠: 上流は `(reference, instance)` ごと、`restart` ごとに w:num を作り、設定した**全レベル**に
  `lvlOverride/startOverride`（各レベルの `start`）を書く（`src/file/numbering/numbering.ts:404-447`）。段落の
  `numbering: { reference, levels }` で文書の `numbering` に無い定義を足すこと、`custom: true` で `ListParagraph` を付けないこともできる
  （`src/file/paragraph/properties.ts:102-131`）。plan の段落には `instance` しか無く、`restart`・段落内定義・`custom` が無い。
  G6 は abstractNum とレベルだけで、ooxml-docx の `create_list`（`numbering.rs:121`）は override の無い w:num を 1 つ作るだけ。
  `instance` を使うデモ 4 本、`restart` を使うデモ 4 本（M1 クラスだけのもの）がある。override が無いと 2 つ目の instance は
  前の番号を引き継ぎ、python-docx の解決した番号が上流と変わる（`Ok` での黙った誤り）。
- 修正案: G6 に「既存 abstractNum を指す w:num を、レベルごとの startOverride 付きで作る」を足す。plan の numbering 参照に
  `restart`・`custom`・段落内定義を入れるか、契約外として `UNSUPPORTED_OPTION` にすると明記する。

### M6（Major）: `Document.load` が ooxml-docx の write gate に当たることが書かれていない
- 根拠: 構造の編集とスタイルの追加は `write_gate_for(Operation::Structure | Style)` を通る（`structure.rs:307, 412`）。
  gate は open 時に決まり、`w:trackRevisions`（`TrackRevisionsOn`）、文書保護（`DocumentProtected`）、`StaleFieldRisk` で拒否する
  （`document.rs:46-55, 294-298`）。`StaleFieldRisk` は `Structure` で `TC`/`XE` 以外、`Style` ではすべてのリスクのある field
  （`TOC`、`PAGEREF`、`REF` など）で拒否する（`fields.rs:753, 779-786`）。目次のある報告書テンプレートは、
  `enable_update_fields_on_open`（`styles.rs:260`、`settings.xml` を変える）を呼ばない限り、段落の追記もスタイルの追加もできない。
  § 4 の許可・拒否の一覧と条件 7 の fixture は、この gate を前提にしていない。base に目次があり、追記側にも `TableOfContents`
  がある場合、`updateFields` を入れるかどうかも決まっていない。
- 修正案: § 4 に gate ごとの扱いを書く（変更履歴 ON と保護は拒否してコードを決める、stale field は「`updateFields` を立てて
  進める（settings の変更を局所性の例外に入れる）」か「拒否」かを決める）。条件 7 の fixture の 1 つに目次のある Word 文書を入れる。

### M7（Major）: デモを「使うクラス」で分類すると、契約外のオプションで拒否されるデモが M1 に入り、条件 5 が満たせない
- 根拠: Conformance は「Each demo is classified … by the classes it uses」。`demo/` のうち、`new X(` が M1 のクラスだけの
  デモは 139 本ある。その中には `ImageRun` の `floating`（6 本、owner 決定 5 で別 ADR）、`externalStyles`/`externalNumbering`
  （4 本）、上の M1/M4/M5 の機能を使うものが含まれ、M1 の実装では `UNSUPPORTED_OPTION` か差分になる。条件 5「M1 の
  デモがすべて通れば M1 完了」は、分類が契約と合わないと決まらない。ADR-0037 の round 2 M1 と round 3 M1 と同じ形。
- 修正案: 分類を「クラスと、使っているオプションが生成した互換表（条件 4）の契約内か」で機械的に決めると書く。
  S1 の項目 6 で、M1 に入るデモの数と一覧を出して ADR に記録する。

### m1（Minor）: load での `dcterms:created` の扱いが矛盾する
- 根拠: plan は常に `created` を持ち、条件 11 は「出力の `dcterms:created` は plan の `created`」。§ 4 は「文書プロパティは代入したときだけ書く」。
- 修正案: 条件 11 を白紙に限るか、load では `created` を書かない（`modified` の扱いも）と書く。

### m2（Minor）: G1 の「`doc_props` exists in core」は custom properties には当たらない
- 根拠: `crates/ooxml-core/src/doc_props.rs` は core と app のテキストプロパティだけで、`docProps/custom.xml` を扱わない。
  上流は `custom.xml` を常に書き、`customProperties` を受け付ける。
- 修正案: G1 の大きさを見直すか、`customProperties` を M1 の契約外にする。

### m3（Minor）: settings への書き込みが G に揃っていない。`evenAndOddHeaders` は文書全体に効く
- 根拠: plan の `settings` は `updateFields`、`evenAndOddHeaders`、`defaultTabStop` を持つが、ooxml-docx の settings への書き込みは
  `enable_update_fields_on_open` だけ。G5/G10 が前の 2 つに触れるだけで、`defaultTabStop` を担う G が無い。
  load で `even` の header を持つ section を追記するとき、`evenAndOddHeaders` を立てると base の偶数ページの header も変わる。
- 修正案: settings の書き込みを 1 つの G にまとめ、load で `even` header を許すかを § 4 に書く。

### m4（Minor）: universal measure の換算で、golden 側（上流の文字列を python-docx が換算）と 1 twip ずれうる
- 根拠: 上流は `"2.5cm"` を文字列のまま書き（`src/util/values.ts`）、python-docx は自分の規則で丸める。こちらは JS で四捨五入した整数を書く。
- 修正案: S1 の項目 4 で python-docx の丸めを確かめ、比較で同じ丸めに揃えるか、許容差を known-differences に書く。

### m5（Minor）: G3/G8 で、ヘッダー・脚注・セル内の表と、空の新しいパートへの最初の挿入が明示されていない
- 根拠: 表と header/footer の両方を使うデモが 5 本ある。ooxml-docx の挿入は既存の段落を基準にする（`Place::Before/After`、
  `structure.rs:306`）ので、新しい header パートや新しいセルの最初の内容を置く API が要る。
- 修正案: G3 の「nested content」を「セル・header/footer・脚注の中の表、空のコンテナへの最初の挿入」と書く。

## 集計の方法

`demo/**/*.ts` の `new X(` を正規表現で数え、§ "Milestones" の M1 クラス（`Document`、`Paragraph`、`TextRun`、`Tab`、
`PageBreak`、`ImageRun`、表の 3 クラス、リンクと bookmark、`PageReference`、`SequentialIdentifier`、脚注・文末脚注の参照、
`TableOfContents`、`Header`、`Footer`、`PageNumber`）だけを使うファイルを数えた（`python3 -I`、ソースは読むだけ）。
文字列での判定なので、数は目安。

## 判定

converged: no（Blocker 0 / Major 7 / Minor 5 / nit 0）

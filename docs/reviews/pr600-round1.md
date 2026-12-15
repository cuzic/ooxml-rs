# PR #600 レビュー（Opus, round 1）

対象: fix/xlsx-name-edit-invalidation @ 615e7f89d6811c74ca74b4b46a6045faf1568261

## 結論（先に）
Phase1 グラフの名前マスクによる無効化は、直接・推移的（名前→名前→名前→セル）・共有式メンバー・
シート修飾のローカル名（`S!Rate`）・大文字小文字違い・ローカル名による隠蔽のどれでも期待どおりに動き、
関係のないシートはバイト単位で残る。拒否（条件付き書式・x14 `xm:f`・入力規則・グラフ・別名経由）は
すべて入力とバイト単位で同一だった。ただし ADR-0009 §9 自身が名前の利用箇所として挙げる
`docProps/custom.xml` の `linkTarget` が拒否されず、`Ok` のまま古い値が残る（M1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: `docProps/custom.xml` の `linkTarget` が名前を使っていても拒否されず、リンクされたプロパティの値が古いまま `Ok` になる
- 根拠: 定義名 `Rate` = `S!$A$1`、`docProps/custom.xml` に
  `<property … name="Linked" linkTarget="Rate"><vt:r8>7</vt:r8></property>` を置き、
  `set_global_defined_name("Rate", "S!$A$2")` を呼ぶと `Ok(())` が返る（スクラッチのプローブ）。
  `name_edit.rs` の `check_formulas` が見る属性は `val`(cfvo)、`cell`(parameter)、
  `linkedCell`/`listFillRange`/`textlink`/`formula`、`fmla*` だけで、`linkTarget` は入っていない。
  ADR-0009 §6 の表と §9 の「Uses are counted in … `docProps/custom.xml` `linkTarget` (9 corpus packages)」は、
  これをグラフの外にある名前の利用箇所として挙げている。キャッシュ値（`vt:*`）を持つ点はグラフ系列の
  `c:numCache` と同じで、Issue #379 の owner 決定（グラフが網羅しない利用は、まず拒否）と
  #597 のスコープ 2（「そのほか census の外の式」）に反し、`Ok` のまま古い値が残る。
- 修正案: `check_formulas` の属性一覧に `linkTarget`（custom properties の `property` 要素）を足し、
  拒否と `Err ⇒ byte-identical` のテストを付ける。

### m1（Minor）: Journal の `SetAutofilter` は無効化の記録を残さず、逐次の結果と分かれる（古いキャッシュが残り、`fullCalcOnLoad` も付かない）
- 根拠: `INDIRECT("A1")`（キャッシュ 1）と `E1+1`（キャッシュ 2）を持つシートに
  `set_autofilter("A1:A2")` を適用した（lib 内のプローブ）。逐次の `Workbook` は E1/F1 の `<v>` を消して
  `fullCalcOnLoad="1"` を付ける。`Journal::append(autofilter)` のあとの `save()` は、両方のキャッシュを残し、
  `fullCalcOnLoad` も付けない。`commit_name_edit` は `invalidate` の戻り値（`Invalidated`）を捨てていて、
  `record_structural` を呼ばない。そのため Deferred の shadow では、剥がす記録も再計算フラグも保存側に届かない。
  `Pair::finish` もこの差を見逃す（同じプローブで panic しない）。
  barrier の `SetAutofilter` は今はクレート内からしか呼べず、Python にも出ていないので Minor とする。
  PR の Open question の書き方（「既存テストは成功」）は、実際の差（黙って古いキャッシュが残る）より弱い。
- 修正案: Open question を「Journal の保存では名前に依存するキャッシュが残り、再計算フラグも付かない」と書き直し、
  Journal で barrier を公開する前に解消する follow-up Issue を立てる（`commit_name_edit` で
  `record_structural` 相当の記録を返す。oracle に `Everything` セルを持つ fixture を足す）。

### m2（Minor）: 関係のない XML part が壊れているか DTD を含むと、名前の変更と `set_autofilter` がすべて拒否される
- 根拠: `customXml/item1.xml` を `<root><unclosed></root>` にすると `Err(Core(Xml{…}))`、
  DTD を含めると `Err(Core(DtdNotAllowed{…}))` になる（どちらも開くのは成功し、拒否はバイト単位で同一）。
  `commit_name_edit` が、名前の利用を調べるために `+xml`/`.xml` の part をすべて parse するため。
  既存の `set_defined_names` 呼び出し元にとっては新しい拒否だが、ADR note には書かれていない。
- 修正案: 式を持ち得ない part（customXml、sharedStrings、styles など）を走査から外すか、
  parse に失敗した part は名前の利用を判定できないという拒否として ADR-0009 §9 note に明記する。

### m3（Minor）: ピボットキャッシュの `worksheetSource/@name` が名前を使っていても拒否しない
- 根拠: `pivotCacheDefinition` に `<worksheetSource name="Rate"/>` を置き、`Rate` を変えると `Ok`。
  セルの値を編集したときもピボットキャッシュは古くなるので、`Ok` は許容できる。ただし ADR note の
  「グラフ系列は拒否」との違い（グラフ系列は拒否し、ピボットは許す）がどこにも書かれていない。
- 修正案: ADR-0009 §9 note に「ピボットキャッシュの名前ソースは拒否しない（キャッシュは更新時に読み直す）」と 1 行足す。

### n1（nit）: `Worksheet::set_autofilter` の doc に新しい拒否が載っていない
- `IterativeCalculation`・`MacroSheetDependent`・`RichValueCell`（§12 のガード）が、自動フィルターでも
  返り得るようになった。doc の拒否一覧に足す。

## 確かめたこと（問題なし）
- 推移: `Top`(シートローカル) → `C3x` → `Rate` の 3 段を使う A1 と、その依存先 B1 が剥がれ、無関係な C1 は残る。
- スコープ: `S` のローカル `Rate` を変えると、`S!A1`（`Rate`）と `T!A1`（`S!Rate`）が剥がれ、`T!B1`（グローバル）は残る。
  グローバルを変えても、ローカルに隠されたシートの利用は残る。`rate`/`RATE` の綴りも同じに扱う。
- 共有式: master とメンバーの両方が剥がれる。関係のないシートの part はバイト単位で同一。
- 拒否: 条件付き書式、別名経由の条件付き書式、x14 の `xm:f`、入力規則、グラフの `c:f` で `NameInUse`。
  どれも入力とバイト単位で同一。
- fixture の走査（reference/fixtures/xlsx、61 件）で新しい名前を作った: 拒否はすべてバイト単位で同一。
  `UnresolvedSibling(definedNames)` で拒否される fixture があるが、挿入の経路はこの PR で変わっていない（既存の挙動）。
- 他の open PR（#599、#601 が `sheet_ops/mod.rs` と ADR-0009 に触る）とは `git merge-tree` で衝突なし。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）

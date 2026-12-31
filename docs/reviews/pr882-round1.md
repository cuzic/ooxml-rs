# PR #882 レビュー（Opus, round 1）

対象: impl/opx-m3-hyperlinks @ 24fe0cdbf7432f0fdc667c9af8fb060bef54ea83

## 結論（先に）
一呼び出し化（`multi_op_call` で RemoveHyperlink + SetHyperlink）、途中失敗の巻き戻し、merged 非アンカーの
`RefusedError`、範囲リンク内セルの書き込み拒否と読み取りは仕様どおり。ただし空セル判定が「値が無い」だけを見ており、
キャッシュ値の無い数式セルを URL 文字列で上書きする（数式が黙って消える）。ほかに `"#Sheet2!A1"` という
よくある書き方が壊れたリンクになる点と、範囲リンク内セルへの `= None` が黙って何もしない点が Major。
converged: no。CI はレビュー時点で pending。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### B1（Blocker）: キャッシュ値の無い数式セルにリンクを付けると、数式が URL 文字列で上書きされる
- 根拠: `journal/public.rs` `set_hyperlink` は `c.value()? == CellValue::Empty` で空セルと判定する。
  `CellRef::value`（`worksheet.rs` L170–171）は `<v>` の無い数式セル（native の数式書き込みと openpyxl 製ファイルの
  `<v></v>` はどちらもこれ）を `Empty` と返す。すると `LinkOptions.text` が入り、`set_hyperlink_inner` の
  text 書き込み（`set_string` と同じ書き込み）が数式を文字列に置き換える。
  再現: `ws["B1"] = "=A1*2"; ws["B1"].hyperlink = "https://example.com/"` → 保存結果の B1 は
  `"https://example.com/"` の文字列で、数式は消える。upstream（`cell/cell.py` L245–246、`if self._value is None`）では
  `_value` が `"=A1*2"` なので値は変わらない。正常系で利用者のデータが黙って失われる。
- 修正案: 空の判定を `value() == Empty && formula().is_none()`（cell が無い場合は従来どおり空）にし、
  「数式セル + hyperlink で数式が残る」テスト（Rust と Python の両方）と、判定から `formula` 条件を外す変異を足す。

### M1（Major）: `cell.hyperlink = "#Sheet2!A1"` が開けないリンクになる（Ok での黙った誤り）
- 根拠: `_core.py` `_set_hyperlink` はスキームが無い文字列を `kind="file"` にする。native の `Link::File` は
  `#` を `%23` にエスケープする（`hyperlink.rs` `escape_target(…, true)`）ので、関係の Target は `%23Sheet2!A1` になる。
  Excel はこれを相対ファイル名として開こうとして失敗する。upstream は Target を `#Sheet2!A1` のまま書き、Excel は
  ブック内ジャンプとして開く。シート内ジャンプを `"#Sheet!A1"` で書くのは openpyxl の利用例で最もよく見る書き方。
  読み戻しも `target="%23Sheet2!A1"` で upstream と違うが、これを試すケースが無いため scoreboard には出ない。
- 修正案: 先頭が `#` の target は `location`（`#` を外したもの）として書くか、`UnsupportedFeatureError` で拒否する。
  どちらにするかを決めて § 10 に行を足し、own ケースを 1 つ追加する（前者なら読み戻しの target/location の違いを known に入れる）。

### M2（Major）: 複数セルのリンク範囲の中にあるセルへの `= None` が Ok を返し、何も変えない
- 根拠: `Journal::remove_hyperlink` は `ref` がそのセルと完全に一致するリンクだけを見るので、`A1:A3` のリンクがある
  `ws["A2"].hyperlink = None` は no-op で `Ok` になる。直後の `ws["A2"].hyperlink` も範囲のリンクを返し続ける。
  ADR-0039 M3 の H 行は範囲内セルへの書き込みを `UnsupportedFeatureError` にすると決めており、`None` の代入も
  書き込みにあたる（「何も無いところへの `None` が no-op」という共通規則は、リンクが無いセルについての規則）。
  upstream は読み込み時に範囲の各セルへリンクのコピーを持たせるので、A2 のリンクだけが消える。
  セル範囲が merge と同じ `A1:B2` のリンク（Excel が merged セルに付けるときの形）でも、アンカーへの `= None` が同じく無視される。
  `test_cell_inside_range_link_reads_it_and_refuses_write` はこの経路を試していない。
- 修正案: `remove_hyperlink`（Journal か Python 層）で、そのセルを含む複数セルのリンクがあれば
  `HyperlinkOverlap`（Python では `UnsupportedFeatureError`）を返す。Err ⇒ byte-identical のテストを付ける。

### m1（Minor）: 置き換え・削除で外部関係が残り、消したはずの URL がファイルに残る。§ 10 に行が無い
- 根拠: `apply_hyperlink_deletions` は関係を残す（ADR-0014 §4 の Accepted 判断。妥当な OPC で、局所性 T1/T1b/T2 にも反しない）。
  ただし upstream は保存時に関係を作り直すので、`cell.hyperlink = None` や置き換えの後で古い URL が `.rels` に残るのは
  ooxml-rs 側だけで起きる違い。同じセルを繰り返し置き換えると、置き換えた回数だけ関係が増える。
- 修正案: § 10 に 1 行足す（「置き換え・削除された外部リンクの関係は残る。Excel は次の保存で落とす」）。
  関係を消す方向に変えるのは ADR-0014 の判断を変えることになるので、この PR ではしない。

### m2（Minor）: `#fragment` を分ける件と `id=None` の Open questions は § 10 の行で足りるが、`#fragment` にはケースが要る
- 根拠: どちらも § 10 に載っている（§ 6 の「黙った違いを残さない」は満たす）。ただし `#fragment` は読み戻した値が
  upstream と違うのに、それを試すケースが無いので、今の差分が known の内容と合っているかを harness が確かめていない。
  `id=None` は、関係 id を利用者に見せない native の方針どおりで問題ない。
- 修正案: `https://example.com/p#sec` を書いて読み戻す own ケースを 1 つ足し、known-differences に入れる。

### m3（Minor）: 読み戻したリンクを別のセルへ代入すると拒否される
- 根拠: Excel 形式の `target` + `location` を持つリンクや、ooxml-rs が `#fragment` を分けて書いたリンクを読み、
  `ws["B1"].hyperlink = ws["A1"].hyperlink` とすると「両方ある」として `UnsupportedFeatureError` になる。
  安全側には倒れているが、リンクをコピーする書き方が使えない。
- 修正案: `target` が外部 URL のときは `target#location` を `Link::Url` に組み直して受け付けるか、§ 10 に書く。

### n1（nit）: `cell.hyperlink` の読み取りが、壊れた `ref` を 1 つでも含むシートでは `ValueError` を投げる
- `range_boundaries(d["ref"])` を try で包み、解釈できないリンクは飛ばす。

### n2（nit）: 同じ共有ファイルに触る PR との順序
- #879（CM）と #881（DN）も `public.rs`、`workbook.rs`、`_native.pyi`、`_core.py`、`known-differences.toml`、
  `docs/compat/openpyxl.md`（scoreboard の件数）を変える。後からマージする PR は scoreboard を作り直すこと。

## 確認したこと（問題なし）
- 置き換えは `multi_op_call` の 1 呼び出しで、2 つ目の op が失敗すると 1 つ目を `truncate` で戻す
  （`refusals_are_byte_identical` の bad URL ケースで確認）。Python 側も native の呼び出しは 1 回（Spy テスト）。
- 空セルへの値の補完は target、無ければ location で、upstream の `val.target or val.location` と同じ
  （target と location の両方がある形は拒否するので、`or` の違いは出ない）。
- merged 非アンカーは `MergedCell` → `RefusedError`、範囲内セルへの書き込みは `HyperlinkOverlap` → `UnsupportedFeatureError`、どちらも byte-identical。
- 使う op（`SetHyperlink` の text あり/なし、`RemoveHyperlink`）は oracle 1 と barrier テストに既にあり、
  text の書き込み先は `barrier_targets` で読まれる。

## 判定
converged: no（Blocker 1 / Major 2 / Minor 3 / nit 2）

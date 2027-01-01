# PR #969 レビュー（Opus, round 1）

対象: fix/docxjs-m1-harness @ 130d9496d8c36ed6a6daeb689c1a09feb193dc09

## 結論（先に）
A・B・D・E と、wasm 側で使う C は upstream docx 9.21.0 と同じ出力になる。手元の Rust テスト・Node テスト・harness も CI もすべて緑。
harness の 3 つの変更（`fill="auto"`、裸の `vMerge`、`EMPTY_RUN`）は狭く、変異テストで本当の差は落ちる。
ただし新しい公開 API `Document::replace_run_with_page_field` は、アンカーの run を中身を見ずに消す。
既存フィールドの `end` を消して壊れたフィールドを `Ok` で書き、脚注参照・コメント参照も黙って消す（M1）。converged: no。

## 前ラウンドの解消状況
round 1 なので無し。

## Findings

### M1（Major）: `replace_run_with_page_field` がアンカー run の中身を問わず消し、`Ok` で壊れたフィールドや参照の消失を書く
- 根拠: `crates/ooxml-docx/src/insert_field.rs` の `ReplaceAnchor` は、挿入後に `p.remove_at(index - 1)` でアンカー run を丸ごと消す。
  中身の確認は無い。rustdoc は「The anchor run's text is dropped」と書いているが、実際には text 以外も消える。
  クレート内のプローブ（コミットしない）の結果:
  - 既存の `PAGE` フィールド（begin / instr / separate / `3` / end）の **end の run** をアンカーにすると `Ok`。
    出力は `begin PAGE separate 3` の後に新しいフィールドが続き、外側のフィールドの `end` が消える。
    fldChar の対応が崩れた文書になる（後ろの `x` まで外側フィールドの結果に入る）。
  - `<w:r><w:footnoteReference w:id="1"/></w:r>` をアンカーにすると `Ok`。参照が消え、脚注は参照されないまま残る。
  - `<w:r><w:commentReference w:id="0"/></w:r>` をアンカーにすると `Ok`。コメントの範囲だけが残る。
  - `<w:t>a</w:t><w:tab/><w:br/><w:sym/>` を持つ run も `Ok` で全部消える。
  どれも Text ゲートだけで通る。wasm の `write_pages` では自分で作ったアンカー（テキストだけ）なので問題は出ないが、API は公開されている。
- 修正案: アンカー run が `rPr` と `w:t`（空を含む）だけを持つときに限って受け付け、それ以外は `InvalidValue` か `RunNotTextOnly` で拒否する。
  拒否で出力がバイト単位で同じであることのテストと、上の 3 ケース（既存フィールドの end、脚注参照、コメント参照）のテストを付ける。
  公開する必要が無いなら `pub(crate)` か `#[doc(hidden)]` にするだけでもよい（wasm は同じクレート群の中）。

### m1（Minor）: 結果の無いページフィールドが ADR-0015 §7 の規則と食い違い、新しい API と拒否の記録が無い
- 根拠: ADR-0015 §7 は「For `Page`, `NumPages` and `SectionPages` it is the caller's number or `1`」と定め、D3e note も
  「The default pagination cache is 1」と書く。新しい API はキャッシュを書かない。記録は ADR-0038 の note に API 名が 1 つあるだけで、
  ADR-0015 は変わっていない。拒否（ページ系以外は `InvalidValue`、run が無ければ `NoSuchRun`、ラップされた run は `UnsupportedContext`、
  リビジョン、フィールドの中）もどこにも書かれていない。
  表示への影響: Word と LibreOffice は PAGE / NUMPAGES / SECTIONPAGES をレイアウト時に計算するので、結果が空でも表示される
  （upstream も同じ形で書いている。実機での確認はしていない *(u)*）。
  再計算しない読み手は空になる。python-docx の読み戻しは `Page 1/1 in 1` から `Page / in ` に変わった（e2e テストの期待値の変更）。
  `w:dirty` は付かず、ADR-0015 の鮮度規則（ページ系は W2 の対象外）には反しない。
- 修正案: ADR-0015 に post-acceptance note を足す。例外の範囲（ページ系 3 種、アンカーの置き換え）、再計算しない読み手では空になること、
  拒否の一覧、M1 の修正で加わるテキストだけという条件を書く。

### m2（Minor）: ADR-0038 du2 の既知の差（Tab と break に run の `rPr` が付かない）が古くなった
- 根拠: `docs/adr/0038-docxjs-compatible-api.md` の du2「`break: n` and `Tab` become plan inlines without the run's `rPr`」。
  B で Tab は run の文字列に入って `rPr` を持つようになった。D で、同じ `TextRun` の文字列が後に続く break も `rPr` を持つ。
  残る差は、文字列が後に続かない break（`children` がフィールドから始まる場合や、break だけの `TextRun`）だけになる。
- 修正案: du2 の Known differences の行を、残る差だけに直す。

### m3（Minor）: `EMPTY_RUN` の `style` 条件にテストが無い
- 根拠: `scoreboard.mjs` の `isEmptyRun` から `!c.run.style &&` を外す変異は、harness に足された 2 件のテスト（spellings と EMPTY_RUN）を通る。
  `props` の条件を外す変異と、`items[0] === ''` を外す変異は落ちる。
  `known-differences.json` の `option`（`TextRun.text`, `TextRun.children`, `Paragraph.text`）は harness で照合されず、upstream の空の run はどこから来たものでも取り除かれる。
  書式もスタイルも無い空の run は、どの読み手でも何も表示しないので、実害は無い。
- 修正案: `style` を持つ空の run が差として残るテストを 1 行足す。

### n1（nit）: 幅 `nil` のサイズ
- upstream の `createTableWidthElement` は型によらず `w:w` にサイズを書く。ours は `nil` を常に 0 で書く。この PR より前からの差で、M1 のデモには出ない。

## 確認したこと（問題なし）
- **A**: `table.ts:142` の `width ?? { size: 100 }` と `createTableWidthElement`（`type` の既定は `auto`、`w:w` は常にサイズ）に一致する。
  `{ size }` だけを渡すと `auto` とそのサイズ、`auto` で 0 なら `w:w="0"`、dxa はそのまま、pct は 50 倍で、どれも upstream と同じ。
  `columnWidths` と grid では、`preferred()` が auto を 0 として扱い、upstream の `resolvePreferredWidth` が undefined を返すのと一致する。
  セル幅と余白も同じ `width()` を通るので、auto のサイズが残るようになった。これは upstream と同じ。
  `TableWidth::AutoSized` は公開 enum への追加で、Rust 側に網羅的な match は無い。
  変異 2 件（既定を `{type:'auto'}` に戻す、auto のサイズを捨てる）はどちらもモデルテストで落ちる。
- **B**: upstream の run.ts では、文字列と Tab は 1 つの `w:r` に入る。ページフィールドは `following` の run に分かれ、ours の `flush()` と同じ境界になる。
  plan の `\t` と `\n` は `text.rs` で `w:tab` と `w:br` になる。変異（Tab を別の inline に戻す）は落ちる。
- **C（wasm）**: upstream の `pageNumberFieldOf` と同じく、begin・instr・separate・end の 4 run で、結果の run は無い。
  `write_pages` は右から左に処理するので、後の置き換えが前のアンカーの位置を動かさない。
  `Err` はすべて staging の前に返るので、出力はバイト単位で同じ（作者のテストとコードで確認）。
- **D**: 同じ `TextRun` の break と文字列は、upstream では 1 つの `w:r` の中の `br`×n と `t` になる。
  先頭の `\n` は同じ結果になる。break の上限の数え方は変わらない（結合した break も `countBreaks` に数えられる）。変異（`joinBreaks()` を外す）はテスト 5 件で落ちる。
- **E**: `CT_RPrDefault`/`CT_PPrDefault` の子は `minOccurs=0` なので、子の無い要素はスキーマに合う。
  読み込んだ基底では既存の子が消え、空の子は書かれない。結果は従来の空の `rPr` と同じ。
- **harness `fill="auto"`**: ECMA-376 Part 1 §17.3.5 では、`fill` を省くと `auto` とみなす。
  正規化は `shd` の `fill` キーだけを落とし、`val` と `color` は比べたまま残る。
  変異「どの fill も落とす」と「fill が auto なら shd ごと落とす」は、どちらも harness テストで落ちる。
- **harness `vMerge`**: `dump.py` の `props()` は、属性も子も無い要素を `true` にする。
  `CT_VMerge/@val` の既定は `continue` なので、この正規化は正しい。変異「vMerge はすべて continue」は落ちる（restart との比較）。
- **`EMPTY_RUN` の根拠**: ADR-0038 du2 の Known differences「an empty `text` or child string writes no run」と du1。
  upstream の dump からだけ取り除き、`props`・`style` が無く、`items` が `['']` の run に限る。
- **既存テストの期待値の変更**: どれも A・B・C・D・E の出力の変化そのものによる。
  その内訳は、表の `auto` の幅が `6000` になったこと、ヘッダーのページフィールドで `1` が消えたこと、
  break の数え方が `breaksOf` に変わったこと、doc defaults の空の子が消えたことである。正当な変更。
- **テスト**: `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features -- --test-threads=2`（systemd-run 6G）は失敗 0。
  `bash packages/docx/build.sh` の後、`node --test packages/docx/test/*.test.mjs` は 127/127 が通った。
  harness.test.mjs は 14/14 が通り、`scoreboard --check`・`gen-contracts --check`・`classify --check` も通った。scoreboard は M1 40/43。
- **du4–du12、読み込んだ基底、一括と 1 件ずつのバイト一致**: 上の crate テスト（`same_plan_twice_is_byte_identical` などを含む）と Node テストで退行は無い。
- **main と CI**: `git merge-tree origin/main HEAD` は衝突しない。`gh pr checks 969` は全ジョブ pass（Rust 1.99 の test/clippy/codegen と libreoffice を含む）。
- **du13（loop-du13 @ ff1b81cf、PR 無し）**: `git merge-tree` では `docs/adr/0038-docxjs-compatible-api.md` の末尾の note だけが衝突する（両方とも追記）。
  `normalize.mjs`・`doc.rs`・`plan.schema.json` は自動でマージされる。
  du13 のテストは、表の auto 幅 0 やページフィールドのキャッシュ `1` を期待していない（grep で確認）。後から入る側が note を並べ、du13 の e2e を回し直す。

## sequential-captions の Open question への推奨
単一 run と引用符なしの識別子は実装せず、既知の差として ADR-0038 に記録することを勧める（owner の判断）。
- ADR-0015 §7 は「Arguments are quoted with straight quotes」と定め、D3e はフィールドを 5 run（結果なしなら 4 run）で書くと定めている。
  単一 run モードと引用符なしを入れると、この 2 つの規則に例外が増え、W2 の分類器が見る命令の形も増える。
- Word と LibreOffice にとって、フィールドを run に分けるかどうかと、`SEQ Caption` か `SEQ "Caption"` かは同じフィールドである。
  ours の識別子は ADR-0015 D3e で英字始まりの英数字と `_` に限られ、空白を含まない。
  だから作者の言う「空白を含む識別子で危ない」は ours では起きないが、引用符を外して得るものも表示上は無い。
- harness でフィールドの run の分け方と引数の引用符を正規化する方法もある。ただし run の比較全体を緩めることになり、本当の差を隠す範囲が広い。
  やるなら、`SEQ` の命令だけを対象にした既知の差に留める。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）

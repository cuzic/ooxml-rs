# ADR-0033 レビュー（Opus, round 3）

対象: PR #638 `plan/xlsx-deferred-row-moves` @ `bc086088`（ADR 本文 revision 3 と spike section E）。コードの確認は
同じ head の `crates/ooxml-xlsx`（main `6c35b6ae` 相当、ADR の baseline から関係する差はない）。

## 結論（先に）

rev 3 は core を変えず、木を op の時点で振り直す。そのため、round 1・2 の Blocker（規則の保留中に木を読む経路）は
すべて構造的に消えた。遅延案の要約も正確である。
ただし、M1 の「何をずらし、何を読み直すか」の規則が実際の op より狭い。
- 既定の `StripDependentCaches` で、行 op は編集中のシートを読む**すべての**式の cache を消す（`seed_all` はシート全体）。
  この strip で、本文も位置も変わらない census entry の `has_cache` が変わる。
- strip だけを受けたほかのシートは「staged」に入らない。
- セッションで式を書いたシート（`disturbed`）の id 順も扱っていない。

いずれも release では `Ok` のまま、派生状態が whole rebuild と食い違う（M1）。
E1 については、spike S6 が測ったのは E1 の仕様でも今の `GridPlan` でもない。利得は 0 前後と見るべきである（M2）。
**converged: no**。

## 前ラウンドの解消状況

- round 2 B1・M1・M2・m1・m2・n1: 遅延（M2/M3）を採らないことで**該当しなくなった**。木は op の時点で振り直され、
  accessor・`PartRev`・writer は変わらない（§1）。遅延案の要約は「Alternatives considered」に正しく入っている（下の 5. を参照）。
- round 2 M3（直接の walk は遅延なしで取れる）: E1 として取り込まれた。ただし測定の前提が違う（下の M2）。
- round 2 m3（削除で `columns` を落とす）: **解消**。§3 で削除時に落とし、`stored_columns` を比べる。変異 `ColumnsKept` も入った。
- round 2 m4（比較用のコピーの置き場）: **解消**。生きた package から `Loaded::load` で別の値を作り、`measuring()` で切る。
  木は最新なので fork は要らない。この判断は正しい。`verify_narrow`（`workbook.rs:627`）と同じ形である。
- round 2 m5（実装者）: 解消。
- round 1 m5（共有式の member）: M1 に残っている（§3）。解消。

## Findings

### M1（Major）: M1 の「ずらす／読み直す」の規則が、行 op の apply が実際に変えるものより狭い。strip が変える census のフィールド、strip だけを受けたシート、`disturbed` なシートの id 順が抜けており、release では `Ok` のまま whole rebuild と違う状態が残る

- 根拠 1（strip）:
  - 行 op の dependents の種には、編集中のシート**全体**が入る（`grid.rs:1160` の `Band::seed_all(sheet)`、`grid.rs:189-196`）。
  - 既定の policy は `StripDependentCaches`（`workbook.rs:87-90`）。そのため、編集中のシートを読むすべての式の
    `<v>`/`t` が apply の中で消える（`grid.rs:1275-1277` の `strip_cells`）。これには帯の前にある式や、帯にかからない
    参照の式も含まれる。
  - 今は whole rebuild が木を読み直すので、その式の census entry は `has_cache: false` になる（`census.rs:705`）。
  - 例: Sheet1 の B2 に `=A1*2`（帯は 10 行目、B2 は動かず本文も変わらない）。§3 の規則（at・range をずらし、
    「本文を書き換えた entry」だけを読み直す）では、`has_cache: true` が残る。
  - Sheet2 の `=Sheet1!A1` も同じである。Sheet2 は strip されるだけで、`patches` にも registry の stage にも入らない。
    strip は apply の closure の中で `xml_part_mut` で書く（`grid.rs:1276`）。
  - §3 は「another sheet the op staged (its formulas or features rewritten) is scanned again」としか書いていない。
    そのため Sheet2 の census は carry され、`has_cache` が古いまま残る。
  - 同じ #575 round 1 M1 の型（strip が `spill_error` を変えたのに carry した）は、`CensusReuse` が
    `spill_error`・`results_stripped` を scan と同じ値に戻すことで塞いでいる（`rebase.rs:150-165`）。
    しかし `has_cache` は、strip されたシートを読み直す前提で戻していない。
  - `has_cache` は次の op の `plan_strip`（`edit.rs:1850`）が使う。テストでは `VERIFY_ROW_SHIFT` で拾えるが、§7 の
    M1 の行にこの形のテストも変異もない。
- 根拠 2（`results_stripped`）: 編集中のシートの entry は、前のセル書き込みで `results_stripped = true` を持ちうる
  （`edit.rs:1736,1983`）。whole rebuild（scan）はこれを false にする。entry を「ずらして残す」と、その true が残る。
- 根拠 3（id 順）:
  - `verify_narrow` は `census.cells` を fid ごとに比べ（`format!("{:?}", census.cells)`）、`census_dump` は
    `by_pos` の fid と `disturbed` まで比べる（`workbook.rs:1177-1188`）。
  - whole load の fid は、シート順・文書順に詰めた連番である。§3 の「entries of deleted cells are removed」を
    `Census::remove` で行うと、穴が空き、`disturbed` にも入る（`census.rs:169-171`）。後ろのシートの fid もずれない。
  - さらに、セッションで式を書いたり消したりしたシートは、すでに `disturbed` である（`edit.rs:2038`、
    `census.rs:171`、`snapshot.rs:300`）。その slice は文書順ではない。今の carry は、disturbed なシートを再利用しない
    （`rebase.rs:138`）。
  - §3 のフォールバック一覧（implicit references、index `Err`、列 op）には `disturbed` がない。S1 の
    「2,000 session writes」付きの Journal fixture は、まさにこの状態になりうる。
  - 位置順に並べ直せば文書順にできるのは、行が昇順で、各行のセルも昇順のときだけである。`RowErr::CellsOutOfOrder` は
    `validate` では拒否されない（下の m1）。
- 修正案: §3 を次のように書き換える。
  - 編集中のシートで読み直す entry は「本文を書き換えたもの」ではなく、「apply が書いたセルすべて」にする。
    つまり formula edit、`ref` の変更、strip の位置（`planned.fids`／`strip.sheets`）である。読み直しは、
    scan の per-cell reader で木のノードから行う。
  - そのほかの entry は、scan が返す値に揃える（`results_stripped = false`、`spill_error` は reuse と同じ規則）。
  - strip だけを受けたシートも `touched` に入れる。より一般には、apply の closure が `xml_part_mut` を取ったすべての
    part を入れる。G3 の M6 検査（`PartRev` が変わったシートは `touched` にある）がこれを拾うことを、§9 の順序の理由に書く。
  - 結果の census は、whole load と同じ fid の並び（全シートを詰め直す）にし、`disturbed` を空にする。
  - `disturbed` なシートは、位置順に並べ直す。行かセルが乱れた順序のシートはフォールバックにする。
  - §7 の M1 にテストを足す。
    - 帯の前にある、本文の変わらない式（`=A1*2`）と、ほかのシートの `=Sheet1!A1` を持つ行 op（既定の policy）。
    - セッションで式を書いた後の行 op。
  - §7 に変異を足す。
    - `StripCacheKept`: strip された entry の `has_cache` を残す。
    - `StripOnlySheetCarried`: strip だけを受けたシートを carry する。
    - `DisturbedOrderKept`: disturbed な slice の順序をそのまま残す。

### M2（Major）: S6 は E1 の仕様も今の `GridPlan` も測っていない。production の E1 は今より速くならない可能性が高く、§0 の判断と §9 の受け入れ条件の根拠になっていない

- 根拠: spike の「eager plan」（`main.rs:198-238`）と今の `GridPlan` は、次の点で違う。
  - spike の「eager plan」は、セルごとに `format!` で `String` を作り、`Vec<(usize, usize, String)>` に積む。
  - 今の `GridPlan::validate` が積むのは `(usize, usize, CellIndex)`（Copy、`grid.rs:370,494`）である。
    文字列は `renumber` が 1 つの再利用バッファに書く（`grid.rs:553-557`）。

  spike の「direct walk」（`main.rs:241-293`）も、§4 の E1 と違う。
  - spike は列の文字をそのまま写す（`split_ref`）。これは §7 の変異 `LettersVerbatim` そのものである。
    `CellIndex::parse` も `Display` も通らない。
  - row の子要素は、`c` に限らずすべての要素を処理する。`extLst` を持つ row では panic する。

  一方、§4 の E1 は次のことをする。
  - `validate` の parse（セルごとの `CellIndex::parse`）を残したまま、walk でもう一度 `CellIndex::parse` する。
  - `CellIndex` の `Display` で書く。`Display` は `column_name` で、セルごとに `String` を確保する（`reference.rs:49-63`）。
    したがって「no per-cell `String`」（§2・S6）は E1 には当てはまらない。

  production で E1 が減らすのは、110 万要素の `cells` の Vec（push と再確保）だけである。増えるのは、110 万回の
  2 回目の parse と、row ごとの子の列挙である。差は数 ms から ±十数 ms と見込まれ、負になりうる。
  §8 の「at most 0.03–0.05 s」は上限として正しいが、根拠のある期待値ではない。
  §9 の受け入れ条件（「20 ms 以上下がる」）は満たせない見込みが高い。満たせなかったときにどうするかも書かれていない。
- 意見（重点 3）: **E1 は ADR から外すことを勧める。**
  - 利得は最大でも約 3% で、上の理由で 0 前後になりうる。
  - 一方、出力バイトの同一性に 11 種の byte fixture と 4 つの変異が要る。
  - `VERIFY_RENUMBER` の比較相手を作り直す必要もある（下の m2）。
  - 拒否は変えないが、`validate` の内部の不変条件（「行が動けばそのセルは全部動く」）に依存する経路が 1 つ増える。

  `lens_mut_at` と `set_attr` の node あたりの費用（S6 の 200〜225 ms）が床である以上、意味のある短縮には core の
  primitive が要る。これは「Alternatives considered」の最後の案で、§0 が M1 の後の測定に回したものである。
- 修正案: 次のどちらかにする。
  - (a) E1 を「Alternatives considered」に移す。理由は上の測定の不一致と、core primitive なしでは床があること。
    §0 の owner 決定の文言（「today's eager renumber made faster」）には owner の確認を取る。
  - (b) E1 を残すなら、spike section E を `GridPlan` と同じ形に書き直して測り直す。つまり plan は `CellIndex` を
    積み、apply は再利用バッファに `Display`、walk は 2 回目の `CellIndex::parse` と `tag("c")` の絞り込みを入れる。
    そして §9 に「`structural_ops_cost` で validate と apply の合計が 20 ms 以上下がらなければ E1 は入れない」と書く。

## Minor

- **m1**: `validate` は行の順序を検査しない。§3 の「a sheet whose index is `Err(_)`（the op's `validate` refused before
  reaching here in that case）」と、§7 の E1 の拒否 fixture「rows out of order … with `Err` equal to main's」は、
  コードと合わない。
  - `GridPlan::validate`（`grid.rs:416-519`）が拒否するのは、`r` の欠落・不正、セルと行の不一致、alternate content、
    帯のはみ出しだけである。
  - `SheetIndex::build` の `RowsOutOfOrder`（`index.rs:200`）や `RowErr::CellsOutOfOrder` は、`edit_grid` では拒否に
    ならない。index は `Result` のまま保持され、`grid.rs:957` は `.ok()?` で読み飛ばす。
  - 重複した行（`<row r="5"/><row r="5"/>`）や降順の行がある op は、今は `Ok` で通る。
  - M1 のフォールバックはこの場合も正しく働く。ただし「validate が拒否済み」という前提の文は直す。fixture は
    「乱れた順序の行: main と同じく `Ok`、バイトも main と同じ」にする（main が拒否するなら、そのテストを示す）。
  - M1 のテストに、乱れた順序の行（フォールバック）と、行内のセルが乱れた順序の行（M1 の並べ直しを使わない）を足す。
- **m2**: §4 は、`VERIFY_RENUMBER` が比べる「today's full plan」を「rebuilt for the comparison from the same walk」と
  書いている。新しい walk と同じ列挙から作った plan と比べるなら、比較は循環する。たとえば `WalkSkipsLast` は
  比較相手にも同じ穴を作る。
  - 比較用の plan は、今の `validate` のセルごとの `band.cell(from)`（テスト専用の分岐）から独立に作る、と書く。
  - §7 の `WalkSkipsLast` には、殺すテストの名前がない（表の見出しは「each a switch with a named killing test」）。
  - E1 を外すなら（M2 (a)）、この指摘も消える。
- **m3**: 削除の索引ずらし。`grid.remove` は行を `remove_indices(…, true)` で消す（`grid.rs:642-665`）。連続した削除行の
  間にある空白テキストも一緒に消える。
  - そのため、後ろの `RowEntry::item` と `sd_len` を下げる量は「消した行の数」ではなく、「消した item の範囲」である。
    §3 の「the number of removed items before it」は文字どおりには正しいが、実装は `remove` が実際に消した範囲から
    計算する、と明記する。
  - §7 の M1 に「字下げしたシートで連続する行を削除」を足す。字下げした fixture は今は E1 の側にしかない。
  - 変異 `IndexItemsKept` に加えて、`WhitespaceNotCounted` を足す。
- **m4**: §3 の context の記述が実際と合っていない。
  - `SheetContext` は merges・tables・pivots・query_table である（`workbook.rs:690`）。「cols, panes」は含まない。
  - `load_context` は、シートの relationships と table part も読み、最後に `ensure_index` を呼ぶ（`workbook.rs:665-692`）。
    M1 が「index なしで読み直す」には、`ensure_index` を呼ばない変種が要る。
  - op が table part を書き換えた場合（`/tables/`）、今の `carry_sheet_state` はすべてのシートの context を捨てる
    （`side_touched`、`workbook.rs:606`）。これは正しいが、M1 の利得の条件として §8 に書く。
  - フォールバックには、`rebuild_narrow` の既存の条件（`census.block`、`bx_any`、`workbook.rs:521`）も入る。
    `Narrow::Rows` がその filter の下にあることを書く。

## nit

- n1: ADR-0033 の単位名「M1」は、ADR-0032 の memo 表の M1〜M20 とも、レビューの指摘 ID とも同じ形である。§9 で
  G3 の M6 と並べると紛らわしいので、たとえば「R1」に変えるとよい。
- n2: §「What a row op does today」の step 8 と S1 は、census を「from its text」と書いている。実際には、編集中の
  （dirty な）シートは `scan_parsed_sheet` で木から読む（round 1 M2 の根拠）。数字には影響しない。

## 重点ごとの所見

1. M1 の正しさ: 索引の行番号のずらしと `columns` の扱いは正しい。挿入では空の行しか増えないので `columns` を保てる。
   `RowEntry::cells` は列と item の位置だけを持つので、行 op では変わらない。`WrongRow`・`BadCellR` は `validate` が
   先に拒否する。
   census は M1 の指摘のとおりである。ほかのシートの式が編集中のシートを参照する場合、本文の書き換えは `patches`
   で正しく staged になるが、strip だけの場合は漏れる。
   Journal（replay・truncate・recover）は同じ `edit_grid` を通るので、追加の論点はない。
   `VERIFY_ROW_SHIFT` は生きた package に対する別の値との比較で、`verify_narrow` と同じく本物の比較になっている。
   read_counts は `measuring()` で切れる（`read_counts.rs:159`）。
2. E1: 拒否は `validate` に残るので変わらない（m1 の fixture の誤りは除く）。
   - `set_attr` は同じ値なら書かない（`ooxml-core` `lens.rs:1311`）。動く行のセルは必ず値が変わるので、dirty の集合は今と同じになる。
   - apply の中で walk の前に走る `strip_cells`・`apply_formulas`・`features.rewrite` は、`c` の `r` も行内の `c` の
     位置も変えない。walk の再 parse が失敗する経路は見当たらない。
   - 失敗時の poison は今の `set_attr` の失敗と同じ扱いで、Err ⇒ byte-identical の範囲は変わらない。
   - 局所性 T1/T1b/T2 も今と同じである。

   正しさには問題がない。問題は利得である（M2）。
3. E1 の価値: M2 のとおり外すことを勧める。
4. 受け入れ条件と変異: M1 の変異は、上で足すもの（`StripCacheKept`、`StripOnlySheetCarried`、`DisturbedOrderKept`、
   `WhitespaceNotCounted`）があれば十分である。
   G3 との順序（M1 は G3 の後）は正しい。G3 の M6 検査が、M1 の strip だけのシートの漏れを捕まえる。
   なお、open PR #639（ADR-0031 C1）は `workbook.rs`・`sheet_ops/mod.rs` に触れる。M1 の実装はその後に main から
   始めること。
5. 採らなかった案の要約: round 1 B1/B2、round 2 B1・M1・M2・M3 の要約は、それぞれのレビューの根拠と合っている。
   round 1 の対応表（B1〜M4、m1〜m4・m7・n2・n3 は該当なし、m5 は M1 に残す）も正しい。

## 判定

converged: no（Blocker 0 / Major 2 / Minor 4 / nit 2）

- M1 は §3 の規則と §7 のテストを足せば解ける。設計の方針（派生状態をずらす）はそのままでよい。
- M2 は E1 を外すのが最も簡単である。§0 の文言に触れるので owner に確認する。

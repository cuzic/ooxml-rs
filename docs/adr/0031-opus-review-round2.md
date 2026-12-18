# ADR-0031 レビュー（Opus, round 2）

対象: `plan/xlsx-journal-more-ops` @ `0629f963e631c0195f1d39ef7cb9e32062dc9631`
（`docs/adr/0031-xlsx-journal-more-ops.md`, revision 2）。
照合したコード（baseline と同じ main 上）: `journal/commit.rs`（`calc_inputs_before`、`structural_inputs`）、
`edit.rs`（`structural_deps`、`structural_hit_cells`、`plan_strip`）、`sheet_ops/mod.rs`（`invalidate`、`record_structural`）、
`sheet_ops/copy_sheet.rs`（fork、`comment_guids` の書き戻し、`retain`）、`copy_sheet/identities.rs`（`fresh`）、
`comments/threads.rs`（`guid`、`known_ids`、`random_bytes`）、`rebase.rs`（save 後の `comment_guids` の消去）、
`workbook/state_diff.rs`、`journal/sheets.rs`（`AddChart` の `calc_inputs_before(Some(seq))`）、`journal/replay.rs`（`calcs.clear()`）、
`journal/mod.rs`（`accept_barrier` の echo 終了）。
spike は 1 本（M1 の確認、下記。コミットしない）。

## 結論（先に）

round 1 の B2・M1 と Minor・nit はすべて設計に入り、一貫している。B1 の「記録済み strip をコピー先へ写す」も方針・対象・truncate での消え方・
oracle 1 の ⊆ の議論は正しい。ただし写像の手順 2 が「コピー先で式セルでない位置は飛ばす」としており、記録が配列・spill の
**結果セル**（式を持たない）を名指す場合にそれを落とす。spike で、名前の再定義の記録が配列の結果セルを含むことを確かめた。
この規則のまま実装すると、コピー先の配列結果に古い値が残る（M1）。**converged: no**（Blocker 0 / Major 1 / Minor 2 / nit 2）。
修正は手順 2 の 1 文を消して固定ケースを 1 つ足すだけで、次のラウンドはその確認だけでよい。

## 前ラウンドの解消状況

- B1: 大筋は解消（§6.2 の 3 つ目の箇条、§6.4、§7 の表、C1 の固定ケース・変異・coverage floor）。対象（`calc_inputs().structural` のうちコピー元シートのもの）、
  写像（位置 → コピーの fresh run）、置き場所（コピーの op の `LoggedCalc.strips`、seq はコピーの op のもの、`truncate` で一緒に消える）、
  ⊆ の議論（写したセルのコピー元は、逐次側ではコピーより前に strip 済み。逐次側でキャッシュを持ち直す経路は無い：
  キャッシュを与える呼び出しは Journal で拒否される）は正しい。ただし手順 2 の skip 規則が誤り（新 M1）、replay 時の範囲の指定が抜けている（新 m1）。
- B2: 解消。見出しセルを target とし、echo のある key だけ呼び出しの前後で状態を比べて終わらせる規則は `accept_barrier`（`journal/mod.rs:1385-1405`、`1504-1515`）と同じ。
  固定ケースと変異 `HeaderEchoKept` もある。見出し位置の求め方（`table_for_rename` と同じコードで、テーブル・列・見出し行が無ければ target 無し）も妥当。
- M1: 解消。`GuidSource` の Draw/Record/Replay、fork への move と全経路での戻し、`fork()` は常に `Draw`、ログは `guid()` の戻り値
  （`known_ids` の走査と `fresh` での `comment_guids` への挿入はそのまま。`identities.rs:348-351`）で、replay 後の `comment_guids` /
  `comment_guids_scanned` は live と一致する（書き戻しは `copy_sheet.rs:219-220` で Ok のときだけ。save 後は `rebase.rs:769-770` が消すので、
  save をまたいでも食い違わない）。衝突・不足・余りの `JournalInternal` は replay（同じ prefix）でだけ起き、append の拒否経路には入らないので
  `Err ⇒ byte-identical` とぶつからない。live の append で `Err` のときは記録を捨てて `Draw` に戻すだけで、`comment_guids` も書き戻されない。
  素の `Workbook` は `Draw` のままで公開 API の挙動は変わらない。Q4 の理由も一意性に直っている。oracle 1 への渡し方は m2。
- m1（S1 の内訳）: 解消（preview apply の行、2.0〜2.3 s と 1.5 s の条件、C2 の目標）。
- m2（Consequences）: 解消。
- m3（タブ色の no-op）: 解消（属性を自分で比べる。固定ケースを 2 つに分けた）。
- m4（`Keep`）: 解消。
- m5（見出しの特定）: 解消。
- m6（`Carry` の各フィールド）: 解消。`style_seq` の「net rule」は `calc_inputs_before` の `net_style_seq`（`commit.rs:436`）と一致する。
- m7（`_FilterDatabase`）: 解消。
- n1（入口の reset）: 解消。

## Findings

### M1（Major）: §6.2 手順 2 の「式セルでない位置は飛ばす」が、記録に入った配列・spill の結果セルを落とし、コピー先の結果に古い値が残る
- 根拠:
  - 記録の strip は `invalidate` の `plan_strip` の `cells`（`sheet_ops/mod.rs:711-719`）で、`plan_strip`（`edit.rs:1847-1868`）は依存する配列・spill の
    **結果範囲**の位置も `cells` に入れる。R3 はその位置を `structural_deps`（`edit.rs:1630-1648`）で「式があればその式、無ければ覆う anchor の結果範囲」として
    strip する。anchor のエントリからは anchor のセルのキャッシュしか消えず（`d.formulas` だけ）、結果範囲は結果セルのエントリから来る。
  - spike（`structural_calc_tests.rs` に一時的に追加。`synthetic/o1_arrays.xlsx` の `B1` の配列式 `A1:A3*2`（ref `B1:B3`、キャッシュ 2/4/6）を `MyR*2` にし、
    `MyR = Sheet1!$A$1:$A$3` を定義。`Deferred` で `set_defined_name("MyR", "Sheet1!$A$9:$A$11")` → `take_structural_calc`）:
    記録は `B1`、`C1`、`B2`、`B3` で、`B2`・`B3` は `census.at` が `None`（式セルでない結果セル）。
  - ADR の手順 2 のまま `copy_sheet(Sheet1, …)` を続けると、コピー先には `B1` と `C1` だけが写り、`B2`・`B3` の 4 と 6 は残る。逐次側は名前の再定義の時点で
    コピー元の `B1:B3` を消しているので、コピー先にも値は無い。Journal は古い値を保存し、`read_range` も（マスクは同じ記録を読むので）古い値を返す。
    oracle 1 の ⊆ は破れないが、キャッシュの述語（逐次側が消したものを Journal も消す）で落ちるはずのケースで、C1 の固定ケースは配列を含まないので拾わない。
  - 「only a cached formula can be stale」の前提が誤り。結果セルは式を持たないがキャッシュ値を持つ。
- 修正案: 手順 2 の最後の文（「A position the copy has no formula cell at is skipped」）を消し、エントリは位置ごとにすべて写す
  （式も anchor も無い位置は R3 の `structural_deps` が何もしないので、飛ばす必要は無い。写像は fresh run があればいつでも引ける）。
  C1 の固定ケースに上の spike の形（配列式の名前を再定義してからコピー。コピー先の `B1:B3` がすべて値無し、`read_range` も保存前にマスク）を足し、
  変異 `CopySkipsResultCells` をそれで落とす。

### m1（Minor）: replay 時に写す範囲を `calc_inputs_before(Some(seq))` と明記していない
- 根拠: replay は `calcs` を消して op ごとに作り直すが、`log` の `Op::Structural`/`Op::Splice` の記録は全部残っている（`replay.rs:268`、`commit.rs:384-385` の注記）。
  `calc_inputs()` をそのまま呼ぶと、replay 中のコピーが**後の**行列操作の記録（コピー元の id が生きていれば）まで写し、live と replay で記録が変わる
  （`replay.rs:443` の `assert_eq!(live.calcs, twin.calcs)` で落ちる）。`add_chart_sheet` は同じ罠を `calc_inputs_before(Some(seq))` と変異
  `ChartReadsFutureStrips` で避けている（`sheets.rs:136-147`）。§6.2 は「logged before the copy」と書いており意味は正しいが、実装の入口を書いていない。
- 修正案: 手順 1 に「`calc_inputs_before(Some(seq))`（の `structural` 部分）を使う」と書き、変異 `CopyMapsFutureStrips`（oracle 12 の replay 一致で落ちる）を C1 に足す。

### m2（Minor）: oracle 1 で GUID を流す順序が決まっていない
- 根拠: §6.3 (4) は逐次側の `copy_sheet` を「Journal がその op でログした GUID」の `Replay` で走らせるとするが、oracle 1 が逐次側と Journal 側を
  どちらから進めるかは書いていない。逐次側を先に走らせる構成では GUID がまだ無い。また逐次側は `StripDependentCaches` なので、
  GUID の数が一致する根拠（コピーされる part の `xr:uid` とスレッドの数は strip に依存しない）も一文要る。
- 修正案: 「各 copy op は Journal 側を先に append し、その `SheetLogged::Copy.guids` で逐次側を走らせる。GUID の数は strip と無関係」と書く。

### n1（nit）: `state_diff` が `Workbook` を網羅的に分解している
- 根拠: `workbook/state_diff.rs:43-47`、`88-92` は `comment_random: _` まで列挙しており、`guid_source` を足すとコンパイルが通らない。
- 修正案: C1 の触るファイルに `workbook/state_diff.rs` を足し、`guid_source` は比較しない（op の外では常に `Draw`）か `Draw` であることを assert する、と書く。

### n2（nit）: §6.2 の箇条「The copy's own strips are recorded.」が 2 行重複している（490 行と 491 行）
- 修正案: 490 行を消す。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 2 / nit 2）

M1 は 1 文の削除と固定ケース 1 つで直る。次のラウンドはその確認だけでよい。m1、m2、n1、n2 は revision 3 で一緒に直すか、C1 のタスク仕様で拾う。

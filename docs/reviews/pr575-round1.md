# PR #575 レビュー（Opus, round 1）

対象: perf/xlsx-rebuild-narrow @ 34fd41de7a67844d4f1dca896f9709a1756f521b

## 結論（先に）
converged: no。狭めた再構築は、セッション中に古くなった census の欄を、op が触っていないシートでそのまま引き継ぐ。
whole rebuild はシートを読み直すので、この古さを消していた。実際に再現したのは `spill_error` の 1 件。
`#SPILL!` キャッシュを持つ数式のキャッシュがセッション中に strip された後、`add_sheet`、`move_sheet`、
`rename_sheet`、`add_chart_sheet` のどれかを実行すると、census が新しく開き直したものと食い違う。
PR 自身の `verify_narrow` もこの食い違いで panic する。その後の書き込みでは、開き直した場合には残る
キャッシュまで strip され、出力のバイト列が変わる（M1）。それ以外の派生状態（シート一覧、名前と
`localSheetId`、calcPr、calcChain、sst キャッシュ、context と index のキーの付け替え、first_visible、
rename で書き換わる他シート）は、下記プローブで新しく開き直したものと一致した。手で解いたマージも正しい。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: strip で古くなった `FCell::spill_error` が狭めた再構築を生き延び、後の書き込みが開き直しと違う bytes を書く
- 根拠: `copy_sheet`（`rebase.rs`）は、touched でも disturbed でもないシートの census を丸ごとコピーする。
  一方、strip（`edit.rs` の 2 箇所、`c.has_cache = false`）は `has_cache` だけを下げる。
  scan はキャッシュ `t="e"`/`<v>#SPILL!</v>` を見て `spill_error` を決める（`census.rs` の `spill_error = c.t == "e" && v == "#SPILL!"`）。
  したがって strip 後に scan し直せば `spill_error` は false になるはずだが、コピーされた census では true のまま残る。
  rebase は、strip で再描画された part を読み直すのでこの問題は起きない。
  ADR note (c) の「the same assumption the rebase after a save already makes」は、この点で成り立っていない。
  プローブ（手元のみ、コミットしていない）:
  1. `rich_base` の Sheet2!B1 を `<c t="e"><f>Sheet1!A1</f><v>#SPILL!</v></c>` に差し替えて開く。
  2. Sheet1!A1 に `set_number(5)` を書く。B1 は `Prec::Everything` なので strip される。
  3. `add_sheet("X", end)` を実行する。NARROWED=(2,0) で、狭めた経路を通ったことを確認した。
  4. `fresh_diff` は `census cells: … spill_error: true … != … spill_error: false` を返す。
     既定の `VERIFY_NARROW` を有効にして `move_sheet(2, 0)` を実行すると、`verify_narrow` が
     「a narrowed rebuild differs from a whole one in census cells」で panic する。
  5. 続けて、live と「`to_bytes` を開き直したもの」の両方に同じ操作をする。Sheet3!A2 に
     `set_formula_with_result("Sheet2!D9", 7)` を書き、Sheet1!A1 に `set_number(6)` を書く。
     live では B1 の古い spill 領域（B1 からシート末尾まで）が queue に入り、Sheet3!A2 のキャッシュが消える
     （`Empty`）。開き直した方では `Number(7)` が残る。`to_bytes` の結果は一致しない。
  PR 前は structural op が丸ごと scan し直していたので、この 5 の結果は開き直したものと一致していた。
  変わる方向は保守的（strip が増える）。それでも「op の後の状態 = 新しく開き直した状態」という PR の主張に反し、
  キャッシュ値を黙って失う範囲が PR 前より広がる。既存テストと oracle の生成器は `#SPILL!` キャッシュを
  作らないので、この欠陥を見ていない。
- 修正案: 狭めた再構築のコピーで、scan と同じ規則を当てる。`copy_sheet` で `c.spill_error &= c.has_cache` とするのが最小の修正
  （`results_stripped` を false にしているのと同じ扱い）。別案は、strip で `spill_error` を持つセルのキャッシュを消したシートを disturbed として扱うこと。
  どちらの場合も、上の 1〜5 を回帰テストにし、変異（その 1 行を戻す）で落ちることを確かめる。
  ほかにキャッシュから導かれる欄（`has_cache` 以外）がないかも列挙して、ADR note (c) を直す。

### m1（Minor）: wasm のガードテストに抜け道がある
- 根拠: `no_instant_now_in_the_library_path` が調べるのは `workbook.rs` の、
  リテラル `Instant::now()` だけである。しかも直前 2 行のどこかに `#[cfg(test)]` があれば通す。
  そのため次の 3 つを見逃す。
  - 関数内の `#[cfg(test)] let …;` の直後に置いた `Instant::now()`
  - `unwrap_or_else(Instant::now)` のように関数として渡す書き方
  - 他ファイルでの呼び出し
  現 head のライブラリ経路には、`Instant::now` の呼び出しが無いことを grep で確認した
  （`edit.rs`、`journal/replay.rs`、`journal/read_range.rs` の呼び出しはテストモジュール内）。
  CI の XLSX Node ジョブも緑。なお、`Workbook::new()` の `SystemTime::now()` は main からあるもので、この PR の範囲外。
- 修正案: 判定を「その行が属する item が `#[cfg(test)]`」に近づける。あるいは
  `phase` タイマーをモジュールごと `#[cfg(test)]` に入れ、ガードをクレート全体の grep（`src/**` からテストモジュールを除く）にする。

### n1（nit）: ADR note (e) と `verify_narrow` の比較対象
`verify_narrow` は sst キャッシュを `kept_sst` のときだけ比べる。これは PR 本文のとおりで問題ない。ただ ADR note (e) の列挙には calcChain と sst が無く、PR 本文と揃っていない。

## 確認したこと（問題なし）
- **手で解いたマージ 0547e57b**: `git show --remerge-diff` で確認した。
  - `commit()` と chart-sheet 経路は、#574 の `style_removal`、`keep_effective(styles)`、`refs_to_lower()` を取り込み、
    `narrow` と `touched` も保っている。
  - `let change = change.stage(..)?` は、`touched` を持つ `Change` を `rebuild_keeping_narrow` に渡している。
  - ADR note は (4) → (5) の順で、本文は落ちていない。
- **プローブ（VERIFY 無効、`fresh_diff`）**:
  - 先頭シートを hidden にして move した後、先頭への add、hidden の前を越える move、`'` を含む名前への rename、
    それぞれの後で一致した。
  - その後の follow-up（rename 先を参照する `set_formula`、`add_table` の名前衝突による拒否、
    数値の書き込み、2 回目の move、`insert_rows`）では、live と「開き直し + 同じ操作」のバイト列が一致した。
  - shared 数式の master への上書き（handoff）の後に add、move、rename を行っても一致した。
- このラウンドで回したもの（release、`--all-features`、既定の件数）は、すべて pass した。
  - oracle 12（既定 = Rebase で、shadow と新しく開き直したものを比べる oracle 13 の検査を含む）を、
    構造 op あり／なし、Reopen あり／なしで回した。
  - `oracle1_with_{structural_ops,chart_sheets,structural_chart_sheets,iso_writes}`
  - `journal::tests::narrow` 全件。4 つの変異テストと `the_built_in_comparison_sees_a_mutant` を含む。
  - `no_instant_now_in_the_library_path`
  - CI では XLSX Node ジョブ（wasm）が緑。Rust ジョブはレビュー時点で pending だった。
- **ほかの open PR との干渉**: #276（copy-worksheet）は `sheet_ops` に触る古い PR で、マージ時に `Change` のフィールドの扱いだけ注意すればよい。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）

# PR #613 レビュー（Opus, round 1）

対象: perf/xlsx-journal-open @ cff852fe263e45016b5758dcc39a7c2a6e37dacf

## 結論（先に）
`Workbook::base_counts` は、旧 `base_style_counts` + `base_sst_counts` と同じ値・同じ最初のエラーを返す。
`t="s"` の件数は同じ関数（`registry::scan_sheet`）を同じバイトに対して実行した結果で、保持されずその場で消費されるため古くなる経路も無い。
Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- **値の一致**: 対象シートは `census_sheet_parts`（Worksheet / MacroSheet / DialogSheet、chartsheet は除外）で旧来と同じ。
  `SharedCounts` は `base_counts` の中だけで生きる局所値なので、activation 後の part 変更・rebase 後に古い件数が使われることはない。
  memo なし（`activate_counting(self, None)`）なので memo/delta の entry は無く、全 census シートが `scan_sheet` を通る。
  content type が XML でない census シートと、`part_names` と綴りの違う part 名は第 2 ループで `p` をキーに入るので、キーの不一致は起きない。
  同じ part を指す 2 枚のシートは旧来どおり 2 回加算される。prefix・名前空間・`t` の trim・`<is>`・shared formula は同じ `scan_sheet` なので差は出ない。
- **バイトの出所**: activation が clean tree の `source()` を読むとき、`source` は BOM を含む元のバイト列そのもの（`checked_source` は BOM を残したまま `&str` にする）で、
  UTF-16 は parse の段階で拒否される。`max_part_bytes` は source の経路でも確認されている。`read_part` には累積の予算が無いので、
  省いた再 inflate だけが失敗する入力は無い。
- **エラーの順序**: poisoned → activation（part ids → census シートの順）→ `base_style_counts` の残り → sst の rels → sst part、で旧来と同じ。
  registry が既に active のときは `shared = None` で旧来の全走査になる。sst part が無いときはシートを読む前に `None` を返す（旧来と同じ）。
  open は出力を作らない。save の reopen 経路のエラーは旧来と同じ関数・同じ順序から出る。
- **可視性**: `base_counts`・`activate_counting`・`SharedCounts` はすべて `pub(crate)`。公開 API の変更は無い。
- **時計**: 追加された `tick()`/`prof()` は非 test で `Tick` の空構造体と no-op。ライブラリに `Instant::now`/`SystemTime::now` は増えていない（diff を grep）。
- **他 PR との干渉**: 同じファイルに触る open PR は無い。`git merge-tree` で main と衝突なし。
- **手元で回したもの**（clone、`tools/heavy.sh` 経由）: `cargo test -p ooxml-xlsx --all-features` 全通過（lib 1214 passed）、
  `cargo clippy -p ooxml-xlsx --all-targets --all-features -- -D warnings` 警告なし。
- **手書き変異**（どちらもコミットしていない）:
  - activation が記録する件数を `scan.shared + 1` にする → `VERIFY_OPEN_COUNTS` の assert（strings.rs:348）で `journal::tests::commit` の約 20 件と `open_counts` が落ちた。
  - `sst_counts_with` で共有の件数が無いシートを `0` にする（再走査を省く）→ 同じ assert と `registry::strings::compact_tests` が落ちた。
- **プローブ**: Reopen ポリシーの save の前後だけで `SHARED_HITS` を測ると 3（census シート 3 枚分）。reopen した shadow も共有の件数を使っている。

## Findings
### m1（Minor）: Reopen の save で共有の件数が使われたことをテストが確かめていない
- 根拠: `journal_sessions_take_the_counts_from_the_style_scan` は `hits` を `Journal::open` の前に取るので、`SHARED_HITS.get() > hits` は最初の open だけで成り立つ。
  reopen 経路を旧来の 2 呼び出しに戻しても（値は同じなので）このテストは通る。挙動は上のプローブで正しいと確認した。
- 修正案: Reopen の save の直前に `hits` を取り直し、save の後に census シートの枚数分増えたことを assert する。

### n1（nit）: `base_counts` が `styles()` の前段（`check_poisoned` + activation）を複製している
- 根拠: `registry/strings.rs` の `base_counts`。`styles()` に前処理が増えたとき食い違う。コメントで意図は書かれている。
- 修正案: 現状のままでよい。`styles()` を変えるときに合わせる旨をコメントに残すか、activation を引数に取る小さな共通関数にする。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

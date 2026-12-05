# PR #522 レビュー（Opus, round 1）

対象: perf/xlsx-journal-range-write-linear @ f95197e39072e9961884011ab9fb60c5282b8061

## 結論（先に）
列範囲キャッシュ（`SheetIndex::columns`）が古くなる経路は見つからなかった。`SheetIndex` の `rows`/`cells` を変えるのは
`build`・`sheet_data_created`・`row_inserted`・`row_removed`・`cell_inserted`・`cell_removed` だけで、
前者 4 つ（build は新規）と削除 2 つはキャッシュを捨て、`cell_inserted` だけが広げる。キャッシュ命中時に毎回
フルパスと突き合わせるプローブを入れて `ooxml-xlsx` の lib テスト全体（oracle-1・range_writes・snapshot 復元・R2 を含む）を
回し、不一致も「キャッシュは Ok だがフルパスは Err」も 0 件。Journal 側の HashSet/HashMap 化も順序と「最後の項目が勝つ」意味を保っている。
converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと

### 列範囲キャッシュの鮮度
- index の変更経路を全数確認（`grep` で `SheetIndex::build`・`indexes.insert/clear/get_mut`・`&mut self.rows`・
  `remove_element_at`/`insert_element_at`/`insert_at::<sml::{Row,Cell}>`/`remove_at`）:
  - セル挿入: `WriteEffect::update`（worksheet.rs）、snapshot 復元（snapshot.rs の行あり/行なしの挿入）→ `cell_inserted` で拡張。
  - セル削除: `prune_empty_cells`、snapshot 復元（無かったセルの除去・セッション行の除去）→ `cell_removed`/`row_removed` で破棄。
  - 行挿入（layout.rs の行プロパティ、write_cell）→ `row_inserted`。空行なので列範囲は不変で正しい。
  - 構造操作（`shifted_sheet`）・apply 途中失敗・`rebuild` → `SheetIndex::build` か `indexes.clear()` で新規（キャッシュ無し）。
  - `canonical.rs` の `canonicalize_at` は同じ位置での置き換え（挿入→旧ノード削除）で、セル集合は不変。
  - `Workbook` の clone（journal の shadow/truncate）は OnceLock ごと複製され、データと整合したまま。
  - `extent_index` の `Cow::Owned` と `plan_writes` の `staged_index` は毎回 `build` した新規 index。
- 行の `alternate` や `cells: Err` は `build` でしか設定されない。キャッシュがあるのは全行が読めたときだけなので、
  キャッシュ命中で行単位の拒否を飛ばしても旧来のエラー（最初に読めない行）と変わらない。シート単位の拒否（`alternate`・
  wrapped grid・`rows: Err`）は命中前に `target_rows` で毎回確認される。
- 行内のセルは `row_cells` が厳密な昇順を保証する（逆順は `CellsOutOfOrder`）ので、先頭と末尾で列範囲が決まる。
- プローブ: `stored_columns` のキャッシュ命中時に全セル走査と `assert_eq!`、および走査が Err なら panic。
  `cargo test -p ooxml-xlsx --all-features --lib --release`: 988 passed / 0 failed / 26 ignored、プローブ発火 0。
  linear テストが通る（パス数 ≤ 4）ので命中は実際に起きている。
- `sheet_data_created` のリセットは、sheetData が無かった（＝セル無し）状態からなので保持しても結果は同じ。テストが無いが無害。

### Journal 側
- `accept_decided` / エコーパス / 2 つ目の `fresh` 走査: `fresh_keys`/`echoed_keys` への挿入は `push` と同時のみ。
  `fresh.clear()` の直後は必ず `break` するので、集合を消し忘れても観測されない。
- `keys_of`: `last_of` は後勝ちの `insert`（旧 `rfind` と同じ）、`seen` は最初の出現順（旧 `Vec::contains` と同じ）。
  `RowId`/`ColId`/`Key`/`CellKey` はすべて `#[derive(PartialEq, Eq, Hash)]` で、手書きの等価は無い。

### 他の open PR
- #507、#491 とも `git merge-tree` で文字上の衝突なし。#491 の snapshot.rs/worksheet.rs の変更は index を読むだけ（変更しない）。

### 数値
- PR 本文の bench（Journal 40k/10k 比 19x → 4.9x、sequential は 4.1x のまま）は、セルごとのフルパスが消えたことと整合する。
  bench はレビュー中には回していない。

## Findings
Blocker/Major/Minor なし。

### n1（nit）: `journal/tests/mod.rs` の `mod linear;` が `r2` と `range_writes` の間にあり、並びが崩れている
- 修正案: 並べ替える（任意）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

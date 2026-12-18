# PR #624 レビュー（Opus, round 1）

対象: impl/chunked-deflate-d1 @ 91036792dfb59f8b99169fc3f579280c954b1980

## 結論（先に）

書き出しの中身（full flush、`03 00`、CRC の結合、ヘッダ、Stored、size guard、区切り関数の登録）は ADR-0030 §1・§2 のとおりで、
実際の出力をプローブしても壊れたところは見つからなかった。readers の CI ジョブ（LibreOffice・SheetJS・ExcelJS・zipfile・openpyxl、100,000 行）も緑。
ただし `ooxml-core` に直接依存を足したのに `bindings/python/Cargo.lock` を更新しておらず、CI の `python` ジョブ（ubuntu・windows）が
`--locked` で落ちている（M1）。完了の定義を満たさないので **converged: no**。修正は lock の 2 行で、再レビューはその差分と CI を見るだけでよい。

## 前ラウンドの解消状況

PR の round 1 なので前ラウンドは無い。ADR-0030 round 1・2 の指摘（M1 呼び方の規則、round 2 m1 容量 0、m4 ヘッダのチャンク、
m5 1 MiB の下限、m6 登録経路、n1 走査の細部）は、どれも実装とテストに入っていることを確かめた（下の「確かめたこと」）。

## Findings

### M1（Major）: `bindings/python/Cargo.lock` が古く、CI の Python binding ジョブが落ちる

- 根拠: CI の `Python binding (ubuntu-latest)`（job 154971800654）と `(windows-latest)` が
  `error: cannot update the lock file .../bindings/python/Cargo.lock because --locked was passed` で失敗している。
  `ooxml-core` の依存に `flate2` と `crc32fast` が増えたが、binding の lock の `ooxml-core` の `dependencies` に入っていない。
  手元で `bindings/python` に `cargo metadata --offline` をかけると、差分は次の 2 行だけ（新しい crate は増えない）:
  ```
   name = "ooxml-core"
   dependencies = [
  + "crc32fast",
  + "flate2",
  ```
  `origin/main` では同じ確認が通るので、この PR が壊している。AGENTS.md の完了の定義（binding の依存クレートに触れた PR は `python` ジョブも緑）を満たさない。
  （`fuzz/Cargo.lock` も `--locked` で通らないが、これは `main` でも同じで、この PR の問題ではない。）
- 修正案: `bindings/python` で `cargo metadata --offline --format-version 1 > /dev/null`（または `cargo update -p ooxml-core --offline`）を実行し、上の 2 行だけの lock の差分をコミットする。PR 本文の「CI に任せたもの」に python ジョブの結果を書き直す。

### m1（Minor）: 「区切りが 2 つ以上」の条件を外す変異が生き残る

- 根拠: `chunked.rs` `chunk_ranges` の `if starts.len() < 2 {` を `< 1` にすると、1 MiB 以上で区切りが 1 つも無い part（ヘッダだけ）が
  1 チャンクの区切り deflate（full flush + `03 00`）で書かれ、§2「at least two chunks」に反して今と違うバイトになる。
  この変異で `cargo test -p ooxml-core --lib chunked` は 10 件すべて通る。xlsx 側の `the_scan_counts_only_row_numbers_of_a_u32_above_zero`
  は `boundaries` の戻り値しか見ず、`<x:row` だけの 1 MiB 以上のシートを書き出すテストが無い。
- 修正案: core に「登録済みで 1 MiB 以上だが関数がヘッダしか返さない part は、未登録の `to_bytes` と byte-identical」を足す（または xlsx で `<x:row` のシートで同じことを確かめる）。変異の表にも足す。

### m2（Minor）: size guard の境界のすぐ下で `expect` が panic する

- 根拠: `write_fresh` は `stream.len() < u32::MAX` を確かめるが、`one_entry_zip` の
  `u32::try_from(out.len()).expect("below ZIP32_LIMIT plus a header")` は、ローカルヘッダ 30 バイト + 名前 + stream の長さを u32 に入れる。
  `u32::MAX - 30 - name.len() <= stream.len() < u32::MAX` のとき、旧来の書き方に回らず panic する（`Err` ではなく panic）。
  ほぼ 4 GiB の圧縮しにくいシートでしか起きず、実用上は届かない。
- 修正案: guard を「`stream.len() + 30 + name.len()` が `ZIP32_LIMIT` 未満」にする（中央ディレクトリの分は offset に入らないので不要）。
  `the_size_guard_writes_the_old_way` の圧縮後側の境界をこの値に合わせる。

### n1（nit）: zip の `time` feature が有効なビルドではヘッダの時刻が他のエントリとずれる

- 根拠: zip 9.10 の既定 feature には `time` があり、組み込み側が `zip = "9"` を既定のまま依存すると feature の統合で
  `start_file` は現在時刻を書く（`DateTime::default_for_write`）。区切りのエントリは 1980-01-01 のまま。
  ADR-0001 はコンテナのフィールドを保証の外に置いており、post-acceptance note にも「in this build (zip without its `time` feature)」と書いてあるので、
  挙動の問題ではない。テスト (7) はそのビルドでは落ちる。
- 修正案: 不要。気になるなら note に「`time` が有効なビルドでは時刻だけ異なる」と 1 文足す。

## 確かめたこと

1. **出力の正しさ**（プローブ: `--example chunked_sheet` 20,000 行の出力を `python3 -I` で解析）
   - チャンクのエントリ: ローカルヘッダと中央ディレクトリの version・flags・method・時刻・日付・CRC・サイズが一致、bit 3（data descriptor）なし、extra なし。
     base（1 本のストリーム）の同じエントリと、CRC・サイズ以外のフィールドが同じ（made by 0x0314、外部属性 `0o100644 << 16`）。
   - raw inflate が `eof` で終わり余りなし、末尾は `00 00 ff ff 03 00`、`crc32(inflate) == CRC`、長さも一致。
   - `raw_copy_file` 経由でもフィールドがそのまま残ることは、core の `a_chunked_entry_has_the_header_fields_of_start_file`（ASCII 名・非 ASCII 名、bit 11）が出力側で比べている。
   - zip64: 1 エントリ zip は zip64 を書かず、テキスト・圧縮後とも `u32::MAX` 以上は旧来の書き方（m2 の隙間を除く）。出力全体のオフセットが 4 GiB を超えたときの zip64 は `raw_copy_file` 側の既存の処理。
   - Stored: `write_fresh` は `method == Deflated` のときだけ区切る。`a_stored_sheet_stays_stored` は未登録の出力とバイト一致まで見ている。
   - 区切りの位置: 正規表現は `<row r="([0-9]+)"` の literal で、切る位置は常に `<` の位置（UTF-8 の境界）。`<rowBreaks` は一致しない。
     属性値・テキストの `<` はシリアライザが `&lt;` にするので、偽の一致はコメントか CDATA の中だけで、その場合も切る位置がずれるだけ（どこで切っても DEFLATE は正しい）。
2. **決定性**: `deflate_chunk` は毎回新しい圧縮器で `compress_vec` を 1 回だけ呼び、全入力の消費と 6 バイトより多い空きを確かめてから採用する（§1）。
   出力が `avail_out == 0` に一度も達していないので、結果はバッファに依らない。テスト (5) は容量 0・ちょうど・1 MiB と、中身の入った 3 MiB の scratch で同じバイトを確かめている（レベル 1 の 0x90 以上も）。
   wasm とネイティブの一致は PR 本文の手元の確認だけで CI には無いが、ADR はそれを求めていない。
3. **登録漏れ**: `grep` で xlsx が `Package` を作る経路を見直した。テスト以外の生成は `Workbook::open`/`from_bytes`/`from_bytes_allow_empty`/`from_package`/`new_at`/`new_empty_at`
   で、すべて `load_package` を通る。`fork` は `Package::fork` が登録を複製し、rebase はその場で `Package` を変えるので残る。
   `rebase.rs:435` は読むだけ、wasm の `Package::from_bytes`（XLSB）も読むだけ。`ooxml-xlsx-wasm` と binding は `Workbook` の構築経由。
   docx/pptx は登録しないので `write_fresh` は `boundaries = None` で `start_file` を同じ options で呼ぶ（以前と同じバイト。python-pptx・python-docx の CI も緑）。
   open の PR #623（ADR-0029 R1）の `rebuild_from_package` も `Workbook::from_package` を通るので、マージ順に関係なく登録される。
4. **Err ⇒ byte-identical**: 新しい `Err` は 1 エントリ zip の読み直し（`ZipArchive::new`・`by_index_raw`）だけで、自分が書いたバイトなので実際には起きない。
   size guard は書き出し前に決まる。既存テストの期待値の変更なし（diff で確認）。`to_bytes_unchunked` は `chunk = false` で旧来の `start_file` と同じ options。
5. **変異**: PR の 8 つはどれも §6 D1 の変異そのもので、それぞれ別のテストで落ちる（`chunked_mutants_are_killed` ほか 3 本が毎回確かめている）。
   自分で試した 4 つ:
   | 変異 | 結果 |
   |---|---|
   | `Package::fork` が登録を複製しない | 落ちる（`every_xlsx_package_splits_a_large_sheet` の `Workbook::fork`） |
   | `to_bytes_rebasable` に区切り関数を渡さない | 落ちる（`to_bytes_rebasable_writes_the_bytes_of_to_bytes`） |
   | `write_with_compression` の `.filter(\|_\| chunk)` を外す（`to_bytes_unchunked` が区切る） | 落ちる（`the_export_paths_are_not_chunked`） |
   | `chunk_ranges` の `starts.len() < 2` を `< 1` に | **生き残る**（m1） |
6. **CI ジョブ `xlsx-chunked-readers`**: npm は `--ignore-scripts --no-package-lock` で `xlsx@0.18.5`・`exceljs@4.4.0`、pip は `openpyxl==3.1.5`。
   トップレベルは固定、推移的な依存は固定されていない（lock・hash なし）が、既存の `tables.py` ジョブや TypeScript ジョブと同じ水準で、読むのは自分で生成したファイルだけ。
   秘密を使わず、`permissions` も既定のまま。結果: 100,000 行（テキスト 32.9 MB、+0.43%）を SheetJS・ExcelJS・zipfile（`testzip`）・openpyxl・LibreOffice CSV がすべて一致で読んだ。
7. **CI の状態（このレビューの時点）**: readers・libreoffice・python-pptx・python-docx・openpyxl・Node・browser は緑、Python binding 2 本は赤（M1）、
   `test, clippy, codegen --check` は実行中。

## Open question への判断

1. **`#[doc(hidden)] Package::to_bytes_unchunked`**: このままでよい。ADR-0030 §2 は「the string-storage and style exports」を
   「written exactly as today」の一覧に明示的に入れ、Consequences も「Unchanged: ... every export path」と書いている。
   「明示的に圧縮し直す経路だけ」という読みは ADR の文言に無い。`ooxml-xlsx` は別 crate なので `pub(crate)` にはできず、
   `set_chunk_boundaries` と同じく `#[doc(hidden)]` の公開が最小の形。post-acceptance note にも記録済み。
   エクスポートを区切りの対象にしたくなったら、ADR の改訂として owner に聞く（D2 の並列化の恩恵を受けたいときなど）。
2. wasm の初回保存 +2〜4%: ADR S4（256 KiB チャンクで +6%）の範囲内で、§3 も「Wasm's first save costs what it costs today」の程度として許している。問題にしない。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）

M1 を直したら、round 2 は lock の差分と CI（とくに Python binding 2 本と `test, clippy, codegen --check`）を確かめるだけでよい。m1・m2 は同じ修正で入れてもよいし、follow-up でもよい。

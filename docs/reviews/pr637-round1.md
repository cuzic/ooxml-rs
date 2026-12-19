# PR #637 レビュー（Opus, round 1）

対象: impl/chunked-deflate-d4 @ 91b704a3fac4426d3acf0a0c7e89439d2c69db49

## 結論（先に）

レベル 6 の出力は全経路で D3 と同じバイトになる。レベル 0〜9 の出力は zip として正しく、CRC も合う。
表はレベルを記録し、同じレベルでしか使い回さない。Journal の設定は replay、`truncate`、full rebuild の後も保たれる。
範囲外のレベルは拒否され、出力は変わらない。Blocker と Major は無い。**converged: yes**。
Minor 2 件はテストの穴（size guard でのレベル 0→1、`fork` がレベルを写すこと、レベル 0 の capacity 非依存）で、follow-up でよい。
ただし #635 のマージ後、`xml/mutant.rs` が main と衝突している（両側が enum の末尾に足しただけ）。
CI が回るように、マージ前に main の取り込みが要る（Codex に渡す）。

## 前ラウンドの解消状況

初回のため無し。PR #632 round 1 の「レベル検査に殺すテストが無い」（確かめたことの 4）は、`ChunkReuseAnyLevel` と
`a_table_is_reused_only_at_its_level` で解消した。手書きの変異 A（下）でも確かめた。

## 確かめたこと（重点 1〜6）

1. **レベル 6 のバイト**: `write_fresh` の条件は書き換わったが、レベル 6 では前と同じ分岐をたどる。
   - chunk に分ける part は前と同じ: `boundaries` → `chunk_cuts`。`whole` は false で、`reusable(…, 6)` を呼ぶ。
   - 分けない part は前と同じ: `or_else` が `None` を返し、`start_file(…, compression_level(None))` に落ちる。
   - size guard を超えた part は前と同じ: `level != LEVEL` が偽なので `None`。
   - `ChunkTable::new` が記録するレベルは 6、`moved` はレベルを保つ。
   - `fork` と `from_bytes_with` は 6 で始める。`to_bytes_rebasable` の decline 経路（`self.to_bytes()`）も同じ writer を通る。
   - Journal は 6 を shadow に設定するだけなので、replay と full rebuild の後も同じ。
   - 明示的な export 経路（`to_bytes_with_compression`、`to_bytes_with_deflate_level`、`to_bytes_unchunked`）は `requested` か
     `chunk=false` の側を通る。そこでは `self.deflate_level` を読まない（ただし `to_bytes_unchunked` の `write_fresh` には
     レベルが渡る。xlsx の export 経路は `fork` した Workbook の package を使い、そのレベルは常に 6）。
2. **レベル 0〜9 の zip**: プローブ（コミットしない）で、core の package を、登録あり／なし × Deflated／Stored × 0〜9 の
   40 通り書き出した。Journal の出力も、レベル 0 と 1 で書き出した。それらを `python3 -I` の `zipfile.testzip()`、`unzip -t`、`bsdtar` で読んだ。
   - すべて CRC が合った。method は、Deflated の part が 8、Stored の part が 0 のまま（レベル 0 でも Stored に化けない）。
   - flag bits は 0（data descriptor なし、CRC とサイズはローカルヘッダにある）。
   - zip 9.10 の `start_file` も、圧縮オプションのビット（bit 1–2）を立てない。したがって、`one_entry_zip` のヘッダは、
     どのレベルでも `start_file` の出力と同じ形になる。
   - レベル 0 の stream は、method 8 の中に stored block が並ぶだけの標準的な DEFLATE で、D1 で reader を確かめた
     full flush + `03 00` の形と同じ。
   - 空の part も確かめた: 6 以外では `00 00 00 ff ff 03 00` になり、読める。
   - `start_file` がレベル 0 を拒否するので、小さい part を 1 chunk の writer に通す判断は正しい（zip 9.10 の
     `deflate_compression_level_range` は `Compression::fast()` から）。
   - Excel／LibreOffice での確認は、6 以外のレベルでは無い（CI の libreoffice ジョブは既定レベルの出力だけを開く）。
     形は D1 で確かめたものと同じなので、ブロックはしない。
3. **使い回し表とレベル**:
   - `reusable` は、レベルが違えば全部 `None` を返す。
   - 新しい表は、書いたときの `self.deflate_level` を記録する。`Keep` の part の表は `moved` で元のレベルを保つ。
     したがって、レベル 3 の保存で raw copy した sheet の表は 6 のまま残り、次のレベル 3 の保存では使われない
     （reopen と同じく、全部 deflate する）。
   - `whole` の part は表を作らない（`reuse.filter(!whole)` は等価な守り。変異 D）。
   - `fork` はレベルを写す。rebase と replay では、Journal が保存の直前に毎回設定し直すので、古いレベルが残る経路は無い。
4. **Journal の設定と拒否**: プローブ（コミットしない）で、`force_full` の下でレベル 3→3→0→6→9→9 と変えながら保存した。
   どの保存も、前の出力の reopen に同じ編集を同じレベルで加えたものとバイト単位で一致した。
   公開 API の `set_deflate_level(1)` → 編集 → `truncate` → 別の編集 → `to_bytes` は、`truncate` しない同じ編集のレベル 1
   の出力と一致し、レベル 6 とは異なった（`truncate` はレベルを保つ）。範囲外（10、255）の拒否は `Err(InvalidArgument)` で、
   次の保存は呼び出しなしの保存とバイト単位で同一（PR のテスト）。
5. **Open questions への意見**:
   - Q1（Python／wasm）: wasm crate には Journal が無いので、出す先が無い。Python の `Workbook` は Journal のセッションなので、
     出すのは小さい。ただし公開面の形（setter か、`save` の引数か）は、ユニット P（ADR-0031 Q2 (B)）の Journal の
     公開メソッドと一緒に決めるのがよい。この PR では出さないことに賛成。owner への質問は「ユニット P に含めるか」の 1 つにまとめる。
   - Q2（6 以外の小さい part の約 7 バイト）: 今の形に賛成。6 以外は 1 本の writer に揃うので、出力が zip crate の
     ストリーム実装に依存しない。part 1 つにつき 7 バイト（`00 00 00 ff ff` と `03 00` の差）で、xlsx 全体でも 100 バイト台。
     レベル 0 だけを分ける案は、分岐が 1 つ増えるわりに得るものが小さい。
6. **計測の読み方**: ADR の基準（入口だけ、8 workers、レベル 3 ≤ 25 ms）の判定には、3 回それぞれの中央値の中央値を使う。
   それは 22.7 ms で、満たしている。外れた 1 回（26.8 ms）では、同じ回のレベル 6 も 7% 遅く、負荷平均も 10 と最も高い。
   ホスト側の揺れと読むのが妥当である。余裕は約 10% で、厚くはない。保存全体（`to_bytes`、レベル 3 で 73 ms）では、deflate の外の約 50 ms
   （#632 n2）が支配的になる。レベルを下げて得られるのは保存全体の約半分まで、という点は note にある通り。
   この PR では再計測していない（手元の負荷は 5〜12 で揺れていた）。

## Findings

### m1（Minor）: 文書にある 2 つの規則に、殺すテストが無い
- 根拠: 手書き変異 B（size guard を超えた分で `level.max(1)` を `level` にする）と C（`fork` が `deflate_level` を写さず 6 にする）は、
  `cargo test -p ooxml-core --all-features --lib package::` の PR 側のテストをすべて通った（プローブだけが落ちた）。
  B が残ると、6 以外の size guard 経路は `start_file` の拒否で `Err` になる。xlsx の実害は 4 GiB 近い part だけだが、
  note は「level 0 is written at 1 there」と挙動として書いている。C は今のところ xlsx から見えない
  （Journal が保存の直前に設定し直すため）。しかし note は「copied by `fork`」と書いている。
- 修正案: `the_size_guard_writes_the_old_way` を 0〜9 で回す（`limit` を小さくし、chunk 境界あり／なしの両方で読み戻す）。
  `every_level_…` か `a_refused_level_…` に、`pkg.fork().to_bytes() == pkg.to_bytes()`（レベル 1）を 1 行足す。

### m2（Minor）: レベル 0 の「capacity に依存しない」がテストされていない
- 根拠: `a_chunk_is_the_same_for_every_initial_capacity` が見るのは、レベル 6 と 1 だけである。レベル 0 の zlib は
  `deflate_stored` を通り、block の長さを `avail_out` で切る。§1 の「出力が capacity に依存しない」は、そこでは別の理由で
  成り立つ（成功した呼び出しでは `avail_out` が制約にならない）。プローブで確かめた: レベル 0、1、3、9、20,000 行の本文、
  capacity は 0、exact、1 MiB、8 MiB、bound×3、16 MiB の汚れた scratch。すべて同じバイトだった。D4 でレベル 0 が公開されたので、
  回帰テストに入れておく価値がある。
- 修正案: 同じテストの `(chunk, level)` に `(&body, 0)` と `(&bin, 0)` を足す（`bin` は 64 KiB を超えるので、stored block が複数になる）。

### n1（nit）: 6 以外では、chunk に分けない大きい part も、メモリ上で丸ごと 2 回持つ
- 根拠: 6 以外では、分けない part（例: 大きな `sharedStrings.xml`）も `deflate_chunks` の stream と `one_entry_zip` の
  コピーを経て `raw_copy_file` される。前は `start_file` に流し込んでいた。レベル 0 では圧縮後 ≈ 本文なので、ピークに本文約 2 つ分が乗る。
  D1 で chunk に分ける part はすでに同じ形なので、新しい種類の問題ではない。
- 修正案: note の「Level 0 and non-chunked parts」に 1 文足す。

## 手書き変異（PR と別。コミットしない）

`cargo test -p ooxml-core --all-features --lib package::`（基準は 53 passed、うちプローブ 3）:

| 変異 | 結果 |
|---|---|
| A: `chunk_tables` で表に `self.deflate_level` ではなく `LEVEL` を記録する | **killed**（`a_table_is_reused_only_at_its_level`） |
| B: size guard を超えた分で、レベル 0 を 1 に上げない | survived（PR のテスト）。プローブ `probe_size_guard_levels` が落ちる（m1） |
| C: `fork` がレベルを写さない | survived（PR のテスト）。プローブ `probe_write_files` の fork の assert が落ちる（m1） |
| D: `whole` の part にも表を照合させる（`reuse.filter(!whole)` を外す） | survived（等価。Header の chunk が本文全体と一致したときだけ使い回し、そのバイトは deflate したものと同じ） |

## 他の open PR との干渉

open は #497、#196 だけで、どちらもこの PR のファイルに触れない。#635（03:55 にマージ）の後、main との 3-way merge は
`crates/ooxml-core/src/xml/mutant.rs` で衝突する。両側が `Mutant` enum の末尾に variant を足しただけなので、両方残せばよい。
`package.rs`、`rebase.rs`、`journal/*` は自動マージでき、マージ後の `Package` のリテラル（`fork`、`from_bytes_with`）にも
`deflate_level` が入っている。

## CI（読んだだけ）

91b704a3 で、test/clippy/codegen（Rust 1.99）はまだ実行中だった。ほかのジョブ（libreoffice、chunked readers、python-pptx、
python binding ×2、node、browser、openpyxl、python-docx）はすべて success。ただし main と衝突しているので、取り込み後の
head で全部緑になってからマージする。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

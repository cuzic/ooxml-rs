# PR #632 レビュー（Opus, round 1）

対象: impl/chunked-deflate-d3 @ c5610ef437b8db8d5abd9485cce0ffc3ce82a1b0

## 結論（先に）

圧縮済み chunk の使い回しは、どの経路でも「表のソースとのバイト比較」と「レベル一致」を通ったときだけ起きる。
使い回した chunk は、使い回さなかったときと同じバイトになる。表の寿命（rebase の失敗のない末尾でだけ設定され、拒否・失敗では何も入らない）、
保持された part の表の移し替え、registry plan・削除と再追加・`from_package`・D2 の並列も確かめた。
#629 との衝突解消も正しい。Blocker と Major は無い。**converged: yes**。
Minor 3 件（閾値の検査が無い、R2 後の文書が古い、`release_part` が表のソースを手放さない）は follow-up でよい。

## 前ラウンドの解消状況

初回のため無し。ADR-0030 round 2 の m3（`ptr_eq` は絞り込みにすぎない、変異の差し替え）と n2（`PartPlan::Tree` だけが表を作る）は
実装と変異 `ChunkReuseAnySource` に反映済み（`chunked.rs` `consulted`、`rebase.rs` `chunk_tables`）。

## 確かめたこと（重点 1〜5）

1. **出力の正しさ**
   - `reusable` は新しい chunk を、**表のソース**の同じ key の範囲とバイト単位で比べる（`source.get(old.text)`）。
     圧縮バイトは `base[data + old.deflated]` から取る。D1 の chunk はそれぞれ、辞書なし・新しい compressor・full flush で
     独立に圧縮されている。したがって、テキストとレベルが同じなら、位置や前後の chunk が違っても同じバイトになる。CRC は
     `new_with_initial_len(crc, len)` と `combine` で正しく合成される。
   - 表は `to_bytes_rebasable` の出力 `Arc` と、新しい archive の entry i の `data_start` から作る。出力の entry 順は
     `self.parts` の順と一致し、`rebase_after_save` も `index = i` にする。表は `rebase.parts.len() == self.parts.len()` を
     確認した後、失敗しない末尾で全 part に入る。`ChunkTablesBeforeCheck` の変異は殺される。
   - `Fresh::Tree(out)` の `out` は `serialize_for_rebase` の `new` と同じ `Arc` で、`apply_rebase` はそれを木のソースにする。
     clean で detached の part は `recs` が空なのでソースを替えないが、そのときは `out` も元のソースと同じ `Arc` である。どちらの場合も `ptr_eq` が成り立つ。
   - `Keep` の表は、`ptr_eq` が成り立つときだけ新しい出力と新しい `data_start` に移る。raw copy は圧縮データをそのまま運ぶので、
     chunk の相対位置は変わらない。archive は rebase でしか替わらないので、`Keep` の part の entry は表が記述した entry と同じである。
   - 区切りのずれ: ヘッダの長さが変わると後ろの chunk の位置がすべてずれる（core テストの "the header only"）。
     その場合も、後ろの chunk は key で照合して使い回される。変異 A（下）でそれを確かめた。
   - `set_part`／`reset_part`／registry plan の `staged`／削除と再追加／`fork`／replay と `recover`（新しい shadow で、表は無い）／
     `from_package`（表を保つ）では、新しい `Arc` か detached によって照合が外れる。外れなくても、比較で守られる。
   - D2 の並列: 使い回さない chunk（`todo`）だけを workers に渡し、`deflated.next()` を index の順に消費する。
     `reused_chunks_give_the_bytes_of_deflating_them` が 1、2、8 workers で検証している。
2. **衝突解消**（`git show --remerge-diff c5610ef4`）: `rebase_of` の末尾で、#629 の `too_large` の分岐と `tables: Vec::new()` の
   両方を残している。正しい。`a_failed_or_declined_rebase_installs_no_table` は R2 の挙動（`Err`、Base は不変、replay、
   再試行で失敗しなかった Journal と同じバイト）に沿って書き直されている。`PartTooLarge` の拒否も含む（n1 も見よ）。
3. **メモリ**: 表の `base` は rebase 後の `self.archive` と同じバイトである。archive は次の rebase まで替わらないので、追加の保持は無い。
   古い表が追加で保持するのは、木が差し替えられた後の旧ソースだけで、最大でシート 1 枚分のテキスト（100k の fixture で 38.8 MB）。
   Journal では、次の保存の rebase で落ちる。R2 で保存が `Err` になったときも、`recover` が shadow ごと捨てる。
   wasm では線形メモリが縮まないので、この分はピークに乗る。ただし保持は保存 1 回分なので、受け入れてよい。例外は m3。
4. **レベル検査に殺すテストが無い件**: `LEVEL` は定数で、表もそれを記録する。今は `self.level != level` が成り立つ入力が
   存在せず、その変異は等価である。殺すテストは ADR §6 で D4 の受け入れ条件（m3 テスト）に割り当てられている。受け入れてよい。
5. **計測**: 手元で再計測した（release、`tools/heavy.sh`、3 回の中央値）。
   - 入口だけ: 表あり 12.9 ms（98/99 を使い回し）、表なし 92.5 ms。負荷平均は前 8.63 / 11.39 / 14.51、後 9.15 / 11.37 / 14.45。
   - xlsx の `to_bytes_rebasable`: 表あり 100.9 ms、表なし 127.9 ms、出力は同じ 4,102,407 バイト。負荷平均は後 9.02 / 10.11 / 13.30。
   - PR の数値（12.3 / 88.9、102.3 / 124.1）と合う。ADR の基準（deflate の分 ≤ 50 ms、入口だけで測ることは §6 が認めている）を
     約 4 倍の余裕で満たす。32 スレッドの機械で負荷 9 前後なので、この余裕なら結論は変わらない。n2 も見よ。

## Findings

### m1（Minor）: D2 の閾値と worker 数が「deflate する chunk だけ」を数えることに、殺すテストが無い
- 根拠: 変異 C（`deflate_chunks` で `workers(text.len(), ranges.len())` と、使い回す chunk も数える）を入れても、
  `package::` の 46 テストはすべて通った。出力のバイトは変わらない（性能だけ）。しかし D3 の note と PR 本文は、これを挙動として書いている。
- 修正案: `deflate_chunks` に渡す `workers` クロージャが受け取る `(len, chunks)` を記録し、使い回しのある呼び出しで
  deflate する分だけになっていることを assert するテストを 1 つ足す。

### m2（Minor）: R2 の後で、文書の記述が古い
- 根拠: ADR-0030 の D3 note は「in the Journal both fall back to a reopen, whose package has no table」と書いている。
  #629 の後、Journal の保存は `Err` を返し、`recover` が古い Base に replay する。PR 本文の受け入れ表とマージコミットも、
  まだ `a_failed_rebase_drops_the_table`（"reopened shadow"）を挙げている。
- 修正案: note の 1 文を「保存は `Err`、`recover` の replay には表が無い」に直す。PR 本文の表のテスト名を
  `a_failed_or_declined_rebase_installs_no_table` にする。

### m3（Minor）: `release_part`（と `reset_part`）の後も、表が旧ソースを保持する
- 根拠: `release_part` の目的は、clean な木を捨ててメモリを返すことである。しかし `part.deflated` が `Arc<str>` のソース
  （シートのテキスト全体）を握ったままなので、ソースは解放されない。その表は `Raw` の part では照合されず、再パースすると
  新しい `Arc` になるので、二度と使われない。xlsx には今のところ呼び出し元が無いので、影響は公開 API の利用者だけ。
- 修正案: `release_part` と `reset_part`（と `set_part`）で `self.parts[i].deflated = None;` を 1 行ずつ足す。
  PR 本文にある「`add.rs` の経路をいくつも触る」必要は無く、`package.rs` の 3 か所で済む。ADR の note にも書く。

### n1（nit）: xlsx テストの「a failed rebase installs no table」は、core の規則ではなく replay で成り立っている
- 根拠: `RebaseFails` は core の `rebase_after_save` より前で失敗する（`ooxml-xlsx/src/rebase.rs:671`）。そのあと `recover` が
  shadow を作り直すので、`chunk_table_len == None` は必ず成り立つ。core の規則を確かめているのは
  `a_refused_rebase_installs_no_table`（`ChunkTablesBeforeCheck` を殺す）。
- 修正案: assert のメッセージを「the replayed shadow has no table」にする。

### n2（nit）: 保存全体で縮むのは 27 ms で、残りの内訳が書かれていない
- 根拠: 入口での差は約 80 ms なのに、`to_bytes_rebasable` の差は 27 ms しかない（127.9 → 100.9 ms）。
  加算で見積もると表ありは約 48 ms になるはずで、約 50 ms が説明されていない。PR は「serialization walk、regex、コピー」と
  まとめているが、測ってはいない。
- 修正案: D4 か follow-up で、`prof` か入口の外の区間を 1 つ測り、どこに残っているかを note に書く（pr630 round 1 の提案と同じ）。

## 手書き変異（PR と別。コミットしない）

`cargo test -p ooxml-core --all-features --lib package::`（基準は 46 passed）:

| 変異 | 結果 |
|---|---|
| A: `reusable` で表の chunk の範囲ではなく、新しい chunk の範囲で旧ソースと比べる | **killed**（`a_later_save_…`、`a_kept_part_…`、`a_refused_rebase_…`） |
| B: 使い回した chunk の CRC を長さ 0 で合成する | **killed**（上の 3 つと `reused_chunks_give_the_bytes_of_deflating_them`） |
| C: D2 の閾値と worker 数に、使い回す chunk も数える | survived（性能だけ。m1） |
| D: key が重なったとき、表の最初ではなく最後の chunk を使う | survived（等価。比較で守られ、使い回す数も今のテストでは変わらない） |
| E: `Keep` の表の移し替えで `ptr_eq` の絞り込みを外す | survived（等価。`Keep` の entry は表が記述した entry と同じ） |

## 他の open PR との干渉

#631、#497、#196 は、`package/{chunked,rebase}.rs`、`package.rs`、`add.rs`、`mutant.rs`、`journal/tests/chunked.rs`、ADR-0030 のどれにも触れない。

## CI（読んだだけ）

c5610ef4 で test/clippy/codegen はまだ実行中。ほかのジョブ（libreoffice、chunked readers、python-pptx、python binding、
node、browser）はすべて success。マージは test/clippy/codegen が緑になってから。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）

# PR #617 レビュー（Opus, round 1）

対象: perf/xlsx-string-write-sst @ fda981003af3d0eab061ab950bfb4cca47cf78a9

## 結論（先に）
Blocker と Major は見つからなかった。`sst_scan` を設定できるのは Journal だけ（open の `open_shadow` 直後と
reopen の swap）で、逐次の `Workbook` は `from_bytes` で常に `None`、shadow を外へ出す公開 API も無い。
shadow の original archive が変わるのは Rebase 保存と reopen だけで、どちらも保存の先頭で `take` した後に起きる。
replay の新しい shadow は `open_shadow(&self.base)` で、`self.base` を変えるのは `commit.rs:871` だけなので、
引き継いだ件数は新しい shadow の original archive を数えたものになる。
`VERIFY_SST_SCAN` はこの経路にも効いている（下の変異 X4 で lib の 30 件以上が落ちる）。
Minor が 1 つ（件数を消す責任が Workbook の rebase に無く、doc と合わない）。converged: yes。

## 前ラウンドの解消状況
（round 1 なので無し。#616 round 1 の m1 は #616 の b6b3f84a で対応済み）

## 確かめたこと

- **件数を設定する経路**: 非テストのコードで `sst_scan` に代入しているのは次の 3 か所だけ。
  - `journal/mod.rs:374`: open
  - `commit.rs:876`: reopen の swap。Rebase で済んだ経路（`Some((None, …))`）は take した `None` のまま。
  - `replay.rs:256`: 引き継ぎ

  `edit.rs:782` は、`take` したものを戻すだけ。`Workbook::clone` は、`registry/styles.rs` の `Planner`
  （`Styles` の clone）を除くと、テストからしか呼ばれない。そのため「clone を別々に編集する」経路は、
  今の非テストのコードには無い。clone は package（同じ archive）も複製するので、仮に呼ばれても件数は正しい。
- **構造操作・part の置き換え**: `shared_now` が件数をそのまま使うのは次の 2 つの場合だけ。
  - part が `Raw` のとき
  - part が clean な `Parsed` で、detached でないとき

  core は、un-detached で clean な木を original entry と同じソースのときにしか作らない
  （`package/add.rs:1997-2006`。Bytes は `Replaced` になり、dirty か original と違う木は detach される）。
  また、`detached` が外れるのは core の rebase（`package/rebase.rs:215`）だけで、これは save の中で起きる。
  行・列の挿入と削除は dirty な木になり、`edited_shared` に回る。シートの削除と追加は新しい part 名になる
  （プローブ: Sheet2 を消して追加すると `sheet3.xml`）。copy は別の名前になる。どの経路でも、
  名前が同じで中身が違う part に古い件数が当たる道は見つからなかった。
- **書き込みの連続・失敗**: 有効化の後は registry があるので、2 回目の書き込みは有効化しない。構造操作で
  registry が落ちた後の書き込みは、その時の part の状態で判定する。有効化が `Err` のときは件数を戻し、
  registry は main と同じ `?` で返る。有効化の後に書き込みが失敗した場合も、件数は変わらない。
  panic のときだけ件数が失われる（n1）。
- **Err ⇒ byte-identical、エラーの種類と順序、上限**: 件数を取るシートは、open のときに同じ
  `parse_options` で `read_part` と `scan_sheet` を通っている。読むシートの順序は census の順で変わらないので、
  最初に失敗するシートも、エラーの種類も main と同じ。新しい拒否は無い。
- **`#[cfg(test)]` の `activate`**: 残りの呼び出し元はすべてテスト専用だった。
  - `rebase.rs:782`、`commit.rs:897`: `#[cfg(test)]` の中
  - `workbook/state_diff.rs`: モジュールごと `#[cfg(test)]`
  - `journal/tests/*`

  手元で `cargo check -p ooxml-xlsx --all-features` と、feature なしの `cargo check -p ooxml-xlsx` を回し、
  どちらも通った。CI では `test, clippy, codegen --check`、Python binding（ubuntu / windows）、
  XLSX browser distribution、Node のジョブが全部緑。
- **手元のテスト**: head fda98100 で `cargo test -p ooxml-xlsx --all-features --lib` を回した。
  1,236 passed、0 failed。
- **他の open PR**: 同じファイル（`edit.rs`、`workbook.rs`、`registry/strings.rs`、`journal/{commit,mod,replay}.rs`、
  ADR-0024）に触る open PR は無い。

## 手書き変異（どれもコミットしていない。lib 全体、`VERIFY_SST_SCAN` は on）

| 変異 | 内容 | 結果 |
| --- | --- | --- |
| X1 | `shared_now` で `Replaced` も件数を使う | 1,236 件通過。**survived**（下の注） |
| X2 | `shared_now` の detached の検査を外す | 1,236 件通過。**survived**（下の注） |
| X3 | `shared_strings_active` が件数を戻さない（`self.sst_scan = scan;` を削除） | killed（`a_string_write_takes_the_open_counts`） |
| X4 | `shared_now` で dirty な木も件数をそのまま使う（hook を通さずに） | killed（barrier、bisim、compaction、fast など 30 件以上） |

注: X1 と X2 は #616 から変わっていない守りで、この PR では触っていない。プローブでは、Journal の op で
「件数のキーと同じ名前の、detached か Replaced のシート」を作る道は見つからなかった
（削除と追加は新しい名前になる。`select_tab` の detached は `views_only_original` で別に扱う）。
そのため、今の op の範囲では X1 と X2 の効果が出ないのだと思う。今は守りの役だけで、将来 op が part 名を
再利用したり、シートのバイト列を置き換えたりしたときに効く。テストの穴としての指摘はしない
（必要なら follow-up で、core の plan で直接 detach したシートを使い、`activate_with` と `activate` を比べる）。

## Findings

### m1（Minor）: 件数を消す責任が `Workbook::rebase_after_save` に無く、フィールドの doc と合わない
- 根拠: `workbook.rs:249-253` の doc には「Taken by every save … and by a rebase of the package」とある。
  しかし `Workbook::rebase_after_save`（`rebase.rs:635`）は `sst_scan` に触れない。同じように original archive
  に結びついた `views_only` は、そこで `clear()` している。今は、唯一の呼び出し元（Journal の save、
  `commit.rs:677`）が先に `take` しているので正しい。ただ、件数が `Workbook` に乗ったので、
  「archive が変われば件数は消える」という不変条件が、Journal 側の順序だけで保たれている。
  将来 rebase を別の経路から呼ぶと、古い件数が残る（`VERIFY_SST_SCAN` は on のテストでしか見ない）。
- 修正案: `rebase_after_save` の `self.views_only.clear();` の隣で `self.sst_scan = None;` とする
  （または doc を実装に合わせる）。前者なら変異（その行を消す）は、save の take を消す変異と組み合わせないと
  落ちない。そのため、テストは要らない（防御の一行）。

### n1（nit）: `activate_with` の中で panic すると件数が失われる
- 根拠: `edit.rs:780` で `take` してから呼ぶので、panic すると `sst_scan` は `None` のまま残る。panic した
  呼び出しの後の replay も `None` を引き継ぐ。その結果、次に保存するまで、どの有効化も全部のシートを読む。
  安全側で、出力は同じ。
- 修正案: 対応不要（性能だけの差）。気になるなら、take せずに clone した参照で渡す（`SharedCounts` の clone
  の費用と比べて決める）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

# PR #605 レビュー（Opus, round 1）

対象: perf/xlsx-save-style-refresh @ 86189fd0

## 結論（先に）
memo を使う条件（`Raw` か、未編集で detached でない tree。`write_to` が raw-copy する条件と同じ）は、
走査結果が前回の保存と同じになることを保証している。走査結果（`part_ids` と `scan_sheet`）はパートのバイトだけで決まり、
census かどうかと styles パートは毎回判定し直し、part 名は core で変わらない。memo は保存の最初に取り出され、
swap のときにだけ戻される。Blocker/Major はない。Minor 1 件（detached の判定がテストで固定されていない）。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- **走査が依存するもの**: `part_ids` はバイトと「styles パートかどうか」（slicer の除外）だけに依存する。styles パートは毎回読む。
  `scan_sheet` はバイトだけ。census かどうかは毎回 `census_sheet_parts` で決め、census なのに memo に `max_s` が無ければ読み直す。
  XML かどうか（content type）も毎回判定する。
- **memo の値と出力のバイトが同じか**: refresh から serialize までの間にパートを変えるものはない（`save_inner` では fault point があるだけ）。
  `Workbook::to_bytes` は `pkg.to_bytes` で、`to_bytes_rebasable` は `write_with_compression(None, None)` と同じ書き方をする。
  どちらも各パートを `read_part` と同じ規則で書く（Raw と、未編集で detached でないものは元のバイト、それ以外はシリアライズ）。
  なので refresh が読んだテキストは出力のバイトと同じ。
- **part 名と archive の対応**: core には part の rename が無い。追加したパートは `detached: true`（`package/add.rs:1509`）。
  rebase は index を振り直して archive を差し替え、detached を外す（`package/rebase.rs:213-227`）。シートを削除して同じ名前で足しても、
  足したパートは detached か Replaced なので memo は使われない。
- **ライフサイクル**: `self.base` を書き換えるのは swap（`commit.rs:755`）だけ。replay と rebuild は `self.base` から shadow を開き直すので、
  memo はそのまま正しい。失敗した保存では `take()` によって memo が残らない。`NoReopen` と NoR4 では memo を保存しない。
  ログが空の保存は Base を返すだけで、memo は Base の memo のまま残る（正しい）。
- **`VERIFY_SCAN_MEMO`**: `activate_with` で memo を渡したときは必ず全走査と比べ、dump とパートごとの scan の両方を `assert_eq!` する。
  手元でも効いていた（下の変異 B は、verify が on の 2 テストで `styles.rs:865` の assert が panic して落ちた）。
- **プローブ**（コミットしていない）: 両ポリシーで、Sheet2 に書式と `dxfId='40' numFmtId='300'` という文字列を書いて保存し、
  Sheet2 を削除して新しいシートを足して保存、数値を書いて保存、rename して保存、move して保存、Fill を書いて保存、数値を書いて保存した。
  verify は on のまま全部通り、memo は 34 回使われた。最後のレジストリも全走査と同じ。
- **手元**: `cargo test -p ooxml-xlsx --all-features --lib`（debug）は 1184 passed / 0 failed。
- **ライブラリ本体の時計**: `tick`/`prof` は main からあるもので、`Instant::now` は `#[cfg(test)]` の側にしかない。
  非 test の `Tick` はユニット構造体。`wasm_guard` テストも通っている。
- **`scan_sheet`**: `to_owned()` をやめただけで、比較の意味も演算子の優先順位も同じ。
- **別件**: `OOXML_SAVE_POLICY=reopen` を付けると、`journal::tests::oracle1::table_display_name_mutant_is_killed_by_generated_cases` は
  main 0e694415 でも PR head 86189fd0 でも同じように FAILED になった。PR とは関係ない。follow-up でよい
  （ポリシーを強制した実行ではこのテストをスキップするか、テストの中でポリシーを固定する）。
- 同じファイルに触る open PR はない。

## 手書き変異

| 変異 | 結果 |
| --- | --- |
| A: `reads_original` から `&& !wb.pkg.is_detached(name)` を外す | **生き残った**: `journal::` の 788 テスト（verify on）、`style_scan` とプローブ（m1） |
| B: memo を使ったパートの `dxf` の最大値を捨てる（`ids.1 = None`） | killed: `saves_with_the_scan_memo_equal_saves_without_it` とプローブ（`VERIFY_SCAN_MEMO` の assert） |
| C: `scan_sheet` で `row` の `s` を数えない | killed: `keep::a_delete_keeps_the_style_registry_when_nothing_removed_reaches_a_maximum`（`registry::` だけのテストでは生き残る） |

## Findings

### m1（Minor）: `reads_original` の detached の判定を固定するテストが無い
- 根拠: 変異 A は journal のテストをすべて通る。この判定がいらないわけではない。registry plan が登録し直したパートは
  `PartState::Parsed`（未編集）で `detached: true` になる（`package/add.rs:1497-1509` の `NewContent::Rels`）。
  `read_part` と `write_to` はこれをシリアライズして読み書きする。だから、同じ名前のパートを前回の保存で読んだ memo の値を使うのは誤り。
  いまは、そういう rels パートと同じ名前で、走査で読まれるテキストを持つものが memo に入っている経路を、テストで作れていない。
- 修正案: `reads_original` に、detached で未編集の tree を持つパート（例: シートを足して作った rels パート）について false を返す単体テストを足す。
  そのパート名の memo の値をわざと大きくしておき、`activate_with` が全走査と同じ結果になることを確かめる。

### n1（nit）: 失敗した保存で memo を捨てるのは必要より保守的
- 失敗した保存は Base を変えないので、取り出す前の memo は、失敗したあとも Base を正しく表している。いまの `take()` は安全側なので、
  変えなくてよい。PR 本文とノートの「失敗したら memo は残らない」も正しい。値を戻したい場合も、`KeepScanMemoOnError`
  （新しい memo を残す）とは別物なので、混同しないこと。

## Open question についての意見（follow-up）
案 1（dirty ノードの差分走査）がよい。ただし二つに分ける。
1. `numFmtId`/`dxfId` の字句走査（`part_ids`）は、全文に対してもそれほど重くない（`scan_ids` は合計 0.06〜0.36 s）。
   なので、編集したシートについても全文を読むままにしてよい。そうすれば、断片の境界でテキストがつながる問題（C6f follow-up 4 の m3）を避けられる。
2. 重いのは census の NsReader 走査。こちらだけ差分にする。新しい最大の `s` は `max(memo.max_s, 足した dirty ノードの s)` とし、
   消したノードの `s` がすべて memo の最大値より厳密に小さいときだけ使う。そうでなければ全走査に落とす。
   名前空間の文脈は、足したノードを tree の上で見れば（テキストに直さなければ）要らない。
いずれも C6f follow-up 4 の `StyleUses` と同じ「厳密に小さい」論法なので、ADR の note に書いてから進めるのがよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

# PR #555 レビュー（Opus, round 1）

対象: perf/xlsx-deletes-keep-strings @ d44aea35ccfa118cdb8eef86a799f3c7111721b4

## 結論（先に）
削除系 3 op で保持した文字列 registry は、試したすべての入力・3 つの計算ポリシーで新しいスキャンと一致し、
続く書き込みのバイトも再オープンと一致した。ただし「削除されかつ strip されるセル」のガードは、
ADR note と PR 本文が「公開 API からは到達しない」と書いているが、**到達する**。しかもガードがなければ
`refs` が負になり、`sst/@count` が誤り、バイトが再オープンと食い違う。そしてテストが 1 本も無い
（ガードを外す変異は ooxml-xlsx の全テストを生き残る）。
**converged: no**（Blocker 0 / Major 1 / Minor 1 / nit 0）。

## 前ラウンドの解消状況
（round 1。#554 round 1 の推奨（削除系は文字列 registry だけを正確に引いて保持し、スタイルは落とす）に沿っている）

## 確かめたこと（プローブはコミットしていない）
- keep.rs に足した使い捨てプローブ（3 ポリシー × 素の活性化/書き込みによる活性化。op の後に `scan_equal`、
  再利用・新規・orphan（書いて数値で上書き）を含む文字列書き込みのあと `to_bytes` = 再オープン + 同じ書き込み）:
  - inlineStr・rich・phonetic の item、1 つの item の重複使用、他シートの `Sheet1!B1` や `Sheet1!B1:D1` を読む `t="s"` キャッシュ
    （#REF! 化と strip）で delete_rows / delete_cols / delete_sheet（両方向）: 一致。
  - 共有式の master を削除（子は re-master、キャッシュの `t="s"` は残る）、行と列の両方: 一致。
  - delete_rows → delete_cols → delete_sheet の連続: 一致。
  - 削除範囲だけで使われる item（orphan）のあとの書き込み・保存: 一致。
  - 2 つの `<sheet>` が同じ part を指す、別シートの rels が削除シートの part を指す: どちらも `RegistryRefused` で拒否（数え違いの経路にならない）。
- delete_sheet の strip は `invalidate` の `gone_part` で削除シート自身を除外しており、二重計上しない。
  macro/dialog sheet は `NotAWorksheet` で削除できないので、census にあって `scan_sheet` されない part は生じない。
- grid の `attr().trim() == "s"` と `scan_sheet` の `normalized_value().trim() == "s"` は、リテラルのタブ・文字参照・NBSP でも同じ判定になる（どちらも Rust の `trim`）。
- Journal: rebase.rs に delete_sheet を書き込みの間に挟むセッション（keep_base、Sheet4→Sheet2、Sheet3、Sheet2/3/4 の連続）を足し、
  Reopen = Rebase のバイト、保存ごとの `check_shadow` と `compare` が通った。
- 3 つの変異（`DELETE_FORGETS_STRIPPED_USES`、`DELETE_SUBTRACTS_TWICE`、`DELETING_OPS_KEEP`）のテストは `--all-features` で通過（kill される）。
- 干渉: #556 が `journal/tests/rebase.rs`、#276 が `sheet_ops/grid.rs`・`mod.rs` に触れる。#276 の copy は `Change::default()`
  （`exact_refs: false`、`Keep::NONE`）なので意味の衝突は無い。テキストの衝突は取り込み時に解く。

## Findings

### M1（Major）: 「削除されかつ strip される」ガードは到達し、必要だが、テストが無い
- 根拠: 配列式の anchor が自分の `ref` の外にある入力（開ける）:
  `A1..A3` が `t="s"`、`B1..B3` が数値、`A5` に `<f t="array" ref="A1:A3">B1:B3&amp;""</f>`（`t="s"` キャッシュ）。
  `StripDependentCaches` で `delete_rows(0, 3)`。`extent` は ref 全体が削除帯の中なので `Ok(None)` で通し
  （`ArrayFormulaSplit` にならない）、A5 は生き残って帯を読むので dependent になり、その結果矩形 A1:A3 が strip される。
  strip の位置は `[(0,0),(1,0),(2,0),(3,0)]`、削除した `t="s"` セルは `[(0,0),(1,0),(2,0)]` で、ガードが真になる。
  ガードを外す（`strings: true`）と、`refs` が 4 → -3（実セル 0）、書き込みによる活性化では 6 → -1（実セル 2）になり、
  registry がスキャンと食い違い、続く書き込みのバイトも再オープンと違う（`sst/@count` は `max(0)` で誤った値になる）。
  ガードを残すと registry を落とし、一致する。
  ガードを外した状態で `cargo test -p ooxml-xlsx --all-features` は全件通る（lib 1101 件ほか）。
  つまりガードは正しいが、それを守るテストが無い。ADR note（C6f follow-up 3 (b)）と PR 本文の「not reachable through the API」は誤り。
- 修正案: 上の入力を keep.rs のテストにする（3 ポリシー。default では registry を落とし、ほかの 2 つでは保持し、どちらもスキャンと一致、
  バイト = 再オープン）。ガードを外す変異（例 `DELETE_IGNORES_OVERLAP`）を付けて kill を確かめる。ADR note の到達性の記述を直す。
  （代わりに、anchor が ref の外にある配列式を open か grid の検証で拒否するのも手だが、それは挙動の変更なので別に扱う）

### m1（Minor）: Journal セッションのテストに delete_sheet が無い
- 根拠: ADR note (d) と PR 本文は「row and column and sheet deletes between writes」と書くが、`delete_sessions` は
  `Axis::Row`/`Axis::Col` の削除だけ。delete_sheet の `lower_kept_refs`（finish 側の経路で、grid とは別）は Journal のセッションで覆われていない。
  上のプローブでは一致したので挙動は正しい。
- 修正案: `delete_sessions` に `OpKind::Sheet(SheetCall::Delete { .. })` の段を足す（keep_base の Sheet2/Sheet3/Sheet4）。
  または記述を row/col に直す。

## Open questions への推奨
- **スタイル registry も保持するか**: 今回はしない（落としたまま）。削除で下がる `s`/`style` の最大値と、削除シートの part にある
  `numFmtId`/`dxfId` テキストの論証は #554 m2 と同じ種類の難しさがあり、計測で文字列側の 547 → 61 ms のような効果が出てから別 PR で行う。
- **strip した insert の文字列 registry**: 保持してよい（#554 round 1 で `apply` の `refs` がスキャンと一致することを確認済み）。
  別 PR で、keep.rs の insert ケースの期待値を変え、`apply` に渡す数をずらす変異を付ける。

## CI
レビュー時点で `test, clippy, codegen --check (Rust 1.99)` は pending、ほかのジョブは pass。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）

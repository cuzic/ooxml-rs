# PR #555 レビュー（Opus, round 2）

対象: perf/xlsx-deletes-keep-strings @ 270fd3168cf729a226c95cdda32d1cc9c026642a（差分 c2927d38..270fd316）

## 結論（先に）
M1 は直った。round 1 の入力（配列式の anchor が自分の `ref` の外）が行・列・3 ポリシーでテストになり、
ガードを外す変異 `DELETE_IGNORES_OVERLAP` は 2 本の新テストで kill される。作者の「共有式 master と delete_sheet では
重なりが無い」はプローブで確かめた。ほかの重なりの形も探したが、届くものはすべて拒否されるか、ガードで正しく扱われた。
m1 も直った。**converged: yes**（Blocker 0 / Major 0 / Minor 0 / nit 1）。

## 前ラウンドの解消状況
- M1: 解消。`a_cell_both_deleted_and_stripped_is_not_counted_twice`、`the_overlap_guard_fires_under_the_default_policy_only`、
  `mutant_ignoring_the_overlap_is_killed` が `--all-features` で通る。ADR note（C6f follow-up 3 (b)）と PR 本文の到達性の記述も直っている。
- m1: 解消。`delete_sheet_sessions`（Sheet4 → Sheet2 → Sheet3 を書き込みの間に削除）を Reopen と Rebase で回し、保存ごとに
  `check_shadow` と `compare` を行い、両方のバイトが一致する。`delete_sessions` の呼び出しを外して `delete_sheet_sessions` だけにしても、
  `DELETE_SUBTRACTS_TWICE` は kill される（delete_sheet の経路を単独で守っている）。

## 確かめたこと（プローブはコミットしていない）
keep.rs に使い捨てのプローブを足した。3 ポリシー × 素の活性化/書き込みによる活性化 × ガードあり/`DELETE_IGNORES_OVERLAP` で、
op の後に `scan_equal` を取り、続く書き込み（再利用・新規）のバイトを再オープンと比べた。
- 共有式 master（`t="s"`）が削除帯にあり、子が `$A$1` を読んで `#REF!` 化・strip される: ガードは発火せず、変異でも一致する（重なり無し。作者の主張どおり）。
- 共有式の子が帯にあり、帯の外の master が帯を読む: 重なり無し、一致。
- 配列の anchor が帯にあり `ref` が帯の外: 一致。
- 配列の anchor が外にあり `ref` が帯の端をまたぐ: `ArrayFormulaSplit` で拒否し、出力はバイト同一。
- 配列の anchor と `ref` がどちらも帯の外で、帯を読む: 重なり無し、一致。
- `t="dataTable"` で anchor が `ref` の外: `ReferenceDeleted`（`@r1`）で拒否し、出力はバイト同一。
- 帯の外に anchor がある配列 2 つ（`ref` は帯の中に 1 つ、帯の外に 1 つ）: default ではガードが発火し、registry を落として一致する。
  変異の下では `refs = -2` になりスキャンと食い違う。新テストの形の変種で、ガードが要る形はこの系統だけだった。
- delete_sheet: 削除するシート自身に、`t="s"` キャッシュを持つ `INDEX(Sheet1:Sheet2!A1,1)&""` と `Sheet1!A1&Sheet2!A1` があり、
  残るシートには `Sheet1!A:A` と 3D 式の依存がある: どちらも一致し、変異でも変わらない（`gone_part` で削除 part を strip から外すので重なり無し）。

## Findings

### n1（nit）: `overlap_cases` の 3 つめ（shared）のコメントが入力と合わない
- 根拠: コメントは「子 B5 は帯を読む」と書くが、子の式は `A1` を相対で共有するので B5 は `A5` を読み、帯（行 1）を読まない。
  strip されず、重なりの隣の形にもなっていない。上の `$A$1` のプローブ（子が帯を読み strip される）が本来の形で、挙動は正しい。
- 修正案: master の式を `$A$1` にするか、コメントを直す。

## CI
レビュー時点（head 270fd316）: Python binding (ubuntu)、XLSX package tests/types、docx/pptx read-back は pass。
`test, clippy, codegen --check (Rust 1.99)`、`xlsx table read-back`、`libreoffice`、Python binding (windows) は pending。
マージ前に全緑を確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

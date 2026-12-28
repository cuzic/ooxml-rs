# PR #759 レビュー（Opus, round 1）

対象: perf/xlsx-u6a-row-index @ 5a683f9072512a2d5853e3e5e537f907b1bbc611

## 結論（先に）
コピー元の行インデックスを複製する経路は、試した入力のすべてでコピーの木の新しい構築と一致した。`reparses_alike` の判定は保守側（CDATA が絡む形でも、取り込める場合に `ensure_index` に回すだけ）で、判定を外す変異は `VERIFY_COPY_INDEX` と PR のテストで落ちる。出力・拒否・公開 API は変わらない。Blocker / Major は無い。converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 検証したこと
- **位置のずれ（重点 1）**: プローブ（コミットしない）で `sheetData` 14 形 × 編集 14 種 × コピー位置 0/1/2 を `VERIFY_COPY_INDEX` を有効にして回した（コピー後にコピーへ書き込み、保存・再読込まで）。panic 0。
  - 形: 字下げ（空白テキスト）、コメントと処理命令（`sheetData` 直下と行の中）、空白・コメント・空白の並び、CDATA、空の CDATA、文字参照だけの空白（`&#10;` `&#32;` `&#9;`）、テキストと CDATA の混在、`mc:AlternateContent` の行と行内の `mc:AlternateContent`、`xmlns:x` 付きの `x:row`/`x:c` と `xmlns:q` 付きの行、共有数式と配列数式、行末の `extLst`、空の `sheetData`、空白だけの `sheetData`。
  - 編集: なし（未編集の木を再利用する経路）、値の上書き、行末・行頭へのセル追加、行の追加（間と末尾）、`clear_value`、数式、`prune_empty_cells`（2 種）、`insert_rows`/`delete_rows`/`insert_cols`、コピー済みの別コピーの後でのコピー（コピー元の位置がずれる場合）。dirty なコピー元はすべて「編集後のテキストの再パース」経路を通る。
  - 一時的な計測では、複製（TAKE）が 432 回、形の判定で `ensure_index` に回ったのが 102 回。`mc:AlternateContent` の 2 形は `copy_sheet` 自体が既存の拒否（`structural edit blocked by AlternateContent`）で止まり、この経路に来ない。
- **検出力**: 形の判定を外す変異（`if false && let Some(sd) …`）で、PR の `the_copy_takes_the_sources_row_index` と、プローブの字下げ形の `prune C1` 9 件・空白とコメントの形 3 件が `VERIFY_COPY_INDEX` の assert で落ちた。空の CDATA とテキスト・CDATA 混在の形は判定を外しても一致した（パーサーは CDATA を別の項目として残すので、再パースでも同じ）。判定は保守側に倒れているだけで、誤りではない。
- **コピー元のインデックスの鮮度（重点 1・2）**: 複製元は `rebuild_narrow` の `carry_sheet_state` が `old_of` で移した fork のインデックスで、コピー元の part は `touched` に入らない。full rebuild（narrow が外れる場合）ではインデックスが空になり `copy_index` は `None`。Journal は `state.rs` で `shadow.indexes.clear()` する。編集で古くなったインデックスが残る経路は見つからなかった（narrow の carry は既存の `VERIFY_NARROW` が新しい構築と比べている）。`source_now` は `old_of` の写像と一致する（位置 0 のコピー後のコピー元 1 をプローブで確認）。
- **本番経路（重点 2）**: 不一致を作るには変異が要り、本番の入力で `VERIFY_COPY_INDEX` を切って差が出る経路は見つからなかった。参考: `CopyReusesEditedTree` 変異で `VERIFY_COPY_INDEX` を切ると、copy は `Ok` で、コピーの `A6` が `None`（古いテキストのため）。インデックスの不一致での panic は起きない（不一致は黙って進む性質なので、判定の正しさは VERIFY とテストに依存する）。
- **read pin（重点 4）**: `copy: copy_sheet` の `index` 1→0 は、コピーのインデックスを `plan_strip` の `ensure_index` で作らなくなった分。PR のテストが `VERIFY_COPY_INDEX` と `VERIFY_NARROW` を切って build 数の差（prune あり = なし + 1）を確かめており、理由と一致する。
- **ADR-0031 C2 の U6a note（重点 5）**: U1–U4 と同じ形。判定の内容（空・隣接テキストで `ensure_index` に戻す）、VERIFY、read pin の変更が書かれている。コードと一致。
- **Err ⇒ byte-identical と局所性（重点 6）**: 追加処理は fork（`shadow`）の中だけで、新しい `Err` 経路は無い（`xml_part(&part)?` は `#[cfg(test)]` の VERIFY の中）。出力は変わらない（PR の計測でハッシュ一致、プローブでも値一致）。
- **他の open PR**: #756（`test/xlsx-729-copy-order`）も `copy_sheet_tests.rs` の末尾に追記しており、`git merge-tree` で衝突する。main とは衝突しない。後に入る方で main の取り込みが要る（Codex）。

## Findings
### m1（Minor）: `mutant_copy_reusing_an_edited_tree_is_killed` がどの panic でも kill と数える
- 根拠: `copy_sheet_tests.rs` の変更で、`catch_unwind` の `Err` を無条件に kill 扱いにした。変異と関係ない panic（たとえば別の VERIFY や fixture の `unwrap`）でもテストが通る。一方、プローブで `VERIFY_COPY_INDEX` を切って同じ変異を当てると、copy は `Ok` でコピーのセルは `None` になり、元の `assert_ne!(…, Some(42.0))` だけで落ちる。
- 修正案: このテストの中で `VERIFY_COPY_INDEX.set(false)` にして元の `assert_ne!` に戻す（終わりで `true` に戻す）か、panic の文言が `#656 U6a` の assert であることを確かめる。

### n1（nit）: 空の CDATA とテキスト・CDATA の隣接でも複製できるが、判定が `ensure_index` に回す
- 根拠: 判定を外す変異で、この 2 形は VERIFY が一致した（パーサーが CDATA を別項目のまま残す）。性能だけの話で、実ファイルではまれ。
- 修正案: 対応不要。直すなら `RawText` の `cdata` を見て、CDATA は「空」「隣接」の判定から外す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

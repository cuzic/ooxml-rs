# PR #276 レビュー（Opus, round 6）

対象: impl/xlsx-copy-worksheet @ f8ee1611554ccf7a7a84791846a3c6ce798f48b4

## 結論（先に）
main の取り込み（40c58f4e）の手での衝突解消で、main 側と PR 側のどちらの変更も失われていない。
OQ1〜OQ3 は owner 決定どおりに実装されていて、大文字小文字・引用符付きのシート名・R1C1 形の名前・
定義名との衝突のプローブでも誤りは出なかった。拒否は入力とバイト単位で同一だった。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
- n2（round 5、Deferred の strip で属性の綴りを保たない）: e30737e9 で ADR の note を「`copy_sheet` 自身が行う strip」に限定する書き方に直した。解消。

## 確認したこと

### main の取り込み（40c58f4e）
- `git show --remerge-diff` の衝突は 2 ファイル、3 か所。
  - `sheet_ops/mod.rs` の strip: main の `StyleUses` の記録（`cleared.add_stripped` → `style_removal`）と、PR の `strip_cells(.., preserve)` の両方が残っている。
  - `add_sheet` / `stage_sheet_insertion`: main が `add_sheet` の末尾に入れたもの（`stage_shared_string_count`、`Keep::ALL.unless_style_scan_text`、`narrow`、chartsheet の `rebuild_keeping_narrow` と `lower_kept_refs`、`record_structural`）は、共通化された `stage_sheet_insertion` の呼び出しの後ろに移り、`add_sheet` にだけ残っている。`stage_sheet_insertion` は workbook.xml と app.xml の挿入だけを持つ。`copy_sheet` は `Change::default()`（`keep` は NONE、`narrow` は None）のまま `finish` で全面再構築するので、main の「空のシートの挿入だけの narrow 再構築」が copy に漏れることもない。
  - ADR-0018: P7d の note と main の P7b の note の両方が残っている。
- コミットメッセージに、strip の順序、`add_sheet` に残したもの、両 note を残したことが書かれている。
- locations の表: round 5 の基点（3f99e496）から fbb832bd までで `crates/ooxml-xlsx/src/locations.rs` に変更はない。copy の表から漏れる新しい行は無い。
- #450 の Wasm スカラー分類ガード: スナップショットは `pkg.generation()` とシートの番号で照合され、`edit.rs` の使い回しは「計画の前後で generation が同じで、キャッシュがその generation のもの」のときだけ。`copy_sheet` は `finish` → `pkg.apply` で generation を進めるので、ガードを変える編集として扱われる。追加されたテスト `copy_invalidates_scalar_guards_before_the_next_cell_write` は、挿入で番号がずれたシートの古いスナップショットがセルの書き込み後も拒否されることを確かめている。
- 現在の origin/main とは `git merge-tree` で衝突しない。

### OQ1（L46 テキストボックスのリンク）
- `prefixes` が `21 | 46 | 47` になり、`PrefixEdit::Copy` で単一シートの参照だけを書き換える。プローブ（コピー元 `My Data`、3 番目に挿入）:
  - `'my data'!A1`、`SUM('MY DATA'!A1)`、`'My Data'!A1:'My Data'!B2` は、大文字小文字を区別せずにコピー先の名前に書き換わる。
  - 新しい名前 `Bob's` → `'Bob''s'!A1`、`R1C1` と `A1` → `'R1C1'!A1`、`'A1'!A1`（引用符付き）。
  - `'My Data:Last'!A1` と `Last!A1` は変わらない。コピー元の drawing はバイト単位で同じ。
- `rewrite_location`（ナビゲーション先）は `Rename` だけを扱い、`Copy` では `None` を返す。ADR の note（「ナビゲーション先はコピー元の明示的な修飾を保つ」）と一致する。

### OQ2（3-D の端点）
- `PrefixEdit::Copy { .. } if z.is_some() => Ok(None)` で、端点にコピー元が含まれていても 3-D の接頭辞は書いてあるとおりに残る。`Data:Data!A1` のように両端が同じものも残る（owner 決定の文言どおり）。`Copy` を match する箇所は `names.rs` の 3 か所と `rewrite_location` だけで、ほかの経路（`scan.rs`、`collect_registered_formulas`）は `matches!(edit, Delete)` で判定しているので、`Copy` は rename の規則として扱われる。

### OQ3（テーブル名）
- プローブ（テーブル 1 つの Data シートを位置 1 にコピー）:

  | 元の名前 | 定義名 | 結果 |
  | --- | --- | --- |
  | `tbl` | — | `tbl_2` |
  | `Tbl1` | — | `Tbl_2` |
  | `R0` | — | `R_2` |
  | `RC0` | — | `RC_2` |
  | `Tbl` | `TBL_2` | `Tbl_3`（大文字小文字を区別しない衝突回避） |
  | `XFD1x` | — | `XFD1x2`（番地の形ではない） |
  | `Tbl_` | — | `Tbl_2` |

- 下線付きの候補は `reference_like_name` に当たらない。番地の形になる基底は 3 文字以下の英字か `R`/`C`/`RC` なので、下線付きの候補が 255 単位を超えることはない。255 単位の超過は `valid_name` で拒否され、既存テストが `Err` ⇒ バイト単位で同一を確かめている。

### 変異（手書き、プローブ用でコミットしない）
- `prefixes` から `46` を外す → `copied_links_and_local_names_retarget_only_single_sheet_references` が落ちる。
- 番地の形の判定を `if false` にする → `copied_table_avoids_cell_addresses_and_checks_utf16_length` が落ちる。
- `Copy` の 3-D を残す腕を消す → `copied_links_and_local_names_…` が落ちる。

### 他の open PR
- #599、#600、#601 が `sheet_ops/mod.rs` に触れるが、`copy_sheet`・`stage_sheet_insertion`・`names.rs` の hunk ではない。

## Findings

### n1（nit）: OQ1 のテストは `xdr:sp/@textlink` だけで、`cdr:sp/@textlink`（chart の中の図形）を通していない
- 根拠: `locations.rs:470-471` の L46 は Drawing と ChartShapes の 2 行。どちらも同じ `row.id` の判定を通るので挙動は同じ。
- 修正案: follow-up で chart drawing の textlink を 1 つテストに加える。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

手元で回したもの: `cargo test -p ooxml-xlsx --test copy_sheet`（18 passed、1 ignored）、上記のプローブと変異 3 つ。
回していないもの: workspace 全体、clippy、コーパス、Excel での確認（CI は f8ee1611 で全緑）。

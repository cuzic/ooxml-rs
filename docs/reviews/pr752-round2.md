# PR #752 レビュー（Opus, round 2）

対象: impl/opx-gw1b-gw6 @ e7c734da494c63acf112bb969f1ee808ad237079

## 結論（先に）
M1 は直っている。`set_alignment` と `write_date` は main（#746）の `style_cells` → `multi_op_call` を通り、呼び出しの途中への `truncate` は `TruncateRefused` になる。拒否はまとめて巻き戻る。
main の取り込み（手で解いた 3 ファイル）で、どちらの側のメソッド・stub・variant も欠けていない。
残りは文書の Minor 2 件だけ。
converged: yes（Blocker 0 / Major 0 / Minor 2）。

## 前ラウンドの解消状況
- M1（Major）: 解消。`each_cell` は削除され、`style_cells`（`journal/public.rs` L556）経由になった。新しいテスト `truncate_inside_an_alignment_batch_is_refused_and_changes_nothing` は、途中の 2 か所への `truncate` が `TruncateRefused` になり、`to_bytes()` が変わらないことを確かめる。呼び出しの端（`entry`）への `truncate` は通る。手元で通過を確認した。
- m1（Minor）: 未対応。ADR-0039 § 10 にも `spikes/0039-openpyxl/known_differences.toml` にも、マイクロ秒の丸めと起点前の日付の拒否が無い。下の m1 に持ち越す。
- m2（Minor）: 解消。`write_date_uses_the_1904_serial`（43831）と `batch_refusal_after_uncommitted_ops_undoes_only_the_batch`（`write_cells` と `insert_rows` を積んだ後、3 セル目で拒否 → seq とバイトが参照と一致）が入った。
- m3（Minor）: 解消。helper は main の `style_cells` の 1 つだけになった。

## 確認した点（指摘なし）
- **取り込みの衝突解消**（`git show --remerge-diff e7c734da`）:
  - `public.rs`: use 行は両側を足し合わせたもの。main の G-W1..G-W4 メソッド、`style_cells`、`multi_op_call` は残っている。
  - `workbook.rs`: import は和集合。main のスタイル setter が先で、`set_alignment` と `write_date` が後ろに来る。
  - `_native.pyi`: 両側の stub がある。`set_alignment` の `cells` は main と同じ `Any`。
  - main 側のファイルで変更が落ちたものは無い（`git diff e7c734da^2 e7c734da` は PR の 10 ファイルだけ）。
- **新しい variant の網羅**: `fields`、`plan_call`、`apply_seq`、oracle 1 の `tally_skip` は、どれも新しい variant を明示している。`view.rs` と `state.rs` のワイルドカードは、新しい variant には関係しない（式のエコーとスタイル部品の比較だけ）。`temporal_write` は `None` を返して `plan_call` の専用の腕に進む。正しい。
- **write_date の起点**: `plan_call` と `set_datetime_num_format` は、どちらも `wb.date1904()?` を読む。1904 系のテストは 43831 を見て、45293 が無いことも確かめる。経過時間は起点に依らない。
- **Python `set_alignment`**: `cells_arg` は list なら各要素を `cell_arg`（A1 文字列か `(row, col)`）に通し、それ以外は範囲として読む。既存の Python テストの `["A1", (1, 2)]` と `["A1", "ZZZZZ99999999"]` は list なので、意味は変わらない。list でない iterable（tuple や generator）は範囲として解釈されるようになった。この API は未リリースで、main のスタイル setter と同じ形なので問題にしない。Python CI はレビュー時点で pending。
- **Err ⇒ byte-identical**: `refusals_leave_the_save_byte_identical` と、未コミットの op を積んだ後の一括拒否のテストがある。
- 手元（load 24）: `cargo test -p ooxml-xlsx --all-features --test journal_opx_style_date`（6 passed）。`--lib -- draws_copies cell_styles truncate`（42 passed。#748 の後でも `the_structural_generator_draws_copies` の 384 は下限を満たす）。

## Findings

### m1（Minor）: openpyxl との日付の差が known-differences に無い（round 1 m1 の持ち越し）
- 根拠: round 1 と同じ。マイクロ秒はミリ秒に丸められる。1899-12-30 と、1904 系の 1900 年以前は `DateOutOfRange` になる。
- 修正案: ADR-0039 § 10 の表（負の `timedelta` の行の隣）に 2 行を足す。follow-up でよい。

### m2（Minor）: 新しい公開 API が PR 本文にも ADR の note にも記録されていない
- 根拠: PR 本文は空である。`Journal::set_alignment`、`Journal::write_date`、`DateWrite`（`lib.rs` の再公開）、Python の `set_alignment` と `write_date` が新しい公開 API で、AGENTS.md「完了の定義」は記録を求める。手元で回したものと CI に任せたものの区別も無い。
- 修正案: PR 本文に、公開 API の一覧と検証の内訳を書く（コード変更は不要）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

# PR #823 review — round 1

Fixes #822（main CI red: `truncate_inside_*_batch_is_refused` のバイト比較が時々落ちる）。対象 head は 43ff5c1e。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

## 確認したこと

- **原因の説明は筋が通る。** `Workbook::new()` は `docProps/core.xml` に現在時刻（秒）を書く。落ちた 2 本は、比べる 2 つの Journal を別々の `new()` で作っていた。PR は落ちたときの出力を展開し、違いが core.xml の時刻の 1 秒差だけであることを示している。ライブラリの `Err ⇒ byte-identical` の違反ではない。
- **修正はテスト側だけ。** 比較そのものは緩めていない。#535 で `journal_public.rs` に取った対処（同じ入力から作る、固定時刻）と同じ形。
  - `journal_sheet_writes.rs`: `new_journal()`
  - `journal_opx_style_date.rs`: `base()` を `new_at(UNIX_EPOCH)` に
  - `src/journal/public.rs`: fault-injection テストを 1 つの Base から
- **再現率。** 修正前は 4/300 と 2/300 で落ち、修正後は 0/500 と 0/500。`new()` に戻す変異で再び落ちる。
- **同じ形の残りを grep した。** `crates/ooxml-xlsx/tests/` と `src/journal/tests/` で、`Journal::new()` や `Workbook::new()` を 2 回以上呼び、別々の 2 つを `to_bytes` で比べる箇所を探した。候補は `journal/tests/fixed.rs` と `tests/journal_public.rs` の 2 つ。どちらも 1 つの Base を使い回すか、比較に使わないため、該当しない。

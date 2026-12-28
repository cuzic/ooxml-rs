# PR #801 レビュー（Opus, round 1）

対象: loop-dg11 @ 26f7a05999e0cfa31f5677b1ad410f23a1ed2aca

## 結論（先に）
PR 単体では受け入れ条件を満たしている。`write_setting` への切り出しは `enable_update_fields_on_open` の挙動と bytes を保ち、
拒否は byte-identical、挿入位置は CT_Settings の順（defaultTabStop → … → evenAndOddHeaders → … → compat）に従う。
ただし main（dg5, #4a646e69）が `Document::even_and_odd` フィールドを足し、`append_header_footer_story` が
それで `displayed` を計算し直す。テキスト上は衝突なしにマージできるが、マージ後は `set_even_and_odd_headers` の結果が
次の `add_header` / `add_footer` で古い値に戻る（M1）。converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: main とのマージ後、`set_even_and_odd_headers` が `self.even_and_odd` を更新せず、ヘッダー・フッター追加で `displayed` が古い値に戻る
- 根拠: `git merge-tree --write-tree origin/main HEAD` は衝突なし。マージ後の `document.rs` の `append_header_footer_story`
  は `section_uses(..., self.even_and_odd)` で全ヘッダー・フッターの `sections` を作り直す。`self.even_and_odd` は open 時の値のまま。
  プローブ（マージ後の tree、`tests/format.rs` に追加、コミットしていない）:
  even ヘッダーを持つ文書で `set_even_and_odd_headers(true)` → `displayed == true` を確認 → `add_footer(0, Default)` →
  even ヘッダーの `displayed` が `false` に戻り失敗（`stale even_and_odd after add_footer`）。`Ok` での黙った誤り。
- 修正案: main を取り込み、`set_even_and_odd_headers` で `self.even_and_odd = on` を設定し、`refresh_section_uses` は引数でなく
  `self.even_and_odd` を使う（`append_header_footer_story` と同じ計算を 1 か所にまとめてよい）。上のプローブをテストとして足す。

### m1（Minor）: `defaultTabStop` の生成ビューは i16（SDK の NonNegativeShort）で、u32 の大きな値は読めない
- 根拠: 生成された `DefaultTabStopView::val()` は `parse_i16`。`set_default_tab_stop(u32::MAX)` は ECMA の ST_TwipsMeasure としては妥当だが、
  Open XML SDK の検証（0..32767）と Word の受け付け範囲から外れうる。仕様が u32 全範囲を求めたので PR は仕様どおり。
  Codex 自己レビューの P2 と同じ。
- 修正案: owner 判断。上限（例 31680 か 32767）で `InvalidValue` にするか、現状のまま ADR note に「生成ビューと SDK は i16」と書く。

### m2（Minor）: 仕様の手書き変異 3 つの結果が PR 本文に無い
- 根拠: 仕様「テストが落ちることを PR 本文に書く」。テストを読む限り、ゲートを W1/W3 に弱めると `settings_refusals`（StaleFieldRisk）、
  `displayed` を計算し直さないと `settings_displayed`、同値で書き直すと `settings_header_locality` と `settings_tab_stop`（`'0720'`）が落ちるはず。
- 修正案: 本文に追記する。

## 確認したこと
- `cargo xtask codegen --check` はマージ後の tree でも通る（allowlist の追加行は dg4b/dg5/dg7a と重複・衝突なし）。
- マージ後の tree で `cargo test -p ooxml-docx --all-features --test format` は既存 38 件が通過（M1 のプローブだけ失敗）。
- manual_check のファイル追加は無い（`tools/lo-check/expected.json` は対象外）。
- ADR-0007 の post-acceptance note はあり、Format ゲート、on は `w:val` 省略、同値は元の綴りを保つ、を書いている。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）

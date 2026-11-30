# PR #175 レビュー（Opus, round 5）

対象: impl/xlsx-ej-c3a @ 9f16fde（コードは 3e448e6 と同じ）

## 結論（先に）
converged: **no**。N1 の修正（除外を `cached` に限る）とその 2 つのテストは正しく、
round 3 の N2・N3 の変異も今は落ちる。ただし `finish_calc` の契約
（`written` の seq と `cached` を「最後の書き込み」で決める）は、style だけの書き込みを
内容の書き込みと同じに数える。そのため、J1 がこの文面どおりに呼ぶと、
キャッシュを与えた後に style を書いたセルで sequential とずれる。
片方の向きでは古いキャッシュが残り、flag も立たない（M1）。

## 前ラウンドの解消状況
- N1（round 2, Major）: 解消。cached_pair の probe 1・2 が `style_written_base_cache_strips_and_flags` と
  `restored_written_cell_strips_and_flags` になっていて、sequential と一致する（probe 1 はバイト一致）。
- N2（Minor）: 解消。Mutant A（Deferred の腕を `StripPlan::default()` に戻す）で
  `deferred_write_refuses_like_sequential` が落ちる（手元で確認）。
- N3（Minor）: 解消。Mutant B（grid.rs の `!deferred` を外す）で
  `structural_op_under_deferred_strips_nothing` が落ちる（手元で確認）。
- N4（Minor）: 解消。walk するのは cached セルの seq だけ。
- round 3 のレビューファイルはブランチに無い（3e448e6 は round 3 の N2/N3/n1 を直したと書いている）。

## Findings

### M1（Major）: `written` の seq と `cached` を「最後の書き込み」で決めているが、style だけの後の書き込みが効いてしまう
- 根拠: `crates/ooxml-xlsx/src/edit.rs:1205-1215` の doc と ADR-0024 の post-acceptance note (a) は、
  `cached` を「written cells whose last write supplied a cache」、`written` の seq を「last-write seq」と定める。
  sequential（Strip）では、style だけの書き込みはそのセル自身の `<v>` を消さない。
  また、そのセルのキャッシュの新しさも変えない。手元の probe（cached_pair。コミットしていない）:
  1. `set_number(A1,2)`(1) → `set_formula_with_result(B1,"A1*2",4)`(2) → `set_format(B1)`(3)。
     sequential: B1=4, flag=true。契約どおり（B1 の最後の書き込みは style なので `cached=[]`、B1 seq 3）に
     呼ぶと、Deferred は **B1=Empty**。呼び出し側が与えたキャッシュが消え、バイトも一致しない。
  2. `set_formula_with_result(B1,…,4)`(1) → `set_number(A1,3)`(2) → `set_format(B1)`(3)。
     sequential: B1=Empty, flag=true（seq 2 で古くなる）。`cached=[B1]` で B1 seq 3 として呼ぶと、
     Deferred は **B1=4（古いキャッシュ）, flag=false**。Excel も Excel 以外の reader も古い値を出す。
     これは round 7 B1 と同じ種類の誤りになる。正しいのは `cached=[B1]` で B1 seq 1 のとき
     （B1=Empty, flag=true）。
  つまり、正しい入力は「最後の *内容* 書き込み」で決まる。いまの文面のどちらに沿って読んでも、
  呼び出し側（J1）が誤った入力を作る。
- 修正案: 契約を「`written` の seq と `cached` は、そのセルへの最後の内容書き込みで決まる。
  style だけの書き込みは cached を外さず、seq も進めない（style seed は従来どおり `style_seeds` で渡す）」に改める。
  edit.rs の doc と ADR note (a) を直し、上の 2 つの順序を sequential とのバイト一致テストにする
  （2 は値と flag も見る）。`finish_calc` の本体は変えなくてよいはず。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）

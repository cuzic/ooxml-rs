# PR #336 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j3e-a @ a19492506fde71da06ce2c21cbee8449543a4caf（e3014a12 以降はマージコミット 1 つ）

## 結論（先に）
round 1 M1 の「chart → structural op なら chart part の差を全部許す」緩めは消え、新しい固定テストは緩めを戻すと落ちる。
ただし代わりに入った Base 参照の逆写像は、点の `idx` を **出力の** `c:f` の始点（を Base へ戻したもの）から数える。
点は AddChart 時点の範囲の始点から数えた古い値のままなので、範囲の先頭行・列を消すと 1 つずれる。
その結果、正しい出力を拒み（生成ケースで起こる偽陽性）、**別のセルの Base キャッシュに一致する誤った値を通す**（M1）。
また PR は main と衝突しており（`mergeable: CONFLICTING`）、a1949250 に CI が走っていない。converged: no（Major 1）。

## 前ラウンドの解消状況
- M1: 緩め（`chart_then_structural`）は削除済み。`p_equal_allowing_chart_caches` と固定テスト
  `a_structural_op_after_a_chart_sheet_keeps_the_strict_chart_allowance` は seed 5f82b6dd の手順を使い、
  値の変更・`ptCount` の変更・余分な点を拒み、恒等 model では 19 を拒む（緩めを戻すとこのテストは落ちる）。ただし逆写像に穴がある（下の M1）。
- m1: 解消。`known_table_refusal_difference` の doc と ADR-0024 の J3e-a note が issue #430（OPEN）を挙げている。
  判定は対（AddTable、逐次 `ArrayResultCell`、Journal `TableRange`）で厳密なまま。
- m2: follow-up として残し、`p_dimension` に KNOWN HARNESS GAP のコメントあり。main と同じ緩さで退行ではないので
  Minor のままでよい。ただし J3e-c（受け入れ）の前に issue にすること（下の m1）。
- m3: この PR の範囲外（#319 / #322）。変化なし。
- n1: 解消（`prefix_check_under_mutant` のコメント）。

## マージ（remerge-diff）の確認
- `tests/mod.rs`: main の sheet op の model 更新（`self.model.apply_sheet`）を残し、その中で `structural_ops` を
  退避・復元する（sheet op はケース全体を緩めない）。`charts_at` を削除。正しい。
- `predicates.rs` `unrenamed`: main の安定 sheet 対応（`stable_sheet`/`sheet_position`）とこの PR のトークン単位の置換を合成。
  main 版の `\u{1}` の目印による置換は、トークン走査の 1 パス置換で不要になっている。正しい。
- `across.rs`: `journal_record_in(&j, &model)` など main の新しいシグネチャに追従。
- 結合で困るのは次の 1 点だけ: 現 main（b87c8637、96 コミット先）とまた衝突している。

## Findings

### M1（Major）: 逆写像した Base 参照が範囲の先頭の削除で 1 つずれ、別セルの Base キャッシュを通す
- 再現（プローブ、コミットしない）: `position_workbook_flat`、`A1 = 1`（Base へ書き戻し。逐次は `C1 = SUM(A:A)` を剥がす）、
  `AddChart` over `Sheet1!$C$1:$C$3`、`delete_rows(0, 1)`。
  - Journal の chart: `<c:f>Sheet1!$C$1:$C$2</c:f>`、`ptCount 3`、`idx 0 = 19, 1 = 3, 2 = 4`（逐次は idx 0 がないだけ）。
    これは round 1 で確認した「両側とも structural op では点を更新しない」状態そのもので、idx 0 の 19 は Base の C1 の
    キャッシュ。decision 4 で許される差。
  - `chart_output_allowance(seq, journal, base, &p.model)` =
    `Err("Sheet1!$C$1:$C$2[0]: the Journal's 19 is not the Base cache of a cell back to Base")`。`Pair::finish` は
    `P differs at xl/charts/chart1.xml` で panic する。**偽陽性**。
  - Journal の idx 0 を `3`（Base の **C2** のキャッシュ。C1 の値ではない）に書き換えると `Ok(1)`。**誤りを通す**。
- 原因: `base_lookup_mapped`（sheets.rs）は出力の `c:f` の両端を model で Base へ戻し、`idx` を Base の始点から数える。
  始点の行が消えると、新しい始点は Base の C2 になる。点の `idx` は AddChart 時点の範囲（Base の C1 から）の番号なので 1 つずれる。
  範囲の内側の削除と、範囲の前・内側への挿入は正しく動く（両端が生きている）。rename（`Zed!`）は正しく引き、
  誤った値（12）を拒む。move も通る（生成器は引かない）。
- 生成器から届く: `SheetG` kind 3 は `Sheet1!$A$1:$A$3` / `$C$1:$C$3` / `$G$2:$G$3` の chart を引き、`SGen` は
  `row: true, insert: false, at: 0`（または `at: 1` と `$G$2`）を引ける。書き戻しで点がない状態と重なると生成ケースが落ちる
  （2,000 件で出なかったのは組み合わせが稀なだけ）。
- 修正案: AddChart の step で、各 series の範囲の各 `idx` の Base セル（`model.id_of` で、FRESH なら Base キャッシュなし）を
  chart part と series ごとに Pair に記録し、`chart_output_allowance` はその表で引く（出力の `c:f` から位置を作り直さない）。
  固定テストに上の手順（先頭行の削除、偽陽性が出ないこと、19 → 3 が拒まれること）を加える。

### m1（Minor）: round 1 m2（dimension 条項の緩め）は issue になっていない
- コードのコメントと PR 本文だけにある。J3e-c の受け入れで忘れられないよう issue にするか、J3e-b/c の計画に書く。

## 確認したこと
- **PR #322 / owner decisions 8, 9**: #322 は OPEN（6a9fd1da）。この PR の許容は「逐次にない点の Journal の値が
  対応する Base セルのキャッシュ」だけを見て、「内容が Base に戻ったか」は見ない。よって同値 XF をそのまま残したケース
  （#322 後は R3 の種にならず、Journal が Base の点を残す）も、点の差だけなら同じ許容で通る。decision 9 と矛盾しない。
  #322 の新テスト `an_equivalent_xf_left_in_place_is_allowed_a_non_equivalent_one_is_not` は `chart_allowance(&p, &base)`
  （シグネチャはこの PR で据え置き）を使うので、#322 と sheets.rs が衝突しても字面だけ。ただし上の M1 のずれは同値 XF のケースにも同じく効く。
- **テスト**: `cargo test -p ooxml-xlsx --lib journal`（oracle 1 の生成テストを含む）: `--all-features` 535 passed / 0 failed / 21 ignored、
  既定の features 506 passed / 0 failed / 21 ignored（どちらも a1949250、debug）。
- **CI**: a1949250 にはチェックが無い（PR が main と衝突しているため `pull_request` のワークフローが走らない）。
  最後の緑は e3014a12 以前（2026-12-03 の CI と LibreOffice manual-check）。main を取り込み直したあと CI 全緑が要る。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）

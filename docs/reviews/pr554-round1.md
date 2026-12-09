# PR #554 レビュー（Opus, round 1）

対象: perf/xlsx-structural-keep-registries @ 50b800b10101c756734ffe26ed606beea1732e5c

## 結論（先に）
保持する op ごとに、strip（`t="s"` を落とす）の検出、文字列 registry、スタイルのテキストスキャンを確かめた。
文字列 registry は、保持した 10 op と 3 つの計算ポリシーで新しいスキャンと一致した。
スタイル registry が新しいスキャンと食い違う入力は 2 つ見つけた。どちらも出力は妥当なまま（ID は一意）か、
安全側の拒否で済み、Journal の保存は `refresh_styles_registry` で作り直すので影響を受けない。
**converged: yes**（Blocker 0 / Major 0 / Minor 2 / nit 2）。

## 前ラウンドの解消状況
（round 1。#551 round 1 M1 の「strip すると保持した数がずれる」は、保持するすべての op で次のように扱われている。
`keep_effective` は `removed_shared_refs` を見る。grid の挿入は `delta == 0` を見る。この 2 経路を確かめた）

## 確かめたこと（指摘なし）
- strip の検出: add_sheet、chart の add、move、rename_sheet、rename_table は `invalidate` で
  `change.removed_shared_refs` を足す。commit と `commit_table_rename` は `keep_effective` より前に
  `stage_shared_string_count` を呼ぶ。`finish` に直接入る経路（worksheet の add）も、カウンタは `invalidate`
  の中で設定済み。`set_*` 系には `invalidate` が無い。Deferred と KeepStaleCaches では strip は計画だけで、
  `delta` は 0 になる。
- insert_rows / insert_cols: 行や列がシートの外へ押し出される場合は `ShiftOffSheet` で拒否される（セルも CF も）。
  そのため `t="s"` も `s` も消えない（例外は m2）。insert の `formula` の書き換えで、`numFmtId='N'` の N
  （引用符で囲まれた値）は変わらない。引用符で囲まれるのはシート名と文字列リテラルだけだから。
- `rebuild_keeping(wb.sheets.is_empty(), …)` は `rebuild()` と同じ動作（`rebuild()` 自身が
  `rebuild_with_empty(self.sheets.is_empty())`）。
- 手書きの変異: grid の挿入で `strings: delta == 0` を `true` にすると、
  `what_a_structural_op_keeps_equals_a_scan` が「string registry kept = true, expected false」で落ちる（kill）。
  ただし落ちるのは**期待値の判定だけ**で、`scan_equal` は通っている。つまり `SharedStrings::apply` が調整した
  `refs` は、このケースでは新しいスキャンと一致する（Open questions の 3 番目への材料）。
- 4 つの変異テストと 18×3 のケース表を確認した。変異は thread_local で、並列のテストに漏れない。
  `mutant_restoring_after_a_strip_is_killed` は insert を除外している（grid の経路はこのフラグを読まない）。
  insert の strip 条件は上の手書き変異で覆った。
- 干渉: #276（copy_sheet）が `sheet_ops/mod.rs`、`grid.rs`、`table_rename.rs` に触れる。
  copy の rebuild は既定の `Keep::NONE` に落ちるので、意味の衝突はない（テキストの衝突は取り込み時に解く）。

## fast.rs の判定
リセット（`j.shadow_mut().registries = Default::default()`）を外して `journal::tests::fast` を回すと、5 本が落ちる。
落ちる箇所はすべて、registry が冷えていること（cold）を確かめる assert だった
（`registries.styles.is_none()` か `activation_count` の差 1。行 1165/1222/1249/1289/1334）。
R3 の解決済み XF 比較や、replay と同じバイトになるかの比較で落ちたものは無い。したがって、このリセットは
cold 分岐へ入るための前提づくりで、本物の挙動を隠してはいない。**問題なし**（名前については n1）。

## Findings

### m1（Minor）: rename_sheet が書き換える数式テキストにスキャン名があっても、スタイル registry を保持する
- 根拠: `Sheet1!A1` に `<f>numFmtId='900'!A1</f>` を置く。`numFmtId` は定義名、`'900'` はシート名で、比較式になる。
  この状態で `rename_sheet("900","950")` を実行する（KeepStaleCaches）。
  保持した registry の `next_numfmt` は 901、新しいスキャンでは 951 になる（`max_attr` は `numFmtId=` の後の
  `'…'` を値として読む）。続けて `NumFormat` を書くと、再オープンして同じ書き込みをした結果とバイトが違う。
  確認したのは old/new の名前だけ（`mod.rs` の `unless_style_scan_text(&[old, new_name])`）で、
  名前の**前**にあるテキストは見ていない。影響は ID の選び方だけで、どちらの ID も一意なので壊れたファイルにはならない。
  Journal（Rebase と Reopen）は保存時の `refresh_styles_registry` で一致した（プローブで確認）。
- 修正案: rename_sheet と rename_table が返す `RewrittenLocation` の before/after テキストも
  `unless_style_scan_text` に渡す。

### m2（Minor）: insert_cols は XFD を越える `<col style>` を消すが、スタイル registry を保持する
- 根拠: `features.rs`「Formatting shifted entirely past XFD has no surviving columns」は `Ok(true)` を返し、
  その `<col>` は削除される。ADR note と grid.rs のコメントにある「no `s`, `style`, `dxfId` is added or removed」は、
  この場合に成り立たない。
  プローブ: `<col min="16384" max="16384" style="9"/>`（cellXfs は 4 件）に `insert_cols(0,1)` を実行する。
  保持した `max_ref` は 9 のままで、新しいスキャンとは一致しない。次の `Fill` の書き込みは
  `DanglingReference{cellXfs,9}` で拒否されるが、再オープンした側では成功する。
  範囲内の `style` なら挙動は変わらない（`max_ref` が効くのは `m >= count` のときだけ）。
  影響は、元からぶら下がった参照を持つ入力で、安全側に拒否が増えることに限られる。
- 修正案: 挿入の計画が `<col>` を削除するとき（features のスキャンが `<col>` で true を返したとき）はスタイル registry を落とす。
  あわせて ADR note の主張を直す。

### n1（nit）: fast.rs の `insert_first_row` は registry を冷やす処理を含むのに、名前がそれを表していない
- 修正案: `insert_first_row_cold` などに改名する。挿入の後に registry が温まったままの経路は、
  rebase.rs のセッションのテストで覆われている。

### n2（nit）: `rename_table_column` で header cell を書き換えない経路（`!header_changed` で `Keep` を設定する経路）に、keep.rs のケースが無い
- 表のケースは header を変える経路（drops: true）だけ。header が変わらない入力を 1 つ追加する。

## Open questions への推奨
- **削除系（delete_sheet / delete_rows / delete_cols）**: 文字列 registry だけを正確に調整して保持するのがよい。
  delete_sheet ではすでに `scan_sheet` で `removed_shared_refs` を計算しているので、`refs` から引くだけで正確になる。
  delete_rows / delete_cols でも、`deleted_strings`（`attr` の値に `trim() == "s"`）と `scan_sheet`
  （`v.trim() == "s"`）は同じ正規化をしている。`t=" s "` や `t="&#115;"` の場合にも一致することを固定するテストを
  付けてから使う。スタイル registry は落としたままにする。削除で下がる `max_ref` や数値書式の最大値は、
  m2 と同じで、残すと再オープンとのバイト一致が崩れる。
- **表の行や列の挿入（shifted write で終わる op）**: 今回は触らない。計測で効果が大きいと分かってから、
  shifted write が registry に書いた結果を基準にして、別の PR で論証する。
- **strip した insert の文字列 registry**: 上の手書き変異で、`apply` が調整した `refs` が新しいスキャンと
  一致することを確認した。保持してよい。その場合、keep.rs の insert ケースの期待値を「保持する」に変え、
  `apply` に渡すカウントをずらす変異を付ける。
- **#551 m1（add の strip が `sst/@count` を下げない）**: 既知の別件として扱う。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）

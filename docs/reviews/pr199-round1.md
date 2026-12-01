# PR #199 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1c1 @ 71c398f81365bbd6867d05438c787b817535c0f6

## 結論（先に）
Barrier ops（merge / merge_clearing / unmerge、hyperlink、validation、CF 3 モード、autofilter、
add_differential_format）は shadow 上で同じ公開 API を呼ぶ構造で、P 比較・拒否等価・Err ⇒ byte-identical・
replay の byte 一致をプローブでも壊せなかった。Blocker / Major は 0。**converged: yes**。
Minor 2 件（workbook-scoped な `AddDxf` が範囲外の `sheet` で panic、生成系列での replay byte 一致がスイートに無い）は follow-up でよい。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（プローブ。コミットしていない）
- oracle 1 の proptest を `OOXML_J0_CASES=4000` で実行: 通過（450 s）。
- 生成器の決定的 1500 ケースのうち barrier op を含むものすべてで `rebuild()` 後の shadow bytes が一致（oracle 12 相当）: 通過。
- 手書き系列（すべて P 一致、`assert_replays` 通過）:
  - `set_number(C3,9)` → `merge_clearing(B3:C3)` → `unmerge` → `set_number(C3,7)`: R2 が Base ノードを戻し changed 集合は空、再 `merge_clearing` も一致。
  - Base に無いセル（列スタイルあり B3 / なし D3）に書いてから `merge_clearing`: 空 `<c>` と `None` スナップショットを取り違えて R2 で消すことはない（differs = true のまま）。
  - hyperlink の text を Base 値で書き戻し（`link(A1, text "x")` → `set_number(A1,1)`）: R2 で戻り、リンクは残る。続く `remove_hyperlink` も一致。
  - 既に style が変わったセルへの同一文字列 text（B1）: content restore 経路で P 一致。
  - 隠れセルへの keyed 書き込み（fill、clear_value、style_index）: 両側同じ受理・拒否。
  - 依存先が行順不正のシートにある `merge_clearing` / hyperlink text: 両側 `OutOfOrder`、ログ 0。
- dxf id: 逐次の `add_differential_format` と shadow の再利用 index が一致（append-only、§4.4 どおり）。
- 範囲は id コーナー + 原文で保存され、J1 では id が動かないため常に原文で replay される（`ReplayCanonical` 変異はテストで落ちる）。`remove_validation` も同じ `CellRange::parse` を使うので、「text のみ」の `RangeSpec` が受理された op としてログに残る経路は今は無い。
- 除外された呼び出し（`set_hyperlink_tooltip`、`unmerge_intersecting`、`merge_preserving_covered_values`）は `BarrierCall` に表現が無く、Journal に入る口が無い（黙って受理される経路は無い）。`Unsupported` の変種は ADR-0024 P3–P6 で入る予定のまま。

## Findings

### m1（Minor）: `AddDxf` に範囲外の `OpInput::sheet` を渡すと `op_of` が panic する
- 根拠: `OpKind::Barrier` の doc と `accept` は「`AddDxf` は `OpInput::sheet` を無視する」としてシート検査を飛ばすが、
  `op_of`（`journal/mod.rs` L920 付近）の先頭 `let sheet = self.sheets[input.sheet];` が添字で引く。
  `add_dxf(true)` の `sheet` を 7 にすると逐次は `Ok`、Journal は shadow に dxf を足した後で
  `index out of bounds` で panic する（stale mark が残り、次の呼び出しで replay により戻る）。今の呼び出し元（テスト・生成器）は常に 0 を渡すので実害は無い。
- 修正案: `op_of` で `sheet` を workbook-scoped でない腕の中だけで引く（または `get`）。範囲外 `sheet` の `AddDxf` が逐次と同じく `Ok` になるテストを 1 つ付ける。

### m2（Minor）: 生成系列の replay byte 一致（oracle 12）がスイートに無い
- 根拠: `assert_replays` は固定ケース b01–b15 だけ。`oracle1.rs` の `drive` は P 比較だけで、replay は fault 注入時に間接的に通るだけ。
  レビュー側で 1500 ケース回して通過したが、CI では見ていない。
- 修正案: `the_generator_hits_every_op_family_and_some_refusals`（決定的シード）の各ケースの最後で `rebuild()` して shadow bytes を比べる。

### n1（nit）: `append` は seq を返し、dxf id は返さない
- 根拠: 逐次の `add_differential_format` は id を返すが Journal 側は shadow から読むしかない。shadow は同じ workbook なので値は一致する（上のプローブ）。J1d の front-end で id を返す口を作るときに、この等価を前提にしてよいことを PR 本文か ADR note に一行残すとよい。

## 他の open PR との干渉
- #198（J1a）と `journal/mod.rs`、`journal/tests/mod.rs`、`proptest-regressions/journal/tests/oracle1.txt` で衝突する（`git merge-tree` で確認）。
  後からマージする側の衝突解消では、`accept_barrier` が直接作る `Tracked` に J1a の `content_seq` / `style_seqs` を入れ、
  barrier の target が J1a の `write_back`（content_seq の更新）を必ず通ることを確かめること。regressions ファイルは両方の行を残す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

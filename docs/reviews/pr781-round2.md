# PR #781 レビュー（Opus, round 2）

対象: impl/opx-gr6-gw7 @ c27681edb772c95b47e6a7320ff581b51e936c51

## 結論（先に）
round 1 の M1・M2・m2 は直った。getter と setter は view 0 だけを読み書きし、2 view のファイルの固定テストがある。
`SetActiveSheet` は oracle 1 の生成器、history の生成器と固定ケース、narrow のセッションに入り、
oracle 1 の「accepted kind」に `active_sheet` が加わった。新しい Blocker/Major は無い。converged: yes（CI 緑が条件）。

## 前ラウンドの解消状況
- M1: 解消。`active_sheet` は `workbook_views()?.first()` の `activeTab`（空・無しは 0）。テスト
  `active_sheet_reads_and_writes_the_first_view` は `<workbookView/><workbookView activeTab="2"/>` で 0 を読み、
  `set_active_sheet(2)` が view 0 だけに `activeTab="2"` を書くことを見る。doc と `.pyi` も直った。
- M2: 解消。`BGen::Active` は `Prot` の重み 3 を 1+2 に分けたので、ほかの variant の draw 位置は変わらない。
  history は既定の腕の `v >= 128` を `SetActiveSheet` に回した（シート状態の draw は半分になるが、固定ケースが残る）。
  narrow は「active にしてから hide」「戻す」の 2 step で `check_shadow` を通る。
- m1: 互換層側の対応（C1b）に回す。本 PR の範囲外。
- m2: 解消。`set_workbook_views` と同じ 2 つの `refuse_alternate_content` を早期 return の前に置いた。
  `Err ⇒ byte-identical` と `current_seq() == 0` のテストあり。
- n1: そのまま（害なし）。
- Python: 非表示シートの拒否（名前・index）で `to_bytes` が変わらないテストが入った。

## Findings

### n1（nit）: oracle 1 の 3 テストのケース数増（32→64、256→640、320/384→480/640）で CI 時間が伸びる
- 根拠: `oracle1.rs` の `the_generator_hits_every_op_family_and_some_refusals` ほか。下限は変えず、件数で吸収した。
  draw 位置は保たれているので、下限が動いたのは `Active` の拒否（非表示シート）が後続の op の結果を変えるため。
  件数を上げるのは下限を下げるより検出力を保つので妥当。CI の Rust ジョブ時間が目立って伸びたら、件数を戻して下限を測り直す。
- 修正案: 今は対応不要。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

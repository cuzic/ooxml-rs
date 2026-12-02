# PR #272 レビュー（Opus, round 2）

対象: impl/0023-u2-followup @ efd00d4df39b6143c040865065f375cb863f785b

converged: yes。Blocker 0 / Major 0 / Minor 0。残存指摘なし。

## 指摘の解消

- #230 の m1 は、再定義された組み込み 14、21、22、46 の代替とカスタム書式の再利用を確認済み。m2 は Journal の DateTimeKind と Duration の field 規則をテストで固定した。
- #272 の R1（2d59c9df9bfd2ab67b5cc7dcdddcf978ca00acc0）は、CellWrite の rustdoc（n1）と既存スタイル・同一バッチのテスト（n2）を指摘した。
- n1 は CellWrite の両 variant の rustdoc に4つの代替書式を記載して解消。既存の setter の挙動と phase2 の回帰テストは維持している。
- n2 は一致する再定義済み書式で style index と styles.xml が保持されること、異なる型の書式の置換、同一バッチおよび次のバッチでの書式 ID 再利用を確認するテストで解消。

## 検証の範囲

R2 はリモートと隔離チェックアウトの同一 SHA を確認し、R1 からの差分が rustdoc とテストだけであることを確かめた。実行したテストと変異の結果は PR 本文の作業者による記録。レビュー側では再実行していない。レビュー時点では CI の一部は実行中だった。

この記録は read-only Opus の検証済み結果に基づく。R1 のジョブは b26cdb3f-6d94-48c6-a882-a051d150d4fb、R2 は 1623d51d-e030-4dd3-94c0-5dcdf6356672。

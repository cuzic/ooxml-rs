# PR #600 レビュー（Opus, round 2）

対象: fix/xlsx-name-edit-invalidation @ ef1360230762dbcf56e242e261ecc0de1c816359

範囲: round 1 の head（615e7f89）からの差分（`ef136023` のみ。main の取り込みは無い）。

## 結論（先に）
M1 は直った。`docProps/custom.xml` の `property/@linkTarget` が、編集する名前（大文字小文字の違い、
シート修飾のローカル名、別名経由を含む）を使っていれば `NameInUse` で拒否し、出力は入力とバイト単位で同一。
セル範囲を指す `linkTarget` や関係のない名前は拒否しない。m2・m3・n1 は ADR-0009 の note と doc に書かれ、
m1 は Issue #602 に移った。修正で入った新しい Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`check_formulas` に `"linkTarget" if local == "property"` が入り、テスト
  `name_edit_linked_custom_property_refuses_atomically` が付いた。この行を消すとテストが落ちる（手書きの変異で確認）。
- m1: Issue #602（OPEN）に移管。
- m2: 解消（文書化）。ADR-0009 §9 note に「走査する XML part が壊れているか DTD を含むと、名前と無関係でも拒否する。
  `set_autofilter` も同じ」と書かれた。
- m3: 解消（文書化）。ピボットキャッシュの `worksheetSource/@name` は拒否しない、と note に書かれた。
- n1: 解消。`Worksheet::set_autofilter` の doc に `IterativeCalculation`・`MacroSheetDependent`・`RichValueCell` が載った。

## Findings
なし。

## 確かめたこと（問題なし）
スクラッチのプローブ（コミットしない）。拒否はすべて `assert_unchanged` でバイト単位の同一を確認した。
- `Rate` を変更し `linkTarget="rate"`、`rate` を変更し `linkTarget="RATE"`: `NameInUse`。
- `Alias` = `Rate*2` があり `linkTarget="Alias"`: `Rate` の変更で `NameInUse`（別名の追跡が効く）。
- ローカル `Rate`（`localSheetId="0"`）を変更し、`linkTarget="S!Rate"` / `'S'!Rate`: `NameInUse`。
- `linkTarget="&#82;ate"`（文字参照）: 復号後の `Rate` として `NameInUse`。
- `linkTarget="S!$A$1"`、`S!$A$1:$B$2`（セル範囲）、`Other`（無関係な名前）、`Rate` を使うが別の名前 `Other` を変更: すべて `Ok`。
- 安全側の過剰拒否（指摘にしない）: `T` に新しいローカル `Rate` を足すと、修飾の無い `linkTarget="Rate"` でも拒否する。
  拒否はスコープを見ず名前だけで判定するため。挙動は無変更で安全。
- `git merge-tree` で origin/main（6224051d）と #601 のどちらとも衝突なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

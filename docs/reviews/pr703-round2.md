# PR #703 レビュー（Claude, round 2）

対象: impl/pptxgenjs-plan-core @ ea66b6126e76d71196792d8c8dbe5bb29e7abb09

## 結論（先に）
converged: yes。round 1 の M1・m1・m2 はいずれも直っており、修正による新しい Blocker/Major は見つからなかった。
`cargo test -p ooxml-pptx-wasm --all-features` は 22 件通過（手元で実行）。wasm32 ビルドは CI に任せる。

## 前ラウンドの解消状況
- M1: 解消。`resolve` がスライスごとに layout placeholder 数の `used` を作り、`validate` が選択子ではなく
  解決後の index で重複を見る。type と idx の別名（`{type:"obj"}` と `{idx:1}`）も同じ index に当たり
  `PlaceholderReused`（パスは `/slides/j/objects/k/placeholder`）で拒否される。検証段階で、`build` が
  `pres` を作る前に走るため、`Err` なら出力は無変更。`used` はスライスごとなので、別スライスでの同じ
  placeholder の使用は許可される（テストあり）。曖昧一致は従来どおり先に `PlaceholderAmbiguous`。
- m1: 解消。`loaded` が placeholder・図形・notes を含む計画で許可集合外の不変を確かめ、props 代入時
  （`core.xml` を許可）も確かめる。
- m2: 解消。`\r` / `\n` / `\r\n` を検証段階で `InvalidPlan`（`.../runs/j/text`）として拒否。
  適用時失敗は `NoTextBody`（pic placeholder）に付け替え、検証が適用より先であることを維持。

## Findings
なし（Blocker 0 / Major 0 / Minor 0 / nit 0）。

## 残り（round 1 の m3）
読み込み時 `facts` の過剰拒否は安全側のため未対応で可。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

# PR #604 レビュー（Opus, round 1）

対象: impl/xlsx-onecell-row-clamp @ bfcacaf23be1deadb0411ee3214f7d9be0d774d6

## 結論（先に）
Issue #253 で owner が承認した契約（96 dpi の固定行モデル、始点だけが削除範囲に入るときのクランプ、不確かな形状の事前拒否）を、計画段階（`wb.pkg` は編集前のまま）で実装している。
Excel の実測 2 例、疎な行と既定値、境界、最終行の内側、拒否時のバイト同一性をプローブで壊しにいったが、壊れる入力は見つからなかった。
指摘は Minor 2 件（テストの穴）だけ。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（プローブ。コミットしていない）
- Excel の実測 2 例: 全行 15 pt → `(1,0)/(5,152400)`、不均一な行高 → `(1,0)/(6,66675)`。PR のテストで一致し、drawing 全体を比較している。
- `customHeight` 無しで `ht` だけある行: `ht` を使う（実測 2 例がこの形）。
- `defaultRowHeight` の有無: 無いと sheetData に無い行の高さが不明になり、`StructureBlocked` で拒否してバイト同一。有れば記録の無い行に既定値を使う。既定値 14.4 pt と `ht=13.8` を混ぜた例でも、手計算（19 px と 18 px の行単位の切り捨て）と一致した。
- 非表示の行が終点より後ろにだけある場合（Excel の 15 行目を hidden）: Ok。結果は `(1,0)/(5,152400)` で変わらない。
- 同じ drawing に oneCell、`editAs='absolute'`、editAs 無し（twoCell）を並べた例: absolute はバイトが変わらない。twoCell は従来どおり始点 `(1,0)`、終点 `9→6`（offset 7 は保持）。列の値と trivia も変わらない。
- 複数 anchor のうち 1 つが拒否される例（2 つ目の oneCell の終点が非表示行に入る）: 先に処理した anchor の編集も含めて全体が `Err`、パッケージ全体がバイト同一。
- `editAs=' oneCell '`（ASCII 空白付き）も oneCell として扱われる。始点が削除範囲にあり終点がそれより上にある不正な anchor は拒否してバイト同一。oneCell の行挿入は従来どおり拒否する。
- Journal: `Journal::delete_rows` は `op.rs` で `Worksheet::delete_rows` を再実行するので、同じ経路を通る（テスト用の book に styles part が無く、Journal のプローブは開く段階で `NoStylesPart` になった。経路はコードで確認した）。
- 変異: `floor` → `ceil` は `one_cell_excel_row_heights` で落ちる。`floor` → `round` は**落ちない**（m1）。
- 干渉: 同じファイルに触る open PR は無い。

## Findings
### m1（Minor）: 切り捨て（floor）と四捨五入（round）の違いをテストが区別しない
- 根拠: `row_heights.rs` の `height()` で `.floor()` を `.round()` に替えても `cargo test -p ooxml-xlsx --test phase7_drawing_grid one_cell` は 5 件すべて通る。不均一な行高の例で端数のある行（11, 16, 19, 14, 20 pt）のうち、測る範囲に入るのは 20 pt（26.67 px）の行だけで、編集前の高さと編集後の歩きの両方に同じ量で入るので差が消える。Issue #253 が根拠にしている 11 pt と 14 pt（実測でそれぞれ 14 px と 18 px）は、測る範囲の外にある。
- 修正案: 端数が 0.5 以上になる行高（例: 11 pt = 14.67 px）を、削除する始点の行か、終点を求める歩きの途中のどちらか片方だけに置く例を足す。`round` でも落ちることを確かめる。

### m2（Minor）: 承認された契約のうち、許可する側の 2 つの境界にテストが無い
- 根拠: 「終点より後ろにだけある非表示行は拒否しない」と「1 つの anchor が拒否されたら、同じ drawing の他の anchor の編集も含めて全体がバイト同一」は、上のプローブで正しく動くことを確かめた。しかし PR のテストには無い。前者は将来の変更で過剰に拒否するようになっても気づけず、後者は拒否の判定を apply 側に移すような変更で壊れても気づけない。
- 修正案: `one_cell_refusals_are_atomic` に、成功する oneCell anchor と拒否される oneCell anchor を同じ drawing に並べる例を足す。成功側のテストに、終点より後ろの行を `hidden='1'` にした例を足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

# PR #703 レビュー（Claude, round 1）

対象: impl/pptxgenjs-plan-core @ 01729a908ca00478444c3eda1b1fd23792ef0b9b

## 結論（先に）
converged: no。Major が 1 件ある。同じ placeholder を指す 2 つのオブジェクトを `Ok` のまま黙って上書きする（データ消失）。
それ以外は、panic 経路、日付パーサ（うるう年）、wasm 時計、ベース照合、ロケーリティ（空スライス）とも問題を見つけられなかった。
`cargo test -p ooxml-pptx-wasm` は 20 件通過（手元で実行）。wasm32 ビルドは手元で回していない（CI に任せる）。

## 前ラウンドの解消状況
初回ラウンド。

## Findings
### M1（Major）: 同じ placeholder を選ぶオブジェクトが複数あると、後のものが先のものを黙って上書きする
- 根拠: 読み込み済みデッキ（`poi/table_test2.pptx`）の layout 1 に、`placeholder {type:"title"}` のオブジェクトを 2 つ
  （テキスト `t` と `dup`）並べた計画を `build` すると `Ok`。出力スライスのタイトルは `dup` だけで `t` は消える。
  `Shape::validate` は layout 側の一意性しか見ず、同一スライス内の重複使用を検査しない。
  `apply` は先頭段落の run を消してから書くため、上書きになる。
- 修正案: `resolve` で、同じスライスの placeholder オブジェクトが同じ layout placeholder に当たったら
  `InvalidPlan`（または専用コード）で `/slides/i/objects/j/placeholder` を指して拒否し、テストを足す。

### m1（Minor）: ロケーリティのテストが空スライスしか見ていない
- `loaded` は `objects: []`・notes なしの 1 枚だけで「許可集合外は不変」を確かめる。placeholder・図形・notes を
  含む場合と、props を代入した場合（`core.xml` 以外が不変か）は未検証。
  プローブ（placeholder 2 つ + notes）では変化したのは `[Content_Types].xml`、`presentation.xml(.rels)`、`app.xml` のみで、挙動は正しい。
- 修正案: 上記の計画でも許可集合外が不変であることを `loaded` に足す。

### m2（Minor）: run 本文の改行（`LineBreakInRun`）が適用時エラーになる
- 検証段階では見ず、適用中にスライス途中で `Err` になる（非公開の複製なので出力は変わらず安全）。ADR §2 の「適用前に検査」
  の趣旨からは検証段階に寄せたほうがよい。`application_error` テストはこの挙動を固定している。

### m3（Minor）: 読み込み時の `facts` が no-op 計画でも構造を厳しく見る
- master/layout の対応が欠けたデッキは、スライスを足さない計画でも `UnsupportedContent` で拒否される（安全側の過剰拒否）。

## 確認したもの（問題なし）
- `timestamp`: `lengths[month-1]` は範囲検査の後、`s[..4]` などは ASCII 検証後。うるう年（2100 は平年、2024 は閏）と
  1970 起算の日数は正しい。`SystemTime::now` / `NewOptions::default` は crate 内に無く、`ooxml-pptx` 側は読み込み経路で呼ばない。
- `Color::spec` の `unwrap` は 6 桁 hex 検証済み。`expect("validated …")` は `validate` が先に保証する。
- `check_json` は位置配列・文字列で書くべき enum のオブジェクト形・XML 禁止文字（token 内を含む）を型デコード前に拒否する。
- `base` 照合は本体を開く前。no-op（props 代入なし・スライスなし）は入力バイトをそのまま返す。`bindings` は wasm32 限定で、
  テンプレート用の 3 関数は変更なし。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 0）

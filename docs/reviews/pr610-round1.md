# PR #610 レビュー（Opus, round 1）

対象: perf/xlsx-style-delta-accept @ af81fcb8

## 結論（先に）
受け入れ条件 `!opaque && (removed < m || added >= m)` は正しい。新しい経路が頼る事実は 2 つで、
「逐語の span の値はすべて `m` 以下」と「`added` に数えた値はすべて出力にあり、`scan_sheet` もそれを数える」。
どちらも #609 の `max(m, added)` が既に頼っていたもので、新しい前提は増えていない。memo の `m` が `None` になるのは
「`scan_sheet` が `s` を 1 つも見つけなかった」場合だけで、「未計算」は外側の `Option` が担い、差分には届かない。
一方、opaque の判定が新しい経路（`m` が `None`、`added >= m`）でも効いていることを固定するテストが無く、
手書き変異が 2 つ生き残る（Minor 1 件）。Blocker/Major はない。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。#609 round 1 の Open question 1 の提案（`m.is_some()` を条件に含める）に対して、PR は `m = None` も受け入れた。
下の「`m` が `None` の意味」のとおり、これは正しい（提案のほうが保守的すぎた）。

## 確認したこと
- **`m` が `None` の意味**: `PartScan.max_s` は `Option<Option<u32>>`。外側の `None` は「census として読んでいない」で、
  `scan_parts` は `m.get(&name)?.max_s` の `?` 相当（`and_then`）でそこで止まり、差分に進まない。内側の値を書くのは
  `e.max_s = Some(scan.max_s)`（`scan_sheet` の結果）と `e.max_s = Some(max_s)`（差分の結果）の 2 か所だけ
  （`styles.rs:635/638`。`PartScan {` を作るのは `:623` だけで、そこでは外側が `None`）。`scan_sheet` の `max_s` は
  `Option::max` の累積で、`None` は「SML の要素の prefix 無し `s`/`style` に `u32` として読める値が 1 つも無い」だけを意味する。
  `scan_sheet` が失敗した場合は `sheet_errors` に入り、活性化自体が `Err` になって memo は作られない。
  `kept` 側も `!is_census || e.max_s.is_some()` で外側の `None` を除いている。「不明」を意味する `None` は差分に届かない。
- **`m` と `added` の数え方**: `scan_sheet` は「`SML_NS` に解決される任意の位置の `c`/`row`（`s`）と `col`（`style`）、
  prefix の無い属性、`normalized_value` を `trim` して `u32`」。`style_value` は「tree の ns が `SML_NS` の `c`/`row`/`col`、
  `QName::new("", …)`、`trim` して `u32`」。範囲は一致する（`sheetData` の外の `col` も両方数える）。
  `added` が数えすぎるのは、tree の ns と出力での束縛が食い違う場合だけ。描き直すタグの `xmlns` は新旧とも opaque、
  作られたノードは親の prefix を使う（下のプローブ P1 の `x:c r="D1"`）。値が `m` を超えうるのは API が書いた属性だけで、
  ソースのまま残る属性は `m` 以下なので、値の綴り（`&#51;` など）の違いも結果に効かない。
- **下限（出力 ≥ `added`）**: `walk` が `rerender` と判定するノードは、シリアライザ（`ooxml-core/src/xml/write.rs` `write_node`）
  が必ず書く。判定が食い違っても、逐語で書かれるタグの属性はソースと同じ値（#609 で確認済み）。コメントや PI は
  `RawItem::Markup` で `added` に入らず、CDATA と作られたテキストはエスケープされるので、`added` は要素の属性からしか来ない。
- **プローブ**（スクラッチのテスト。`Workbook` で編集し、memo ありの活性化と全走査を `dump` と scan で比べた。すべて一致）:
  - P1: `<x:sheetData xmlns:x="SML" xmlns="urn:foo">`（SML は prefix、既定は外の名前空間）で、最大 `s` の行の上に insert、
    最大のセルへの文字列書き込み、`set_style_index(3)` の新しいセル（`x:c` で作られる）: 差分を使い一致。行の削除は全走査。
  - P2: `m = None` のシートで insert、新しいセルの `set_style_index(2)`、`set_column_style_index`（`col/@style`）、
    `set_row_style_index` のあと別の行を削除: すべて差分を使い一致。
  - P3: 描き直す行に `<!-- <c s="99"/> -->`、逐語のセルに `<![CDATA[<c s="50"/>]]>` を置き、insert と文字列書き込み（差分、一致）、
    最大のセルの付け替え（全走査、一致）。
- **`VERIFY_SCAN_MEMO`**: 新しい経路も `activate_inner(memo)` の中の同じ式で、`activate_with` が memo のある活性化を必ず全走査と比べる。
  覆われている。ただし opaque と組み合わさる入力はどのテストにも無い（m1）。
- **Err ⇒ byte-identical**: 差分は読むだけで、新しい拒否は無い。
- **時計**: diff に `Instant::now`/`SystemTime::now` は無い。`tick()` の `Instant::now` は既存の `#[cfg(test)]` 側だけ。
- **手元**（debug、`--all-features`、af81fcb8）: `cargo test -p ooxml-xlsx` は lib 1202 passed / 0 failed、ほかの 55 バイナリもすべて ok。
  `cargo clippy -p ooxml-xlsx --all-targets -- -D warnings` は警告なし。長時間のオラクルは PR 本文の結果を読んだ（reopen の 1 件は既知の #606）。
- 同じファイルに触る open PR はない。

## 手書き変異（`cargo test -p ooxml-xlsx --all-features --lib -- journal registry`、verify on）

| 変異 | 結果 |
| --- | --- |
| M1: `m` が `None` なら opaque でも `Some(added)` を返す | **生き残った**（884 passed） |
| M2: `style_value` の ns の確認を外す（外の名前空間の `c` も `added` に数える） | **生き残った**（884 passed） |
| M3: opaque を `survives` の側だけに掛ける（`(!opaque && survives) \|\| reaches`） | **生き残った**（884 passed） |

M2 は API から外の名前空間の `c`/`row`/`col` を描き直す経路が見つからず、#609 から変わっていない（記録のみ）。
M1 と M3 は m1 のとおり。下の修正案の 2 行を足すと、M1・M3 とも落ちることを確かめた。

## Findings

### m1（Minor）: opaque の判定が新しい受け入れ経路で効いていることを固定するテストが無い
- 根拠: 変異 M1・M3 が journal と registry の全テストを通る。opaque の白箱テスト（`style_delta_tests`）は
  どれも `edited_max_s(&doc, Some(3))` で、`added < 3` のため `reaches` が偽になり、opaque が無くても `None` になる。
  新しい経路では、opaque が名前空間の付け替え（逐語の外の名前空間の `c s="99"` が SML に解決される）に対する唯一の守りで、
  ADR の note も「opaque の規則は変えていない」ことを正しさの前提にしている。
- 修正案: `a_namespace_declaration_on_a_re_rendered_tag_falls_back`（と、できれば `a_moved_or_duplicated_child_falls_back`）に
  `assert_eq!(edited_max_s(&doc, None), None);` と `assert_eq!(edited_max_s(&doc, Some(2)), None);`（`added == m`）を足す。
  手元で M1・M3 がこの 2 行で落ちることを確かめた。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

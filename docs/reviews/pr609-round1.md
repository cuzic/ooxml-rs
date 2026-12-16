# PR #609 レビュー（Opus, round 1）

対象: perf/xlsx-save-style-delta @ 8d12e9d1

## 結論（先に）
`StyleDelta::walk` の「描き直すか」の判定は core `write_node` と一致しており、消えたソーステキストの読み落としは見つからなかった。
数え方のずれはどれも数えすぎ（全走査に落ちる）の側に倒れる。`VERIFY_SCAN_MEMO` は差分経路をすべて覆い、
`c`/`row` 側の手書き変異は落ちた。一方、`col/@style` と opaque（全走査に落とす）経路はスイートのどのテストも通っておらず、
それを外す変異が生き残る（Minor 2 件）。Blocker/Major はない。converged: yes。

## 前ラウンドの解消状況
なし（round 1）。#605 round 1 の m1（detached の判定がテストで固定されていない）は、
`the_scan_memo_is_not_taken_for_a_detached_part` と `ScanMemoIgnoresDetached` 変異で解消済み。

## 確認したこと
- **描き直しの判定とシリアライザ**（`ooxml-core/src/xml/write.rs` `write_node`）:
  - `walk` が呼ばれるのは、root と、`span` が無いか `subtree_dirty` の子だけ。シリアライザが逐語で書かないノードと同じ集合。
  - `rerender` は `own_dirty || span 無し || (自己終了 && 子あり)`。シリアライザの `empty()` は deferred なら deferred content を見る。
    自己終了の deferred ノードは content が空なので、`children()` を展開しても結果は同じ。
  - own が clean で子が dirty のノードは、元の開始タグがそのまま書かれる。差分はこれを数えない。値はソースにあるので `m` 以下で、正しい。
  - `preserves_attribute_spelling` の経路（`render_preserved_tag`）は綴りをソースから借りるが、値は tree の属性。`added` を tree から読むので一致する。
  - own が dirty の deferred ノードは content を逐語で書く。`walk` はタグを処理してから return するので一致する。
  - 閉じタグには属性が無い。prolog と epilog は逐語。
- **消えたテキスト**: 保持される範囲は、clean な子の span、dirty な子の span（中身は再帰で処理）、span のあるテキスト。
  それ以外の content は gap として字句的に読む。Markup（コメント、PI）は逐語で書かれるのに gap に入るが、
  字句リーダーでは Comment/PI イベントなので数えない。`scan_sheet` もコメント内は数えないので一致し、しかも数えすぎの側。
  CDATA、属性値の中の `s=`、`x:s`（`scan_sheet` は prefix 付きの属性を飛ばす）、prefix 付きの `x:c`（数える＝数えすぎ）、
  `&#56;`（数える）、未定義エンティティ（opaque）。どれも見落としの側には倒れない。
- **`may_name_style` の前置フィルタ**: クォート中の `=`、空白や改行を挟んだ `=`、`"s="` の直後に続く属性も見つける。
  偽陰性になるのは prefix 付きの `x:s` だけで、これは `scan_sheet` も数えない。
- **移動と作られたノード**: 順序が逆の子や親の content の外にある子は opaque になる（このチェックが無いと `src[at..r.start]` が panic する）。
  作られたノードの下にある clean な子は `keep` を進めない。そのため元の位置は gap として数えられ、数えすぎの側になる。
  複製は 2 回目の `keep` で opaque になる。
- **名前空間**: `added` は tree の ns（SML）で判定し、属性は `QName::new("", "s")` で読む。`scan_sheet` の
  「SML に解決される要素の、prefix の無い `s`」と同じ。描き直すタグに `xmlns` があれば（新旧どちらでも）opaque になる。
- **ソース＝memo の対象**: `Replaced` のパートは parse できない（`package.rs` `ensure_parsed`）。registry plan で stage した tree は、
  dirty か元の entry と違えば detached になる（`add.rs:1997-2007`）。なので、detached でない Parsed tree の source は Base。
  replay と rebuild は Base から開き直し、memo は保存のたびに差し替わり、失敗した保存では消える（#605 で確認済み）。
- **`VERIFY_SCAN_MEMO`**: 差分は `activate_inner(memo)` の中で動き、`activate_with` は memo があれば必ず全走査と dump、パートごとの scan を比べる。
  差分経路はすべて覆われている。
- **Err ⇒ byte-identical**: 差分は読むだけで、tree も保存の状態も変えない（`children()` で自己終了の deferred ノードを展開しうるが、出力は変わらない）。
  新しい拒否は無い。既存の `a_failed_or_panicking_save_changes_nothing*` は通った。
- **時計**: 新しい `tick()`/`prof()` が呼ぶ `Instant::now` は `#[cfg(test)]` 側だけ。`wasm_guard` も通った。
- **手元**（debug、`--all-features`）: `cargo test -p ooxml-xlsx` は lib 1193 passed / 0 failed、他もすべて ok。`cargo clippy -p ooxml-xlsx --all-targets` は警告なし。
- 同じファイルに触る open PR はない。

## 手書き変異（`cargo test -p ooxml-xlsx --lib -- journal`、verify on）

| 変異 | 結果 |
| --- | --- |
| A: `add_removed_text` で `row` を数えない | killed: 6 件（bisim、`structural::maps_and_ids` など。`styles.rs:1057/1058` の verify assert） |
| B: `add_removed_text` で `col` を数えない | **生き残った**（794 passed） |
| C: 最後の子の後ろの gap を読まない | killed: 13 件 |
| D: `added` を数えない | killed: 15 件以上 |
| E: `style_value` で `col` を読まない | **生き残った**（794 passed） |
| F: 元のタグの `xmlns` で opaque にしない | **生き残った**（`journal registry`、872 passed） |
| G: 順序が逆か外にある子で panic させる | **生き残った**（一度も到達しない） |
| H: `opaque` を無視する | **生き残った**（872 passed） |

## Findings

### m1（Minor）: `col/@style` の差分経路を通るテストが無い
- 根拠: 変異 B と E が journal の全テストを通る。fixture の `col style="1"` は、どのシートでも最大値ではない
  （`fixtures.rs:189` は `row s="2"` が最大）。読んだ限りでは挙動は正しい（`c`/`row` と同じコード）。それでも、
  `delete_cols` で最大の `style` を持つ `col` が消える経路と、`insert_cols` で描き直される経路は、`VERIFY_SCAN_MEMO` でも一度も比べられていない。
- 修正案: `delta_base` に `<cols><col min="2" max="2" style="4"/></cols>`（シートの最大値）を持つシートを足す。
  `delete_cols`（全走査に落ちる）と `insert_cols` の後ろ側への書き込み（差分を使う）を、verify on で `edited_sheet_saves_...` に足す。
  変異 B を `mutant_hooks` に入れ、`kept_after` で落ちることを確かめる。

### m2（Minor）: opaque（全走査に落とす）経路を通るテストが無い
- 根拠: 変異 F・G・H が生き残る。スイートでは、名前空間宣言を持つタグの描き直しも、子の移動も、字句的に読めない gap も起きていない。
  opaque は正しさの要（名前空間の付け替え）でもあり、panic の防止（逆順の `keep` での `src[at..r.start]`）でもある。
  ここが外れても、いまは何も落ちない。
- 修正案: `StyleDelta` の白箱単体テストを足す。`XmlDocument::parse` した tree で、(a) 子を入れ替えて逆順にする、
  (b) 描き直すタグに `xmlns:x` を足す、(c) gap に `&bogus;` を入れる。どれも `edited_max_s` が `None` を返すことを確かめる。
  H の変異で落ちることも確かめる。

### n1（nit）: `rerender` の判定で `node.children()` を呼ぶと、自己終了の deferred ノードを展開する
- 結果は変わらない（content は空）。シリアライザに合わせて `is_deferred()` なら空とみなすか、そうしている理由をコメントに書くとよい。

## Open question 1 についての意見（収束判定とは別）
**入れてよい。** 条件は `!opaque && m.is_some() && (removed < m || added >= m)`。
- 正しさ: ソースの SML の `s` はすべて `m` 以下。出力は「逐語で残ったソース（どれも `m` 以下）」と「描き直したノード（`added`）」でできている。
  描き直したノードはすべて書かれるので、`added >= m` なら出力の最大値は `added` そのもの、つまり `max(m, added)`。
  消えた値は関係ない。字句的に数えた `removed` が `m` を超える場合（外の名前空間の `c`）も同じ。
- **opaque の条件は外さないこと**。名前空間の付け替えで、逐語のソースのうち `m` の計算に入っていなかった要素（外の名前空間の `c s="99"`）が
  SML に解決されると、`m` 以下という前提が崩れる。
- `m` が `None`（ソースに `s` が無い）のときも、opaque でなければ結果は `added` で正確になる。いまは全走査に落ちる。
- テスト: 最大の `s` を持つセルより上での `insert_rows`（`removed == m`、`added == m`、差分を使う）。
  `StyleIndex(0)` で最大値を消す既存のケース（`added < m`、全走査）はそのまま残す。変異として「`added >= m - 1` でも通す」を用意し、
  `kept_after` で落ちることを確かめる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

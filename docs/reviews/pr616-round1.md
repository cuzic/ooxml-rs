# PR #616 レビュー（Opus, round 1）

対象: perf/xlsx-first-save-sst @ c11c5cf294f3f7752246aa95f0cdc86c73c6d5d8

## 結論（先に）
Blocker と Major は見つからなかった。`edited_shared` は core の serializer（`write_node` / `write_child` /
`render_preserved_tag`）の動きと一対一に対応しており、手で作った入力（属性の正規化、エンティティ、CDATA・
コメント・PI の中の `<c t="s">`、属性値の中の `>` と `&lt;c`、extLst の中の SML `c`、prefix 付き root、
sheetData での default 名前空間の再宣言、セルの移動・コピー・行の並べ替え）でも、全シートを読む有効化との
食い違いは出なかった。`sst_scan` の寿命も、Base が変わる経路（Rebase、reopen、失敗した保存、リプレイ）では
すべて捨てるか作り直していて、古い件数を使う経路は見つからなかった。
ただし、opaque に落とすための守り 3 つは、外しても suite が落ちない（m1）。converged: yes。

## 前ラウンドの解消状況
（round 1 なので無し）

## 確かめたこと

- **手元**: head c11c5cf2 で、変異を入れた状態で `cargo test -p ooxml-xlsx --all-features --lib` を 3 回回した
  （下の変異 A/B/C）。PR の lib テスト 1,226 件はどの回も全部通過した（落ちたのは自分のプローブだけ）。
  clippy は手元で回していない。CI の Rust ジョブはこの時点で pending で、ほかのジョブは緑。
- **serializer との対応（コードを読んで確かめたこと）**:
  - span があり `subtree_dirty` でないノードは verbatim になる。walk もこれを `keep` するだけ。
  - re-render の条件は、`own_dirty`、span が無い、または自己終了タグが子を持った場合。deferred な内容は
    `deferred_content` の判定と一致する。walk の `is_deferred` での早期 return も、verbatim になる内容と合っている。
  - `render_preserved_tag` は元の綴り（`t="&#115;"` など）を残すが、値は正規化して照合している。そのため
    scan の正規化 + trim と、木の値の trim は一致する。preserved でないときは `escape_attr` が `\t\n\r` を
    文字参照にするので、ここでも trim 後の値は変わらない。
  - `Markup`（コメント・PI）は `keep` されないので、ギャップとして読まれる。ただし reader では Comment/PI の
    イベントになり、`c` として数えられることは無い。CDATA の中も同じ。
  - 外へ移したセル（行を消して、その `c` を sheetData の直下へ）は、行の残りの部分だけがギャップになるので
    正しく数える。コピー、順序の入れ替え、別の行への挿入は `keep` の順序・範囲の検査で opaque になる。
  - 未束縛の prefix は core の parse が拒否する（`parse.rs` の "unbound prefix"）。そのため、
    `attr(QName("", "t"))` が prefix 付きの属性に当たることは無い。
- **プローブ**（一時的なテストで、コミットしていない。各ケースで `VERIFY_SST_SCAN` を切って
  `activate_with(Some(open の counts))` と `activate` を直接比べた）:
  - 木を直接編集したもの: BODY の 4 行をそれぞれ削除、ext / extLst の削除、`c` を外へ移動、`c` を末尾や別の行へ
    コピー、行の並べ替え、extLst の ext を sheetData へ移動、default を `urn:o` に再宣言した ext の削除。
  - Journal の op 列（Rebase / Reopen の両方）: 値の書き込み、行・列の挿入と削除、文字列の書き込み。
    次の 3 種類のシートで行った。
    - `x:` だけで SML を書くシート
    - root が `x:` で、sheetData が `xmlns=SML` を再宣言するシート
    - 行に `xmlns:q` があり、`c` に `q:t="s"` があるシート
  - シート操作の列: Sheet2 を削除 → 新しいシートを追加（同じ `sheet2.xml` が detached で作られる）→
    文字列の書き込み → rename → move → 行の削除。各 op の後に保存した。
  - すべて一致した。counts が使われたシート数も期待どおりだった（detached の新しいシートは読む）。
- **寿命**: `save` の最初に `take` するので、失敗した保存の後は None になる（recover のリプレイは古い Base から
  作るので、残しても正しいが、捨てるのは安全側）。Rebase で成功した後も None。reopen の後は、作り直した shadow
  の `base_counts_and_memo` の値を入れる。rebase で済んで shadow が残る経路（`Some((None, …))`）は None のまま。
  truncate はリプレイで `open_shadow(&self.base)` から作り直し、base は保存でしか変わらないので、counts は有効なまま。
  文字列の書き込みで registry が先に有効になった場合、R4 は有効化しない。後で構造操作が registry を落としても、
  パートごとの判定（detached、Replaced、dirty）でその時の状態に合わせる。
- **エラー・上限**: counts を取るパートは、open（または reopen）のときに同じ `parse_options` の上限で
  `read_part` を通過している。編集済みの木は main でも上限なしで serialize されるので、変わらない。
  `compact_sst_with` は有効化のエラーを握りつぶすので、Ok/Err の区別だけが出力に効く。これは `VERIFY_SST_SCAN` が
  比べている。新しい拒否も、Err の経路の変化も無い。
- **refs を誤ったときの影響**（重大度の判断のため）: `refs` は保持される registry と `sst_counts_after_compaction`
  に入り、次の保存の `count = base_count + (counted - base.refs)` と reset の判定に効く。つまり、件数を誤ると
  後の保存で `@count` が黙って変わる。それを防いでいるのは、下の守りと `VERIFY_SST_SCAN` だけになる。
- **計測**: `open_cost` の書き込みは `Number`（`measure.rs:1252`）なので、R4 で有効化が起きる。R4 の phase が
  526→93 ms と、全読みが無くなった分だけ減っており、主張と合っている。main と同じ `measure.rs` の変更を当て、
  1 回の `heavy.sh` の中で続けて測っていて、負荷平均も書いてある。手順は妥当。最初の書き込みが文字列だと
  恩恵が無いこと（`edit.rs` の有効化）は、PR の Open questions に書いてある。

## 手書き変異（どれもコミットしていない）

| 変異 | 内容 | PR の suite（lib 全体） | プローブ |
| --- | --- | --- | --- |
| A | `keep` の検査から `r.start < at` を外す（順序外・重なりを許す） | 1,226 件通過。**survived** | `c` のコピーで食い違い（killed） |
| B | `removed_text` の `text.contains("xmlns")` を外す | 1,226 件通過。**survived** | `xmlns="urn:o"` の ext の削除で食い違い（killed） |
| C | `count_t` の `a.key.prefix().is_some()` の除外を外す | 1,226 件通過。**survived** | `q:t="s"` を持つセルの書き換えで食い違い（killed） |

どれも、プローブでは `refs` が全読みと食い違う。つまり、守りは実際に必要で、等価変異ではない。

## Findings

### m1（Minor）: opaque に落とす守り 3 つと prefix 付き `t` の除外に、それを確かめるテストが無い
- 根拠: 上の変異 A/B/C は、どれも `cargo test -p ooxml-xlsx --all-features --lib` の全件（`VERIFY_SST_SCAN` は
  on）を通る。PR のテストが確かめているのは、prefix 付きの `x:c` での fallback、trim、`inner` の取り方だけ。
  今のコードの挙動は正しい（プローブで確認済み）。ただ、外しても気づけない守りが件数の正しさを支えていて、
  誤ると後の保存の `@count` が黙って変わる。
- 修正案: `journal/tests/sst_scan.rs` に、木を直接編集するケースを足し、それぞれで `activate_with` と `activate`
  を直接比べる（検証は off）。足すケースは次の 3 つ。
  - (a) 行を残したまま、その `c` を sheetData の末尾へコピーする（`insert_element_at`）。opaque になり、
    数が一致することを見る。
  - (b) `<ext uri="u" xmlns="urn:o"><c t="s"/></ext>` の削除。
  - (c) 行に `xmlns:q` を宣言したシートで、`t="s" q:t="s"` を持つセルを数値にする op。
  これで A/B/C が落ちることを確かめる。

### n1（nit）: #615 と ADR-0024 の末尾、`measure.rs` が重なる
- 根拠: #615（`perf/xlsx-sheet-state-narrow`）も `docs/adr/0024-xlsx-edit-journal.md` の末尾に note を追記し、
  `journal/tests/measure.rs` に触れている。後にマージする方で、テキストの衝突が出る。
- 修正案: 対応は不要。マージの順番だけ意識する（後の方で main を取り込み、両方の note を残す）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

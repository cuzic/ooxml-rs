# PR #671 レビュー（Opus, round 1）

対象: test/xlsx-oracle-rename-bytes @ ac0a496a5f379d55c6315155d3e046ac43380926

## 結論（先に）
テストのみの PR で、製品コードには触れていない。並べ替えで意味が変わらないための条件（表の名前を参照する op が無い、行の操作は表より下、copy は `Sheet2`、rename の両側で同じセルを書かない）は正しく、除外した入力にも本物の差は見つからなかった。skip は 1,000 件中 0 件だった。生成器の位置による除外を外して 300 件を回すと、除外にかかったのは 48 件で、47 件はバイトが一致した。残りの 1 件は ADR-0024 C7/R3 に書かれた epoch の形だった。
ただし、PR 本文と ADR の note にある「48 件で殺された」は、乱数の種によって成り立たないことがある。#664 の変異は 8 回中 3 回しか落ちない（m1）。どちらの変異も #668 の固定テストが確実に殺すので、Major にはしない。
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）。

## 前ラウンドの解消状況
初回。#670 は pr668-round1 の P1・P4 と「oracle の検出力」の節から来ている。そこで提案した形（rename を先頭に移した session とのバイト比較、oracle 13 に rename を足す）が、そのまま入っている。

## 検証
プローブと変異はコミットしていない。変異は環境変数で切り替える形で、1 回のビルドにまとめた。debug、ローカルの負荷平均は 7〜12。

### 1. 並べ替えが意味を変えない条件（重点 1）
- **表の名前・範囲**: セルの op の対象は `A1–A5 A8 B6 D1 D2`（Sheet1）、`A2 B1`（Sheet2）、`A2 C1`（Cp）。どれも `E1:F3` と `G1:G3` の外にある。行の op は `at` が 0 始まりの 3..10（4 行目から 11 行目）で、表（1〜3 行目）より下にある。STATS を出すプローブで数えると、行の op は 300 件中で一度も拒否されなかった。挿入も削除も、実際に当たっている。
- **rename が parse し直すシート**: Sheet1 だけである。Sheet2 の数式（`Sheet1!A2+Sheet2!A2`）とそのコピーは表を名指さないので、copy の検査（`copy_has_no_s0`）は rename の位置とは関係なく効く。
- **skip の件数**: `prop_assume` で捨てるのは、行の移動の後に同じ id のセルを rename の両側で書くケースである。この skip は 48 件で 0、1,000 件でも 0 だった。そうしたケースは、生成器の位置による除外（`session_s` の `first`）が先に落としている。
- **除外が隠すもの**: 位置による除外を外す変異（NODEDUP）で 300 件を回した。prop_assume にかかったのは 48 件で、そのうち 47 件はバイトが一致した。差が出た 1 件は次の形である。`A2 ClearValue` → rename → `A2 = 3` → `A2 = 2`（Base の値に戻す）。結果は `<c r="A2" s="0">`（`t="n"` が落ちる）で、Sheet2!A1 のキャッシュが落ちる。pr668-round1 の P3 と同じで、ADR-0024 §7.1 C7/R3 の「後の epoch の snapshot に戻したセル」に当たる。本物の差を隠してはいない。
- `cell_key` は `&self` なので、鍵を取っても Journal は変わらない。拒否された op の鍵も数えるが、そのせいで起きるのは余分な skip だけである（実測では 0）。

### 2. fixture の変更の影響（重点 2）
`A2`・`A4` に `s="0"` を足すのは、新しいモジュールの中の `base()` だけである。`tables::sales_base()` は変わっていない。PR の差分は `rename_bytes.rs`、`tests/mod.rs` の 1 行、ADR の段落だけなので、既存のテストへの影響は無い。`rezip_replace` は置き換える文字列がちょうど 1 回出ることを assert するので、fixture が変わって置き換えが黙って外れることも無い。

### 3. 検出力（重点 3）
48 件（CI の既定）で、proptest-regressions のファイルを毎回消して 8 回ずつ回した。

| 変異 | rename order | oracle 13 across renames | 既存の固定テスト |
| --- | --- | --- | --- |
| notags: `c7_bases` が `rename_tags` を読まない（#668 の変異） | 8/8 | 0/8 | — |
| tagnone: rename の直前に取るタグを全部 `None` にする | 8/8 | 0/8 | — |
| order: rename のタグを持つセルの属性を並べ替えない（Base の順にしない） | 8/8 | 0/8 | — |
| nobase: `c7_bases` の no-Base を落とす（#664 の変異） | **3/8** | 0/8 | `tables::no_base_wins_over_a_rename_tag` が殺す |
| noclear: save で `rename_tags` を消さない | 0/8 | **6/8** | `tables::a_save_clears_the_rename_tags` が殺す |
| last: 後の rename のタグで上書きする（`insert`） | 0/8 | 0/8 | `tables::the_first_rename_keeps_the_base_tag` が殺す |
| orderall: C7 の属性の並べ替えを全部やめる | 0/1 | 0/1 | （差分 oracle では両側が同じになる。対象外） |

- 最初の 1 回では、nobase と noclear も 48 件で生き残った。そのときは失敗した種が `proptest-regressions/journal/tests/rename_bytes.txt` に残り、後の実行でそれが再生された。PR の「殺された」が再現しないことがあるのは、このためだと思われる。
- last は、構造上この oracle では見えない。違いが出るのは、同じセルを 2 つの rename の間でも書いたときだけで、生成器はその形を除外している。

### 4. CI の時間（重点 4）
- ローカルの debug（負荷平均 8〜12）では、rename order が 5.5 s、oracle 13 across renames が 9.9 s だった。1,000 件の rename order は 116 s だった。PR の数値（6.7 s・11.7 s）と合う。
- CI の `cargo test` の ooxml-xlsx lib は、この PR で 2,218 s だった。main の 2 回は 1,787 s、ほかの PR では 1,708〜2,901 s だった。run ごとのばらつきが大きく、この PR の分（数十秒）は見分けられない。問題にしない。

### 5. #669（行・列の属性）の扱い（重点 5）
生成器は `row`・`col` の属性の op（`Hidden`・`Height` など）を引かない。そのため、#672 の修正（rename の前の行・列のタグ）はこの oracle では守られない。#672 は固定テストを 2 本足している。#672 のマージの後に、生成器に行の属性の op を足すのがよい（m3）。#672 は `journal/tests/tables.rs` に触れるが、この PR が使う `rename`・`rename_col`・`sales_base` は変えないので、衝突しない。

## Findings

### m1（Minor）: 「48 件で殺される」は確率的で、#664 の変異は 3/8 しか落ちない
- 根拠: 検証 3。copy の後に Cp のセルを書くケースは、全体の約 9%（STATS で 300 件中 27 件）しか無い。そのため nobase は 48 件で 8 回中 3 回しか落ちない。noclear も oracle 13 で 6/8 である。PR 本文の表と ADR の note（「with the no-Base entries of `c7_bases` dropped (#664), its copy check fails; with `rename_tags` kept over a save, (a) fails」）は、毎回落ちると読める。どちらの変異も #668 の固定テストが確実に殺すので、挙動を守る線は残っている。
- 修正案: Cp のセルの op の重みを上げる（例: copy を引いたら、その後の op の一部を sheet 2 に向ける）か、note の書き方を「48 件では確率的に落ちる。確実に守るのは `tables::no_base_wins_over_a_rename_tag` と `a_save_clears_the_rename_tags`」に改める。

### m2（Minor）: 「最初の rename のタグが勝つ」は、この oracle の構造上見えない。その点が note に無い
- 根拠: 変異 last は、rename order でも oracle 13 でも 0/8 だった。違いが出るのは同じセルを rename の両側で書く形だけで、生成器（と skip）はその形を除外している。守っているのは固定テスト `the_first_rename_keeps_the_base_tag` だけである。
- 修正案: ADR の note に「(b) は rename の両側で同じセルを書く形を除くので、`rename_tags` の最初のタグが勝つ規則は固定テストが守る」と 1 文足す。

### m3（Minor）: 行・列の属性（#669 / #672）が生成器に無い
- 根拠: 検証 5。
- 修正案: #672 のマージの後の follow-up にする。`op_s` に `Hidden(true)`・`Height` の行の op（Sheet1、表より下の行）を足す。

### n1（nit）: oracle 13 の L2 は `rename_table_column` を引かず、L2 の rename の約 1/8 は拒否になる
- 根拠: `r2 = [rename("Ts","Tu"), rename("Sales","Tv")]`。L1 が `rename_col` だけで終わると表は `Sales` のままで、L2 の rename が 1 つなら `Ts→Tu` は拒否になる。拒否の一致も比べているので誤りではないが、列の rename は L2 に一度も出ない。
- 修正案: L2 の候補に、そのとき残っている名前に対する `rename_col` を足す。

## 他の open PR との干渉
- #672（fix/xlsx-rename-table-rowcol-c7）: `journal/tests/tables.rs` などに触れる。この PR が使う helper は変えないので、衝突しない。ADR は #672 が 0031、この PR が 0024 で、重ならない。

## CI（読んだだけ）
@ ac0a496a: `test, clippy, codegen --check (Rust 1.99)` を含む 13 件がすべて成功している。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）

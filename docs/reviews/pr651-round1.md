# PR #651 レビュー（Opus, round 1）

対象: `perf/xlsx-copy-sheet-c2` @ `c973cc6fe0276a759d3a4a435bce4d650acf2321`
（base は main `99a6b626`。`git merge-tree` で衝突なし。ADR-0031 §8・§9 C2・C1/C2 の post-acceptance notes、owner 決定 F2、
`docs/reviews/pr639-round*.md`、ADR-0032 の M6・G2/G3、ADR-0033 の R1 と照合）。
CI は `test, clippy, codegen --check` が pending で、ほかのジョブは緑。長い oracle は回していない。
手元では `ooxml-xlsx` の lib テスト（変異 1 を入れた状態で全件。それ以外は対象を絞った実行）、一時プローブ 2 本、手書き変異 3 つを回した。

## 結論（先に）

3 つの速度改善は、どれも main と出力が同じになる理由が構造から言える。item 1 は、`Location::matches` が Worksheet の行を
深さまで一致させる（anchored）ので、`sheetData` の下で式の位置になりうるのは `row/c/f`（行 4）だけである。行 4 は接頭辞を
書き換えないので、表をコピーしないときに書き換えるものは無い。item 3 は、パーサと `scan_sheet` が同じ `with_checks(true)` と
`normalized_value(Implicit1_0)` を使い、木は値を展開済みで持ち、xlsx は遅延展開を使わない。item 4 の census の再利用は、
`verify_narrow` と M6 の検査が全テストで比べている。プローブ（引用符の要るシート名、共有式・配列式、`x:` 接頭辞の行とセル、
inline 文字列、`t="&#x73;"`、DV と x14 の `xm:f`、セッションで dirty になった木）でも、速い経路と古い経路のバイトは一致した。
**converged: yes**（Blocker 0 / Major 0 / Minor 2 / nit 1）。マージは CI の `test, clippy, codegen --check` が緑になってから。

## 前ラウンドの解消状況

初回のため無し。PR #639 round 2 の m3（oracle 11 の F/noise の op）は C2 の範囲外で、この PR では扱っていない（follow-up のまま）。

## 確かめたこと（指摘なし）

- **item 1 の等価性**: `find` は Worksheet の行を anchored で照合する（`locations.rs:126`、`path.len() == self.path.len()`）。
  そのため `sheetData` の下で一致しうる行は、`path[1] == sheetData` の行だけになる。`sheet_data_holds_only_cell_formulas` は、
  属性付きの行も含めて、その行が行 4 だけであることを固定している。古い walk は、`sheetData` の下では `value()` の `find` が
  外れるか、行 4 で `prefixes=false` になる。表が無ければ `rewrite` は `None` を返し、拒否も出さない。したがって、スキップで
  Ok/Err は変わらない。表があるときの速い walk は、実際の名前を path に積んで `f` を訪ねる。`row` 以外の子や名前空間違いの `f` は
  `find` で外れるので、結果は全体の walk と同じになる。ADR §8 の「別名のバイト前置フィルタ」を省いたことは note に書かれている
  （速さだけの差で、安全側）。
- **item 3 の等価性**: `t="s"` でないセル、`is` の inline、空の `v`、`t="str"` は、どちらの方法でも数えない（`t` だけを見る）。
  `x:` 接頭辞の SML 要素は、どちらも名前空間で解決する。`&#115;`、`&#x73;`、前後の空白は、どちらも正規化と trim で `s` になる。
  属性の重複は、パーサも `with_checks(true)` で拒否する。UTF-16 も、パーサの `checked_source` が拒否する。「解析できたテキストは
  走査できる」という前提が崩れる入力は見つからなかった。`parsed_part` が `Some` の part は、clean なら原文、dirty か detached なら
  serialize したものを `read_part` が返す。どちらも木と同じ内容なので、`shared_in_part` は以前の読み方と一致する。
  ooxml-xlsx は `with_defer` を使わないので、木を歩いても遅延展開でメモリが増えることは無い。
- **item 4 と census・M6・R1**: copy の map は `add_sheet` と同じ形で、`maps_sheets` が part と kind を確かめる。コピー元と他の
  シートの slice は、`is_clean`（`replaced` と `disturbed`）を満たすときだけ移される。セッションで編集したシートは `disturbed` で
  読み直される。live 側の `touched` は `Change::touched`（strip を含む）で、`finish` が `revs_before` を入れるので M6 の検査も走る。
  `rows: None` なので、R1 の経路（行索引の移動）には入らない。fork 側の `touched`（`preview_touched`）は workbook part だけになる。
  これを空集合にする変異は生き残ったが、等価変異である。preview は census シートを stage しないので（M6 の検査が全テストで
  それを確かめている）、`touched` が効くのは sst と `side_touched` だけで、どちらにもこの集合は関わらない。
- **出力**: 一時プローブ `rev651_probe_fast_equals_old`（コミットしていない）で確かめた。シート `My 'Sheet` に表 `Tab`、
  `SUM(Tab[a])`・`'My ''Sheet'!A2+Other!A1`・`[#This Row]`、共有式（マスターと子）、配列式、`<x:row>/<x:c t="s">`、
  `<x:f>Tab[[#Headers],[a]]&amp;"&gt;'"</x:f>`、inline 文字列、`t="str"`、`t="&#x73;"`、DV の `formula1`、x14 条件付き書式の `xm:f` を
  置いた。もう 1 枚の `Other` はそれを参照する。2 シート × 位置 0..=2 の 6 通りで、速い経路と古い経路（`FULL_WALK`、
  `TREE_COUNT_OFF`、`NARROW_OFF`）のバイトが一致した。検証スイッチも panic しなかった。
- **sst/@count**: 一時プローブ `rev651_probe_dirty_session` で確かめた。2 シートに `set_string` と `set_number` をして dirty にしてから
  コピーした。速い経路と古い経路のバイトは一致し、`sst/@count`（10）は出力の全シートを走査した数と等しかった。
- **他の open PR**: #649 は `edit.rs`・`table_rename.rs`・ADR-0031 に触る。`table_rename.rs` は `stage_shared_string_count` を
  呼ぶが、関数自体には触れていない。ADR-0031 の note は別の箇所なので、衝突はしない。後からマージする側は main を取り込み直すこと。

## Findings

### m1（Minor）: `stage_shared_string_count` の dirty な木を数える新しい経路を、決定的に固定するテストが無い
- 根拠: `shared_in_part` が木を数える経路は、copy・`table_rename`・`add_sheet` など 5 か所から呼ばれる。`VERIFY_TREE_COUNT` は、
  木の数を同じ木の serialize と比べるだけである。そのため「間違ったテキスト（例: dirty な木の原文）を数える」誤りは見えない。
  手書き変異 1（`Some(doc) => shared_in_tree(&XmlDocument::parse(doc.source().as_bytes())?)`、つまり dirty な木の編集前の原文を数える）を
  入れて lib を全件回した。落ちたのは乱数の `oracle12_under_the_default_policy_with_structural_ops` 1 本だけで、PR のテストは
  どれも落ちなかった。
- 修正案: 上の `rev651_probe_dirty_session` の形で決定的なテストを足す（セッションでコピー元以外のシートに `t="s"` を書き、
  `copy_sheet` と `rename_table` の後で `sst/@count` が出力の走査と等しいことを確かめる）。変異 1 がそのテストで落ちることも確かめる。

### m2（Minor）: `the_fast_paths_write_the_old_bytes` の 7 ブックには、item 1 と item 3 の難しい形がほとんど無い
- 根拠: `book()` の表の式は 1 行目の `SUM(Sales[h1])` だけである。fixture には、行をまたぐ表の式、共有式の子、配列式、`x:` 接頭辞、
  引用符の要るシート名、DV や x14 の式を同じシートに持つものが無い（`o1_arrays` と `NewStyleConditionalFormattings` が一部だけ持つ）。
  等価性は構造からも言えるし、プローブも通ったので、挙動の誤りではない。ただし、後で `sheetData` のスキップ条件や
  `shared_in_tree` を変えたときの安全網が薄い。
- 修正案: 上の `rev_book()`（プローブの入力）を 8 冊目として `inputs` に足す。全位置で比べること。

### n1（nit）: `sheet_data_holds_only_cell_formulas` は、Worksheet の行が anchored で照合されることを固定していない
- 根拠: このテストの 2 つ目の assert は「行の path が `worksheet` で始まる」ことしか見ていない。スキップが正しいのは
  `matches` の `anchored`（Worksheet が除外リストに無いこと）による。Worksheet を unanchored に変えても、このテストは通る。
- 修正案: `find(PartKind::Worksheet, <worksheet/sheetData/row/c/extLst/ext/... の深い path>, …)` が `None` になる assert を足す。
  または `Location::matches` の除外リストに Worksheet が無いことを assert する。

## 計測の読み方（重点 4）

- 6 回の実行は「main → C2」を交互にした。その間に負荷平均は 23 → 13 と下がり続けたので、各組で後に走った C2 が少し有利になる。
  ただし main の 3 回（7,178 → 7,612 → 7,798 ms）は、負荷が下がっているのに遅くなっている。負荷の向きと値の向きが逆なので、
  この偏りは差（約 3.4 s）と比べて小さい。負荷がほぼ一定（14.4 → 15.4）だった no-session の組は 8,410 対 4,122 ms で、比は約 2.0 倍。
  **比で 1.7〜2.0 倍の短縮は信用してよい。** 絶対値（4.0〜4.4 s）は高負荷でのものなので、S1 の 6.9 s や Q7 の 2.3 s とは直接比べられない。
- Journal の save+rebase の差（3,184〜3,340 ms 対 3,149〜3,445 ms）はノイズの範囲で、「変わらない」という PR の読みは正しい。
- フェーズ別の表は、負荷 67 → 28 の中での warm な 1 回なので、PR のとおり比だけを読む。Q7 を閉じる判断（2.3 s に届いたか）は、
  item 2 か census のどちらかを入れた後に、負荷平均 4 未満で測り直してから行う。

## Open questions への推奨（Claude 向け）

1. **item 2（parse 0.7 s + 再 parse 0.7 s）**: 今は (C) とし、続けて安い一歩を足す。shadow がコピー元を **clean** な木で持っている
   （`parsed_part` があり、`!is_dirty()` で、detached でない）ときは、その木を読み取り側（guards、ids、refs の walk）に使う。
   その木の `source()` は `read_part` が返す原文と同じなので、パッチの span も同じになり、出力は変わらない。セッションの無い場合
   （コピー元が最初に見えるシート）では、parse の 0.7 s が消える。(B) はパッチの書き方と lens の書き方の二重化になり、検査も
   要るので勧めない。(A) は `ooxml-core` の API を足すことになる（ADR-0001/0002 の note と python-pptx オラクル）。Q7 は
   「報告するが gate にしない」目標なので、(A) は owner が 2.3 s を求めるときだけ行う。**owner に聞くのはこの 1 点だけでよい**
   （「Q7 の 2.3 s のために core API (A) を足すか」）。
2. **census の引き継ぎ**: (B) を勧める。`formula_census` が、clean な木も dirty な木と同じように歩く。copy の fork と live（0.68 + 0.70 s）
   だけでなく、save の rebase（0.79 s）とすべての rebuild に効く。等価性の根拠は、dirty な木で既に頼っているものと同じである。
   clean な木と原文の一致は構造上成り立つ。別のユニットとし、`VERIFY_*` スイッチ（clean な木では text の走査とも比べる）と変異を
   付ける。出力も API も変わらないので、Claude が決めてよい。(A) は Journal の strip しないコピーにしか効かない。
3. **item 5（`invalidate`）**: プロファイルを follow-up の Issue にする。決めることは無い。
4. **コピー後の save（3.3 s）**: (A) を勧める。item 3 と同じ形で、変わるのはテスト側の `read_counts` の固定値だけである。
   (B) は ADR-0032 §3 の「`TextMemo::record` は現在の archive の entry だけ」という不変条件に例外を作るので、避ける。
   R4 で一番大きい `compact_styles_deferred`（0.57 s）は、先にプロファイルする。付け足しとして、`stage_shared_string_count` の
   raw な part と clean な木は `TextMemo` の `shared` を引ける（`text_memo::current`）。そうすれば、構造編集のたびに大きな raw シートを
   走査し直さずに済む。これも F2（毎回数え直す）の範囲内で、memo は「数え直した値の記録」にあたる。
5. **staging（0.39 + 0.43 s）**: 37 MiB の木を 2 つの plan に clone している。live の plan には fork の plan から move し、clone を
   1 回にできるかを follow-up の Issue で見る。§8 の外なので、この PR では扱わない。

## 手書き変異（PR とは別）

| 変異 | 結果 |
| --- | --- |
| 1: `shared_in_part` が dirty な木の編集前の原文を数える（`shared_in_tree(&XmlDocument::parse(doc.source().as_bytes())?)`） | **killed**。ただし lib 全件で落ちたのは乱数の `oracle12_under_the_default_policy_with_structural_ops` 1 本だけ。一時プローブ `rev651_probe_dirty_session` でも落ちる（→ m1） |
| 2: fork の narrowed rebuild の `touched` を空集合にする（`preview_touched = Default::default()`） | **survived**（`copy`・`narrow` の 70 本）。上に書いた理由で等価変異。preview が census シートを stage すれば M6 の検査が落とす |
| 3: 表をコピーするときの速い walk が、`sheetData` の最初の `row` だけを訪ねる（`node.elements().take(1)`） | **killed**（`journal::tests::copy::table_renames_around_a_copy`。`VERIFY_FAST_WALK` の比較で落ちる） |

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

# PR #720 レビュー（Opus, round 1）

対象: perf/xlsx-u2-style-tree @ d68b006c0092c9adfe44c55d8e4c0db2eedc6408

## 結論（先に）

Open question の memo 記録の規則（clean で detached でない木、つまり `part_rev == Original(doc.source_id())`
の木の walk を記録し、detached の木は記録しない）は ADR-0032 §1/§3 に沿う。
その木の歩いた値は、main が記録していた `scan_sheet(d.source())` と同じテキストを読んだ値になる。
`Original(source_id)` なのに木とテキストが違う経路は、木が clean のまま中身だけ変わる core の不変条件違反しか無い。
その場合は save の raw-copy も壊れるので、U2 で新しく増える危険ではない。
`scan_tree` は `scan_sheet` と同値で、`VERIFY_TREE_COUNT` は walk の全経路で効く（プローブと変異で確認）。
converged: **yes**（Blocker 0 / Major 0 / Minor 2 / nit 1）。

## 確かめたこと

### 1. memo 記録の規則（Open question）

- **鍵の作り方**: `Original(id)` は `Parsed && !dirty && !detached` のときだけ（`Package::rev_of`）。
  `census_tree` は、さらに `id == doc.source_id()` を求める。木の `source_id` がアーカイブの entry id になるのは
  2 か所だけ: `parse_current`（`Original` の part をその entry から parse したとき）と、rebase の確定部分
  （出力に書いた木を、出力の entry に付け替える）。それ以外の parse（`XmlDocument::parse_with`。copy_sheet の
  patch 後の再 parse、#718 の `restore_base_spelling`、table rename の再 parse）は `SourceId::fresh()` になる。
  clone は `source_id` を保つが、別の part に入れると entry の index が違うので一致しない。
  したがって「一致する木」は、その entry のテキストから parse された木か、rebase でそのテキストを書いた木に限られる。
- **木がテキストと違いうる経路**を順に見た。
  - lens の編集: dirty を立てる（`mark_path_dirty`）。この木は `current()` が `None` なので記録しない。
  - `preserve_attribute_spelling`: フラグだけで、属性の値は変えない。rebase の `Keep` で消える。
  - #718 の復元: `parse_with` からの新しい木（fresh id）に lens で書き戻して dirty にする。どちらの場合も
    `id != source_id` か dirty なので、記録しない。
  - rebase の直後と、copy の後の rebase: rebase は、出力に書いたテキストの id を木に付ける。
    それ以後 `read_part` が返すのはその出力の entry なので、木とテキストは同じ。
  - fork: 木も memo も clone し、archive id も共有するので、記録済みの entry はどちらでも正しい。
  - truncate の速い経路（snapshot の restore、`replace_element_at` / `clean_up`）: 木を clean に戻すのは、
    `may_clean` が「タグが source のとおり」と言ったときだけ。core の doc にあるとおり、同じ数の並べ替えは
    見逃す。それでも `max_s` と `t="s"` の数は並べ替えで変わらない。
  - 残る危険は「clean なのに中身が違う」という core の不変条件の違反だけ。その場合は save の raw-copy が
    すでに黙った誤りになるので、U2 で新しく生まれる危険ではない。
- **detached を落とす部分**: 変異 A（detached も記録する、`is_detached` の分岐を消す）は **生き残った**
  （lib 1416 passed）。害は無い: copy_sheet の木は patch 後のテキストから `parse_with` されるので
  `source_id` は fresh。`TextMemo::record` は別アーカイブの id を記録しないので、落とさなくても記録されない。
  → m1。
- **変異 B（dirty の木も記録する）**: dirty の木の値を、その source の鍵で記録する
  （`TextMemo` に鍵を指定する記録を足した）。**殺された**: 34 件が失敗した（`VERIFY_SCAN_MEMO`:
  "the style registry from the scan memo differs from a whole scan"、oracle1/oracle12/bisim/compaction/history など）。
- **変異 C（`census_tree` の id の検査を外し、parse 済みの census シートを全部 walk する）**: 生き残った
  （lib 1417 passed、プローブ込み）。上で見たとおり、`Original(id) != source_id` の clean な木を作る経路はテストに無い。
  core の現状ではそもそも作られない（作られたら save が壊れる）ので、防御として残すのは妥当。
  U1 の `shared_in_part` と同じ関数を使っているので、PR #673 と状況は同じ。指摘にはしない。

### 2. `scan_tree` と `scan_sheet` の同値性

- 属性値: パーサは `normalized_value(Implicit1_0)` で正規化して保持する（`xml/parse.rs`）。`scan_sheet` も同じ。
  そのうえで両方とも `trim` → `parse::<u32>`。名前空間: 要素は解決済みの `SML_NS` だけを見て、属性は接頭辞なしだけを見る。
  `t` は SML の `c` だけ、`s` は `c`/`row`、`style` は `col`。両方とも深さに制限は無い
  （`mc:AlternateContent` の中も `extLst` の中も数える）。
- プローブ（コミットしない）: 次のものを含むシートを開き、copy_sheet → save → save → 丸ごとのスキャンと比べた。
  含めたのは、`style=" 2 "`、接頭辞付き SML の `x:col style`、`s="&#32;4&#9;"`、`x14ac:dyDescent`、
  `y:s="99"`（他の名前空間の属性）、`y:c s="97" t="s"`（他の名前空間の要素）、`t=" s "`、
  `extLst` 内の `x14:c s="96"` と既定名前空間を宣言し直した SML の `c s="6"`、`mc:AlternateContent` の中の
  `row`/`c`（Sheet2）。それに sequential の copy_sheet と `to_bytes`。結果は緑。
  - 同じプローブに変異 D（walk が名前空間と要素名を見ずに `s` を読む）を当てると、開いたときの walk で
    `VERIFY_TREE_COUNT` が落ちる（`left: Some((1, Some(97))) right: Some((1, Some(6)))`）。
    開いたときの walk は実際に走っていて、比較も効いている。
- `VERIFY_TREE_COUNT` は `scan_tree` の中で毎回比べる。tree の分岐（開いたとき、R4 の activation、deferred refresh、
  次のスタイル書き込み）はすべて `scan_tree` を通るので、全経路で効く。比べる相手は `read_part`
  （clean な木なら entry、dirty か detached なら serialize）で、save が書くテキストと同じ。
- **変異 D の扱い**: 実装者の手書き変異（`row` を読まない、名前空間を見ない）も、殺したのは `VERIFY_TREE_COUNT` の
  panic だけ。U1 の `mutant_tree_count_rows_only_is_killed` のように、比較を切ったときに出力か registry の誤りで
  落ちるテストは無い。→ m2。

### 3. read_counts、`Err ⇒ byte-identical`、出力、ADR note

- ピン: open の `sheet_scan` が 3 → 2、`copy: save after copy_sheet` が 2 → 0、新しい `copy: style` /
  `save after style` は main と同じ。本文の「styles.rs を main に戻すとピンが落ちる」と合う。
- 拒否: walk は失敗しない。tree の分岐に入るのは、parse できた木か、serialize したテキストだけ。
  `scan_sheet` がそれを拒否する経路は無い（同じ正規化で、パーサのほうが厳しい）。新しい拒否も、消える拒否も無い。
  `part_ids` は今までどおりテキストを読むので、その拒否の順序も変わらない。
- 出力: registry の値が `VERIFY_TREE_COUNT` で同じと確かめられているので、出力のバイトは変わらない
  （本文の hash も Issue と同じ）。
- ADR-0031 の C2 note: 記録の規則（detached は記録しない、dirty は今までどおり、clean で `Original` なら記録する）が
  書かれていて、実装と合う。

### 4. `history_independence_across_structural_ops` の失敗

- 失敗のメッセージ（`cache: sheet 1001 …: kept <v> (None, "2"), the Base's is None`）は値キャッシュの比較で、
  スタイルの registry とは関係ない。実装者は `styles.rs` を main（c14658ae）の版に戻しても、保存したケースが
  同じく落ちることを確かめている。この PR がコードで変えたのは `styles.rs` だけなので、
  **main 由来と判断する**。regression ファイルがコミットされていないので、ここでは再現していない。
  → **Issue 化を勧める**（ケースの `Fx::Thread` variant 1、`[Copy(0), Plain(Barrier(230,0,0)), Struct{…at:54,count:0}]`。
  シード付きの regression 行を、実装者の手元から Issue に貼ってもらう）。
- 別の既存の問題（main でも再現）: `t="s"` の `c` が `sheetData/row` の外にある Journal の save では、
  `compact_sst_inner` の `debug_assert_eq!(counted, reg.refs)` が落ちる（プローブ: `t="s"` が
  `mc:AlternateContent/…/row/c` と `extLst/ext/c` にあるシートで `left: 3 right: 7`）。
  styles.rs を c14658ae の版に戻しても同じく落ちる。走っている数（`scan_sheet` と同じ、どの深さでも数える）と、
  再計数（`sheetData/row/c` だけ）の定義が違う。release ではアサーションが無く、再計数の値が出力されるので、
  出力は再計数のほう。この PR の範囲外。→ **Issue 化を勧める**。

## Findings

### m1（Minor）: `activate_counting` の detached を落とす分岐は、テストで観測されず、理由も一段ずれている
- 根拠: 変異 A（分岐を消す）で lib 1416 passed。copy の木は `parse_with` からの fresh id なので、
  `TextMemo::record` の archive の検査ですでに記録されない。コメントの「its text is not the source its
  `source_id` names」は正しいが、実際に効いているのは `record` の archive の検査。
- 修正案: 防御として残すなら、コメントに「`record` の archive の検査でも落ちる。将来 detached の木が entry の id を
  持った場合の保険」と書く。または分岐を消して、ADR note の記述を `record` の規則に合わせる。どちらでもよい。

### m2（Minor）: U2 の walk の誤りを、`VERIFY_TREE_COUNT` を切って出力か registry で捉えるテストが無い
- 根拠: U1 には `Hook::TreeCountRowsOnly` と `mutant_tree_count_rows_only_is_killed` がある（比較を切って、
  `sst/@count` の誤りで落ちるのを確かめる）。U2 の変異はすべて `VERIFY_TREE_COUNT` の panic で殺されている。
  比較そのものが壊れた場合（たとえば `#[cfg(test)]` の分岐を誤って消した場合）、それを捉えるものが無い。
- 修正案: `mutant_hooks` に「`scan_tree` が `col/@style` を読まない」などの hook を足す。比較を切った状態で、
  copy の save の後の `registry_is_a_whole_scan`（または次の `xf` の index）が食い違うテストを 1 つ置く。follow-up でよい。

### n1（nit）: `scan_tree` の `let _ = (pkg, part);`
- release で未使用の引数を黙らせるためのもの。`#[cfg_attr(not(test), expect(unused_variables))]` のほうが
  AGENTS.md の方針（`#[expect]`）に合う。好みの範囲。

## 他の open PR との干渉

`registry/styles.rs`、`journal/tests/read_counts.rs`、ADR-0031 に触る open PR は無い。
`git merge-tree` で origin/main（#718 を含む）と衝突しない。

## 判定

converged: **yes**（Blocker 0 / Major 0 / Minor 2 / nit 1）

Open question への答え: この PR の規則（clean で `Original(source_id)` の木の walk は記録する、detached と dirty は
記録しない）で ADR-0032 §3 に沿う。根拠は上の 1.（`source_id` が entry の id になる経路は 2 つだけで、どちらも
木がそのテキストと等しい）と、変異 B が 34 件で殺されること。

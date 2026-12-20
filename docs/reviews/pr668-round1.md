# PR #668 レビュー（Opus, round 1）

対象: fix/xlsx-rename-table-c7 @ 5f79f10817a54f4df3b9f71146457fc3c42e146e

## 結論（先に）
直し方（table rename の直前に、編集済みセルの Base の開始タグを `edited_cell_tags` で取り、`rename_tags` に残し、`c7_bases` として C7 に渡す）は、ADR-0024 C7 の「履歴によらず 1 つの形」に合っている。rename の位置をずらしても出力が同じになることを、差分プローブ 1,500 件で確かめた（修正前は 188 件が違った）。truncate・replay・2 回目の rename・save の後の続き・copy と重なる場合でも、Base にあったセルのバイトが変わる経路は見つからなかった。
指摘はテストの穴が 3 つ（m1〜m3）と、PR が残した行・列の Open question（m4、別 Issue を推奨）だけである。
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 0）。

## 前ラウンドの解消状況
初回。#664 round 1 の「範囲外の観察」（rename の後の Base のセルが `s="0"` のまま）が、この PR の対象である。固定テスト `a_base_cell_after_a_table_rename_is_canonicalized_against_the_base` で直っている。

## 検証

### 1. `rename_tags` の寿命（重点 1）
プローブはどれもコミットしていない。`journal/tests/` に一時モジュールを置き、`sales_base` を変えて使った。`A2` を `<c r="A2" t="n" s="0">`（schema の順でなく、`s="0"` を持つ）にし、`A4` を `<c r="A4" s="0">` にした。
op は乱数で選んだ。対象は Sheet1 の `A1 A2 A3 A4 A5 A8 B6` と、Base に無い `D1 D2`、それに Sheet2 のセルである。種類は値、`StyleIndex(0)`、`Font(bold)`、`ClearValue`、表の外での行の挿入と削除。比べたのは sheet1 と sheet2 のバイトである。

| プローブ | 比べ方 | この PR | 修正前（挿入を消した版） |
| --- | --- | --- | --- |
| P1 rename の位置 | rename を k 番目に入れた save と、先頭に入れた save（先頭なら `rename_tags` は空で、C7 は本当の Base を読む） | 0 / 1,500 | 188 / 1,500 |
| P2 truncate | `pre + rename + post` を rename の前まで truncate した save と、`pre` だけの save | 0 / 500 | 0 / 500 |
| P3 rename 2 回 | `pre + r1 + mid + r2 + post` と、`r1 + r2 + 全部` | 3 / 500（下記。この PR とは関係ない） | 141 / 500 |
| P4 save の後の続き | `pre + r1` を save し、`post + r2` を続けた save と、1 回目の出力を開き直して `r2 + post` を当てた save | 0 / 400 | 70 / 400 |
| P5 rename を通る replay | `pre + r1 + mid + insert_rows(9)` を `insert_rows` の前まで truncate（replay になる）した save と、`pre + r1 + mid` の save | 0 / 400 | — |

- **最初の rename のタグが勝つ**: P3 で確かめた。`or_insert` を `insert` にする変異（下の変異 B）では、P3 の差が 3 件から 7 件に増えた。
- **save と replay で消す**: P4 と P2・P5 で確かめた。save で消さない変異 C は、P4 で 2 件の差になった。
- **失敗・拒否・panic**: タグは `apply_seq` が成功し、`take_structural_calc` が記録を返した後にだけ入る（`journal/tables.rs`）。拒否（`Err(Op)`）と no-op（`Ok(None)`）はローカルの `tags` を捨てる。panic のときは `stale` の印が残り、次の呼び出しの settle が replay する。replay は `rename_tags` を消してから（`replay.rs`）`accept_table` を通して入れ直す（`mod.rs` の replay 側の分岐）。P2 の乱数 op には、拒否される行の削除も入っている。
- **truncate**: `accept_table` は `Fast::default()`（`eligible: false`）なので、rename を切る truncate は必ず replay になる。rename を残して後ろだけを切る fast path では、`rename_tags` が残るのが正しい（rename はまだ log にある）。
- **rename の後の行の挿入・削除**: タグは `CellKey`（id）で持ち、`c7_bases` が save の時点の位置に直す。死んだ id は `cell_index` が `None` になって落ちる。P1・P3 の乱数 op に入っている。
- **copy と重なる場合**: 固定プローブで確かめた。手順は `A2 = 4`、`copy_sheet(Sheet1 → Cp)`、`Cp!A2 = 7`、`Cp!A2 StyleIndex(0)`、`rename_table` である。`Cp!A2` は `base_s: None` の carried で、同時に rename のタグ（コピーのテキストの `t="n" s="0"`）も持つ。この PR は、rename を後に置いても前に置いても、rename が無くても、`<c r="A2"><v>7</v></c>` を書く。no-Base が勝つ順序を逆にする変異 A では、rename を後に置いたときだけ `s="0"` が残る（m2）。
- **P3 の 3 件**は、修正前にもある別の現象である。例: `A2 = 4`、`r1`、`A2 = 2`（Base の値に戻す）。epoch を閉じる op をまたいで Base の値に戻したセルは、R2 が後の epoch の snapshot にしか戻さない。そのため、C7 の形 `<c r="A2" s="0">`（`set_number` が `t="n"` を落とす）になり、Base のバイト `t="n" s="0"` には戻らない。`insert_rows` をはさんでも同じになる。ADR-0024 §7.1 の C7（「a cell restored to a later epoch's snapshot is included」）どおりの挙動で、P は同じ。残りの 1 件は `SUM(8:8)` のキャッシュで、R3 が epoch をまたいで落とすものである。どちらもこの PR の範囲外で、指摘にしない。

### 2. ロスレス（重点 2）
- `bases` が効くのは、`canonicalize_cells` に渡す `cells`（`c7_cells`。差のある tracked セルと carried セル）の中にあるセルだけである。`rename_tags` にあっても changed set に無いセルには触れない。
- rename の前に編集していないセルは、再 parse した後のテキストが Base のバイトのままである。そのうえ `rename_tags` にも入らない。
- `edited_cell_tags` は、構造操作でずれただけのセル（`r` が dirty）のタグも取る。しかし、そういうセルは changed set に入らないので、出力には効かない。後で編集されたときは、取ったタグが修正前に node の span から読むものと同じになる。
- P1 の 1,500 件で、rename を先頭に置いた save との差は 0 だった。先頭に置いた save では、編集していないセルは Base のバイトのままになる。Base のバイトが変わる経路は見つからなかった。

### 3. 性能（重点 3）
プローブ（release、`sales_base`、Sheet1 の 11 行目から 10 万セルを `write_cells`、`rename(Sales→Ts)`、`rename(Ts→Tu)`、save。計測中の負荷平均は 6〜7）の結果は次のとおり。

| 項目 | 編集セル 0 | 編集セル 10 万 |
| --- | --- | --- |
| `Journal::edited_cell_tags`（全シート） | < 6 µs | 34〜39 ms（4 回） |
| 1 回目の rename（収集込み） | 0.7 ms | 4.47〜4.57 s |
| 2 回目の rename | 0.6 ms | 4.20〜4.27 s |
| save（この PR / タグを入れない版、各 2 回） | — | 4.30・4.38 s / 4.37・5.32 s（差は誤差の範囲） |

- 収集は、rename 1 回の費用の 1% 未満である。rename 自体が全 XML パートを直列化して parse し直すので、そちらが支配的である。
- 費用は「編集したセル」でなく、dirty なセルの数に比例する。行の挿入でずれただけのセルも入るので、10 万セルのシートの先頭に行を挿入してから rename すると、10 万件を集める。また、rename が書き換えないシートのセルは dirty のまま残るので、rename のたびに集め直す（rename R 回で R × E）。どちらも 1 回あたり数十 ms で、rename 自体の秒単位の費用より小さいので、指摘にしない。
- save の `c7_bases` は、タグを clone して `BTreeMap` に入れる。上のとおり、10 万件で差は見えない。#664 round 1 M1 の二乗の問題は、`binary_search_by_key` で避けられている。

### 4. 行・列の Open question（重点 4）
固定プローブで再現した。Sheet1 の 4 行目に `Hidden(true)` と `Height(20)` を当てる。
- rename が無いとき、または rename を先に置いたとき: `<row r="4" ht="20" hidden="1" customHeight="1">`（schema の順）
- rename を後に置いたとき: `<row r="4" hidden="1" ht="20" customHeight="1">`

`canonicalize_rows_cols` は `own_dirty` で選ぶので、再 parse で clean になった行は並べ替えから外れる。セルと同じ形で、ADR-0024 の「canonical attribute order」（decision 7）が履歴によって変わる。P は同じ。直し方もセルと同じで、rename の直前に own-dirty な `row` と `col` の Base タグを取ればよい。ただし、タグを持つ鍵が行 id・列 id になるので、別の仕組みが要る。この PR を大きくしないために、別 Issue にするのがよい（m4）。

### 5. 変異と oracle の検出力（重点 5）
手書き変異（コミットしていない。環境変数で切り替えた）。

| 変異 | `journal::` 978 件 | プローブ |
| --- | --- | --- |
| A: `c7_bases` で no-Base（`None`）が rename のタグに勝たない（`entry().or_insert(None)`） | 生き残った | copy の固定プローブで殺された（P1〜P5 には copy が無いので通る） |
| B: `rename_tags` で後の rename のタグが勝つ（`insert`） | 生き残った | P3 で殺された（差が 3 件から 7 件） |
| C: save で `rename_tags` を消さない | 生き残った | P4 で殺された（2 / 400） |
| 参考: PR の変異（タグを入れない） | PR 本文では固定テスト 1 件だけで殺された | P1 188 件、P3 141 件、P4 70 件 |

oracle の検出力は次のとおり。
- oracle 1 は P（解決したスタイル）で比べ、「a missing `s` equals `s="0"`」とする。属性の順序も見ないので、この種類の誤りは見えない。生成器は rename を引く（`oracle1.rs` の `TableCall`）が、検出には使えない。
- oracle 11（`history/across.rs`）は、F と L の両方に同じライブラリを使う。そのため、C7 が rename の後のセルを読み違えても、両側で同じに出る。加えて、epoch をまたいだ noise は byte 一致で判定しない（`spanning == 0 && strict`）。さらに、生成器のコメントのとおり、fixture の数式は表を名指ししない。rename がシートを parse し直すのは、`TableG` が表を名指す数式を書いたときだけである。
- oracle 12（replay の等しさ）では、live 側も replay 側も `accept_table` を通るので、同じタグになる。replay がタグを消さない、または入れ直さない誤りは見える。しかし、タグの読み違いそのものは見えない。
- oracle 13（save の後の bisimulation、bytes で比べる）は、P4 と同じ形である。しかし、生成器（`tests/bisim.rs`）が table rename を引かないので、変異 C は見えない。
- まとめると、この PR の挙動を守っているのは、固定テスト 1 件と PR の変異だけである。変異 A・B・C は既存のテストでは殺されない（m1〜m3）。上の P1（rename の位置を変えても出力が変わらない）は、oracle 11 の F の中で、rename を先頭に移した F′ と比べる形にすれば、生成器に入れられる。follow-up の候補である。

## Findings

### m1（Minor）: 「最初の rename のタグが勝つ」を守るテストが無い
- 根拠: 変異 B（`or_insert` を `insert` にする）が `journal::` 978 件をすべて通った。P3 では差が出る。後の rename のタグは、前の rename が再 parse したテキストのもので、Base ではない。
- 修正案: 固定ケースを 1 つ足す。`sales_base` の `A1`（Base に `s` 無し）を、`A1 = 5` → `Font(bold)` → `StyleIndex(0)` で変える。次に `rename(Sales→Ts)` をし、`A1` をもう一度変えてから（例: `A1 = 6`）`rename(Ts→Tu)` をする。`A1` に `s` が無いことを確かめ、rename を 2 つとも先頭に置いた save と比べる。

### m2（Minor）: 「no-Base がタグに勝つ」を守るテストが無い
- 根拠: 変異 A が `journal::` 978 件をすべて通った。copy の固定プローブ（`A2 = 4` → `copy_sheet` → `Cp!A2 = 7` → `Cp!A2 StyleIndex(0)` → `rename_table`）では、変異 A は `Cp!A2` に `s="0"` を残す。正しくは `<c r="A2"><v>7</v></c>` で、rename を先に置いても、rename が無くても、この形になる。ADR-0031 §6.2（コピーの受け継いだセルは Base なし）に反する。
- 修正案: この 5 op を固定ケースにし、rename の位置によらず `<c r="A2"><v>7</v></c>` になることを確かめる。

### m3（Minor）: save で `rename_tags` を消すことを守るテストが無い
- 根拠: 変異 C（`commit` の `rename_tags.clear()` を消す）が `journal::` 978 件をすべて通った。P4（save の後に op を続けた結果と、保存したものを開き直して同じ op を当てた結果）では 2 / 400 の差が出る。前のセッションのタグは、新しい Base（保存した出力）ではない。
- 修正案: 固定ケースを足す。`pre + rename` を save し、同じセルを変えてから 2 回目の rename をして save する。これを、1 回目の出力を開き直した Journal に同じ op を当てた結果と比べる。oracle 13 の生成器に table rename を足すのでもよい。

### m4（Minor）: rename の前に属性を変えた `row` と `col` の属性順が、rename の有無で変わる（PR の Open question）
- 根拠: 上の検証 4。`Hidden(true)` と `Height(20)` の後に rename を置くと、出力が `hidden ht customHeight` の順になる。rename が無いか先に置くと、`ht hidden customHeight` の順になる。
- 修正案: この PR では直さない。別 Issue にする（「table rename の後の row/col の canonical attribute order」）。PR 本文の Open questions に、この再現を書き足す。ADR-0031 の note の「Rows the rename made clean are not re-ordered」は事実として正しいので、そのままでよい。

## 範囲外の観察（指摘にしない）
- epoch を閉じる op（rename、`insert_rows` など）をまたいで、Base の値に書き戻したセルは、Base のバイトに戻らない（検証 1 の P3 の 3 件）。修正前にもあり、ADR-0024 C7 のとおりである。
- table rename は、書き換えるパートを探すために、`read_part` ですべての XML パートを直列化する（`rewrite_table_references`）。これは既存の費用で、この PR は増やしていない。

## 他の open PR との干渉
- #667（perf/xlsx-census-from-tree）: `journal/tests/tables.rs` の `save_with` と `workbook.rs` に触れる。この PR は `save_with` にも `workbook.rs` にも触れない。`git merge-tree` で衝突は無かった。ADR-0031 は、この PR が copy の段落（#660 の note）、#667 が別の note に書くので、重ならない。
- #667 は save の後の rebase で shadow の木を clean として扱う。この PR は save で `rename_tags` を消すので、その後の rename は rebase した木から新しくタグを取る（P4 が合う）。
- #666: 重ならない。

## CI（読んだだけ）
@ 5f79f108 の時点で、`test, clippy, codegen --check (Rust 1.99)` は実行中だった。それ以外の 12 件はすべて成功していた。マージの前に、この 1 件が緑であることを確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 0）

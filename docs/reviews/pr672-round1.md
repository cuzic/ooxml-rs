# PR #672 レビュー（Opus, round 1）

対象: fix/xlsx-rename-table-rowcol-c7 @ d9054ff240f8341677fd381e74d536cc6da4af91

## 結論（先に）
直し方（rename の直前に own-dirty な `row`（`r`）と `col`（`min`）の Base タグを取り、行 id・列 id で `rename_row_tags` / `rename_col_tags` に残し、save で今の index に直して `canonicalize_rows_cols` に渡す）は、#668 のセルの仕組みと同じ形で、ADR-0024 decision 7（canonical attribute order）の「履歴によらず 1 つの形」を行・列にも満たす。#668 のプローブを行・列の属性、列の範囲の分割、行・列の挿入・削除まで広げて回した（下の P1〜P4、計 5,000 件）。この PR では差は 0 件だった。タグを入れない版では P1 が 420 件、P2 が 640 件、P3 が 605 件違った。編集していない行・列のバイトが変わる経路は見つからなかった。
指摘はテストの穴 1 つ（m1: 行の `r` を無視する比較を守るテストが無い）と、範囲外の観察だけである。
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）。

## 前ラウンドの解消状況
初回。#668 round 1 の m4（rename の前に属性を変えた行・列の属性順）が、この PR の対象である。固定テスト `rows_and_cols_edited_before_a_table_rename_are_ordered` と、下の P1 で直っていることを確かめた。

## 検証

### プローブの作り
プローブはどれもコミットしていない。`journal/tests/` に一時モジュールを置いた。Base は `sales_base` に次を足したものである。
- `<cols>`: `B:C`（`customWidth width` の順。schema の順でない）、`H:J` の範囲（`hidden width customWidth`。schema の順でない）、`L`。
- 行: 5 行目 `customHeight="1" ht="18"`、7 行目 `hidden="1"`、8 行目 `outlineLevel="1" ht="22" customHeight="1"`（いずれも schema の順でない）。

op は乱数で選んだ。種類は次のとおり。
- 行 0..12 の `Hidden` / `Height` / `Outline`
- 列範囲 `first..=first+0..2`（0..14）の `Hidden` / `Width` / `Outline`。範囲の分割・結合が起きる
- 9 行目以降のセル書き込み（セッションが作る行）
- 表の外での行・列の挿入と削除（1〜2 本）

rename は `rename_table` と `rename_table_column` を混ぜた。拒否の並びが比べる 2 つで違うケースは捨てた。rename が拒否されたら assert で止めた。比べたのは sheet1 のバイトである。

（注意: 最初の版では表の名前に `T1` / `TQ1` を使い、セル参照に見えるために rename が拒否されていた。その結果は捨て、`Ren_a` などで取り直した。）

| プローブ | 比べ方 | この PR | タグを入れない版 |
| --- | --- | --- | --- |
| P1 rename の位置 | rename を k 番目に入れた save と、先頭に入れた save | 0 / 1,000 | 420 / 1,000 |
| P2 rename 2 回 | `pre + r1 + mid + r2 + post` と `r1 + r2 + 全部` | 0 / 1,000 | 640 / 1,000 |
| P3 save の後の続き | `pre + r1` を save し、`post + r2` を続けた save と、1 回目の出力を開き直して `r2 + post` を当てた save | 0 / 1,000 | 605 / 1,000 |
| P4 replay と truncate | `rebuild` した save と live の save（1,000）。`pre + r + mid` を rename の前まで truncate して `mid` を続けた save と、`pre + mid` の save（1,000） | 0 / 2,000 | 0 / 2,000 |
| P6 copy | Sheet1 の行 4 を編集して `copy_sheet`、コピーの行・列を編集する。rename の位置を 0..8 に置いた save を、先頭に置いた save と rename の無い save に比べる（全シート） | 9 / 9 一致 | k ≥ 2 で不一致（Sheet1 の行 4 が `hidden ht`） |

### 1. 列の鍵 `min` と行の鍵 `r`（重点 1）
- **列**: タグは id で持つ。save では id を今の index に直し、`min` がその index + 1 の `<col>` に当てる。`attr_rule_of` は、列については何も無視せずに比べる（`min` と `max` を含む）。そのため、後の列の挿入・削除で動いた範囲、分割された範囲、結合された範囲は、タグと属性の集合が違って `Schema` になる。rename を先に置いたときも、ノード自身の span と比べて `min`/`max` が違うので `Schema` になる。両者は一致する。
- **鍵が別のノードに当たる場合**: 生きている id の位置から始まる `<col>` が、タグを取った時のノードと別のノードになりうるのは、範囲の分割・結合の後である。そのときも `min`/`max` が違うので `Schema` になり、rename を先に置いた場合（そのノードは own-dirty で、span と比べて `Schema`）と同じになる。clean な Base の `<col>` が、他の id の位置に来ることはない（位置が変われば `min` が dirty になる）。P1〜P3 の乱数 op には、範囲の分割（`H:J` の一部への `Width`・`Hidden`）と列の挿入・削除が入っている。そこで差は 0 件だった。
- **行**: 行は `r` が一意なので、生きている id の位置の `<row>` は、その id の行である。タグのある行は `r` を無視して比べる（従来の `ShiftedRowIsChanged` と同じ）。rename の前に挿入で動いただけの行（own-dirty）もタグを取る。これらは Base の順のまま残る（下の m1 のプローブ P8）。
- **`r` の無い行**: `r` を省いた `<row>` はタグを取らず、引くこともできない（従来どおり own-dirty だけで選ぶ）。Excel は `r` を省かないので、指摘にしない。

### 2. 寿命（重点 2）
- **最初のタグが勝つ**: `or_insert`。変異 `lasttag`（`insert` にする）は、PR のテスト `..._through_renames_...` で落ち、P2 では 10 / 1,000 の差になった。
- **save で消す**: 変異 `nosaveclear` は、PR のテストで落ち、P3 では 2 / 1,000 の差になった。
- **replay で消す**: PR は「replay で消さない変異は出力が変わらず検出できない」としている。これを確かめた。変異 `noreplayclear` は、PR のテスト、P1〜P4（P4 は replay と truncate だけを比べる）のどれでも差 0 だった。理由は次のとおり。replay は同じ Base から同じ log を当て、`accept_table` で同じ id に同じタグを入れ直す。古いタグは、どれも同じ Base（save の後なら消えている）から同じ id について取ったものなので、入れ直したタグと値が同じになる。truncate が rename を切った場合、残る古いタグは、その id の行・列の Base タグ（または rename が読み直したテキスト）である。そのノードが clean なら `Base` 規則（並びはそのまま。`sort_attrs_by_key` は並びが変わらなければ dirty にしない）になり、own-dirty なら span と同じタグで比べる。どちらでも出力は同じになる。この主張は正しく、消す行は防御として残すのでよい。
- **truncate**: `accept_table` は fast path に乗らない（#668 round 1 と同じ）。そのため、rename を切る truncate は replay になる。P4 で差 0 だった。
- **失敗・拒否・panic**: `edited_axis_tags` は `apply_seq` の前にローカルへ取るだけで、記録が返った後にだけ `rename_*_tags` に入れる（`journal/tables.rs`）。拒否と no-op ではローカルを捨てる。`edited_axis_tags` が `Err` を返すのは poisoned のときだけで、`internal` に包まれ、何も変えない。panic の後は stale で replay になり、replay はタグを消してから入れ直す。セルの `rename_tags` と同じ流れである。
- **コピー**: P6。rename の位置によらず、rename が無い save と一致した。

### 3. 編集していない行・列のバイト（重点 3）
- `edited_axis_tags` は own-dirty なノードだけを取る。rename の前に編集していない行・列は、読み直したテキストが Base のバイトのままで、タグも持たない。
- 変異 `tagall`（own-dirty でない行・列もすべてタグに入れる）を、PR のテストと P1〜P4 に回した。差は 0 だった。タグを持つ clean なノードの属性が Base と同じなら、並びは変わらず、ノードは clean のまま残る。つまり、タグが余分に付いても、編集していないノードのバイトは変わらない。
- 固定プローブ P5: Base の行 4 に `Hidden` だけ、`H:J` の一部に `Width`、`L` に `Hidden(true)`→`Hidden(false)`、行 5 に `Hidden(true)`→`Hidden(false)`。それぞれを rename の前に置いた。どの場合も、rename を後に置いた save、先に置いた save、rename の無い save の 3 つが一致した。`B:C`、行 5、行 8（いずれも schema の順でない Base）のバイトは、どれでも Base のままだった。

### 4. 性能（重点 4）
プローブ（release）。Base は `sales_base` の 20 行目から 10 万行で、各行は `customHeight="1" ht="20"` とセル 1 つを持つ。手順は、9 行目に行を挿入する（10 万行がずれて own-dirty になる）、`rename` を 2 回、save である。各 2 回計測した。計測中の負荷平均は 11.5〜12.3。

| 項目 | この PR | タグを入れない版 |
| --- | --- | --- |
| `Journal::edited_axis_tags`（10 万タグ） | 4.6・4.7 ms | — |
| rename 1 回目 | 954・883 ms | 985・891 ms |
| rename 2 回目 | 808・794 ms | 790・811 ms |
| save | 571・572 ms | 474・482 ms |

- 収集は rename 1 回の 0.5% ほどで、rename 自体の費用（全パートを直列化して読み直す）が支配的である。
- save は約 95 ms（約 20%）増える。タグのある 10 万行が、clean でも `attr_rule_of` を通るからである。rename が無ければ、この 10 万行は own-dirty のまま同じ処理を通るので、増えた分は rename が無いときの費用に戻っただけである。二乗にはならない。`index_of` は run の数に比例し、`given_tag` は二分探索である。指摘にしない。

### 5. 変異（重点 5）
手書き変異（コミットしていない。環境変数で切り替えた）。

| 変異 | PR のテスト（`journal::tests::tables`、37 件） | プローブ |
| --- | --- | --- |
| `notag`: タグを入れない（PR の A と同じ） | 3 件落ちる | P1 420、P2 640、P3 605 |
| `lasttag`: 後の rename のタグが勝つ（PR の B と同じ） | 1 件落ちる | P2 10 |
| `nosaveclear`: save で消さない（PR の C と同じ） | 1 件落ちる | P3 2 |
| `noreplayclear`: replay で消さない | 生き残る | 全部 0（等価。上の 2） |
| **`rowkeepr`（PR と別）**: タグのある行で `r` も比べる（`attr_rule_of(.., row, &[])`） | **生き残る** | P1 204、P2 303、P3 186。P8 でも落ちる（m1） |
| **`tagall`（PR と別）**: own-dirty でない行・列もタグを取る | 生き残る | 全部 0（等価。上の 3） |

oracle について。#668 round 1 の 5 と同じく、oracle 1（P と順序を見ない）、oracle 11、12、13 は、この種類の誤りを見ない。#671（rename をまたぐバイト比較）は行・列の属性を生成しない。この PR の挙動を守っているのは、固定テスト 3 件だけである。

## Findings

### m1（Minor）: タグのある行で `r` を無視することを守るテストが無い
- 根拠: 変異 `rowkeepr`（`canonicalize_rows_cols` のタグのある行で、`ignored` の代わりに `&[]` を渡す）が、`journal::tests::tables` の 37 件をすべて通った。PR のテストの行（Base 行 4、新しい行 6）は、Base のタグに属性が無いか、タグが `None` なので、`Base` と `Schema` が同じ結果になるからである。固定プローブ P8 で再現した。Base 行 5 は `<row r="5" customHeight="1" ht="18">` である。`insert_rows(at 4)` → `rename_table` の順に当てると、この PR では `<row r="6" customHeight="1" ht="18">` になり、rename を先に置いた場合と同じになる。変異では `<row r="6" ht="18" customHeight="1">` になる。挿入で動いただけの行の Base の並びが壊れ、#669 の前（rename の後に clean になって残る）よりも悪くなる。
- 修正案: この P8 を固定テストにする。schema の順でない Base 行を、rename の前の行の挿入でずらし、rename を後に置いた save が先に置いた save と同じで、行が Base の並び（`customHeight ht`）のままであることを確かめる。`rename_tags_of_rows_and_cols_follow_their_ids` の Base を、schema の順でない行を持つものにするのでもよい。

## 範囲外の観察（指摘にしない）
- **rename の再直列化で、引用符と空白が正規化される**: Base の `<col min="12" max="12" width="7"  customWidth='1'/>`（二重の空白と単一引用符）を rename の前に dirty にする（例: 列の挿入でずらす）。すると、rename の再直列化がそれを `width="7" customWidth="1"` にしてから読み直す。rename を先に置くと、save はノードの生の属性テキストを残す。そのため P1 で 24 / 1,000、P2 で 50、P3 で 6 の差が出た。どれも引用符と空白を正規化すると一致した（属性の順序と値の差は 0）。この PR はタグを入れるだけで、再直列化には触れない。この現象はセルでも同じで（rename の前に dirty になった `c`）、#665 / #668 の前からある。上の表の数字は、この Base の癖を外した版（`customWidth="1"`）のものである。必要なら別 Issue にする（「table rename をまたぐと、dirty なノードの属性の引用符・空白が履歴によって変わる」）。
- #668 round 1 の P3 の 3 件（epoch をまたいで Base の値に戻したセル）と同じ種類の現象は、行・列には出なかった。行・列の op は snapshot を取らず、R2 の対象でもないからである。

## 他の open PR との干渉
- #671（test/xlsx-oracle-rename-bytes @ ac0a496a）: `journal/tests/mod.rs`、`journal/tests/rename_bytes.rs`、ADR-0024 に触れる。この PR は ADR-0031 と、`journal/tests/tables.rs` などに触れる。重なるファイルは無い。`git merge-tree` で衝突は無かった。#671 は行・列の属性を生成しないので、この PR の挙動を守らない（上の 5）。
- origin/main（e49f5e95）はこの PR の base のままで、`git merge-tree` で衝突は無い。

## CI（読んだだけ）
@ d9054ff2 で 13 件すべて成功（`test, clippy, codegen --check (Rust 1.99)` を含む）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

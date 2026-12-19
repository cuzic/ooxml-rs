# ADR-0033 レビュー（Opus, round 1）

対象: PR #638 `plan/xlsx-deferred-row-moves` @ `baebec02`（ADR 本文と spike）。基準は main `99a6b626`
（ADR の baseline `6c35b6ae` から grid・census・index・core writer に関わる差はない）。

## 結論（先に）

M1（census・行索引・context を作り直さずにずらす）は単独で成り立ち、検証（`VERIFY_ROW_SHIFT`）も効く。
問題は M3 の不変条件 R（「span を持つノードの `r` は source の座標、作ったノードの `r` は現在の座標」）を
守らない経路が、§3.3 の表の外にあること。**木から `r` を読んで位置を決める経路が 2 つあり、どちらも `Ok` のまま
別のセルを壊す**（B1: `formula_paths`、B2: C7 の `canonicalize_cells`）。B2 は属性を `attrs()` でまとめて
写すので、§7 の「`attr("r")` の形の読み取り」を grep するゲートテストでは見つからない。
ほかに、`validate` を索引から読む案が今の拒否と一致しないこと（M1）、census の再走査が木を読むことと、
その結果として検証が保留中の規則を消してしまうこと（M2）、公開 API が古い `r` を返すこと（M3）、Q3 の 0.13 s が
採用する書き出し方の費用ではないこと（M4）がある。**converged: no**。

## 確かめたこと

- **現状のコストの内訳（重点 1）**: `edit_grid`（`sheet_ops/grid.rs:1034`）の手順は表の 1〜11 と合っている。
  `validate` は `sheetData` の全 `row`・`c` を読み、`renumber` は動いた行とセルすべてに `lens_mut_at` +
  `preserve_attribute_spelling` + `set_attr` を行う（`grid.rs:524`）。rebuild は `Loaded::load` →
  `formula_census`（`workbook.rs:1367`）と `load_context(first_visible)`（`workbook.rs:665`）で、
  `load_context` の大半は `SheetIndex::build`（merges と tables は小さい）。S1 の内訳は読み方として妥当。
- **M1**: 今の narrowed rebuild（`rebuild_narrow`、`carry_sheet_state`、`verify_narrow` `workbook.rs:575-660`）を
  一つのシートだけ「ずらして持ち越す」形に広げるもので、木は今と同じく op で番号を振り直すから、`r` を読む経路に
  影響しない。`VERIFY_ROW_SHIFT` を whole rebuild と比べる方法は、M1 だけなら十分（M3 では足りない。下の M2）。
- **Journal（重点 4）**: 構造 op は今もすべての snapshot を閉じるので、snapshot が shift をまたいで戻ることはない。
  replay と `recover` は Base から開き直す。`truncate` の fast path は構造 op を取らない（`is_id_op`）。
  rebase 後は core の `apply_rebase` が規則を落とし、xlsx 側の `rebase_after_save` は census を出力から読み直し、
  索引と context は持ち越す（`rebase.rs` 冒頭）。どれも §4 の記述どおりで、ここに問題は見つからなかった。
- **ADR-0030 のチャンク再利用**: `ChunkTable::reusable`（`package/chunked.rs:135`）はチャンクごとにバイトを比べるので、
  規則で `r` が変わったチャンクを誤って再利用することはない。
- **ADR-0032**: `xml_part_mut` で `PartRev` が上がり、`is_dirty` が真なら `write_to` は raw copy しない
  （`package.rs:427,480,822`）。text memo の値は `r` に依存しない。§5 の記述は合っている（m7 を参照）。
- **他の open PR**: #637（ADR-0030 D4）、#497、#196。この ADR が触るファイルとは重ならない。

## Findings

### B1（Blocker）: 保留中の規則があるシートで `formula_paths` が古い `r` で式セルを選び、別のセルの式を `Ok` のまま書き換える

- 根拠: `formula_paths`（`grid.rs:999-1025`）は、編集するシート以外のシートについて `sheetData` を歩き、
  `cell.attr("r")` で `edits.remove(&(sheet, at))` を引く。`edits` のキーは census の位置で、M1 の後は
  **現在の**座標になる。M3 では、行 op を受けたシートの parsed セルの `r` は **source の**座標のまま残る。
  §3.3 の表で `grid.rs` の読み取りが「M3 が取り除く walk」とされているのは、編集しているシートの `validate` だけ。
  再現の筋道（M3 を本文どおりに実装した場合）:
  1. Sheet A の B5・B6・B7 に式がある（`=Sheet2!A1`、`=Sheet2!A1*2`、`=1+1`）。
  2. `A.insert_rows(1, 1)` を実行する。規則が保留になり、census は B6・B7・B8 を指す。木の `r` は B5・B6・B7 のまま。
  3. `Sheet2.insert_rows(1, 1)` を実行する。A の 2 式が書き換え対象になり、キーは (A,B6)・(A,B7)。
     `formula_paths(A)` は source B6 のノード（現在 B7）に、現在 B6 向けの `Sheet2!A2` を当てる。
     source B7 のノード（現在 B8 の `=1+1`）には `Sheet2!A2*2` を当てる。
  4. キーはすべて消費されるので、`"structural formula has no editable cell"` の拒否も出ない。結果は `Ok` で、
     B6（source B5）の式は古い参照のまま残り、`=1+1` は消える。
  キーの一部だけが当たる配置なら、今は通る op が `Malformed` で拒否されるようになる。
  同じシートへの `insert_cols`／`delete_cols` も同じ壊れ方をする。列 op は eager のまま残るが、`validate` の
  `formula_cells` と `xml_row`／`xml_cell` は古い行を読む。§1 は列を後回しにしているが、行の規則が保留中のシートに
  列 op が来たときの扱いを書いていない。
  表に無い読み取りはほかにもある。`table_rename.rs:504` は `range.contains(cell)` で implicit 参照かどうかを
  分ける。古い行で判定するので、構造化参照の書き換えが `Ok` のまま変わる。`sheet_ops/mod.rs:1733` は報告の
  場所を古い `r` で書く。
- 修正案: §3.3 の表を `grid.rs` の `formula_paths`（他シート）、列 op の `validate`、`table_rename.rs`、
  `sheet_ops/mod.rs` まで広げ、どれも「規則を settle してから読む」か「索引で位置を引く」に分類する。
  列 op はまず settle する、と決めて §1 に書く。テーブルの列に「他シートの行 op が、規則保留中のシートの式を
  書き換える」と「規則保留中のシートへの列 op」を加え、手書き変異を足す。

### B2（Blocker）: C7 の `canonicalize_cells` が parsed セルの source `r` を作ったノードに写し、出力が `<row r="11"><c r="A10">` になる

- 根拠: `canonical.rs:434-475` の `plan` は、変更されたセルで子が空白だけ、属性が `COPIED`（`r` を含む）だけのものに
  ついて、`cell.attrs()` の値をそのまま集める。`canonicalize_at`（`canonical.rs:479`）は `insert_at::<sml::Cell>` で
  **span の無い**新しいノードを作り、その値を `set_attr` し、古いノードを外す。Journal の commit は直列化の前に
  これを呼ぶ（`journal/commit.rs:834`）。
  `insert_rows(5, 1)` の後に、source A10（現在 A11）の内容を消してから保存する、という流れを考える。
  新しいノードは `r="A10"` を持ち、不変条件 R では「作ったノード＝現在の座標」とみなされる。規則はこのノードに
  効かず、行の `r` だけが 11 に書き換わる。行とセルの番号が食い違うファイルを `Ok` で書く（Excel は修復を求める）。
  §7 のゲートテストは `attr("r")` の形を grep するので、`attrs()` をまとめて写すこの経路を拾えない。
  §6.1 の `VERIFY_DEFERRED_ROWS` は op の時点しか比べないので、保存時の C7 は対象外になる。
- 修正案: C7 の再構築では `r` を `pending_renumber` で現在の座標に変換する（または、このシートは C7 の前に
  settle する）と §3.3 に書く。ゲートテストは grep ではなく、作ったノードを検査する形にする。
  たとえば `serialize` の debug 検査で「span の無い `c` の行番号が親の `row` の出力値と一致する」ことを確かめる。
  M3 の proptest には「Journal で行 op → セルの内容を消す → 保存」を必ず含める。

### M1（Major）: 「`validate` は帯を索引から読む」は今の拒否と一致しない（§1・§6 の「拒否は増えも減りもしない」と矛盾する）

- 根拠: `validate`（`grid.rs:416`）の walk は、帯の外も含めて次を拒否する。
  - `row`・`c` の `mc:AlternateContent` → `StructureBlocked`
  - `r` が無い → `MissingReference`
  - `str::parse::<u32>` で読めない行番号、または `MAX_ROWS` 以上 → `Malformed`
  - セルの行が行の番号と違う → `Malformed("cell … disagrees with row …")`

  索引（`index.rs:186-205`）の扱いは違う。行番号は `ooxml_core::value::parse_u32` で読み、**XML 空白を trim する**
  ので、`r=" 7"` は索引では通るが `validate` では拒否される。上限は見ない。行の順序の乱れは
  `Err(RowsOutOfOrder)` にするが、`validate` は今これを拒否しない（eager で番号を振り直す）。誤りの型も
  `InvalidReference`、`OutOfOrder`、`UnresolvedSibling` と別物になる。
  また、walk は編集しているシートの `formula_cells`（`formula_paths` の元）も集めている。walk をやめたときに
  それをどこから取るかが書かれていない。今の第二の walk（`formula_paths(doc, …)`）を使うと古い `r` を読む（B1）。
- 修正案: 索引の各状態（`Err(_)`、`alternate`、行ごとの `cells: Err(_)`）が今のどの拒否に当たるかを表にする。
  一致しない場合（trim、上限、順序の乱れ、`wrapped_grid`）は eager 経路に落とすと決める。式セルの path は
  census の位置から `locate` で引く、と書く。M3 の受け入れ条件に「main と同じ入力で同じ `Error` の型」の比較
  （既存の refusal fixtures と、`r=" 7"`・順序の乱れた行・`r="1048577"` のケース）を入れる。

### M2（Major）: census の再走査は汚れた木から `r` を読む。M3 では whole rebuild と `VERIFY_ROW_SHIFT` が古い位置を読むか、規則を settle して保留経路の検証を無効にしてしまう

- 根拠: `formula_census` は、汚れた parsed part を `census::scan_parsed_sheet(doc.root(), …)` で**木から**読む
  （`workbook.rs:1406-1407`、`census.rs:320,371`）。規則が保留中の木は `is_dirty()` が真（§3.1）なので、
  必ずこちらを通る。§3.3 の表は census の行を「`scan_sheet`、the text is the source」としているが、これは
  誤りである。`verify_narrow`（`workbook.rs:627`）と §4 の `VERIFY_ROW_SHIFT` は、`Loaded::load(…, None)` と
  `ensure_index` を**生きている package** に対して走らせる。そのため、比べる相手が古い位置になるか、§3.3 の
  「full rebuild は settle してから」に従って検証そのものが規則を settle するかのどちらかになる。後者では、
  「suite 全体で on」の検証が毎回 settle するので、保存時に書き換える経路（M2 の writer と rebase の分岐）を
  テストが一度も通らない。whole rebuild は行 op 以外の多くの op の後にも走る。そのたびに settle するなら、
  §8 の「k 回の op で 1 回」という見積もりもその分だけ崩れる。
- 修正案: §3.3 の census の行を「`scan_parsed_sheet`（木）: settle が必要」に直す。`VERIFY_ROW_SHIFT` と
  `verify_narrow` は `Package::fork` で作った複製を settle してから比べ、生きている木には触らない、と書く。
  変異 `VerifySettlesLive`（検証が生きている木を settle する）を足し、「行 op → 保存」のテストで規則付きの
  writer が呼ばれた回数を数えて落とす。whole rebuild を通る op の一覧と、それぞれで settle するかを §8 に書く。

### M3（Major）: `Workbook::package().parsed_part(…)` は source 座標の `r` を返す。Q2 (A) の「stale な木を渡さない」は成り立たない

- 根拠: `Workbook::package(&self) -> &Package`（`workbook.rs:917`）と `Package::parsed_part(&self)`
  （`package.rs:527`）は公開 API で、`&XmlDocument` と lens・生成 View を通して `row/@r`・`c/@r` を読める。
  M2 で正しくなるのは**直列化**（`to_bytes`、`read_part`）だけで、木の読み取りは古いままになる。`&self` なので
  settle もできない。Q2 の推奨理由（「`package()` never hands out a stale tree」）と Alternatives の
  3 項目めは、この点を書き落としている。
- 修正案: 公開面での振る舞いの変化として扱い、ADR に書く。選択肢は 3 つ。
  (a) 木の読み取りは保留中の規則を反映しない、と `parsed_part` と `pending_renumber` の doc に書き、
  CHANGELOG/notes に載せる。
  (b) 規則がある間は `parsed_part` が `None` を返す。
  (c) `Workbook::package()` を呼ぶ前に settle する経路を用意する。
  どれを採るかを owner の質問に加える。

### M4（Major）: S2 の B2（0.13 s）は §3.1 の書き出し方の費用ではない。Q3 の 0.13 s 対 0.55 s は過大評価で、速い書き出し方は今の出力とバイトが一致しない

- 根拠: §3.1 では、規則で書き換える開始タグをすべて `render_preserved_tag`（`xml/write.rs`）で描き直す。
  この関数は、開始タグごとに quick-xml で属性を読み直し、`spellings` の `Vec` と正規化した値を作る。
  B1 の「dirty な `serialize` 243.5 ms」は、まさに動いた全行・全セル（約 110 万タグ）をこの関数で描いた費用である。
  したがって (A) の保存は B2 の 132 ms ではなく、少なくとも B1 の直列化と同じ程度（約 0.24 s）に、規則の検索と
  rebase の付け替えを足したものになる。(A) が (B) より速いのは、`set_attr` による振り直し（約 0.30 s）を
  省く分だけ。しかも (B) の `settle_renumber` は `lens_mut_at` のパス検索を通らずに直接書けるので、その差は
  さらに縮む。一方、B2 のように値だけを差し込むやり方は、一般には eager の出力とバイトが一致しない。
  `render_preserved_tag` は値が変わった属性の綴りを保てず、`render_attr` で ` r="…"` に描き直す。たとえば
  `r='6'`（一重引用符）、`r = "6"`、`&#54;` のような綴りは正規化される。spike でバイトが一致したのは、
  fixture がすべて ` r="…"` だったからにすぎない。
- 修正案: §8 と Q3 の数字を「(A) ≈ B1 の直列化 + α、(B) ≈ 直接 settle + B1 の直列化」に直す。(A) を推すなら、
  元の綴りが ` r="数字"` のときだけ値を差し込み、それ以外は `render_preserved_tag` に落とす速い経路を §3.1 に
  書く。その経路の書き出し器を短い spike で測り、数字が出てから Q3 を確定する。

## Minor

- **m1**: §3.2 は「規則を入れてから**後に**作ったノードを op ごとに eager に振り直す」と読める。しかし規則を
  入れる前（直前の保存より後）に作った span の無いノードも、最初の規則で振り直す必要がある。「span の無い
  すべての `row`・`c`」と書く。
- **m2**: §3.2 では、削除された行を引いたとき「debug では assert、release では値を変えずに返す」。release では
  行の重複や順序の乱れを黙って書くことになる。到達しないことを構造で保証し（m3 と合わせる）、テストでは
  `VERIFY_DEFERRED_ROWS` で必ず落ちるようにする、と書く。
- **m3**: §3.1 の guard は detach と同じ part 内のコピーだけを挙げている。core には span を保ったまま部分木を
  動かす `move_in`／`move_in_by`（`lens/move_subtree.rs:242,271`）もある。規則は core にある汎用の仕組みなので、
  scope の下での move も settle の対象に入れる。
- **m4**: 「settle してから読む」読み取りが拒否する経路にある（たとえば `check_table_footprint(&mut self)`、
  `tables.rs:1049`）と、`Err` の後に木が settle 済みになる。出力バイトは変わらないが `PartRev` は上がる。
  ADR-0001 の `Err ⇒ byte-identical` は満たすが、Journal の fast path の比較（dirty フラグまで比べる）に
  影響しないかを §6 に一言書く。
- **m5**: §4 の「本文を書き換えた式の entry を読み直す」は、共有式の member（自分の `<f>` の本文は変わらず、
  anchor の本文と `ref` が変わる）を含むかどうかが曖昧。`VERIFY_ROW_SHIFT` で検出はできるが、仕様として
  「anchor か `ref` が変わったグループは全 member を読み直す」と書く。
- **m6**: Q5（実装者）。M1 と M3 は Journal の shadow の経路に入るが、M2 は `ooxml-core` の writer と rebase に
  触れる。CLAUDE.md の例外（ADR-0024 の実装は Claude のサブエージェント）は M2 には直接及ばない。推奨 (A) が
  M2 も含むことを、選択肢の文に明記する。
- **m7**: `is_dirty()` は今 `root.subtree_dirty()` そのもの（`xml/mod.rs:412`）で、`clean_up`・
  `replace_element_at` が root のフラグを落とすことがある。規則があるときは `is_dirty()` を
  `|| pending` にすると書く。`root().subtree_dirty()` を直接見る呼び出し（`workbook/state_diff.rs:202` など）も
  ゲートで洗う。

## nit

- n1: S2 の表の B2 の行は、列見出し（Renumber／Serialize）と経路の順序（serialize が先、pass が後）が
  入れ替わって見える。数字自体は spike の出力と合っている。
- n2: §3.3 の「the rebase's census reuse rescan settles first」について。core の `apply_rebase` が規則を落とした
  後に xlsx の rebase が出力から読み直すので、settle は要らないはず。順序を明記する。
- n3: §3.2 の「at most two breakpoints」は、挿入でも削除でも 1 つで足りるように読める。

## 判定

converged: no（Blocker 2 / Major 4 / Minor 7 / nit 3）

- B1 と B2 は M3 の設計（§3.3 の表と §7 のゲートテスト）を直せば解ける。M1 の単位はこのままで進めてよい。
- Q1 (A)・Q2 (A)・Q4 (A) の推奨は M3 の修正（読み取りの扱いの選択）を足せば妥当。
- Q3 は M4 の spike が出るまで (B) を既定にしておくのが安全。(B) なら M2 の writer と rebase の分岐が
  要らなくなる。C7 の前に settle すれば B2 も消える。ただし op と op の間は規則が保留のままなので、
  B1・M1・M2・M3 は (B) でも残る。

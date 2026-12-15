# PR #302 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j3d @ 53eb37a2a10f7f63aab032870bcf5aa1941fbb2a（J3d 自身の差分だけ。#285 の分は対象外）

## 結論（先に）

converged: **no**。fast と replay で保存バイトが変わる経路が 2 つある（M1, M2）。oracle 14 は cut の直後に保存しないので、どちらも見えない（M3）。
適格性の判定、再適用の起点、echo / record / keys / ends、失敗時の fallback には問題を見つけなかった。
M1 と M2 は小さな変更で閉じる（下の修正案を手元で試し、自作の乱数比較 12,500 件で差 0）。

## 前ラウンドの解消状況

初回。

## Findings

### M1（Major）: 同じ空の行または空の `sheetData` に作った 2 セルを cut すると、触っていないはずのシートが dirty のまま残り、保存バイトが replay と違う
- 根拠: `fast_exec`（truncate.rs）は `CellKey` 順に `restore_cell` する。2 つ目のセルの snapshot は「1 つ目の書き込みで `own_dirty` になった親」を見ているので、それを最後に戻すと `AncestorMark::allows_clean` が偽になり、親の `own_dirty` が消えない。
- 最小例: Sheet2 が `<sheetData />`。`Sheet3!A1=5`（残す）、`Sheet2!A1=1`、`Sheet2!A2=1`、`truncate(1)`、save。fast は `<sheetData/>`、replay は Base のまま `<sheetData />`。
  自己閉じの行（`<row r='3' />` に A3, B3）でも同じ。書く順が A2, A1 なら起きない。1 セルだけでも起きない。cut 後に log が空になる例では差が出なかった。
- `compare` は Ok を返す（白箱比較に dirty フラグが無い）。シート part の `is_dirty()` は fast が true、replay が false。
- 頻度: 自作の乱数比較（下）で、書式の崩れた fixture 2 種の 3,000 件中 26 件。
- 修正案: `since` の降順（新しい snapshot から）に `restore_cell` する。これだけで同じ 7,500 件と別の 30,000 件が差 0。

### M2（Major）: 空の session 行が保存バイトに出る（PR 本文 Open question 2 の「出力は等しい」は誤り）
- 根拠: oracle fixture で `A8=1`、`delete_cols(A)`（残す）、`B8=2`、`truncate(2)`、save。replay は `<row r="8"/>` を書き、fast は書かない。
  `restore_cell` の session_row 規則は「今 span が無く空の行」なら消すので、snapshot を取った時点で既にあった行まで消す。
- 修正案: 行を消すのは snapshot の行 mark が `None`（その時点で行が無かった）ときだけにする。M1 の降順と組にすると正しい順に消える。
  両方を入れて、最小例 13 通りと乱数比較 12,500 件で差 0。既存の snapshot / R2 テスト全体はこの変更で回していない。

### M3（Major）: oracle 14 は cut の直後に保存しない。ADR の「byte-identical outputs」を検査していない
- 根拠: `oracle14` と `cut_both` は、cut した step を両方に**もう一度適用してから** `save` する。dirty フラグや空行の差は、そこで上書きされて消える。
  `compare` の行 index は空行を除外しており、M2 を意図的に見ない。fixture はすべて正規形の XML なので、dirty の差も再描画で消える。
- 修正案: cut 直後に保存して比べる変種を足す（再適用する変種は残す）。log が空にならない cut を必ず含める。各シート part の `is_dirty()` を `compare` に入れる。
  書式の崩れた fixture（`<sheetData />`、空行、余分な空白、単引用符、sst 無し）を足す。行 index の空行除外を外す。M1 と M2 の最小例を固定テストにする。

### m1（Minor）: `catch_unwind` の skip がどんな panic も飲み込み、件数を誰も検査しない
- `steps_of` は `truncate` を呼ばないので、fast path 自体のバグは隠れない。ただし J3d が append に足したコード（`Fast` の判定、`cell_key`）の panic は隠れる。同じコードは oracle 1 が guard なしで通る。
- 修正案: メッセージが `ArrayResultCell` と `TableRange` の組のときだけ skip し、ほかは `resume_unwind` する。coverage テストで `driver_panics` の上限を assert する。

### m2（Minor）: `style_index_gap` は、その case の残りの比較と保存を捨てる
- 1,200 draw で 51 件（cut 915 件）。条件は「replay が `StyleIndexOutOfRange`」だけで、その index が cut した op の増やした範囲かは見ていない。owner の判断（質問 1）の後に、この免除を消すか、範囲を確かめて続行する。

### m3（Minor）: rollback を繰り返すと、fast だけが style 表の上限で拒否する
- 根拠: 毎回違う `set_fill` を append して cut することを繰り返すと、fast は 255 回目を `StyleTableFull { table: "fills", limit: 256 }` で拒否する。replay は 300 回すべて受け付ける。安全側の拒否なので Minor。質問 1 の決定で一緒に直る。

## oracle 14 の強さ（20% の fast 率と skip）

- fast 率 20% 自体は、CI の件数では許容できる（1,200 draw で fast 201 件）。弱いのは率ではなく M3 の比較内容。keyed op だけの生成器を 1 つ足すと、件数を増やさずに fast の本数が増える。
- 自作の比較（コミットしていない）: 5 fixture（崩れた書式 ×2、oracle、group、position）。append、truncate、save を混ぜた 4〜17 手で、edit-truncate-edit の連鎖と save 後の epoch を含む。難しい op（構造、シート、merge、table、動的数式、2 セル書き込み、行プロパティ）の率は 0 / 5 / 15%。
  - head のまま: 7,500 件で fast 8,017 回、replay 4,038 回、fallback 0、差 26 件（すべて M1 の fixture）。
  - M1 の修正だけ: 7,500 件と 30,000 件で差 0（M2 の形はこの生成器もほとんど引かない。M2 は手書きの例で出した）。
- §10.3 の fallback 条件（構造、シート、splice、barrier、行・列プロパティ、snapshot 無し、複数 target、共有・配列セル。cut した op と再適用する op の両方）は、コードを読んで全部あることを確かめた。再適用の起点は `since`。
- 各 step の fault と panic、拒否時の無変更は PR のテストを読み、`journal::tests::fast` を release で通した（17 passed）。oracle14_2k と全 workspace のテストは回していない。CI の test/clippy/codegen ジョブはレビュー時点で pending。

## Open questions の事実（決めない）

### 1. fast cut の後に残る registry 項目
- 観測できる op: `StyleIndex(i)`（i が Base の数以上）と、m3 の style 表の上限。sst は番号を取る API が無く、観測できる op を見つけなかった。
- 保存バイトは**変わりうる**。拒否の差だけではない。`set_font(A1, italic)`、`truncate(0)`、`set_fill(B1, red)`、`StyleIndex(4)` を C1 に、の順で両方 `Ok` になり、C1 は fast で italic、replay で red になる。
  呼び出し側が cut 前の番号を持ち続けた場合の話で、どちらの側でもその番号はもう元の意味を保証されない。
- ファイルは壊れない。session の xf は内容（`StyleXf`）で log に入り、R4 が参照中の項目だけを残す。上の例の両方の出力で、参照先の xf は存在した。
- fast cut の後に別の理由で replay が走ると、番号がずれる（例: `cellXfs` の数が 6 から 5）。
- truncate しない普通の書き戻し（italic、次に `StyleIndex(0)`）では、今も `StyleIndex(4)` は受け付けられ、replay しても数は 5 のまま。save すると消えて拒否になる。つまり「save までは残る」は今もある挙動で、違うのは replay が消す点。
- 「cut した op が style 表を増やしたときだけ replay」の費用: 生成された fast cut 201 件のうち 73 件（36%）で `cellXfs` が replay より長かった。この 36% が replay になり、64% は fast のまま。
  新しい書式を作った `set_font` 1 回の rollback は replay になる（PR の計測で 231〜452 ms 対 13〜16 us、10,000 行）。既にある xf に当たる `set_font` は fast のまま。判定は append の前後で表の数を比べればよい。
- 長さを戻す案: 原理上は可能（項目は末尾追加だけで、cut 後は誰も参照しない）。op ごとに表の数を記録し、末尾を落とす registry の関数が新しく要る（逆引き、`@count`、dirty フラグも戻す）。既存の `compact_styles` は全セルを走査し registry を作り直すので、そのまま使うと fast の利点が減る。実装や計測はしていない。

### 2. 空の session 行
- 保存で差が**出る**（M2）。cut 直後の保存のほか、その後の行挿入、列挿入、`ClearValue`（C8）、`merge_clearing(B8:C8)`、autofilter、隣の行への書き込みの後の保存でも差が残る。
- 差が消えたのは、その行に書く op（値、書式、行の高さ、hidden、outline）と、その行の削除。
- op の受理・拒否、normalized read、echo の差は 13 通りで 0。差は空の `<row r="8"/>` の有無だけで、どちらも有効なファイル。

### 3. 配列の結果セルへの `add_table`
- 最小例（group fixture、`G2:G3 = {A2:A3*2}`）: `set_number(A2, 99)`、`add_table(G1:G3, columns [Amount, Sum], totals_row)`。
  sequential は `ArrayResultCell { G3 }`、Journal は `TableRange("cell not empty")`。**origin/main（4a245ff9）でも再現する**。`set_number` が無ければ両方 `TableRange`。
- 原因: sequential は A2 の書き込みで G3 の `<v>` を剥がす。Journal は R3 で save まで残す。`plan_table_cell` は「空か」を先に見て、次の plan が配列を見る。どちらも拒否で、違うのは理由だけ。
- ADR: §4.5 と oracle 1 (i) は sequential の拒否を基準にするので、直すなら Journal 側の結果（または検査の順序）。R3 のキャッシュ遅延は規範なので、キャッシュを早く剥がすのは筋でない。配列の検査を「cell not empty」より先にすると両側が同じ理由になるが、sequential の公開挙動も変わる。
- 頻度: `drive` を 40,000 件（keyed 20,000、structural 20,000）、この PR と origin/main の両方で回し、失敗 0 件。PR の「約 1/1,000」は再現しなかった。20,000 件で 0 なら structural 1 件あたり約 1.5e-4 以下（95%）。
  PR の seed（3509…）は、行の挿入と列の削除で配列が E 列に移り、`E1:E4`（totals）に重なる形。`TABLE_RANGES` の組み合わせから、keyed だけの case では届きにくい。
- CI: 同じ生成器と `drive` を使う oracle は flaky になりうる（oracle 14 は skip する）。256 件のテスト 1 本あたり上限約 4%、実測 0。oracle ごとの内訳は測っていない。

## 他の open PR との干渉

#270 と #278 も Journal に触る。衝突の有無は確かめていない。

## 判定

converged: no（Blocker 0 / Major 3 / Minor 3 / nit 0）。質問 1 の owner 決定はこの数に含めていない。

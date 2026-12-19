# ADR-0033 レビュー（Opus, round 2）

対象: PR #638 `plan/xlsx-deferred-row-moves` @ `383acdec`（ADR 本文 revision 2 と spike）。コードの確認は
main `99a6b626`（ADR の baseline から関係する差はない）。

## 結論（先に）

rev 2 の方針（package が関所になる、座標系は 1 つ、遅らせるのは shadow の中だけ、保存の前に settle する）で、
round 1 の B1・B2・M1〜M4 は正しさの面では塞がった。木への `&mut` の入口が settle するので、round 1 の
B1 の筋道も B2 も今は正しい値を読む。
ただし、関所の分類が実際の呼び出し経路と合っていない。
**Journal の shadow は `Worksheet` の `&self` 読み取り（class P）を構造 op の中で毎回通る**。そのため、
遅らせた行 op の直後に `parsed_part(..).expect(..)` が panic する（B1）。
ほかに、`edit_grid` 自身が編集中のシートに触る経路がドア一覧の外にあり、規則が二重にかかりうる（M1）。
`xml_part` の settle は ADR-0032 の「読み取りは `PartRev` を変えない」と G3 の M6 検査に反する（M2）。
M3 の利得が出る条件は §8 より狭く、M2 のコア変更を正当化する根拠が弱い（M3）。
**converged: no**。M1 の単位（派生状態をずらす）は rev 2 でも単独で成り立つ。

## 前ラウンドの解消状況

- B1（`formula_paths` が他シートの base `r` を読む）: **解消**。`edit_grid` は今、すべてのワークシートに
  `xml_part`（`grid.rs:1067` のループ、`:1118`）で触る。rev 2 ではこれが settle するので、
  `formula_paths` は現在の `r` を読む。ドアにするのは利得のためで、正しさには要らない（M1 を参照）。
- B2（C7 が `attrs()` で base `r` を写す）: **解消**。`canonicalize_cells` は `xml_part`／`xml_part_mut`
  （`canonical.rs:286-413`）を通るので settle 済みの木を読む。保存も settle してから行う。
- M1（索引からの `validate` は今の拒否と違う）: **解消**。walk を残し、写像は検査の後にかける。規則は単調で、
  セルの行と行の番号が一致するという関係を保つので、検査は base の値でも同じ結果になる。
- M2（census の再走査、検証が生きた木を settle する）: **解消**。検証は fork 上で行い、
  変異 `VerifySettlesLive` がある。
- M3（`package().parsed_part()` が base `r` を返す）: **解消**。shadow だけで遅らせ、`None` を返し、
  shadow は `pub(crate)` でしか外に出ない（`journal/mod.rs:437,1922`）。docx・pptx・公開利用者には規則が
  立たないので、`None` の新しい意味は届かない。
- M4（書き出しの費用と綴り）: **解消**。S5 で測り、Q3 (A) は保存の前に settle する。
- m1・m2・m4・m5・m7・n1〜n3: 解消。m3: 解消（移動には `&mut XmlDocument` が要る）。
- m6: 選択肢は分かれたが、前提が誤っている（下の m5）。

## Findings

### B1（Blocker）: class P（`Worksheet` の `&self` 読み取り）は shadow で規則の保留中に呼ばれ、`expect("parsed …")` で panic する。§3.3 の「not reached on the shadow」と §4 の「Reads」の記述は誤り

- 根拠: `Workbook::worksheet_by_index`→`worksheet_at`（`workbook.rs:816,823`）は `load_context` を呼ぶだけで、
  文脈がすでにある（M1 で文脈をずらして残す）と早く戻る（`workbook.rs:666`）。木には触らない。
  その先の `Worksheet::cell`（`worksheet.rs:838`）は `self.doc()`、つまり
  `parsed_part(..).expect("parsed when the worksheet was opened")`（`worksheet.rs:712`）を呼ぶ。
  Journal は、構造 op の中でこの経路を毎回通る。
  - `accept_structural`（`journal/structural.rs:53,100`）は、`apply_seq` の**前**に `formula_echo_texts`、
    **後**に `end_rewritten_echoes` を呼ぶ。どちらも `formula_text_of`→`worksheet_by_index(si)?.cell(r, c)`
    （`journal/view.rs:250-263`）を通る。
  - 再現の筋道: Journal でシート A に式を書く（式の echo が残る）→ `insert_rows(A, …)`。op は規則を残して
    戻り、直後の `end_rewritten_echoes` が A の `Worksheet::cell` を呼んで panic する。2 回目の行 op でも、
    `apply_seq` の前の `formula_echo_texts` で panic する。
  - 同じ経路は ほかにもある: `used_range`・`first_free_row`（`journal/extent.rs:15-18`）、
    `read_range`（`journal/read_range.rs:39-50`、`Worksheet::read_range`）、`view.rs:375,402,428`、
    `journal/mod.rs:1406-1421`。Journal の `self.settle()` は「panic した呼び出しを replay で戻す」もので
    （`journal/mod.rs:512`）、行の規則とは関係しない。
  - §7 の proptest に「読み取り」はあるが、式の echo を持つセッションが入る保証はない。§3.3 は class P を
    「テストで panic するだけで古い木は読まない」としているが、これは正常系での panic である。
- 修正案: `Worksheet` を作る唯一の `&mut` の入口である `Workbook::worksheet_at` で
  `settle_rows(sheet)` を呼ぶ。これで class P は丸ごと閉じる。
  - そのうえで、構造 op の中の `formula_text_of` は木ではなく census の本文から読む（M1 の後、census は現在の
    位置を持つ）。そうしないと、式の echo があるシートでは行 op のたびに settle する。
  - §3.3 の class P の行、§4 の「Reads」、§8 の「What settles」を直す。
  - 名前付きのテスト「Journal で式を書く → `insert_rows` → `insert_rows` → `read_range` → 保存」を足す。
  - 変異 `WorksheetSkipsSettle` を足す。

### M1（Major）: `edit_grid` 自身が、編集中のシートとほかのシートに settle する入口で触る。ドア一覧はそれを数えていない。validate の写像と `defer_renumber` の合成の間に settle が入ると、古い規則が二重にかかる

- 根拠: 今の `edit_grid`（`grid.rs:1034-`）は、§3.3 のドア 5 つのほかに次の経路で木に触る。
  - 入口の `self.pkg.xml_part(&part)`（`:1045`、`sheetProtection` の検査と `validate` の引数）
  - 全ワークシートを parse するループ（`:1066-1069`）
  - 全ワークシートの `formula_paths`／`features::plan` の `xml_part`（`:1118-1136`）
  - `removed_uses.add_stripped(self.pkg.xml_part(name)?, …)`（strip の対象シート、編集中のシートを含む）
  - `features::objects`・`completeness`
  - `plan_formulas` の中の data table の `r1`/`r2`（`grid.rs:824`）

  最後の `grid.rs:824` は §3.3 で class S（「呼び出し側が先に settle する」）とされている。だがその呼び出し側は
  同じ行 op の `edit_grid` で、この時点の編集中のシートには**前の行 op の規則**が保留されている。
  - ここで settle すると、同じシートで続く行 op はもう遅れない（§8 の利得が消える）。
  - settle を忘れると `if let Some(doc) = parsed_part(..)` が `None` になる。`r1`/`r2` の書き換えは
    黙って飛ばされ、結果は `Ok` で誤った出力になる。release には検査がない。

  もっと悪いのは順序の問題である。`validate` が古い規則 R₀ で写したあと、上のどれかが `xml_part` で settle したと
  する。その後に `defer_renumber(R₀ ∘ 新しい帯)` を入れると、settle 済みの木にもう一度 R₀ がかかる。
  動いた行はすべて二重にずれ、出力は `Ok` のまま壊れる。§3.1 は「同じ scope なら置き換える（合成は呼び出し側）」
  とだけ決めていて、途中の settle を検出する仕組みがない。テストでは `VERIFY_DEFERRED_ROWS` が拾うが、
  検証は fork の上なので、どの経路が settle したかは分からない。
- 修正案:
  - §3.3 に、`edit_grid` が触るシートごとの経路の完全な一覧を書く（編集中のシートか、ほかのシートか）。
    ドアにするか settle を認めるかを分類する。`grid.rs:824` は（索引による `locate_formula` で）ドアに移す。
  - `defer_renumber` を「呼び出し側が読んだ規則」との比較付きにする。たとえば
    `defer_renumber(part, scope, expected: Option<&Arc<dyn AttrRenumber>>, rule)` で、
    `Arc::ptr_eq` が合わなければ `Err`（apply の closure の中では poison）にする。合成を package の中で
    行う形（`FnOnce(Option<&dyn AttrRenumber>) -> Arc<dyn AttrRenumber>`）でもよい。
  - 変異 `SettleMidOp`（`features::plan` に編集中のシートの `xml_part` を残す）を足す。

### M2（Major）: 読み取りの入口（`xml_part`、`xml_part_with`）が settle して `PartRev` を変えることは、ADR-0032 §2（「A read never changes it」、`xml_part` の行は unchanged）と G3 の M6 検査に反する。§5 はそれを書いていない

- 根拠: ADR-0032 §2 の表は、`xml_part`、`xml_part_with`、`parse_part`、`read_part` で `PartRev` が
  変わらないとしている。`Package::part_rev` の doc（`package.rs`）も「A read never changes it」と書く。
  ADR-0033 §5 は「settle は別の番号を引く」とし、G1 の walk test に `defer_renumber`・`settle_renumber`・
  `pending_part_mut` を加えるとだけ書いている。`xml_part`／`xml_part_with` の行と、generation
  （`touch`）をどうするかは書いていない。
  G3 の M6 検査（ADR-0032 §5、「op の間に `PartRev` が変わった census シートは `touched` にある」）は、
  シート B の行 op がシート A を `xml_part` で読んだときに起きる settle と衝突する（M1 の全シートのループ、
  `formula_paths`、依存の検査など）。
  - A は staged ではないので、検査はテストで落ちる。
  - 実装者が A を `touched` に足すと、A の census と索引を読み直すことになり、M1 の「ほかのシートはずらす」が
    崩れる。

  M3 の順序は G3 の後（§9）なので、この検査は必ず動いている。
- 修正案: どちらかに決めて §5 に書く。
  - (a) settle は `PartRev` を引かない。出力は変わらず、保留中は `parsed()` が `None` なので、base の木から
    計算されたメモはない。generation だけは上げる。
  - (b) settle は引く。ADR-0032 §2 の表の `xml_part`／`xml_part_with` の行と「A read never changes it」を
    この ADR の note で改め、M6 検査は settle だけによる変化を除く。

  どちらでも、G1 の walk test に `xml_part`・`xml_part_with` の「規則がある場合」の行を足す。

### M3（Major）: M3 の利得が出る条件は §8 より狭い。M2 のコア変更（関所）を正当化する見積もりになっていない

- 根拠: §8 と Consequences は「行 op を `k` 回続けて保存すれば renumber は 1 回」と言う。しかし、行 op の中や
  その間に settle が起きる経路が §8 の一覧から抜けている。
  - B1 の修正の後: 構造 op のたびに、式の echo があるシートで settle する（census から読むように直さない限り）
  - `dying_formula_changed`→`snapshot_cell`→`xml_part`（`journal/structural.rs:297`、`snapshot.rs:172`）:
    セッションで触ったセルが削除帯にあれば、削除の前に settle する
  - Journal の読み取り（`read_range`、`used_range`、`read_normalized`）: B1 の修正の後は settle する
  - `name_edit.rs:98` の全 part の走査（下の m1）。settle はしないが、名前の編集のたびに clone・settle・
    直列化・parse をする
  - 挿入した行に書き込む。これは行を挿入する一番ふつうの理由である

  つまり利得が出るのは、セッションの書き込みも読み取りもないまま、同じシートで行 op が続く場合だけになる
  （下から 1 行ずつ消す削除ループなど）。そのとき 1 op あたり約 0.30 s（約 0.5〜0.6 s の残りに対して）。
  これは関所（全アクセサ、`read_current`、walk test、`PartRev` の扱い）、ドア 6 つ以上、分類のゲートテスト
  と引き換えになる。
  一方、§3.1 は settle を「lens のパス検索なしで直接書くので、今の `renumber` 以下」としている。この速くなる
  分は、遅らせなくても今の eager な `GridPlan::renumber`（`lens_mut_at` の繰り返し、`grid.rs:524`）を
  同じ直接の walk に替えれば得られる。spike はこの直接の walk を測っていない（「What the spike does not
  show」も settle を上限でしか見ていない）。
- 修正案（意見）:
  - Q1 に (D)「M1 と、eager な renumber の直接の walk 化。M2 と M3 は見送る」を加え、推奨にする。
  - 直接の walk の費用を spike の section B に 1 行足して測る。
  - M2 と M3 は、セッションで行 op が連続する頻度を測ってから（Python バインディングの典型的な使い方か、
    `read_counts` のような計数で）別の ADR note で判断する。
  - いずれにせよ §8 の「What settles」に上の経路を足し、Consequences の主張を条件付きにする。

## Minor

- **m1**: §3.1 の表の `parse_part`・`parse_part_with` の行（「stored bytes を parse する、木は見ない」）は誤り。
  - 実際は `parse_current`→`read_current`（`package.rs:424-441`）を通る。汚れた木なら木を直列化し、
    木が clean なら元のエントリを読む。規則の検査は `read_current` に入れなければならない
    （`read_part` と `parse_part` の両方がここを通る）。入れないと、規則が保留中で clean な木からは
    base の元のバイトが返る。
  - `sheet_ops/name_edit.rs:98` は class W ではない。ワークシートを含む全 XML part を走り、`None` なら
    `parse_part` に落ちる（`journal/state.rs:145` も同じ形）。
- **m2**: §3.3 の 33 箇所の分類が実際と合っていない。
  - grep では 42 箇所ある。そのうち 7 箇所はテスト専用のコードである:
    - `#[cfg(test)] mod tests` の中: `tables.rs:2213`、`edit.rs:2522,4264`、`dynamic.rs:430`
    - `#[cfg(test)]` の分岐: `journal/commit.rs:138,387`
    - テスト専用のモジュール: `workbook/state_diff.rs`

    これらが class C／S に入っている。
  - `read_range.rs:588` と `journal/state.rs:143`（styles）、`workbook.rs:953,966`（sst）は、
    class S ではなく W である。

  ゲートテストはテスト用のコードを別に数える、と書く。
- **m3**: M1 の削除では、`SheetIndex::columns`（保持している列の範囲、`index.rs:97`）を落とすか計算し直す
  必要がある。`SheetIndex::dump()` は `columns` を含まないので、`VERIFY_ROW_SHIFT` では見つからない。
  §4 と変異の一覧に加える。
- **m4**: `VERIFY_DEFERRED_ROWS` の「同じ op を eager で走らせた clone」の置き場所が書かれていない。
  - 毎 op の前に fork し、`defer_rows` を切った fork で同じ op を走らせるのか。並行する eager な shadow を
    持つのか。
  - suite 全体で on にすると、構造 op の費用は 2 倍以上になる。

  方式と、`measuring()` で切ることを書く。
- **m5（Q5）**: 選択肢 (A) の「Claude **Sonnet** サブエージェント」と、「例外は `ooxml-core` に及ばない」という
  前提は、この開発ラインの owner 決定と先例に合わない。
  - ADR-0029〜0032 の実装者は Claude **Opus** サブエージェントである（ADR-0031 Q6、ADR-0032 Q4）。
  - コアの単位もそうだった: ADR-0032 G1（`ooxml-core`、#635、`b46e1ea8`）と ADR-0030 D1〜D3（core）。

  Q5 は次のように書き直す。
  - (A) ★ M1・M2・M3 とも Claude（Opus）サブエージェント。ADR-0029〜0032 と同じで、G1 と ADR-0030 の
    コア単位と同じ扱い。
  - (B) M2 だけ Codex。
  - (C) すべて Codex。

## nit

- n1: `Journal::settle()`（panic した呼び出しを replay で戻す）はすでにあり、Journal の読み取り経路が
  呼んでいる。ADR の「settle」「`settle_rows`」と紛らわしいので、`apply_pending_rows` のような名前にするか、
  §4 で区別して書く。

## owner の質問について

- Q1: (A) は妥当だが、M3 の指摘のとおり (D)（M1 と直接の walk の renumber。M2・M3 は測ってから）を
  加えたい。
- Q2 (A)・Q3 (A)・Q4 (A): 妥当。Q3 (A) は M2 の writer と rebase の分岐をなくし、S5 の数字とも合う。
- Q5: m5 のとおり書き直す。

## 判定

converged: no（Blocker 1 / Major 3 / Minor 5 / nit 1）

- B1 と M1 は M3 の設計（§3.3 の分類、`defer_renumber` の形）を直せば解ける。M2 は §5 の決定 1 つで解ける。
- M1（派生状態をずらす）の単位は、m3 を足せば今のままで進めてよい。M2 と M3 は M3（Major）の測定まで
  保留することを勧める。

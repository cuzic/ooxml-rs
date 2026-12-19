# ADR-0032 レビュー（Opus, round 1）

対象: PR #633 `plan/xlsx-generation-memos` @ `931f0148`（ADR 本文 1 ファイル）。基準は main `52faf7d7`。

## 結論（先に）

2 つのキーの設計は成り立つ。`SourceId` は「同じ `(ArchiveId, name)` が別の bytes を指す」経路を探したが、
replay（Base の bytes を同じ id で開く）、fork（archive と id を共有）、rebase（新しい id は出力 bytes にだけ付く）、
full rebuild（`from_package` が rebase 済み package を使う）、wasm（`AtomicU64`）のどれにも見つからなかった。
`PartRev` も、core で part の中身を変える経路は `touch()` を呼ぶ 6 か所（`xml_part_mut`、`set_part`、`reset_part`、
`release_part`、`apply`、`rebase_after_save`）がすべてで、`&mut XmlDocument` を返す API は `xml_part_mut` しかない
（grep 済み）。上がり忘れは見つからなかった。指摘は §2 の表と定義が食い違っている点、メモ一覧の漏れ、G3 の検査と
`TreeId` の細部で、どれも Minor。**converged: yes**。

## 確かめたこと

- **一覧（M1–M18）とコード**: M5 の clear 3 か所（`workbook.rs` rebuild、`edit.rs` registry edit、`rebase.rs`）、
  M7 の `take()` 6 か所（`package.rs` 3、`add.rs` 2、`rebase.rs` 1）、M10 の clear 9 か所（`settle`、`append` 2、
  `shadow_mut`、`replay.rs`、`save`、`truncate` 2、`rebase.rs`）、M12 の 3 か所（`table_rename.rs`、`copy_sheet.rs`、
  `rebase.rs`）は、grep の結果とすべて一致した。
- **過去の事例の引用**: #215 m1、#156 m1、#575 M1、#603 m1、#605 m1/n1、#611 M1/m2、#614 m1、#617 m1、#623 m1、
  #629 m3 は、どれも `docs/reviews/` の該当項目と内容が合っていた。`KeepScanMemoOnError` は `journal/commit.rs:860` にあり、
  `style_scan.rs:138` のテストで落ちる。ADR-0024 の note 名 9 つも本文に実在する。
- **D3 を残す理由**: ADR-0030 §4（正しさを決めるのはバイト比較、`ptr_eq` は候補を絞るだけ）と合っている。妥当。
- **M10 を `Package::generation()` で持つ案（プローブ）**: 計画時の `xml_part_mut` で世代が上がり、parked が毎回捨てられる
  のではないかと疑った。`forget_activation` で park するときと `shared_strings_active` で take するときの世代を出力して
  `second_session` を回したところ、take したケースはすべて park したときと同じ世代だった（`gen=1→1`、`0→0`、`16→16`、
  `26→26`）。テストは 11 本とも通った。懸念は外れたので、指摘にはしない。
- **S2 の 195.5→0.6 ms の根拠**: 変更前は書き込みのたびに世代が変わり、10 万 item の位置表を作り直す（1 回あたり
  約 1 ms × 200 回）。変更後は sst part の rev が変わらない。コード（`workbook.rs:948-972`）と合っている。

## Findings

### m1（Minor）: §2 の表が §1 の「`Original` は状態から計算する」という定義と食い違い、§7 の walk テストがどちらに従うか決まらない
- 根拠: §1 と §2 の末尾では、clean で detached でない木は計算上 `Original` になる。一方 §2 の表では、`RegistryPlan`
  apply の staged part は `Edited(next)` になる。ところが `stage_part`（`add.rs:1997-2006`）は、clean で元の entry と
  バイト単位で同じ木を **detached にしない**。この木は定義上は `Original`、表の上では `Edited` になる。§7 の
  「§2 の表どおりの rev 変化をすべての `&mut self` メソッドで確かめる」テストは、どちらかで落ちる。
  どちらを選んでも正しさは保たれる（内容は同じ bytes）が、実装者が決めることになる。
- 修正案: 表の staged 行に「clean で detached でない木は `Original`（定義どおり）」と書き足す。walk テストも、
  表ではなく定義（`Original` ⇔ `write_to` が生のままコピーする）に対して確かめる。

### m2（Minor）: 「すべてのメモ」と言う一覧に漏れがある
- 根拠:
  - `Workbook::shared_strings: Option<Vec<String>>`: sst の item テキストのキャッシュ。registry の追記
    （`registry/strings.rs:311, 833, 929`）でその場で更新され、狭めた rebuild では
    `shared_strings_part_untouched(n.touched)`（`workbook.rs:522`）を条件に引き継がれる。M8 と同じ part のメモで、
    M6 の `touched` に依存している。
  - `SheetIndex::columns`（`index.rs:31`、`OnceLock`）と `contexts`/`indexes`。後者は M6 の行で「移す」と
    触れているが、表の行が無い。
  - M8 と M9 は「世代で捨てる」だけでなく、`Workbook::rebase_after_save` でも明示的に消している
    （`rebase.rs:833` `forget_shared_string_index`、`:836` `scalar_guard_cache`）。「Dropped by」の欄にこれが無い。
  - M12 は、clear だけでなく、その場の更新（`add_table` の insert、`tables.rs:960`、`forget_removed_tables`）でも
    保たれている。また `table_high_water` と組になっている。§5 で世代をキーにするなら、その場の更新は不要になるが
    残しても害はない。一方で、セルを書いた後の `add_table` では毎回 table part を全部読み直すことになる。
- 修正案: `shared_strings` を §5（G3 で sst の `PartRev` をキーにする）か §6（`touched` による証明として残す）の
  どちらかに置く。ほかの漏れは表に行か脚注を足す。M12 にはコストの一文を足す。

### m3（Minor）: G3 の M6 検査（「rev が変わった census シートは `touched` にある」）は、そのままでは views-only のシートで誤って失敗する
- 根拠: `commit_with_views` は、views-only のシートを、staged で rev が変わっているのに `touched` から外す
  （`sheet_ops/mod.rs:857`）。さらに、すでに dirty なシートを、編集しないまま `xml_part_mut` で借用しても rev は上がる
  （§2 の「余分な bump」）。§10 の受け入れ条件はこの 2 つを除外していない。
- 修正案: 検査を「rev が変わった ⇒ `touched` ∪ その op の views-only」にする。余分な bump で失敗したら、
  それは検査の誤りではなく `touched` を見直すきっかけとして扱う、と書く。

### m4（Minor）: M5 を `TreeId` で持つ案の細部（G1 の範囲、fork、apply 後に読むこと）
- 根拠: `DocToken` は `pub(crate)`（`xml/mod.rs:354`）なのに、G1 の範囲に `TreeId` の公開が無い。
  `XmlDocument::clone` は新しい token を作る（`xml/mod.rs:348`）ので、`Package::fork` 後の木は全部 token が変わる。
  そのため、fork した workbook の views-only はどれも一致しなくなる（安全側だが、`Workbook::fork` の挙動が変わる）。
  apply は `Arc::unwrap_or_clone` で木を取り出すので、stage する前の doc の token を記録しても、package の中の木とは
  一致しないことがある。
- 修正案: G1 の範囲に `XmlDocument::tree_id`（hidden）を足す。G3 では、token を apply の **後に** package から読むと書く。
  fork で views-only が外れることは、受け入れるか、fork のときに付け替えるかを決めて note に書く。

### m5（Minor）: `(base, base_archive_id)` は 1 つの値として入れ替える、と書くべき
- 根拠: `SourceId` が不変であることは、「Journal が `base` を開くときの id が、その bytes に引かれた id である」ことだけに
  かかっている。`publish` は `self.base = new_base` を代入する（`commit.rs`）。テスト用の変異 `DeclineKeepsShadow` は、
  rebase なしで `publish` に来る。この経路で id を更新し忘れると、同じ id で別の bytes を開くことになる。
- 修正案: §3 に「`base` と `base_archive_id` は 1 つのフィールドにまとめ、`publish` で一緒に入れ替える。id は
  `Rebase::archive_id()` から取る（rebase が無い経路では新しい id を引く）」と書く。

### n1（nit）: S1 の「計測できる差は無い」は、n=3 で負荷も前後で違う
- 根拠: 差は 2% 以内で、向きもまちまち。結論は妥当だが、「ノイズの範囲内（n=3、after のほうが負荷が高い）」と
  書くほうが正確。

### n2（nit）: §3 の rebase 越しの memo では、再描画したシートの entry に、swap の後まで ids が無い
- `TextMemo` の値 `{ ids, max_s, shared }` が一部だけ埋まった状態を持てるように（`Option` のフィールド）と、
  一言書いておくと G2 で迷わない。

### n3（nit）: #632（D3）と G1 は、どちらも `rebase_after_save` の確定部分に触る
- G1 を始める前に #632 がマージされていれば衝突しない。§10 か PR 本文に順序を書いておく。

## owner の判断事項への意見

1. Scope（A）に同意する。G3 は小さく、計測で効果が出ているのは M8 だけ。
2. replay で Base の `ArchiveId` を使い回す（A）に同意する。不変性の条件は m5 で閉じる。
3. M5 を `TreeId` で持つ（A）に同意する（m4 の細部を書くこと）。
4. 実装者（A）は、ADR-0029〜0031 の前例と合っている。
5. A3 の ADR は G1 の後（A）に同意する。§9 の項目 1 で、シフトを記録する core のメソッド名が要るため。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 5 / nit 3）

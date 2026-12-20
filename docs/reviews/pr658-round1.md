# PR #658 レビュー（Opus, round 1）

対象: perf/xlsx-copy-sheet-reuse-tree @ e26721bf396ef3af6b4cf50d6cf3be9f83b343df

## 結論（先に）
古い内容のままコピーされる経路は見つからなかった。`part_rev == Original(doc.source_id())` は
「clean・非 detached・この archive の該当 entry から解析された木」を正しく表し、rebase 後の木、
truncate（restore）で clean に戻った木、BOM・CRLF・エンティティを含むシートのどれでも、再利用した場合の
出力は旧経路とバイト単位で同じだった。指摘は Minor 1 件と nit 1 件。converged: yes。

## 前ラウンドの解消状況
（round 1。`docs/reviews/pr651-round1.md` の item 2 で勧めた「clean な木を読む安い一歩」が、
core API を足さずに入っていることを確認した。）

## 確認したこと

**1. 古い内容でコピーされる経路（Blocker 候補）: 無し**
- `Package::rev_of`（`package.rs`）は `Parsed` かつ `!is_dirty() && !detached` のときだけ `Original` を返し、
  `read_current` が原本 entry を返す条件と同じ。`unedited_tree` はさらに木の `source_id` が
  `entry(archive_id, part.index)` と一致することを求める。
- `xml_part_mut`・`set_part`・`reset_part`・`release_part`・plan の apply（edit・staged・new）は
  すべて `changed` を通る。`set_part` は `Replaced`、`reset_part`/`release_part` は `Raw` にするので
  `parsed_part` が `None` になり、旧経路に落ちる。新規 part は `detached: true`。
- staged の XML が非 detached になるのは、clean かつ `source()` が原本 entry のバイトと等しいときだけ
  （`add.rs` の `stage_part`、review round 2 N1）。そのため source id の比較が無くても、
  非 detached・clean な木の `source()` は `read_part` と同じテキストになる（下の変異 A を参照）。
- rebase（`package/rebase.rs`）は、すべての `Parsed` な木の `source_id` を新しい archive の entry に付け替える。
  `apply_rebase` は dirty な木の `source` を出力テキストにし、span を張り直す。Journal の `publish` は、
  Base のバイトと rebase の `ArchiveId` を 1 つの値として置き換える。replay は `open_shadow` で Base の id を使う。
  `ArchiveId` はプロセス全体のカウンタから取り、別のバイトに同じ id が付くことはない。
- fork は `archive` と `archive_id` を共有し、木を clone する（clone は `source_id` を保つ）。
- プローブ（リポジトリには入れていない。`copy_sheet_tests.rs` に一時的に追加し、`REUSE_TREE_OFF` の
  on/off で同じシナリオを 2 回回して part ごとに比較。差が出るのは `docProps/core.xml` の時刻だけなので除外）:
  - p1: Journal で Sheet1 に 2 か所書き込み → `to_bytes`（rebase）→ `copy_sheet(Sheet1)` → `to_bytes`。再利用 2 件、出力は一致
  - p1b: `rev_book` に `a&b<c"` の書き込みと `insert_rows` → 保存 → コピー。再利用 2 件、一致
  - p2: 2 か所書き込み → `truncate(0)`（restore で clean に戻る）→ コピー。再利用 2 件、一致
  - p2b: 保存 → 書き込み → 保存直後まで truncate → コピー。再利用 2 件、一致
  - p5: 下の変則シートで、保存 → コピー → コピーのコピー。再利用 4 件、一致

**2. 解析時に正規化される入力: 一致**
- p3: Sheet1 を BOM 付き、タグ間 CRLF、`r='B2'`（単引用符）、`&amp;&#x22;&#13;` を含む式に書き換えた本を
  `Workbook` で開いてコピー。再利用 2 件、出力は旧経路と一致。開くときの木は `parse_current` が
  `read_current` と同じバイトを `pkg.parse_options()` で解析したもので、旧経路の
  `parse_with(read_part, parse_options)` と同じ入力・同じオプションになる（xlsx は `defer` を使わない）。
- UTF-16（BOM 付き）は、開く時点で `UnsupportedEncoding` として拒否されるので、この経路には来ない。

**3. clone の費用と計測**
- 木の `source` は `Arc<str>` なので clone は共有され、複製されるのは node だけ。旧経路の `read_part`
  （展開した `Vec`）と解析結果を両方持つ場合より、ピークのメモリは小さい。
- 処理量は「`read_part` + 字句解析 + 木の構築」から「木の複製」に減るだけなので、向きは負荷に左右されない。
  負荷 46〜62 での phase（705 + 64 ms → 109 ms）は比として読める。一方、合計の表（8,061 や 10,674 の外れ値）は
  読めない。PR もそう書いている。Q7（2.3 s）を閉じるかどうかは、pr651-round1 のとおり負荷平均 4 未満で
  測り直してから決める。この PR はそれを主張していないので、指摘にはしない。

**4. 手書き変異（PR とは別。コミットしていない）**
- A: `unedited_tree` の比較を `matches!(pkg.part_rev(part), Some(PartRev::Original(_)))` に変える
  （source id を見ない）→ `cargo test -p ooxml-xlsx --all-features --lib` の 1,399 件がすべて通り、**生き残った**。
  上の `stage_part` の規則により、公開 API で作れる状態では等価な変異だと考える（nit n1）。
- B: 呼び出し側を `unedited_tree(..).filter(|_| false)` にする（判定とカウンタは動くが、木は使わない）
  → `mutant_copy_reusing_an_edited_tree_is_killed` で落ち、**killed**。呼び出し側が実際に木を使っていることは、
  このテストで間接的に固定されている。

**他の open PR との干渉**: #657（python）、#497・#196（docx）。どれも触るファイルが重ならない。

## Findings

### m1（Minor）: Journal の保存後（rebase した木）の再利用を固定するテストが無く、ADR の note も「session の後は再利用しない」とだけ書いている
- 根拠: プローブ p1・p1b・p5 のとおり、保存後の木は clean で非 detached になり、source id も新しい archive の
  ものなので、再利用される。これはセッションで保存した後のコピーという主要な経路だ。しかし PR のテストは、
  開いた直後の最初のシートしか見ていない。rebase が木の `source_id` を付け替えなくなったり、
  `detached` を戻さなくなったりすると、黙って旧経路に戻る（出力は正しいまま、速さだけを失う）。
  これを捕まえるテストが無い。ADR-0031 の note は "after a session that wrote to it, it does not"
  とだけ書いていて、保存すると再び再利用されることに触れていない。
- 修正案: p1 の形のテストを足す（Journal で書き込み → `to_bytes` → `copy_sheet` の再利用件数が増え、
  `REUSE_TREE_OFF` との出力が一致すること）。note に「保存（rebase）の後は再び unedited になる」と一文足す。

### n1（nit）: source id の比較は、公開 API の範囲では等価変異になる
- 根拠: 変異 A が全テストを通った。note の "A clean, non-detached tree with another archive's source id cannot be
  built through the public API" と同じ内容で、比較は防御として妥当。
- 修正案: note に「変異 A（`Original(_)` だけを見る）は等価。clean・非 detached で staged される木は、
  `stage_part` が原本バイトとの一致を確かめている」と書いておくと、次に読む人が迷わない。

## CI
レビュー時点で `test, clippy, codegen --check` は実行中だった。ほかのジョブ（python、Node、LibreOffice、
各オラクル）は緑。マージ前に、この 3 つの緑を確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

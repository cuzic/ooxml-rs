# PR #635 レビュー（Opus, round 1）

対象: core/xlsx-memo-keys-g1 @ b46e1ea80ef822286bb63ff49229e9d03a9ddd91

## 結論（先に）

Blocker・Major は見つからなかった。`PartRev` は状態から計算され、`write_to`・`to_bytes_rebasable` の
raw copy の判定（`Raw`、または clean で detached でない `Parsed`）と同じ式で、番号を引くのは
内容を変えうる 7 か所すべて（`changed` 経由）。`(ArchiveId, entry index)` の `SourceId` は、
全エントリが part になり正規化後の重複名を拒否する開き方と、rebase での index の付け直しの下で
名前と一対一で、ADR からの逸脱として妥当。M7 を番号と一緒に持つ変更で古いキャッシュを返す経路も
見つからない。Minor 2 件（`PartMemo` の閉包が他の part を読める、walk のメソッド抽出の取りこぼし）と nit 1 件。
converged: yes。

## 前ラウンドの解消状況

初回（ADR の round 1 m1〜m5 のうち G1 に係る m1・m4 は、post-acceptance note と walk の定義検査に反映済み）。

## 確かめたこと

- **上がり忘れ（重点 1）**: `impl Package` は `package.rs`・`add.rs`・`rebase.rs` の 3 ブロックだけで、
  `&mut XmlDocument` を外に渡すのは `xml_part_mut` だけ（`grep`）。内部可変は `name_targets` の
  `OnceLock` だけ。`apply` の content types と package rels の変更も、対応する part の木の edit を通る
  （`add_relationship(None, …)` は `_rels/.rels` の edit になり、`changed` を通る）。`edit.changes()` が
  偽の edit は番号も状態も変えない。`ensure_parsed`（`xml_part`）は Raw→clean `Parsed` で、内容も
  `PartRev` も変わらない。パースが dirty な木を作る経路は無い（`is_dirty` は `subtree_dirty` だけ）。
  `Raw` かつ detached になる経路は無い（`reset_part`・`release_part` が detached を拒否、新しい part は
  `Parsed`/`Replaced`）ので、index 0 の新 part が `Original(entry 0)` になることはない。
  `fork` は `Rev` ごと複製し、番号はプロセス共通なので分岐後は別の値になる。`from_package` は
  xlsx の test で鍵が変わらないことを確かめている。docx/pptx は新 API を使わず、CI の python-docx・
  python-pptx・libreoffice・browser（wasm）ジョブは緑。
- **定義と save の一致**: `rev_of` の式は `read_current`・`write_with_compression`・
  `to_bytes_rebasable` の Keep 判定と同じ。`stage_part` が detach しない clean な木は、原エントリと
  バイト一致のときだけ（`add.rs` の `read_original == source`）なので、`Original` は正しい。
- **`SourceId` の index（重点 2）**: `from_bytes_under` は zip の全エントリを part にし、
  `normalize_part_name` での重複（大文字小文字・percent-encoding）を拒否する。rebase は
  `part.index = i` に付け直し、出力は `parts` の順に 1 part 1 エントリなので index は出力のエントリと一致
  （walk の最後の `assert_rebased` が新しい id での開き直しと比べている）。同じバイトなら index は同じで、
  名前より強い。別のバイトに同じ id を付けられるのは `from_bytes_under`（`#[doc(hidden)]`、呼び手の保証）
  だけで、G1 の中に呼び手は無い。ADR §3 の「(base, id) を 1 つの値で持つ」は G2 の受け入れ条件として残る。
- **M7（重点 4）**: 番号が変わらずに内容が変わるのは rebase だけで、rebase は内容を変えない
  （re-render は `serialize()` と同じ、`Replaced` は同じバイトの `Raw` へ）。`name_targets` は part 自身の
  関係だけを読む（`view_rels_of(self, pi, …)`）。下の変異 1 は既存の `tests/registry.rs` 4 件で落ちる。
- **Err ⇒ byte-identical**: `xml_part_mut`・`set_part`・`apply`・`add_part` 等は、失敗する検査が
  `changed` より前にある。walk の `refused` 4 件も確認。
- **他の open PR**: `ooxml-core` の同じファイルに触る open PR は無い。main（0ac21232）とは clean に merge できる。

## 変異（PR とは別、手書き、コミットしない）

| 変異 | 結果 |
|---|---|
| 1. `changed` が番号だけ変えて `name_targets` を残す（`self.parts[i].rev.n = n`） | `--lib` では生存、`tests/registry.rs` の `numbered_names_refresh_after_{reset_part,xml_part_mut,set_part}`・`numbered_names_observe_retargeted_relationships` で死ぬ。プローブ（`check_add_part` → `set_part` で rels に `foo1.xml` を足す → 再 `check_add_part` が `foo1` を返す）でも検出 |
| 2. rebase が re-render した木だけ `source_id` を付け直す（Keep の clean な木は旧 id のまま） | `the_walk_covers_every_mut_method_of_package`（`assert_rebased`）で死ぬ |
| 3. `parse_current` が状態によらず常に entry の id を付ける | `a_clone_keeps_the_source_id_and_other_text_gets_a_fresh_one`・`the_same_source_id_is_the_same_bytes` で死ぬ |

## Findings

### m1（Minor）: `PartMemo` の閉包は `&Package` を受け取るので、鍵に入っていない別の part を読んで覚えられる

- 根拠: `memo.rs` `get_or_insert_with(&mut self, pkg, part, f: impl FnOnce(&Package) -> T)`。鍵は `part` の
  `PartRev` だけだが、`f` は `pkg.read_part(other)` も読める。ADR §2 は閉包に「その part の木」を渡すとしており、
  他の part を読めない形だった。逸脱は note にあるが、理由（Raw の part のバイトを読むため）は
  その part に限った view でも満たせる。G3 の M8 は 2 つの part（workbook の rels と sst）の鍵が要るので、
  `PartMemo` を sst の名前で使って rels を閉包の中で読む書き方が自然に出てきて、rels の変更で古い値を返す。
- 修正案: 閉包に渡すものをその part だけの view（`read_part` と `parsed_part` をその名前に固定したもの）に
  絞るか、少なくとも doc に「`f` は `part` だけを読む」と書き、G3 では複数 part の鍵（`(PartRev, PartRev)`）を
  別に用意すると ADR の note に書く。

### m2（Minor）: walk の「全 `&mut self` メソッド」抽出は、取りこぼしても気づけない

- 根拠: `package_mut_methods`（`memo/tests.rs`）は行頭が `impl Package {` のブロックで、同じ行に `(&mut self`
  と `fn ` がある行だけを拾う。次の形は黙って漏れ、walk が呼ばなくてもテストは通る:
  シグネチャが複数行（`fn f(\n        &mut self,` — crate の中に `lens.rs` などこの形が既にある）、
  `self: &mut Self`、`impl Package where …`・`#[cfg(…)] mod` 内のインデントされた `impl Package {`、
  `Package` の trait impl。今の 3 ブロックでは漏れは無い（集合が一致して通っている）。
- 修正案: シグネチャを `{` まで連結してから `&mut self`/`self: &mut Self` を探し、`impl` 行は
  `impl` で始まり `Package` を含む行（`for Package` を含む）で開始とする。加えて、拾った名前の数が
  `grep -c` 相当の素朴な数え方（`impl` ブロック内の `&mut self` の出現数）と一致することを assert すれば、
  抽出の漏れがテストの失敗として出る。

### n1（nit）: 性能表は「差が無い」ではなく「ノイズが ±15% 程度で、この計測では判別できない」と読む

- 根拠: `open_cost: Journal::open` が 2,272.5 → 1,946.8 ms（−14%）で、G1 がここを速くする理由は無い。
  負荷 10〜12、n=3 では同程度の悪化も見えない。追加の処理は変更ごとの relaxed `fetch_add` 1 回と、
  パースごとの `SourceId::fresh` の 1 回で、議論としては無視できる量。
- 修正案: PR 本文の一文を「ノイズ（±15% 程度）の範囲で、回帰も改善も判別できない。追加は O(1) の原子加算のみ」に。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

CI: レビュー時点で `test, clippy, codegen --check (Rust 1.99)` は実行中、他のジョブ（python-pptx・python-docx・
libreoffice・browser/wasm を含む）は緑。マージ前に全緑を確認すること。

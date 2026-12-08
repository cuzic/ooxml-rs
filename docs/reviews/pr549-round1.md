# PR #549 レビュー（Opus, round 1）

対象: perf/xlsx-ej-rebase-c6j @ e2891b3a1b617909add92c5bb4ca4bc05a43f93f

## 結論（先に）
converged: **yes**。rebase 後の `ObjectState` は丸ごと既定値に戻り、次の利用で出力の package から（fresh open と同じ
`media_index` / `shape_max` で）読み直される。保存前のメモリ上の状態から詰め直す経路は無い。
攻撃用のプローブ 4 本（dedupe・削除後の追加・解放された shape id・グループと未知の graphicFrame・chart と同居・
sheet rename による fallback を挟む・truncate 後の保存）はすべて Reopen とバイト単位で一致し、各保存後の white box も通った。
残るのは Minor 1 件（oracle 14 の下限を下げる必要が無かった）と nit 1 件。

## 前ラウンドの解消状況（PR #548 round 2）
- m1: 解消。`table_display_name_mutant_is_killed_by_generated_cases` を手元で回し、既定の 256 件で
  display name 付きの表の追加が 40 件、`CACHE_TABLE_NAME_NOT_DISPLAY_NAME` を落としたのが 20 件（PR 本文どおり）。
- n1: 解消（doc の文言のみ）。

## 確認項目
1. **状態の詰め直し元**（`rebase.rs` の `self.objects = Default::default()`、`images/mod.rs` の `insert_image` /
   `set_background_image` / `shape_max` / `note_shape_numbers`）: どれも `wb.objects` が空なら `wb.pkg`（rebase 後は出力）から読む。
   保存の内側で rebase の後に `objects` を埋める処理は無い（`object bookkeeping` の比較が保存直後に両側とも空であることで確認できる）。
2. **プローブ**（`journal/tests/rebase.rs` に一時的に置いた `probe549`。コミットしない。各保存で `check_out` ＝ white box と oracle 13 の compare、
   Rebase と Reopen の出力を保存ごとに比較）:
   - p1（`table_base`: 絵・表・メモ入り）: sheet1 に同じ画像 → 保存 → sheet2 に同じバイト（Base の media に dedupe）→
     sheet1 の絵を全削除 → 同じ画像と別画像を再追加 → 全シートの絵を全削除 → 追加 → 値の書き込み → 追加。8 保存すべて rebase、全一致。
   - p2（Base の drawing に `grpSp`（id 50/51）と未知 uri の `graphicFrame`（id 60）を追加）: 追加・削除・再追加・全削除・追加。
     6 保存すべて rebase、全一致（新しい id は 61 以降で Reopen と同じ）。行挿入は未知の graphicFrame の anchor で
     `StructureBlocked` として拒否される（既存の挙動で正しい側）。
   - p3（`chart_drawing_base`: worksheet の drawing に chart）: 画像追加 → sheet rename（chart を再描画するので fallback）→
     sheet2 に同じバイト → 全削除 → 追加。rebase 4 / fallback 1（rename の保存だけ）、全一致。
   - p4: 保存後に追加 → commit mark へ truncate → 別シートに追加 → 保存 → さらに truncate を挟む保存 → 追加。全一致。
3. **`allocator_probe`**: package だけを読む（`media_index` も package から作り直す）ので、`ObjectState` の古さはこれでは見えない。
   古い dedupe 表や shape-id の印を捕まえるのは既存の `same!("object bookkeeping", …)` で、保存直後は両側とも空のはずなので、
   次の追加でしか効かない古い dedupe 表（`media: Some(..)` が残る）も保存直後に差として出る。
   `mutant_rebase_keeps_the_object_state_is_killed` は実際にこの文言で落ちることを assert しており、手元でも通った。
   `allocator_probe` が新たに見ているのは core の `removed_names` / `removed_rel_ids` 由来の次の名前と rel id で、これはバイト比較では見えないので意味がある。
4. **vouch の規則**（`drawing_parts`）: 媒体を vouch するのは worksheet の drawing の `image` 関係が指し、content type が `image/*` のものだけ。
   chart の画像塗りや VML（ヘッダーの絵）からも参照される media を vouch しても、その media から作られる派生状態は
   `ObjectState.media` だけで、これは rebase で捨てられる。VML 側の `vml_block_high` などは VML part から読むもので media は読まない。
   誤った vouch にはならない。`image` 関係が `image/*` 以外（OLE の `application/vnd.openxmlformats-officedocument.oleObject` など）を指す場合や、
   外部ターゲットは vouch されず fallback する（安全側）。audio/video 関係の part は画像操作で再描画されない。
5. **oracle 14 の下限**: 下の m1。fast path の割合は C6j で下がっていない。
6. **R3HandoffSeeded（500 draws）**: 手元で 500 件の kill の位置を数えた。0..500 で 7 件（最初は 248 件目、以降 401〜468 に 6 件）。
   `> 0` を assert する kill テストとして余裕はある。150 件では 0 件なので、500 への変更は必要。
7. 他の open PR（#507 #497 #491 #276 #196）は同じファイルに触れない。CI は Rust ジョブが pending、他は全緑（レビュー時点）。
   2,000 件の fallback 計測（0/0/0/0）は再実行していない（release で長いので CI/作者の数字を読む）。

## Findings

### m1（Minor）: oracle 14 の fast path の下限を 1/9 に下げる必要が無く、コメントの数字が再現しない
- 根拠: `oracle14_generators_take_the_fast_path_often_enough`（debug、既定の 400 draws）を最終 tree で回すと
  `cut: 298, fast: 45`（15.1%）。`DispTable` の腕を一時的に外すと `cut: 295, fast: 42`（14.2%）。
  どちらも 1/8（12.5%）を満たすので、`total.fast * 8 >= total.cut` のままで通る。コメントの「36 of 291 cuts」は
  最終 tree では出ない（途中のコミットの生成器の重みでの数字と思われる）。fast path の割合は腕を足しても下がっておらず、
  C6j のコードが fast path を退行させたことを隠しているわけではない。ただし下限を不要に緩めると、将来の退行を見逃す余地が増える。
- 修正案: 下限を 1/8 に戻し、コメントを実測（45 of 298）に直す。

### n1（nit）: `allocator_probe` の「media index」は両側とも package から作り直すので、古い dedupe 表は見えない
- 根拠: 上の確認項目 3。PR 本文の「White box: … now also compares `images::allocator_probe` (media index, …)」は、
  dedupe 表の古さをこれが捕まえるように読める。実際に捕まえるのは既存の `object bookkeeping` の比較。
- 修正案: PR 本文か ADR note (c) に一言（「古い `ObjectState` は `objects` の比較が捕まえる。probe は core の割り当て器を見る」）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

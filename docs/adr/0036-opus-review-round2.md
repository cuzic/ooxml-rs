# ADR-0036 レビュー（Opus, round 2）

対象: PR #684 `plan/pptx-size-and-layouts` @ `234d1027`（draft 2、ADR 本文のみ）。

## 結論（先に）

round 1 の M1（レイアウト上の `ShapeMut` の継承解決）と M2（idx の桁あふれ）は解消した。
「`ShapeMut` がパート種別を持つ」前提は今の実装で成り立つ: 継承を読むのは `inherited_xfrm`（`write/shape_properties.rs:374`）だけで、
resolver は `SheetKind::Layout` の layout → master（family で一致）を既に持っている（`resolve.rs:537`、`deck::load` の `layouts`）。
「最小の未使用 idx ≥ 10」は、layout → master の一致が idx を使わない（family だけ）のでマスターの継承と衝突しない。
新しい Blocker/Major は見つからない。Minor 2 件。**converged: yes**。

## 前ラウンドの解消状況

- M1 継承解決: 解消。必要な変更は `inherited_xfrm` で、レイアウトのときは `deck::load` の `entries` を空にし、
  `deck.layouts()` から part 名（`EditPart::Package { name }`）が一致する `Sheet` を選ぶこと。resolver 側の追加は要らない（nit へ）。
  リンク（`write/links.rs` の `LinkTarget` と `EditPart::Package { slides }`）は `UnsupportedAction` で拒否するので、`slide_id` を持たない形でも安全。
- M2 idx の桁あふれ: 解消（max + 1 をやめ、最小の未使用値）。`idx="4294967295"` を含む master のテストは受け入れ条件に書かれていない（m2 へ）。
- m1 PptxGenJS の記述: 解消（Context を実物に合わせ、全種類に `p:txBody`）。
- m2 カスタムプロンプト: 解消（`prompt` → `hasCustomPrompt="1"`）。名前から idx を引く件は互換 ADR の担当として扱える。
- m3 Title 2 つ: 解消（`DuplicatePlaceholder`）。
- m4 `sldLayoutIdLst` の位置と複数 master: 解消（スキーマ位置に挿入、owner の手動確認に追加）。

## 確かめたこと

- slide → layout は idx 優先の一致（`resolve.rs:557` の `match_layout`、idx 無しは 0）。Title は idx 無し（0）、他は ≥ 10 なので、
  `add_slide` が複製した placeholder は自分の layout placeholder に一意に一致する。
- layout → master は `Family::of(type)` だけで選ぶ（`resolve.rs:537–541`）。master の idx を「使用中」に含めるのは不要だが無害。
- `ShapeMut` に shape の削除はない（`write.rs`）ので、新しいレイアウトに作った placeholder の idx が後で再利用されることはない。

## Findings

### m1（Minor）: 既存レイアウトに `add_placeholder` すると、そのレイアウトを使う既存スライドの孤立 placeholder と idx がぶつかりうる
- 根拠: `layout_mut` は master から辿れる任意のレイアウトを開ける（§4 の `LayoutNotFound` の条件）。§3 も既存レイアウトへの追加を認める書き方。
  既存スライドには、レイアウト側に対応の無い idx を持つ placeholder（レイアウト変更の名残）がありうる。
  §2 の「使用中」は layout と master の idx だけなので、その値が選ばれると、既存スライドの shape が `Ok` のまま新しい placeholder から
  位置と書式を継承し始める。
- 修正案: 「使用中」に、そのレイアウトを使う全スライドの placeholder の idx を含める（または `layout_mut` を `add_layout` で作ったレイアウトに限る）と書く。

### m2（Minor）: M2 の回帰テストが受け入れ条件に無い
- 根拠: round 1 は `idx="4294967295"` を含む master のテストを求めたが、draft 2 は規則を変えただけで、テストに触れていない。
  M1 側は「layout placeholders without their own `a:xfrm`」でのテストを書いている。
- 修正案: §2 に「sldNum が `idx="4294967295"` の master の下で `add_placeholder` → idx 10」のテストを加える。

### nit
- §2「this is a change in the shared resolver」は不正確。resolver は `SheetKind::Layout` を既に解決できる。変わるのは
  `ShapeMut::inherited_xfrm` が選ぶ `Sheet` だけ、と書くと実装の範囲が狭く見積もれる。
- `PlaceholderKind` → `p:ph@type` の対応（Picture → `pic` か、PptxGenJS のように type なし = obj か）を表にする。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）

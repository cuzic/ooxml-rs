# PR #699 レビュー（Opus, round 1）

対象: impl/pptx-layout-creation @ 950ee60185c2ecee85a6bdaab8eadd9a378bfcf9

## 結論（先に）
`add_layout` の RegistryPlan（part・2 つの関係・content type・`sldLayoutIdLst` の追加位置と id）、idx の割り当て、
layout → master の継承、リンク・アクションの拒否、スライド側の作成処理の共有化は ADR-0036 どおりに動く。
python-pptx 1.0.2 でも新レイアウトとそこから作ったスライドが読め、継承も正しい。
ただし `layout_mut` が `p:timing` を走査しないため、既存レイアウトのアニメーション参照を `Ok` のまま壊せる（M1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
round 1 のため無し。

## 確かめたこと（問題なし）
- `add_layout(1, …)`（poi/bug68703.pptx、マスター 2 つ）: 新しい `p:sldLayoutId` は master 2 のリストの末尾、
  id は両マスターと `sldMasterId` の全 id の最大 + 1（2147483656）で重複なし。再読込で `master_index == 1`、
  そこから `add_slide` したスライドのプレースホルダは新レイアウトの位置を継承。
- `p:sldLayoutIdLst` の無いマスター: `p:clrMap` の直後・`p:txStyles` の前に作られる。
- run・table セル内の run のリンク、`set_action(…, None)`: どれも `UnsupportedAction` で、保存結果はバイト同一（field は同じ `edit_link` を通る）。
- idx: master の `4294967295` を飛ばして 10、スライドの残り idx 10 で 11（既存テスト）。Title は idx なし。
- python-pptx 1.0.2: `Presentation::new()` と poi/sample.pptx の両方で、全 7 種の placeholder（idx 10–15、Title は 0）・
  固定オブジェクト・画像背景つきのレイアウトと、そこからのスライドが読め、スライドのプレースホルダ位置は layout の rect。
- スライド側の `add_text_box`/`add_shape`/`add_picture`/`add_table`/`set_background` は処理を移しただけ（diff 上で行単位に一致）で、
  `ShapeMut` は `slide_id` を `SheetId::Slide(id)` に置き換えただけ。`cargo test -p ooxml-pptx --all-features` は手元で全部通った。
- 他の open PR: #697 が `lib.rs` と `slides.rs` に触れる（行は重ならない見込み、取り込み時に確認）。

## Findings

### M1（Major）: `layout_mut` が `p:timing` を走査せず、既存レイアウトのアニメーション参照を `Ok` のまま壊せる
- 根拠: `presentation.rs` の `layout_mut` は `refs: SlideRefs::default()` で、`slide_mut` が行う `refs.scan_timing(doc.root())` をしない
  （doc コメントの「Layouts have no timing」は誤り。`CT_SlideLayout` は `p:transition`/`p:timing` を持てる）。
  `layout_mut` は master から辿れる既存レイアウトも開ける。
  プローブ: poi/sample.pptx の slideLayout1.xml に `<p:timing><p:bldLst><p:bldP spid="25" grpId="0" build="p"/></p:bldLst></p:timing>`
  を足し、`layout_mut` → `shape_mut_by_id(25)` → `text_body_mut().set_text("a\nb\nc")` が `Ok(())` で段落数を変えた
  （スライドなら `AnimatedParagraphs` で拒否される）。`spTgt/txEl/pRg`・`charRg` の参照も同様に守られない。
- 修正案: `layout_mut` でも `refs.scan_timing(doc.root())` を呼び（doc コメントを直す）、上の入力で `AnimatedParagraphs` かつバイト同一になるテストを足す。

### m1（Minor）: `ctrTitle` を持つレイアウトに Title を足せる
- 根拠: 重複判定は `p:ph@type == "title"` だけ。poi/sample.pptx の slideLayout1（`ctrTitle`）に `add_placeholder(Title, …)` が `Ok`。
  `ctrTitle` も title family（`resolve.rs` の `Family::of`）なので、2 つの title が並び、スライドの一致が曖昧になる（ADR-0036 round 1 m3 の趣旨）。
- 修正案: `ctrTitle` も既存の Title として数える（ADR の note に書く）。

### m2（Minor）: テストの穴（挙動はプローブで正しい）
- 根拠: `layout_creation.rs` は `add_layout` を master 0 にしか使わず、`sldLayoutIdLst` の無いマスター、field と table セルの run のリンク拒否の
  バイト同一を確かめていない。
- 修正案: `add_layout(1, …)` で master 2 のリストに入ることと再読込の `master_index == 1`、リスト無しのマスター、field・セルのリンク拒否のテストを足す。

### m3（Minor）: python-pptx で新レイアウトを読む自動テストが無い
- 根拠: `examples/oracle_cases.rs` は変わっておらず、CI の python-pptx オラクルは新レイアウトの出力を読まない（手元のプローブでは読めた）。
- 修正案: oracle_cases に `add_layout` + 全 kind の placeholder + そこからの `add_slide` のケースを足す。

### nit
- `layout.rs` と `slides.rs` の `idx.to_string()`/`id.to_string()` は AGENTS.md の方針どおり `format_into` + `NumBuffer` にする。
- 新しい `#[allow(clippy::too_many_arguments)]`（`layout.rs`、`write.rs` の `shape_mut_at`、`table_add.rs`）は `#[expect(…)]` にする。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 2）

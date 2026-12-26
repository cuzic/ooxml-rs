# PR #685 レビュー（Opus, round 1）

対象: impl/pptx-add-picture @ b84c28d9b24f397b1cb9373641b32cfd26a76d9e

## 結論（先に）
`add_picture` と `set_alt_text` は ADR-0012 §3・§4.5・§9（N7）と Issue #677 の受け入れ条件どおりに動く。
プローブで、既存 part との重複排除（fixture の `image1.jpg` / `image1.png`、Override で型付けした `.bin`）、
外部リンクの image 関係を再利用しないこと、削除済み part を拾わないこと、AC と id 枯渇の拒否で byte-identical
になることを確かめた。Blocker/Major は無い。残りはテストの穴と、PNG の幅 0 を受け付けるという ADR note との小さな食い違い。
converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（プローブ。コミットしていない）
- 重複排除: `poi/shapes.pptx` の `ppt/media/image1.jpg` のバイト列を全 6 スライドに追加 → media は 1 つのまま。
  既に関係を持つ slide1 は `rId2` を再利用し、ほかのスライドは新しい関係を得た。`poi/picture-transparency.pptx` の PNG も同じ。
- Override で型付けした別の拡張子（`ppt/media/x.bin`、`image/png`）→ その part を再利用し、新しい part は作らない。
- 外部リンク: slide1 の rels に `TargetMode="External"` で `../media/image1.png` を指す image 関係（`rId99`）を置き、
  同名の内部 part も置いた状態で同じバイト列を追加 → `rId99` は再利用せず、新しい内部関係 `rId100` を `r:embed` が指す。
- セッション内の削除: スライド 2 に追加 → そのスライドを削除（media は cascade で消える）→ スライド 1 に同じバイト列 →
  削除済みの名前は拾わず、`image2.png` を新しく作った（§3 の番号を再利用しない規則どおり）。
- Err ⇒ byte-identical: AC が shape と extLst の両方のスロットにまたがる場合（`Of16-01.pptx` の改変）は
  `Core(UnresolvedSibling)`、`cNvPr id="2147483647"` は `ShapeIdsExhausted`。どちらも保存結果は入力と同一。
  shape だけを含む AC が末尾にある場合は、`p:pic` を AC の後ろに置いて成功した（正しい z-order）。
- 要素順序: `p:nvPicPr(cNvPr, cNvPicPr/a:picLocks, nvPr) → p:blipFill(a:blip, a:stretch/a:fillRect) → p:spPr(a:xfrm, a:prstGeom/a:avLst)`。
  CT_Picture の順序に合う。`p` を既定名前空間にしたスライドでも、`<pic xmlns:a xmlns:r>` が正しく出た。
- shape id は AC 内を含む既存の最大値 + 1（sample.pptx で 2051、名前 `Picture 2050`）。
- `tools/heavy.sh cargo test -p ooxml-pptx --all-features` が手元で通った。

## Findings

### m1（Minor）: AC の z-order 拒否と既存 part との重複排除を検査するテストが無い（手書きの変異が 2 つとも生き残る）
- 根拠: `picture.rs` の `following … .any(has_shape)` を常に false にする変異と、`find_media` の対象を
  `ppt/media/` に限る変異（Override で型付けした別の場所の part や `docProps` の画像を見逃す）を入れても、
  `tests/pictures.rs` の 10 件はすべて通った。重複排除のテストは、このセッションで追加した `image1.png` しか対象にしていない。
  AC の検査は `text_box.rs` と共有せずにコピーしているため、`structure.rs` の text box のテストでは守られない。挙動はプローブで正しいことを確かめた。
- 修正案: `Of16-01.pptx` の AC 改変で `add_picture` が `UnresolvedSibling` を返して byte-identical になることと、
  fixture の既存の画像（例: `poi/shapes.pptx` の `image1.jpg`、Override で型付けした別拡張子の part）を再利用することをテストに足す。

### m2（Minor）: 幅・高さが 0 の PNG を受け付ける（JPEG と GIF は拒否する）
- 根拠: IHDR の幅と高さが 0 の PNG を `Rect { cx: 0, cy: 0 }` で追加すると `Ok` になり、`emu()` の `.max(1)` で 1×1 EMU の画像になる。
  `sniff` は JPEG と GIF では `width > 0 && height > 0` を求めるが、PNG では求めない。ADR の post-acceptance note は
  「ピクセルサイズを与えないヘッダは `UnsupportedImage`」と書いている。
- 修正案: PNG にも `(width > 0 && height > 0)` を付け、`refusals_leave_the_package_byte_identical` の broken header に 0×0 の PNG を足す。

### n1（nit）: `find_media` が画像 part を毎回すべて展開してからサイズを比べる
- 根拠: `read_part` の後で `candidate.len() != bytes.len()` を比べるので、画像の多いデッキで `add_picture` を繰り返すと、
  呼び出しのたびに全画像を展開する。正しさには影響しない。
- 修正案: 必要になったら、展開前に ZIP の uncompressed size で候補を絞る（follow-up でよい）。

## 他の open PR との干渉
#686（pptx body props）・#684 と、allowlist・生成物・`picture.rs`・`text_box.rs`・`error.rs` の重なりは無い。いまは MERGEABLE。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

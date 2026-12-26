# PR #697 レビュー（Opus, round 1）

対象: impl/pptx-slide-size @ 04ef5bc0a2a4d01846cffa088a2f1f12d57ed831

## 結論（先に）
ADR-0035 §1–§3 と Issue #695 のとおりに実装されている。既定サイズの `new_with` は `new()` と（core.xml の時刻を除き）バイト同一、
テンプレートの位置要素は `a:off`/`a:ext`/`a:chOff`/`a:chExt` で尽きていて、範囲の端でも値は 0 や負にならない。
`set_slide_size` は `p:sldSz` だけを変え、拒否はバイト同一。Blocker/Major は無く、**converged: yes**。Minor 1 件と nit 2 件は follow-up でよい。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと（プローブ。コミットしない）
- **既定サイズ**: `new_with(Some(12192000×6858000))` は `None` と同じ経路でバイト同一。テストは `new()` とも core.xml の時刻を正規化して全 entry を比べている。
- **位置要素の網羅**: テンプレートのマスターと 11 レイアウトの要素を数えた。位置を持つのは `a:xfrm` 配下の `a:off`/`a:ext`（36 組）と `p:grpSpPr` の `a:chOff`/`a:chExt`（12 組、全部 0）だけ。
  `a:extLst` の `a:ext`（`uri` 付きで同じ QName）、`p15:sldGuideLst` のガイド、`a:custGeom` は無い。`a:extLst` を持つテンプレートに差し替えると
  `scale_part` が `a:ext[@uri]` を拾って `UnsupportedContent` になるが、テンプレートは固定なのでテストで気付ける（指摘にしない）。
  `p:txStyles` の `marL`/`indent` は ADR が inset と同じく拡縮しないとした範囲。
- **丸め**: `a:off`/`a:ext` は `round`（半分は切り上げ。値は非負）。`sldImg` は `notes.rs` の `fit` そのもの（切り捨て）を `refit_slide_images` から呼ぶ。ADR と Issue のとおり。
- **範囲の端**: (914400, 51206400)、(51206400, 914400)、(914400, 914400)、(51206400, 51206400)、(12192000, 914400) で `new_with` → 全レイアウトに `add_slide` → `ensure_notes_slide(0)` → 再読込が通る。
  マスター・レイアウト・ノートマスターのすべての `a:off`/`a:ext` が非負、位置の 0 でない placeholder の ext に 0 は無く、スライドからはみ出す placeholder も無い。
  `sldImg` は 56:1 でも cy=97971 で 0 にならない。演算は i128。
- **Err ⇒ byte-identical**: 範囲外 3 種と、`p:sldSz` が `mc:Choice` の中にある場合（`p:notesSz` の前に AC を置き、直下の `p:sldSz` は無し）で `to_bytes()` が変わらない。
- **局所性**: `type='screen4x3' cy = '6858000'\n cx="9144000"` の綴りで `set_slide_size(12192000, 6858000)` → `<p:sldSz cy = '6858000' cx="12192000" />`。
  変わったのは `type` の削除と `cx` の値だけで、`cy` の綴りと引用符は保たれる。ほかの part は圧縮後のバイトまで同一（既存テスト）。同じサイズは `type` 付きでも no-op。
- **挿入位置**: `p:sldSz` を消した fixture で `sldMasterIdLst, notesMasterIdLst, sldIdLst, sldSz, notesSz` の順に入る。
- **app.xml**: `PresentationFormat` のテキストだけが `Custom` になり、ほかの要素は変わらない（`set_slide_size` は app.xml に触れない）。
- 手元: `tools/heavy.sh` で `cargo test -p ooxml-pptx --all-features`（29 の test result すべて ok）と `cargo clippy -p ooxml-pptx --all-targets --all-features -- -D warnings`（警告なし）。
- 他の open PR との干渉: #688・#691・#692 が `crates/ooxml-pptx/src/lib.rs` の mod 行に、#688・#692 が ADR-0012 の note に触れる。どちらも機械的な衝突で済む。

## Findings
### m1（Minor）: `set_slide_size_inserts_a_missing_element` が `p:sldIdLst` の後ろであることを確かめていない
- 根拠: `crates/ooxml-pptx/tests/slide_size.rs` の検査は「`p:notesSz` より前」と「挿入した要素を消すと元と同じ」だけ。
  `p:sldSz` が `p:sldMasterIdLst` の直後（`p:sldIdLst` の前）に入っても、消せば元と同じになるので両方とも通る。挙動は正しい（上のプローブ）。
- 修正案: `after_text.find("</p:sldIdLst>") < after_text.find("<p:sldSz")` を足す。

### n1（nit）: テンプレートの既定サイズの定数が 2 つある
- 根拠: `slide_size.rs` の `DEFAULT_SLIDE_SIZE` と `slides/notes.rs` の `SLIDE_SIZE` が同じ値。
- 修正案: どちらかを使う。

### n2（nit）: `PresentationFormat` を手書きの `ElementSpec` で書いている
- 根拠: `slide_size.rs` の `enum PresentationFormat`。#688 は app.xml の読み書きを ooxml-core に移す。
- 修正案: 先にマージされた側に合わせて、後から入る側が置き換える（どちらの PR でもよい）。

参考（指摘ではない）: 4:3 では `sldImg` が 16:9 の枠の中で高さを保って縮み、4114800×3086100 になる。PowerPoint の 4:3 既定（5486400×4114800）より小さいが、ADR §1 の「元の枠の中に収める」に従っている。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）

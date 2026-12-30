# PR #891 レビュー（Opus, round 1）

対象: impl/opx-m3-images @ 6dcc5a30655369236a2c1329d02e1707441df6e9

## 結論（先に）
Blocker・Major は見つからなかった。ヘッダー読み取りは既存の `header::read` が通った後にだけ走り、境界はすべて `get`/`take` で守られている。拒否はどれも記録前に起き、byte-identical のテストもある。EMU は upstream の `int(px * 9525)` と一致する。
ただし PR は main と衝突している（`docs/compat/openpyxl.md` の scoreboard）ため CI がまだ走っていない。マージ前に main を取り込み、scoreboard を再生成して CI を全緑にすること。
converged: yes。

## 前ラウンドの解消状況
なし（round 1）。

## 確かめたこと
- **信頼できない入力**: `pixel_size` を呼ぶのは `header::read` が成功した後だけ。PNG は `len >= 33` を確認済みで、オフセット 16/20 も `be32`（`take` が `get` で境界を確認）で読む。GIF は `le16`。JPEG の `jpeg_scan` は既存の走査をそのまま切り出したもので、`rest.get(2..len)?` が `len < 2` と範囲外を `None` にし、その後の `&rest[len..]` は境界内。`bytes[2..]` も `0xff 0xd8` を確認した後に読む。panic やオーバーフローの経路は無い。JFIF の units=0（dpi 0）は `pixels` で 96 に戻るので、正常な JPEG を誤って拒否しない。
- **EMU**: `int(v * 9525)` は upstream の `_check_anchor` → `pixels_to_EMU` と同じ（3.1.5）。float の切り捨ても一致し、テスト `33.5` は `round` への変異で落ちる。
- **拒否は無変更**: `Image::from_bytes` → `resolve` → `append` の順。`Position::new` が `append` の中で extent（`1..=MAX_EMU`）と anchor を確認するので、0 や上限超えは記録されない。Rust のテストは seq とバイトの両方を確認し、Python のテストは `-1`・`"7"`・`True`・anchor が int の場合を確認している。NaN と inf は `0 <= v < 1e12` で `UnsupportedFeatureError` になる。
- **保存形式**: PNG/JPEG/GIF はバイトをそのまま保存する（`_media` の比較）。BMP/WebP/空/壊れた PNG は `UnsupportedFeatureError`。
- **PIL の duck typing**: 層は Pillow を import しない（`ooxml_rs/` 全体を grep）。`fp` が `None` または閉じている場合は拒否する。upstream も `_data()` で `img.fp.seek(0)` を呼ぶので、`fp` の無い画像は upstream でも保存できない。`Image.new()` 由来の画像は `fp` が無いので最後の `unsupported` に落ちる。
- **サイズは add_image 時点で固定**: テストと § 10 の行がある。
- **局所性**: 既存の `BarrierCall::InsertImage` を使い、新しい op は無い。
- **ハーネス**: c104–c108、`dump.py` の画像比較（sha1 まで）、c107/c108 の known-difference、c1 の unsupported から `add_image` を外したこと。いずれも整合している。

## Findings

### m1（Minor）: ADR-0039 の「Structural edits and these features」段落が直っていない
- 根拠: `docs/adr/0039-openpyxl-compatible-api.md` L725 は今も「The native moves … image anchors」と書いている。§ 10 の新しい行が「Supersedes」と書くだけで、段落と矛盾したまま残る。また § 10 の「ADR-0018 moves two-cell anchors only」は不正確。ADR-0018 §3.6.3 は `oneCellAnchor` と `editAs="oneCell"` の移動を設計済みで、移動しないのは実装の注記（L1891「one-cell anchors … keep the existing refusal policy」）による。
- 修正案: L725 の段落に「one-cell の画像 anchor は今のところ拒否（§ 10、c108）」と書き、§ 10 の理由を「ADR-0018 の実装は one-cell anchor をまだ移動しない（§3.6.3 は設計済み）」に直す。

### m2（Minor）: CI に Pillow が入るので、「層は Pillow なしで動く」ことを確かめるテストが無くなる
- 根拠: `requirements-ci.txt` と release-wheel の venv で、層の pytest と同じ環境に Pillow が入る。今の層は PIL を import しないが、将来 import が入っても CI では検出できない。決定 2 を守る仕組みが無い。
- 修正案: サブプロセスで `sys.modules["PIL"] = None` としてから `Image(...)` と `add_image` を実行するテストを 1 つ足す（または `PIL` が `sys.modules` に入らないことを確認する）。

### m3（Minor）: Rust のテストに JPEG の `pixel_size` と上限超えの拒否が無い
- 根拠: `image_pixel_size_ignores_dpi` は PNG/GIF/BMP だけを扱う。JPEG の幅と高さの取り違えは pytest（`_jpeg(30, 20)`）でしか検出できない。`insert_image` で `MAX_EMU` を超える場合の拒否テストも無い（§ 10 では InvalidInputError と明記している）。
- 修正案: Rust のテストに JPEG のケースを 1 件と、`MAX_EMU + 1` の拒否（byte-identical）を足す。

## Open questions への判断

1. **one-cell anchor より上での構造編集の拒否**: M3 としてはこのまま受け入れてよい（拒否は安全で、byte-identical、§ 10 と c108 に記録済み）。ただし m1 の ADR の直しを入れること。
   使い勝手の影響は M3 の画像より広い。Excel が貼った画像は `twoCellAnchor editAs="oneCell"` で、openpyxl が書いたファイルは `oneCellAnchor` なので、ロゴ入りのテンプレートを `load_workbook` して上に行を挿入する場合も今は拒否される。
   ADR-0018 §3.6.3 が移動の規則（`from` はセルの規則に従い、サイズは保つ）を Accepted で決めているので、新しい owner 決定は要らない。ネイティブの follow-up Issue（ADR-0018 の one-cell anchor と `editAs="oneCell"` の移動を実装）を立てて、M3 の完了前に入れることを推奨する。入った後も、upstream は anchor を動かさないので c108 は known-difference のまま残る（向きが変わる）。
   採らない案: 層で twoCellAnchor を書いて移動させる案は、upstream のファイル構造（oneCellAnchor）と違い、挿入時に画像が伸びるので採らない。upstream と同じく anchor を据え置く案は、決定 4（黙った不整合を作らない）に反する。
2. **CI の `pillow==13.0.0`**: 受け入れてよい。決定 2 は層の実行時の依存についての決定で、Pillow は upstream 側のオラクル（`Image()` と、`dump.py` が `ws._images` を読むときの openpyxl のリーダー）にだけ必要になる。`requirements-ci.txt` のコメントに理由があり、`ci.yml` 側も同じ版に揃えている。条件として m2 の「Pillow なし」テストを足すこと。

## 他の PR との干渉
#882（H）、#890（CF）、#892（DV）が同じ `known-differences.toml`、scoreboard（`docs/compat/openpyxl.md`）、ADR-0039 § 10、`_core.py`、`workbook.rs` に触れている。順にマージするたびに scoreboard の再生成が要る。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）。マージの条件は、main を取り込み scoreboard を再生成したうえで CI が全緑になること。

# PR #183 レビュー（Opus, round 3）

対象: impl/xlsx-ej-c4b @ fab2c3f1ea58a7976664de312e36cf07cab24616

## 結論（先に）
M1・M2 とも挙動で直っている。予約項目（`xf` 0・font 0・border 0・fills 0/1）は参照の順序にかかわらず先頭に固定され、
survivor は `main` の追記と同じくテーブルの子の末尾に置かれる。新しい規則を壊しにいった 8 件のプローブ
（一部のテーブルだけ無い Base、空になるテーブル、予約項目に触るノイズ、末尾コメント、`numFmt` の振り直しとの組み合わせ）は、
すべて正しい出力か F/L のバイト一致になった。残るのは、fills の固定の書き換えを守るテストが無いという Minor 1 件だけ。
converged: **yes**

## 前ラウンドの解消状況
- M1（Major）: **解消**。round 2 のプローブ（中身のない `styleSheet`、A1 に bold と赤の塗り、B1 に `set_style_index(0)`、C1 は `s` なし）の出力は次のとおり。
  `cellXfs` は `[既定, bold+fill]`、fonts は `[既定, bold]`、fills は `[none, gray125, 赤]`、`count` は 2/2/3。C1 は `s` なしのまま既定の `xf` 0 に解決する。
  変異で `xf`・font・border の固定を「未出のときだけ」に戻すと、`m1_reserved_pin_*` の 3 テストが落ちる。
- M2（Major）: **解消**。インデントされた Base と `poi/52348.xlsx` で、F/L の `styles.xml` とシートがバイト一致する（`m2_*` の 4 テスト）。
  変異で挿入位置を旧来の `items[base_count-1] + 1` に戻すと、`m2_*` の 4 テストと下のプローブ P7 が落ちる。

## Findings

### m1（Minor）: fills 0/1 の固定の書き換えを守るテストが無い
- 根拠: `compact_styles_inner` の fills の固定を round 2 の形（`fill_seen.insert(pinned)` で未出のときだけ、`f > pinned` の位置に挿入）に戻しても、
  `compact_styles_tests` は全 34 件が通る。`xf` 0 が先頭に固定されて fill 0 を最初に参照するため、`base.fills == 0` では旧コードも同じ結果になる。
  差が出るのは `base.fills == 1` の場合。プローブ（コミットしない）で確かめた:
  1. Base の fills を `<fills count="1"><fill><patternFill patternType="none"/></fill></fills>` にする。
  2. A1 に赤の塗り、続けて B1 に `set_fill(Pattern gray125)` を書く。B1 は再利用で fill 1 を指す。
  3. `compact_styles` を呼ぶ。

  新コードの fills は `[none, gray125, 赤]` で正しい。旧コードは fill_order が `[2, 1]` のまま残り、fill 1 に赤が入る。
  挙動は正しいので Minor とする。
- 修正案: 上のプローブを `m1_reserved_fill1_pin_after_session_fill` のようなテストとして足す。

## 確認したこと（問題なし）
プローブはすべてコミットしていない。
- P3: Base に fonts と borders はあるが fills・`cellXfs`・`cellStyleXfs` が無い場合。
  - A1 に赤、B1 に bold を書くと、fills は `[none, gray125, 赤]`、`cellXfs` は `[既定, 赤, bold]` で、B1 の `fontId` は 1。
  - F（B1 に bold）と L（B1 に赤 → `set_style_index(0)` → bold）は、`styles.xml` もシートもバイト一致する。
- P8: Base の fills が `none` の 1 件だけの場合。`main` が gray125 を 1 番に足し、コンパクト後も `[none, gray125, 赤]`。F/L もバイト一致する。
- P6: 予約項目に触るノイズ。中身のない `styleSheet` で次の 2 つの履歴を比べた。
  - L: B1 に赤・italic・thin border と `numFmt` "y" を書き、`set_style_index(0)` に戻す。続けて A1 に bold と `numFmt` "x" を書く。
  - F2: A1 に bold と `numFmt` "x" を書き、B1 に `set_style_index(0)` を書く。

  両者は `styles.xml` もシートもバイト一致する。`numFmt` は 164 に振り直され、borders は予約の 1 件だけになる。
- P9: テーブルが空になる場合。中身のない `styleSheet` で、A5 に bold を書いてから `delete_rows(4, 1)` を呼ぶ（session dxf の有無の両方）。
  - 出力は F と同じで、セッションが作ったテーブルは残らない。dxf なしなら `<styleSheet/>`、dxf ありなら `dxfs` だけになる。
  - 削除のあと A1 に bold を書いた履歴も、F とバイト一致する。
- P7: 末尾にコメントがあるテーブル（`<!-- tail --></fonts>`、`<!-- tail -->\n</cellXfs>`、`<!--t-->\n</fills>`）。
  survivor はコメントと空白の後ろに置かれ、`main` の追記と同じ位置になる。F/L はバイト一致する。
  末尾が未知の要素のテーブルは `!stable` で、`main` の追記もコンパクト化も行わない（コードで確認。round 2 と同じ）。
- m1 の Base ノードへの戻し（`reset_part`）は、`order` が空のときだけ走る。予約項目の固定は `!order.is_empty()` が条件なので、互いに干渉しない。
- 実行の段階はテーブルの子の数を生きた木から取る。照合はすべて最初の変更より前にあるので、`Err ⇒ 無変更` は保たれる
  （`err_failed_compact_leaves_tree_unchanged` が通る）。
- ほかの open PR: #182 が ADR-0024 に触れる（注記の位置程度の衝突）。`registry/styles.rs` に触れる PR は無い。
- CI: レビュー時点で `test, clippy, codegen --check` はまだ pending。マージ前に緑を確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

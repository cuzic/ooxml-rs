# PR #734 レビュー（Opus, round 1）

対象: perf/xlsx-u3-keep-registries @ a67b23f8f8d7ec2a1daee9701c6a5d1bca11a880（base: perf/xlsx-u2-style-tree #720）

## 結論（先に）
`copy_sheet` が文字列・書式のレジストリを保つ変更は正しい。コピーは `si`/`xf` を足さず、パッケージにある id を
繰り返すだけなので、書式レジストリが新しい activation とずれる経路は見つからなかった（誤った次の id を出す経路なし）。
文字列の `refs` は `removed − added` で、`added` は activation と同じ `shared_in_tree` で数えるため、#733 の定義変更にも追従する。
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）。

## 確認したこと

### 1. 保ったレジストリと新しい activation の一致
- 書式: 次の `xf`・font・fill・border の id は表の `count` から出る（`push_reserved`）。`max_ref` は
  `push` のぶら下がり検査（`m >= count` なら拒否）にしか使わない。書き込みは `max_ref` を上げないが、書き込みが
  付ける `s` は必ず `count` 未満なので、memo の `max_ref` が小さくても拒否の判定は変わらない。コピーが写す `s`/`style`/
  `dxfId`/`numFmtId` はコピー元にすでにあり、activation が見る最大値は変わらない。新しく現れる文字列は新しい名前と、
  書き換えた式・ローカル名だけで、`unless_style_scan_text` がそれを見ている（`max_attr` は needle の後に `=` と引用符を
  要るので、名前の連結で needle が新しくできる経路もない）。`next_numfmt` も同じ理由で変わらない。
- `VERIFY_COPY_KEEP` の書式比較は「コピー前後の新しい activation が完全一致」と「保ったものがコピー前と同一」を
  毎回見る。これで、書き込み後に `max_ref` が memo になった場合でも、コピーが activation の結果を変えていないことは
  示せる。保ったものの正しさは、コピー前の正しさ（既存の C6f の不変条件）から引き継がれる。穴は見つからなかった。
- 文字列: `lookup_dump` は `refs` を含むので、完全比較になっている。`copy_sheet of the formulas` などの strip ありケース
  （3 ポリシー × bare/by-writes。by-writes はコピー元 `Sheet1` にセッション中の `si`/`xf` を足してからコピーする）で検証されている。
- プローブ（コミットしていない）:
  - コピー元を dirty にする: セッション中の文字列、カスタム `numFmt`、塗りを足す → コピー → コピーとコピー元に
    別の `numFmt`・文字列・塗りを書く。Journal と逐次の `check`（oracle）が通り、逐次の出力は
    `STRUCTURAL_DROPS_REGISTRIES`（U3 以前の挙動）とバイト単位で同一。
  - コピー元の `extLst` に `t="s"`、コピー前に `Sheet2` への書き込みでレジストリを有効にする → コピー → 書き込み。
    `VERIFY_COPY_KEEP` は通り、逐次の `refs`（9）は落とした場合と同じ。Journal の保存は `compact_sst_inner` の
    `debug_assert`（7 vs 9）で落ちるが、コピーを入れなくても落ちる（3 vs 4）。これは #721 の既存バグ（#733 が直す）で、U3 の問題ではない。
- 手書き変異: 書き換えた式・ローカル名を `texts` から外す → `a_copy_rewriting_a_scan_name_drops_the_style_registry` が落ちる（killed）。
  PR 本文の 3 変異と合わせて十分。

### 2. #733（#721）との関係
- U3 の `added_shared_refs` は `crate::registry::shared_in_tree(doc)` を呼んでいる。activation の数え方と同じ関数なので、
  いまはどちらも「任意の深さの `c[t="s"]`」で数えている。#733 は `shared_in_tree` と `scan_sheet` を両方
  `sheetData/row/c` に変えるので、U3 のコードを直さなくても `added` は新しい定義に合う。`removed_shared_refs` は
  census のセル（`sheetData` の中）の strip だけを数えるので、定義の影響を受けない。
- 順序について: どちらが先に入っても U3 のコードは変えなくてよい。ただし #720（U2）の `scan_tree` は任意の深さで数えるので、
  #733 の round 1 が求めたとおり、後から入る側が `scan_tree` を `sheetData/row/c` に揃える必要がある（これは U3 ではなく
  #720/#733 の衝突解消の仕事）。揃えないと `VERIFY_TREE_COUNT` が落ちる。U3 が後に入る場合も、この点は変わらない。
- #733 の `shared_cells_outside_rows_are_not_counted` は、コピーの**後で**レジストリを有効にするので、保った `refs` を検査しない。m1 を参照。

### 3. 不変条件
- 出力バイトは変わらない（上のプローブで落とした場合と同一）。拒否は増えない（`keep` は `finish` でだけ効き、それより前の `Err` は
  `self` のレジストリに触らない）。
- 触ったモジュールのテスト（`registry::` `sheet_ops::` `journal::tests::keep` `journal::tests::copy` `journal::tests::read_counts`）:
  197 passed / 0 failed（手元、heavy.sh 経由）。copy のテストは oracle 12（replay）を含む。
- read_counts のピン: Journal `copy` の保存の `style_part` 12 → 6、逐次のコピー直後の書き込み 0 読み込み。
  変異 `STRUCTURAL_DROPS_REGISTRIES` で読み込みが戻ることも確かめている。
- ADR-0031 C2 note は本文と一致している。

### 4. 計測の主張
- U2/U3 を 3 回ずつ交互に測り、負荷平均も書いている。次の string+style 書き込みは 600/566/597 → 167/180/181 ms、
  Journal の save+rebase は 1752/1713/1736 → 1447/1479/1492 ms で、3 組とも同じ向きにそろって大きく差がある。
  「約 0 にはならなかった」ことも書いている。過大ではない。負荷が 7〜12 あるので、絶対値ではなく差として読むこと（本文もそう書いている）。

## Findings

### m1（Minor）: コピー前にレジストリを有効にした状態で、`sheetData` の外に `t="s"` があるコピー元のテストが無い
- 根拠: 上のプローブ。これは #733 の定義変更と U3 の `refs` 更新が交わる、ただ 1 つの場所。いまは正しく動くが、テストで固定されていない。
- 修正案: #733 か U3 のうち後から入る側が、`stray_shared_base` でコピー前に `Sheet2` へ文字列を書き、コピーしてから書く逐次のテストを足す。
  `VERIFY_COPY_KEEP` が保った `refs` と新しい activation を比べる。Journal 版は #733 の後にだけ通る。

### n1（nit）: `copy: save after copy_sheet` の `style_part` が 0 ではなく 6 になる理由がコメントに無い
- 修正案: 残りの 6 回が何の読み込みかを 1 行で書く。

### n2（nit）: テストのときは `VERIFY_COPY_KEEP` がコピーの前に書式を activation する（`fresh_style_dump`）
- 本番には影響しない。activation が styles part を parse してキャッシュするので、テストのときだけ読み込みの経路が少し変わる。
  `measuring()` では切っているので、read_counts のピンには影響しない。記録だけ。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）

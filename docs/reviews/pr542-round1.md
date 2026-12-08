# PR #542 レビュー（Opus, round 1）

対象: perf/xlsx-ej-rebase-metadata @ 83ddbffdcd9def69fc0dda640d20f68a9b1d8b11

## 結論（先に）
converged: yes。`xl/metadata.xml` に依存する派生状態は census の `dynamic` フラグ（と `UnknownCellMetadata` ブロック）だけ、
という主張はコードで確認できた。subset 規則は十分条件になっている（下の根拠）。Reopen と同じ編集を比べたプローブ 8 系列
（計 46 save）はすべて rebase され、出力はバイト一致、白箱比較（例外なし）と oracle 13 の compare も通った。
フォールバック件数と計測は再実行で一致した。

## 前ラウンドの解消状況
初回ラウンド。

## 確認したこと
- **metadata.xml のほかの読み手**: `images/rich.rs`（`vm` → valueMetadata → richData）は呼ばれるたびに pkg から読み、
  キャッシュしない。`dynamic.rs::ensure_block` も書くたびに現在の doc を読む。`journal/project.rs` は `#[cfg(test)]`。
  valueMetadata・richData を書く経路は無い。calc chain、グラフ（`FCell::dynamic` は census のもの）、索引、
  レジストリ、Base counts は metadata を読まない。census の vm セル一覧はシートの `vm` 属性から作る。
- **subset 規則で足りる理由**: 残す slice の各エントリのフラグは `cm ∈ old` で決まる。新しい集合で結果が変わるのは
  `cm ∈ new \ old` のときだけ。ところが old に無い `cm`（範囲外・非 XLDAPR・array 以外の数式・数式の無いセル）は
  scan で `UnknownCellMetadata` になり、`can_rebase` が先に断る（census.rs:658, 679-685）。
  なので old ⊆ new なら、残した slice は出力を scan したものと同じになる。`metadata_blocks_kept` は
  `Package::read_part` を使い、dirty な Parsed part では現在の serialize を読む（core package.rs:381-389）ので、
  「出力が持つ part」を見ている。
- **プローブ**（コミットしない。journal/tests/rebase.rs に一時追加し、Reopen と Rebase で save ごとに出力のバイトを比べ、
  `check_shadow` と `compare` を通した）:
  - dynamic 数式を書く → 行削除で消す → 書き直す → 消す → 書く（oracle / meta の両方）。meta の既存アンカー F2 を
    消して書き直す: rebase 5/5, 5/5, 3/3、fallback 0。
  - 2 シートで cm ブロックを共有（Sheet2 と Sheet1 にそれぞれ書く）、行削除・列挿入・列削除でスピルを動かす、
    シート追加（workbook rels が再描画される）、新シートに書く、アンカーを持つ Sheet1 を削除、その後に書く:
    oracle と meta の両方で 8/8 が rebase。
  - save 後に truncate し、別のシートに書いてから save: Reopen と Rebase の出力が一致し、白箱比較も通った。
  - metadata の変種: (a) fCollapsed="1" のブロック（writer が新しいブロックを追加する）＋未知の名前空間を持つ
    `extLst`、(b) metadataType が XLRICHVALUE, XLDAPR の順、XLRICHVALUE の futureMetadata が先にある、`extLst` 付き。
    どちらも 4/4 が rebase で一致。
- **ガード**: 手で入れた変異「workbook rels の再描画をトリガーから外す」は
  `the_rebase_declines_a_metadata_part_that_drops_a_block_the_census_read` で落ちた。名前付きの 3 変異は
  それぞれのテストで落ちる。断ったときは既存の Reopen 経路に入る（C6c で検証済み）。いまの編集は
  ブロックを追加するだけなので、通常の操作ではこのガードに届かない。防御として妥当。
- **白箱比較**: `state_diff` に比較する項目を 1 つ（`dynamic_cms`）足しただけで、例外は増えていない（#534 の前例どおり）。
- **フォールバックと計測**（release, seed 7, 2,000 件。oracle 13 の件数は `OOXML_J3C_CASES` で指定）: oracle 12 642,
  12 structural 348, oracle 13 557, 13 structural 479。どれも PR 本文と一致し、unvouched の metadata は 0。
  `rebase_cost_dynamic` を 10k 行、2 回: save+rebase 3.21x（reopen 6.28x）、2 セッション目 54.7 us/op、2 回目の save 2.01x。
  本文の値と合う。
- 他の open PR と同じファイルを触るものは無い。

## Findings
### n1（nit）: ADR C6e (b) の根拠が「編集はブロックを追加するだけ」になっている
- 根拠: subset で足りる本当の理由は、残す slice の `cm` がすべて old 集合にあること（old に無いものは
  `UnknownCellMetadata` が rebase を断る）。追加だけという事実は、ガードが通常の操作で発火しないことの説明にすぎない。
- 修正案: (b) にこの一文を足す。

### n2（nit）: `unvouched_count` の doc comment
- 根拠: journal/rebase.rs の "re-rendered `xl/metadata.xml` (or any part whose name contains `needle`)"。この関数は
  `needle` だけで絞り込み、metadata は呼び出し側の引数にすぎない。
- 修正案: 「`needle` を名前に含む part」と書き直す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）

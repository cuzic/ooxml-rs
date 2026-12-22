# PR #673 レビュー（Opus, round 1）

対象: perf/xlsx-sst-activation-from-tree @ 165ce9652569e3cd05a46158bba0499e7b8e9231

## 結論（先に）
木で数えた `t="s"` の数とテキストの走査の数がずれる経路は見つからなかった。`shared_in_tree` と `scan_sheet` は、
SML 名前空間の `c` を解決済みの名前で照合し、接頭辞の無い `t` を同じ規則（`normalized_value` → `trim() == "s"`）で
数える。`mc:AlternateContent` の中も両方が数える。`stage_shared_string_count` の条件が狭まった件は、本番では数も速さも変わらない。
text memo には何も書かない（ADR-0032 §3 を守っている）。read-count のピンを下げた件も妥当。
指摘は Minor 1 件で、#667 m1 のテストがこの PR で効かなくなった。converged: yes。

## 前ラウンドの解消状況
（round 1。#667 m1/m2 の後続として、`census_tree` を共有する点を確かめた。）

## 確認したこと

**1. 木の数とテキストの数（重点 1）**
- 照合の規則: `shared_in_tree` は `node.is(QName(SML_NS, "c"))` と `attr(QName("", "t"))` の `trim() == "s"`。
  `scan_sheet` は `ResolveResult::Bound(SML_NS)` の `c`、`a.key.prefix().is_none()` の `t`、`normalized_value` の `trim() == "s"`。
  属性値の復号が同じことは pr667-round1 の 1 で確かめてある。
- プローブ（コミットしていない。`registry/mod.rs` に一時テストを足し、同じバイトについて `XmlDocument::parse` の
  `shared_in_tree` と `scan_sheet` を比べた。3 つの包み方で試した: 既定名前空間、`x:` 接頭辞の SML、BOM・CRLF・`extLst` の中にも同じ本体を置くもの）。
  試した入力は `t="s"`、`t=" s "`、`t="\ts\r\n"`（リテラル）、`t="&#9;s&#10;"`、`t="s&#xA0;"`、`t="&#x3000;s"`、`t="&#115;"`、
  `t="S"`、`t="str"`、`x:c`、`x:t="s"`、`x14ac:t="s"`、別名前空間の `o:c`、`xmlns="urn:other"` の `c`、単引用符、
  `mc:AlternateContent` の Choice と Fallback の両方にある `c`、`<is><t>s</t></is>`、CDATA・コメント・PI の中の `<c t="s"/>`。
  **すべて一致した**（`t="S"` は両方 0。NBSP と U+3000 は両方 `trim` で落ちて 1）。
- `VERIFY_TREE_COUNT` の比較: `shared_in_tree` の中の比較（`serialize()` の走査）に加えて、`shared_in_part` が `read_part` の走査と比べる。
  clean な `Original` の木では `read_part` が archive の entry を返すので、旧経路が読んだテキストと直接比べている。dirty や detached の木では
  `read_part` が `serialize()` なので、比較は二重になるが害は無い。比較は `Option<u64>` なので、テキストの走査だけが失敗する場合も panic する。比較は十分。
- CI（`test, clippy, codegen --check`）は head で緑。検証を入れた状態で全テストが通っている。

**2. `stage_shared_string_count` の条件（重点 2）**
- 新しくテキストの走査に落ちるのは、`parsed_part` があって `census_tree` が None の木だけ。つまり clean・非 detached で、
  `part_rev == Original(id)` なのに `id != doc.source_id()` の木。`parse_current` は `Original` のときに id を entry に揃え、
  `rebase_after_save` はすべての木の id を書き直す。`stage_part` が非 detached で置くのは、`source()` が原本 entry と同じバイトの
  clean な木だけ（`add.rs` の `detach` の判定）。なので、新しい経路に落ちる木の `read_part` は木の source と同じバイトで、数は同じ。
  そのような木を作るのは、実際には `CloneDropsSourceId` などの変異と `CENSUS_TREE_OFF` だけ。
- Issue の計測では、`stage_shared_string_count` の 58 ms は dirty な Sheet1 の walk だった。dirty の木は今も walk するので、遅くならない。
- clean だが source と食い違う木（pr667 m2 の `restore_cell` の形）では、旧経路は木の数を使っていた。新経路は出力されるテキストの数を使う。
  変わるとすれば、正しい方向に変わる。

**3. ADR-0032 §3（重点 3）**
- `activate_inner` と `sst_counts_with` の `None` 側は、`shared_in_part` の値を `refs` に足すだけ。`wb.text_memo` には何も書かない
  （`activate_with` は memo を `take` して、同じ値を戻すだけ）。memo の鍵（`(ArchiveId, name)` と rev）を作る、読む、消す、どのコードにも触れていない。
- decision (B)（save が count delta を持ち越さない）とも矛盾しない。この PR は次のセッションの activation で木を数えるだけで、save には何も足さない。

**4. read-count のピン（重点 4）**
- `full: save after num` と `full: string` の `sheet_scan`・`sst_sheet` 2 → 0: full rebuild の activation の時点で、再描画した 2 シートは
  rebase 済みの木（`Original(entry)`、`source_id` が一致）か、insert で dirty になった木なので、`census_tree` を通って walk される。
  G1 の「rebase 後の clean な木 == その entry」に頼る点は #667 と同じ。
- `copy` の新しい列: save の `sst_sheet` が 0 になる（copy は clean・detached）。`sheet_scan 2` は styles の `scan_parts` などの残りで、U2 の範囲。
- 変異 Y2（下）で、`full: save after num` と `copy: copy_sheet` のピンが上に動くことを確かめた。ピンはこの変更を固定している。

**5. 手書き変異（PR とは別。コミットしていない）**

| 変異 | 結果 |
| --- | --- |
| Y1: `formula_census` で `Original` の木だけ `census_tree` を呼ばずにテキストを走査する（#667 の rebase 後の walk を元に戻す） | **survived**（`the_census_walks_clean_trees`）。同じ変異を main の `registry/` と組み合わせると `no save walked a rebased tree` で **killed** → m1 |
| Y2: `shared_in_part` を `census_tree(..).filter(\|d\| d.is_dirty())` にする（clean・detached の木と `Original` の木をテキストで数える） | **killed**（`read_counts`: `full: save after num: sheet_scan 0 -> 2`、`copy: copy_sheet: sheet_scan 2 -> 3`） |

**他の open PR との干渉**: #672（journal・canonical・ADR-0031）は触るファイルが ADR-0031 しか重ならず、`git merge-tree` でも衝突しない。
main 837bf7dd とも衝突しない。

## Findings

### m1（Minor）: `census_tree` が sst の activation からも呼ばれるので、#667 m1 のテスト（`saved > 0`）が formula census の後退を検出できなくなった
- 根拠: `census_tree` は呼ばれるたびに `CENSUS_FROM_TREE` と `CENSUS_FROM_ORIGINAL` を増やす（`workbook.rs:1572-1577`）。
  この PR では `activate_inner` と `sst_counts_with` が 1 シートにつき 2 回呼ぶ（read-count の `note` の判定と `shared_in_part`）。
  `the_census_walks_clean_trees` は、Journal の save の間に `CENSUS_FROM_ORIGINAL` が増えたことで「rebase 後の木を census が walk した」と判定する。
  ところが copy の後の save では、R4 の sst activation も rebase 後の木について `census_tree` を呼ぶ。変異 Y1（formula census だけ旧経路に戻す）は、
  main では killed、この PR では survived だった。出力は変わらないので、ほかのテストも落ちない。
- 修正案: カウンタを `formula_census` 側で増やす（`census_tree` からカウンタを外し、`formula_census` の `Some(doc)` の腕で数える）。
  または、sst 用には数えない別の関数を使う。read-count の判定で `census_tree` を 2 回呼ぶ形も、1 回にまとめるとよい
  （`shared_in_part` に「木で数えたか」を返させる）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

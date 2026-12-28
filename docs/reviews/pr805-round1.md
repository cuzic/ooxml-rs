# PR #805 レビュー（Opus, round 1）

対象: test/xlsx-791-floors @ b333e2a9cd6ec637060eb48ce10021d9f5ec6b67

## 結論（先に）
`focused_case_s(None)` は変更前と同じ乱数の流れで、oracle 1 などほかの利用者の生成ケースは変わらない。PR が挙げた変異も
すべて落ちる。ただし、網羅テストは「CI のオラクルを回す本物の生成器（`structural_case_s`・`fault_s`）が X を引く」ことを
守らなくなった。本物の生成器だけで table rename・name op の腕を 0 にしても、fault の生成器が `RangeFeature` を引かなくしても、
網羅テストは 1 本も落ちない。converged: no（Major 2）。

## 前ラウンドの解消状況
round 1 なので前ラウンドは無い。#777 round 2 の m2（決定的シードの floor が乱数の流れに敏感）は、この PR で
「流れの揺れでは割れない」ようにはなった。ただし M1・M2 のとおり、守る対象も一緒に変わった。

## 確認したこと
- (2) 乱数の流れ: `struct_or_sheet_s(None)` の重みは `w(_, n) = n` で変更前の定数と同じ。`structural_case_s` の
  fixture の `prop_oneof!` に `.boxed()` を付けても乱数の使い方は変わらず、`slot` は `None` で 1。`op_s`、`paired_case_s` も
  `None` を渡す。差分を読んだ限り、oracle 1/7/12/13/14 の生成ケースは変更前と同じ。
- 手元で回した網羅テスト（`journal::tests::oracle1` の `the_structural_generator*`、`the_generator_*`、
  `table_display_name_mutant_is_killed_by_generated_cases` の 9 本、`--all-features`）: head で全部通り、件数は PR 本文の表と一致した。
- 変異（コミットしていない）:

| 変異 | 結果 |
| --- | --- |
| B2 の腕からスレッド削除を外す | B2 の到達テストが落ちる |
| B2 で挿入だけ（`insert = Just(true)`） | 同上 |
| Thread fixture の 2 モード分割を外す | 同上 |
| `reachable` から `RangeFeature` を外す | op families が落ちる |
| `struct_or_sheet_s` の表の腕の重み 2→0（焦点も 0 になる） | table renames が落ちる |
| fixture の `Fx::Thread` を `Fx::Group` に置き換える | copies（GUIDs 0）が落ちる |
| **本物の生成器だけで表の腕を 0**（`if focus.is_none() { 0 } else { w(Focus::Table, 2) }`） | **9 本とも通る** |
| **本物の生成器だけで name の腕を 0**（同じ形） | **9 本とも通る** |
| **`fault_s` が step 5（`RangeFeature`）を引かない**（`Just(5u8)` を `Just(4u8)` に） | **op families が通る**（steps 7/7） |

## Findings
### M1（Major）: 網羅テストが本物の生成器の到達を見なくなった
- 根拠: 各テストの doc は「the structural generator draws …」で、ADR-0031 §9 は各 unit に「`structural_case_s` に
  coverage floor」を求めている（C1 の review round 1 で copy の floor を足した経緯も同じ）。この PR の後、floor を数えるのは
  `focused_case_s(Some(_))` だけになった。焦点の重みは本物の重みの 6 倍なので、本物の重みを 0 にする素直な変異は今も落ちる
  （上の表）。一方で、本物の生成器だけで腕が消える・薄まる変更は落ちない。上の表のとおり、本物の生成器から表の腕・name の腕を
  外しても 9 本とも通る。もっと現実的には、`struct_or_sheet_s` に重い腕を足して本物の rename が 1/10 になっても、焦点の
  生成器では 6 倍の重みと 2 倍の slot がそれを打ち消すので気づけない。オラクル（oracle 1/7/12/13/14）が CI で引く件数は
  どこからも見えなくなった。焦点の分岐（`slot`、`Focus::Thread` の fixture）も本物の生成器と別の経路で、ここに入る変更も守られない。
- 修正案: 本物の生成器での最小限の floor を 1 本残す。`structural_case_s()` で 480 件ほどを**生成だけ**して（`drive` しないので
  ミリ秒単位）、各腕の op（構造 op、copy、name、tab colour、table rename と column rename、Thread fixture の B2 の腕）が引かれた件数を
  数え、期待値の 1/3 程度の floor を置く。引かれた件数は数百件なので、無関係な腕の足し引きでは割れない。受理・拒否・GUID などの
  細かい floor は焦点の生成器のままでよい。あわせて ADR-0031 §9 に post-acceptance note（「受理の floor は焦点の生成器で、
  本物の生成器では引かれる件数だけを見る」）を足す。

### M2（Major）: op families は `fault_s` が各 step を引くことを見なくなった
- 根拠: fault の待ち行列に 7 step の fault を最初から入れたので、`steps fired 7` は `fault_s` が何を引くかに関係なく満たされる。
  `fault_s` の step 5 を `Just(4u8)` に変えると、CI のオラクルは `RangeFeature` の fault を一度も注入しなくなるが、op families は
  通る（steps 7/7）。PR の「`reachable` から外す」変異が落ちるのは、注入の経路を見ているからで、生成器は見ていない。
- 修正案: 待ち行列の先頭の fault は残してよい。そのうえで、ループの中で `case.fault` の step（`k`）を集め、7 種がすべて引かれたことを
  `assert` する（引かれた件数は数ケースに 1 件なので、640 件で各 step 数十件になる）。M1 の生成だけのテストに入れてもよい。

### n1（nit）: part-two の view_selection が 7→5
- 根拠: floor は「受理が 1 件以上」で、表の腕（1/7）に重みを回した分、`View` の腕が薄まった。5 件あれば当面割れない。
  PR 本文に記録済みで、ほかの種類はすべて 5 件以上。対応は不要。

## 他の PR との干渉
`oracle1.rs` に触る open PR は #783 だけで、ファイル末尾への追加なので衝突しない。ただし #783 は Journal の挙動（copy の
fullCalcOnLoad）を変えるので、後からマージする側は main を取り込んで CI を回し直す。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 0 / nit 1）

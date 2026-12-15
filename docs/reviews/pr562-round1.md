# PR #562 レビュー（Opus, round 1）

対象: test/xlsx-followups-batch2 @ e59538e9e33e24a4423181703899d87428a533d6

## 結論（先に）
出力が変わるのは #551 m1 の修正だけである。`add_sheet_part` が `stage_shared_string_count` を呼ぶようになった。
`removed_shared_refs == 0` のときは何もしない。part や `count` 属性が無いときも何もしない。
そのため、剥がしが無い add で `sharedStrings.xml` を書き直すことはなく、無い sst を作ることもない。
プローブで次を確かめた: 保存した count が新しい走査の値と一致する。Journal の Rebase と Reopen が同じバイトを書く。
Rebase は 3/3 回とも rebase した。逐次実行と Journal が同じ sst を書く。
Blocker と Major は無い。converged: yes。

## 前ラウンドの解消状況
- #551 r1 m1: 解消。worksheet と chart sheet の両方で直っている。手元で呼び出しを外す変異を入れると、
  新しいテスト（`keep.rs:807`、count 9 ≠ 走査）が落ちる。正しい理由で落ちている。
- #556 r1 m1: 解消。`struct_sheet_ids` と `stable_sheet` の doc は「id が安定するのは move だけ」と書き、実装と合う。
  新しいテスト `by_id.rs` は、delete の後と途中の add の後で、記録が位置になることを固定する。
  書き手と読み手の一致も確かめる。release の journal スイートで通った。
- #555 r2 n1: 解消。master を `$A$1` にした。手元で確かめたところ、`StripDependentCaches` では子 B4（元の B5）の
  `t="s"` が剥がされ、string registry は kept のままだった。KeepStale と Deferred では cache が残る。コメントのとおりで、
  ケースは意味を保っている（ガードが発火しない隣の形）。
- #554 r1 n2: main で解消済み（PR 本文のとおり）。

## プローブ（コミットしない。keep.rs に一時的に追加）
- 3 シートで、3D 参照の `t="s"` 式を S1 に 1 つ、S3 に 2 つ置いた（count=5、走査 5）。add_sheet を位置 0/1/3 に入れた。
  - Strip では count=2 で、走査も 2。
  - 続けて add をもう 1 回した（剥がすものは無い）。count は走査と一致したままだった。
  - KeepStale と Deferred では `sharedStrings.xml` のバイトが入力と同一だった。
- `count` 属性の無い sst で、剥がしのある add をした。属性は作られず、`uniqueCount` もそのままだった。
- Base の count が古い（99）とき、add の後は走査の値（2）になる。`commit` の既存の扱いと同じである。
- 剥がしの無いブック（3D 参照なし）では、3 つの方針すべてで `sharedStrings.xml` のバイトが同一だった。
- 拒否された add（名前の重複）は byte-identical だった。add_chart_sheet で剥がしがあり、その後に delete しても、count は走査と一致した。
- Journal で add、書き込み、add の順に 3 回保存した。Reopen と Rebase の出力は全部同じバイトだった。
  `OUTCOMES` は Rebase で (3, 0) で、fallback の理由は 0 件だった。sst を書き直す保存でも rebase は落ちない。
  逐次実行（Strip）の sst も Journal の 1 回目の保存の sst と一致した（`count="2" uniqueCount="3"`）。
- `check_sst_removed` を移したことは妥当である。shadow は `Deferred` なので、op の時点では剥がさない。
  剥がしは保存時の `finish_calc` で起きる。記録（`sst_cells_removed`）は削除だけを数える。
  そのため、比べるなら `finish_calc` の前でなければならない。テスト専用のコードで、出力には影響しない。

## Findings
### n1（nit）: 新しいテストの Journal 部分は、この修正を通らない
- 根拠: Journal の shadow は `Deferred` で、shadow 上の add は剥がさない（`removed_shared_refs == 0` で即座に戻る）。
  Journal が保存する count は R4（`compact_sst`）が決める。そのため、`adding_a_sheet_lowers_...` の Journal ループは
  この修正が無くても通る。逐次実行の部分は修正を確かめている。Journal 部分は回帰の番として意味がある。
  ただし、Reopen と Rebase のバイト比較は無い（上のプローブでは一致した）。
- 修正案: 任意。Journal ループの 2 つの方針の出力を `==` で比べ、逐次実行の Strip 出力の sst と比べる。

## 実行したもの
- `cargo --offline test --release -p ooxml-xlsx --all-features --lib -- journal::`: 741 passed、0 failed（oracle 12 と 13 を既定の件数で含む。33 ignored）。
- 変異（`add_sheet_part` の新しい呼び出しを外す）: 新しいテストが落ちる。

## CI
レビュー時点で、Rust 1.99 の test/clippy/codegen ジョブは pending、ほかは全部 pass。マージ前に Rust ジョブの緑を確認すること。
同じファイルに触る open PR は #276（ADR-0018 P7d、古い）だけ。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

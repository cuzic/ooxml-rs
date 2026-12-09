# PR #534 レビュー（Opus, round 2）

対象: impl/xlsx-ej-c6c @ 81f6774cf7d3671f4cf6e246850cb6e2e548fd70

範囲: round 1 のレビューコミット 46b38d2f 以降の 2 コミット（ee1742ca, 81f6774c）。main の取り込みは無い。

## 結論（先に）
M1 は (a) の方法で直っている。スタイルレジストリの activate は C7 と `canonicalize_rows_cols` の後に 1 回だけ走り、
`Styles::dump` の例外は消えて、比較は全フィールドを見る厳密なものに戻った。ほかの例外は足されていない。
レジストリを C7 の後で新しいスキャンとずらす変異 7 種は、どれも `style registry` の差として oracle 12/13 で落ちる。
Reopen の出力は旧い順序と同じバイトになる。残るのは m2 のコメント 1 つの理由づけの誤り（Minor）だけ。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`compact_styles_deferred`（R4）→ C5 → C7 → `canonicalize_rows_cols` → `refresh_styles_registry` の順。
  `dump` は `max_ref` をそのまま出す（registry/styles.rs:154-180）。ADR note の "Known equivalence" も削除済み。
  間の C5/C7（canonical.rs）はスタイルレジストリを読まないので、古いレジストリが見られることは無い。
  `compact_styles` は `#[cfg(test)]` の薄いラッパーになり、本番の呼び出しは commit.rs の 1 か所だけ
  （Reopen と Rebase の共通経路。`skip_r4` は test 専用の変異）。
- m1: 解消。`PROF` の `eprintln!` と `Instant` は消えた。
- m2: 3 つの分岐にコメントが入った。2 つは正しいが、`!sheet_replaced` の理由づけが事実と違う（下の m1）。
- n1: 解消。`SavePolicy::Rebase` の doc とテストのコメントは C6c を指す。

## Findings

### m1（Minor）: `!sheet_replaced` のコメントが言う「replaced と生きたグラフが同時に来る run は無い」は誤り
- 根拠: rebase.rs:256-262 は「構造操作は `rebuild_with_empty` でグラフを捨てるので、`replaced` が立ったまま
  グラフが生きている run はここに来ない」と書く。しかしグラフは `edit.rs:658` の `graph()` で遅延して作り直される。
  構造操作の後に値を書くと、`replaced`（detached のシート）、生きたグラフ、空の `disturbed` がそろう。
  プローブ（`rebuild_derived` で 3 条件がそろったら記録）: `journal::tests::rebase`、oracle 12/13 の Rebase 版
  （各 64 ケース）、truncate/restore 系のテストで約 170 回起きた。
  それでも変異は今日は等価と見られる。`rebuild_with_empty` の後の census は文書順の密な id で取り直されており、
  `disturbed` が空なら census はその後変わっていない。rescan も同じ順序と id を作るので、グラフの id はずれない。
  white-box の比較（グラフを census と env から作り直したものと比べる）も round 1 でこの変異を見逃している。
- 修正案: コメントを「構造操作の後の census は文書順で取り直されていて、`disturbed` が空なら rescan と同じ id になる」
  という理由に直す。follow-up でよい。

（残りの 2 つのコメントは確かめた。snapshot.rs:247-251 は、restore の前にそのシートが `disturbed` に入っていない
場合を記録するプローブを入れて、同じテスト群で 0 回だった。restore 自身も、今のエントリを `Census::remove` で
消しており、そこで `disturbed` が立つ。`keep_shared_strings` は round 1 の変異が生き残っており、コメントの説明と
食い違う挙動は見つからなかった。）

## 検証の記録
- **journal と styles のテスト**（PR head、既定の件数、debug、`--all-features`）:
  `cargo test -p ooxml-xlsx --lib -- journal:: registry::styles` で 688 passed、0 failed、25 ignored。
  ここには、Rebase を強制した oracle 12/13（構造操作あり/なし）、`bisimulation_after_a_rebased_save*`、
  `a_rebased_shadow_equals_a_fresh_open_on_every_fixture` が入っている。
- **比較が厳密になったことの確認**: 環境変数で切り替える手書きの変異（コミットしない）。Rebase 版の oracle 12/13 と
  bisim（各 64 ケース）、fixture テスト、`a_rebased_save_is_taken_and_equals_the_reopen` にかけた:

  | 変異（C7 の後のレジストリ） | 結果 |
  |---|---|
  | なし | 7 passed |
  | refresh をしない（R4 前の古いレジストリのまま） | 6 failed |
  | refresh を R4 の直後に戻す（round 1 の順序） | 4 failed（oracle 12/13 と bisim、構造操作あり/なし） |
  | `max_ref[CellXfs]` が無いときに 0 を足す（round 1 の差そのもの） | 4 failed |
  | `dxf_codes` に 1 件足す | 6 failed |
  | `next_numfmt` + 1 | 6 failed |
  | `cellStyleXfs` の count + 1 | 6 failed |
  | `max_ref[CellXfs]` + 1 | 6 failed |

  失敗はどれも `differs from a fresh open: style registry` から始まる。行と列のスタイル、style seed の除去、
  構造操作は、これらのジェネレータの中で生じる（構造操作ありの版も同じく落ちる）。
- **Reopen の出力が変わらないこと**: 58 個の xlsx fixture それぞれで 3 回の session（値、Fill、`StyleIndex(0)`
  で `s="0"` に戻す、`StyleIndex(1)`）を Reopen で保存し、出力のハッシュを、新しい順序と round 1 の順序
  （refresh を R4 の直後に置く変異）で比べた。174 個の save で一致した。delta の本番コードの変更は、この順序の入れ替えと
  `eprintln!` の削除だけなので、Reopen の出力は origin/main と同じ。
- **CI**（81f6774c）: Rust の `test, clippy, codegen --check` はレビュー時点で pending。それ以外
  （libreoffice、Python binding ×2、XLSX package、python-docx/python-pptx/openpyxl の read-back）は pass。
  マージ前に Rust ジョブの緑を確かめること。
- 他の open PR との干渉は round 1 と同じ（#491、#507）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

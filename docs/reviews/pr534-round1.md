# PR #534 レビュー（Opus, round 1）

対象: impl/xlsx-ej-c6c @ 24fc19bc1f5f859a2298f867ce81620dab69601f

## 結論（先に）
rebase の骨組み（core の rebase → 派生状態の再構築、失敗時は reopen、Err ⇒ byte-identical）は正しく、
oracle 12/13 は実際に rebase を通っている（約 88% の save が rebase、残りが fallback）。構造操作・名前変更・
移動・削除・共有式・配列・truncate・chart sheet を挟む 3〜8 回連続の save でも、出力は Reopen と同一で、
white-box の比較も毎回一致した。ただし、保持しているスタイルレジストリが C7 の後で出力のスキャンと一致せず、
white-box 比較のほうを緩めてその差を隠している（M1）。designer の判断どおり、比較を元に戻し、状態のほうを
合わせる必要がある。converged: no。

## 前ラウンドの解消状況
初回ラウンド。C6b からの引き継ぎ（#532 r2 m1: StrictPackage の decline のテスト）は
`a_strict_package_relationship_declines_the_rebase_and_the_reopen_refuses` で入っている（Err、log と Base は
変わらず、再試行で参照バイトが出る）。

## Findings

### M1（Major）: C7 の後、保持したスタイルレジストリが出力のスキャンと一致しない。white-box 比較を緩めて隠している
- 根拠: `compact_styles` はレジストリを R4（step 3）で `Styles::activate` し直すが、その後の C7（step 5,
  `canonicalize_at` → `set_s(None)`）が最後の `s="0"` を消すことがある。このため保持したレジストリには
  `max_ref[CellXfs] = Some(0)` が残り、出力を新しく activate すると None になる。`Styles::dump`
  （registry/styles.rs:155-164）はこの差だけを比較から外しており、ADR note はこれを "Known equivalence"
  と書いている。プローブ: 例外を外す（env で切り替え）と、Rebase 下の oracle 12/13 の 4 本すべてが
  `style registry` の差で落ちる。差を最小化すると `"(CellXfs, 0)"` の有無だけだった。今日の挙動には影響しない
  （`push` の前に必ず `ensure_reserved` が `cellXfs` を 1 件以上にするので、`0 >= count` は起こらない）。
  それでも、保持した派生状態が新しく開いたものと違い、oracle をそれに合わせて弱めている。C6 の行
  （「派生状態は新しく開いたものと等しい」）に反し、`max_ref` を読む将来のコードがあれば黙って壊れる。
  designer の判断（2026-12-07）でもこの緩めは取り除く。
- 修正案（コストの安い順）:
  (a) `compact_styles` での再 activate を C7 の後に移す（save ごとの activate は今と同じ 1 回）。
  (b) activate で `s="0"` を `max_ref` に記録しない（`sheet_max_s.filter(|&m| m > 0)`。index 0 は
  `ensure_reserved` が必ず予約するので、dangling の検査には使われない）。手元で (b) を当て、`dump` の例外を
  外したところ、Rebase 下の oracle 12/13（各 500 ケース、release）、全 fixture、registry/style の
  テストで 160 passed、0 failed。
  C7 の後に activate をもう 1 回足す方法は避ける。`Styles::activate` は全シートを `read_part` して
  スキャンするので、100k 行では save の費用に響く。
  どの方法でも `Styles::dump` の例外と、ADR note の "Known equivalence" の文は削除する。
- 他に緩めた比較が無いかも確認した。共有文字列レジストリは状態全体（`lookup_dump`）、グラフは自分の
  census と env から作り直したものと比べている（census と env は別途一致を確かめているので同値）。
  `style_sensitive`、`parked_strings`、`structural_calc` は rebase がリセットし、新しく開いたほうも未計算なので、
  「両方あるときだけ」「有無だけ」の比較でも抜けは無い。`shared_string_index` は rebase がリセットする。
  緩めているのは M1 の 1 か所だけだった。

### m1（Minor）: 本番コードに計測用の `eprintln!("PROF …")` が残っている
- 根拠: `journal/commit.rs:218`（`PROF counts`）と `:617`（`PROF serialize`）。どちらも `cfg(test)` の外にある。
  今は `Rebase` をテストからしか選べないが、C6d で既定にすると、ライブラリが save のたびに stderr へ書く。
- 修正案: 2 行と `Instant` を消す。

### m2（Minor）: 3 つの防御的な分岐が、手書きの変異で落ちない
- 根拠: 手書きの変異 5 つを、Rebase 下の oracle 12/13（各 128 ケース）と `journal::tests::rebase::*` に
  かけた結果:
  - 落ちた: `Census::remove` の `disturbed.insert` を消す、`edit.rs` の push 経路の `disturbed.insert` を消す。
  - 生き残った: `keep_graph` の `&& !sheet_replaced` を外す、`snapshot.rs` の `disturbed.insert` を消す、
    `keep_shared_strings = true`（sst を作り直しても cache を読み直さない）。

  生き残った 3 つは、今のどの経路でも結果が同じになる変異と見られる。理由: 構造操作は
  `rebuild_with_empty` でグラフを捨てて census を文書順に取り直す。restore の前には、必ずそのシートを
  disturbed にする編集がある。`compact_sst` と `apply` が cache を保守している。
- 修正案: 各分岐に「防御的で、現状は等価」とコメントするか、`replaced` だけが立つケースを 1 つテストする。

### n1（nit）: 古い呼び名が残っている
- `SavePolicy::Rebase` の doc（「C6a: reparse only the parts…」）と、テストのコメント
  （`oracle12_under_rebase`、`finish_live`）が C6a の fallback を指したままになっている。C6c の in-place
  rebase に直す。

## 検証の記録
- **rebase と fallback の回数**（release、各ジェネレータ 500 ケース、`note_outcome` を一時的に計数。出力行の
  混線で数件の誤差あり）:

  | ジェネレータ | rebase | fallback |
  |---|---|---|
  | oracle 12 | 約 895 | 約 191 |
  | oracle 12（構造操作あり） | 約 982 | 約 82 |
  | oracle 13 | 約 1,306 | 約 188 |
  | oracle 13（構造操作あり） | 約 1,376 | 約 127 |

  fault 行（Rebase）は 18 回すべて rebase。黙って fallback しているのではなく、実際に rebase を強制できている。
- **固定プローブ**（出力は Reopen と同一、各 save の後に `workbook_diff` と `compare` を実行。コミットしない）:
  - oracle_workbook の 8 回連続 save（シート追加 → 新シートを参照する式 → 名前変更 → 移動 → 削除 →
    スタイル付与 → `StyleIndex(0)` で戻す → 値）: 8 回とも rebase、差なし。
  - group_workbook（共有式 master の削除、配列の隣、truncate を 2 回）: 6 回とも rebase、差なし。
  - chart sheet の追加: 1 回 fallback（chart part）、その後の 3 回は rebase、差なし。
  - 文字列を書かない session、シートの削除、行の削除 5 通り: rebase 後の `base_sst` と `base_counts` は、
    新しく開いたものと一致した（decision 1 の R4 由来の数え方は正しい）。
- **fallback の条件**: `can_rebase`（block、`bx`、許可外の part）、`same_sheets` の不一致や rebuild の失敗による
  poison → reopen、`sst` の数え直しの失敗 → `None` で reopen。どの場合も shadow は swap で置き換わる。
  rebase 後の fault（`Reopen`/`Swap`）は `recover` → `replay` が Base から作り直す（fault 行で確認）。
  Strict の decline は Err ⇒ byte-identical。
- **変異**: 名前つきテスト 10 本はすべて通る。そのうち 4 系統（disturbed、graph、sst cache、snapshot）は、
  フックではなく本体のコードを書き換えて確かめた（m2 を参照）。
- **計測**（release、runs=1）: 10k は seq 67.8 ms、save だけ 2.20x、reopen 6.40x、rebase 2.32x、追記 32.5 us/op。
  100k は 675.7 ms、1.97x、6.51x、rebase 2.00x、164.7 us/op。PR の表（2.30x / 2.05x、33 / 178 us/op）と
  ノイズの範囲で一致する。
- 他の open PR との干渉: #491（`journal/commit.rs` と `workbook.rs`）と #507（`journal/tests/mod.rs`）が同じファイルを
  触る。どちらかが先に入ったら、main の取り込みで衝突を解消する（Codex）。#516 と #531 は draft で、C6d で閉じる予定。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）

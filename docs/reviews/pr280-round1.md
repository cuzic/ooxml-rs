# PR #280 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j3c @ dbf8c28f3b3c995e9dae233d18157f7d38121749

## 結論（先に）
テストだけの PR で、oracle 13 は ADR-0024 Test oracle 13 の仕様より厳しく比べている。比べているのは、L2 の各ステップの拒否（`Debug` の文字列なので variant とメッセージの両方）、L2 の前後の used range（Stored/Values）、各シートの used range +1 行 +1 列にわたる正規化読み取り、census・`vm`・行インデックス・dependents（位置ごと）、index fingerprint、ワークシートの dirty、そして次の出力（P とバイト）。
J1（save 後も同じ Journal を使い続ける）と J2（出力から新しく開く）は同じ `Step` 列を順に適用しているので、同じ L2 を実行している。
保存後の live 側を手で壊すプローブを 15 種類入れた。将来の C6 のバグとして現実的なもの（census の誤り、ワークシートに残った dirty、範囲内の古い依存辺、`base_sst`/`base_counts` の誤り）はどれも落ちた。見逃したのは、グリッドの外とワークシート以外の part の dirty だけだった。**converged: yes**

## 前ラウンドの解消状況
初回。

## 確認したこと
- フック（`oracle1.rs` の `Step`/`steps_of`/`paired_case_s`、`mod.rs` の `journal_structural` を `pub(super)` に、`normalized.rs` の `Grid`/`first_diff_grid` を `pub(super)` に）は、すべて `journal/mod.rs:30` の `#[cfg(test)] mod tests;` の下にある。製品コードは変わらない。`#[expect(clippy::large_enum_variant)]` もテストコードに付いている。
- proptest 2 本を既定の 256 件で 1 回ずつ実行した（`--all-features`、debug）。どちらも ok で、`bisim` の 6 テストもすべて ok（約 104 s）。出力に出ている `edit.rs:1911` の panic は、L1 の fault 注入（`injected panic`）によるもので、想定どおり。
- 一時的に入れたプローブ（コミットしていない）。`live.save()` の直後に live 側だけを書き換え、`compare` → L2 → `compare` → 次の save を実行した。L1 は `A1=6`、`B3="new"`、`A3==A1+1`。L2 は空と文字列 2 件の 2 通り。

| 書き換え | 結果 |
| --- | --- |
| census の `has_cache` を反転（A3） | 検出（before L2, derived state） |
| census の `volatile` を反転 | 検出（B1 の dependents） |
| `vm_cells` に B2 を追加 | 検出 |
| ワークシートを `force_rerender`（dirty を残す） | 検出（dirty nodes） |
| グラフにグリッド内の依存辺（B3→A3）を追加 | 検出（B3 の dependents） |
| `base_sst.refs += 3`（L2 で文字列） | 検出（bytes） |
| `base_sst.entries += 1` / `base_counts.cell_xfs += 1`（L2 で文字列） | 検出（registry の assert が panic） |
| 上の 3 つを L2 が空で | 見逃し（出力に現れないので、挙動としては同じ） |
| `by_pos` にグリッド外（E9）の古いエントリ | **見逃し**（m2） |
| グリッド外（U21）への依存辺 | **見逃し**（m2） |
| `sharedStrings.xml` / `styles.xml` を `force_rerender` | **見逃し**（m1） |
| sst の `reuse` 表をずらす | A′ では save で registry が作り直されるため、試せなかった |

- 「保存後も dirty フラグは消えているが、span は旧 Base を指したまま」という C6 のバグを考える。clean なノードは旧 source の `src[span]` を写すので、L2 が空でも次の出力は旧 Base 由来のバイトになり、J2 の出力とバイト比較で食い違うはずである。M1/M4 の固定ケースもこの形を突いている。ただし、この変異は core の `clear_dirty` が `pub(crate)` なので作れず、推論にとどまる。

## Findings
### m1（Minor）: dirty の比較がワークシートの part だけ
- 根拠: `bisim.rs:114` は `commit::sheets_dirty` を使っており、これはワークシートの part しか見ない。保存後に `xl/sharedStrings.xml` や `xl/styles.xml` を `force_rerender` しても、L2 が空でも文字列でも oracle は通る。ADR C6 は「Layer 2 が re-render した**各 part** の dirty を消す」と定めていて、R4 はこの 2 つの part を re-render する。この状態は今のケースではバイトに現れないので Minor とした。それでも、C6 の白箱ゲートとしては穴になる。
- 修正案: 読み込み済みのすべての XML part について、dirty の有無を part 名ごとに比べる（`pkg` の part を走査する。あるいは `sheets_dirty` を part 全体に広げたヘルパーを使う）。

### m2（Minor）: 白箱の比較がグリッド内の位置に限られる
- 根拠: `derived_at` はグリッドのセルしか見ない。`__index_fingerprint` は `census.alive()`（`cells`）を数えるが、`by_pos` とグラフは含まない。そのため、グリッド外の古い `by_pos` エントリ（E9→A3 の fid）や、グリッド外を読む古い依存辺は見逃す。生成器の L2 はグリッドの外を触らないので、今の生成範囲では挙動として現れない。しかし C6 が census やグラフを「残して再利用」する実装になったとき、それを白箱で捕まえられない。共有文字列の `reuse` 表のような registry の状態も、L2 で文字列を書いたときのバイトを通してしか見ていない。
- 修正案: `by_pos` のキー集合と `census.cells` の位置の一致、グラフの辺の要約（fid ごとの precedents）、`registries.strings` の有無と `reuse` 表を比較に加える。または、この限界を ADR の J3e note に書く。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

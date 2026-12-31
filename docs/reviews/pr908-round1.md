# PR #908 レビュー（Opus, round 1）

対象: perf/oracle-memory @ cab80aa1e60c0c7ca21be1d3d6365620e1480d2d

## 結論（先に）
間引き自体は oracle 13 を弱めない。`scan_rows` の時点で shadow は settle 済みで、セルの無い位置の
`read_normalized` は定数になる。`derived_at` が見る状態も `whole_state` と index fingerprint が全体で比べている。
ただし、4096 行を超える経路を通るテストが main に 1 本も無く、行の集合を空にする変異が全テストを通る（M1）。
converged: no（M1）。

## 主な問い（プローブで確認）
- **shadow は今の論理状態か**: はい。`compare` は `scan_rows` より前に `extent` → `Journal::used_range` を呼び、
  そこで `settle()` が走る（`crates/ooxml-xlsx/src/journal/extent.rs`）。その後 `scan_rows` まで op は無い。
  broken な Journal では、`read_normalized` がすべての位置で `Err(Broken)` を返すので、密に読む範囲で比べられる。
  journal にはあって shadow にまだ無いセルが入る隙間は無い。
- **片側だけセルが無い位置**: `read_settled` は `snapshot_cell` で、`cells()` と同じ index（`cell_spot`）を引く。
  ノードが無ければ `state_of(None)` は `present:false, s:0, Empty` を返す。数式・表・spill から値を導く経路は無いので、
  セルの無い位置の読みは両側で同じ定数になる。違いが出るのはどちらかの shadow にセルがある行だけで、
  その行は走査の対象に入る。プローブで確認した:
  - A6000 を両側に置き、A5000 を 1 と 2 にした場合: `normalized read (0, row 4999)` で検出した。
  - A5000 を片側だけに置いた場合: 検出した。
  - 行の集合を j2 側からだけ取る変異でも、片側だけのケースは `derived state of 0!A6000` の `Located { row: Some(7) … }`
    で検出した。行の item 番号がずれるため。
- **`derived_at`**: セルの無い位置では、census entry・vm・dependents は `whole_state`（census、by_pos、vm、
  依存グラフの dump）が全体で比べる。`located` は index fingerprint と、後続行の item 番号のずれで捕まる。
  `derived_at` 自体に新しい穴は無い。
- **代案「行ごとに比べて捨てる」の時間**: debug ビルドでは、密な `compare`（読み 2 側と `derived_at`）が
  6001 行 × 2 列で 1.06 s、1 位置あたり約 88 µs かかった。1,048,576 行 × 2 列なら 1 回の `compare` で約 3 分になる。
  1 ケースで 2 回呼ぶので、256 ケースでは現実的でない。メモリは O(cols) にできるが、時間がもたないため採らない。
  PR の間引きが妥当。

## Findings
### M1（Major）: 4096 行を超える経路にテストが無く、行の集合を壊す変異が生き残る
- 根拠: `scan_rows` の `at.extend(ws.cells()…)` を消す変異を入れた（DENSE_ROWS 超では `rows-1` だけを比べる）。
  `journal::bisim::` の既存 14 テストは全部通った（PR 本文のとおり、main の生成器は 4096 行を超えない）。
  次のプローブだけがこの変異を落とした: 両側に A6000=1 を置き、A5000 を 1 と 2 にして `compare` を呼ぶ（変異ありで `Ok(())`）。
  AGENTS.md は「新しいコードには、それを壊す変異を用意し、テストで落ちることを確かめる」と定めている。
- 修正案: 上のプローブを `bisim.rs` の単体テストにする（0.9 s）。A5000 を片側だけに置き、A6000 を共有するケースも足す。

### m1（Minor）: `cells().flatten()` が行単位の `Err` を捨てる
- 根拠: `Worksheet::cells` は「セルの位置が分からない行」を `Err` で返して続ける。`flatten` でその行は走査の対象から外れる。
  片側だけその行が壊れていて、もう片側のその行にセルが無いと、密なら `Err` と `Ok(empty)` で検出できた差を見逃す。
  shadow がそのような行を持つ経路は確認していない。
- 修正案: `ws.row_numbers()`（index の行。セルを開かず、セルの無い行も含む）を使い、`r - 1` を入れる。
  `Err` なら、その sheet を密に走査するか `compare` を `Err` にする。

### n1（nit）: settle 済みであることに暗黙に頼っている
- `scan_rows` が正しいのは、`extent` が先に `settle()` しているからだけ。その旨を 1 行コメントに書くか、
  `with_sheet`（settle してから読む）を使う。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）

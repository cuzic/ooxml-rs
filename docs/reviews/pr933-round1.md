# PR #933 レビュー（Opus, round 1）

対象: fix/xlsx-923-drop-emptied-rows-2 @ d26d7b51

## 結論（先に）
仕様（#923 の `[codex] タスク仕様`、案 (a)）の筋は正しく実装されている。属性の判定、「この操作で空になった行」と「もとから空の行」の区別、Journal との一致（Journal はシャドウ上で同じ `delete_cols` を再生する）、`delete_rows` で変更が要らないという主張は、いずれも確認できた。
ただし、空になった行の判定が子の **要素** しか数えないため、コメント・処理命令・空白でないテキストを子に持つ行も黙って消える。仕様の「`<c>` 以外の子があれば残す」に反するので M1（Major）とする。converged: no。

## 前ラウンドの解消状況
（round 1）

## Findings

### M1（Major）: `<c>` 以外の要素でない子（コメント・PI・空白でないテキスト）を持つ行も消える
- 根拠: `grid.rs` の `emptied_plain_row` は `row.children().iter().filter(|i| i.as_element().is_some()).count() == dropped` で、要素でない子を見ない。プローブ（`delete_cols(0, 1)`、テストと同じ `book` ヘルパー）:
  - `<row r="1"><c r="A1"/><!--keep--></row>` → 行ごと消え、コメントも失われる
  - `<row r="1"><c r="A1"/><?pi data?></row>` → 行ごと消える
  - `<row r="1"><c r="A1"/>txt</row>` → 行ごと消える
  PR 以前は `drop_cells` の経路で `<c>` だけを外し、これらの子は残っていた。仕様は「`<c>` 以外の子（例: `extLst`）があれば、その行はそのまま残す」としている。
  また、空白でないテキストを持つ行を消すのに `deleted_uses` へ何も足していない。`add_container(row)` も `add_removed(row)` も呼ばないので、スタイル登録表を残してよいかの判定（`survives_removal`）がそのテキストを見落とす（#574 m3 と同じ穴）。
- 修正案: 行を消せるのは、子が `<c>` 要素と空白だけのテキストだけのときに限る。つまり `children()` の全項目について「`c` 要素」か「`trim()` が空のテキスト」であることを条件にする。コメント・PI・空白でないテキストのそれぞれについて、行が残ることをテストに足す。そうすれば `deleted_uses` 側の穴も同時に塞がる。

### m1（Minor）: known-differences.toml の項目が無い（Open question への回答）
- 根拠: 仕様は「属性で残った行が stored extent に数えられる差（upstream の extent は `row_dimensions` を無視する）を `known-differences.toml` に upstream の file:line 付きで書く」としている。このファイルは 1 ケース 1 項目で、`expect` に固定値を持つ（ADR-0039 §10）。そのため項目を書くにはコーパスのケースが要る、という作者の説明は正しい。差そのものは ADR-0018 の note に書かれており、挙動は仕様どおり。
- 修正案: 判断としては受け入れられる。ただ、仕様の成果物なので follow-up として扱う。行の高さを設定した行のセルを `delete_cols` で消し、`max_row` / `dimensions` を読むコーパスケースを足し、`harness.py --dump-diffs` で項目を作る（upstream は `worksheet/worksheet.py` の `max_row` / `calculate_dimension`）。この PR に入れても、Issue に分けてもよい。

### n1（nit）: 消した行の前後の空白
- 根拠: `"\n<row r=\"1\">…</row>\n<row r=\"2\">…</row>\n<row r=\"3\">…"` で行 1・2 が空になると、`"\n\n<row r=\"3\">…"` が残る。`delete_rows` の既存の経路（`remove_indices(.., true)`）と同じ扱いなので、直さなくてよい。

## 確認して問題が無かったもの
- 属性: `r`・`spans` は名前空間なしに限る。`dyDescent` は名前空間 URI で判定するので、別の接頭辞（`q:dyDescent`、AC に束縛）なら消える。`x14ac` が別の URI に束縛されていれば残る。`xml:space` があれば残る。いずれもプローブで確認した。名前空間の宣言は行の中にしか効かないので、行と一緒に消してよい。
- 「この操作で空になった」の判定: `drop` が空でないことが条件なので、もとからセルの無い行（`<row r="1"/>`）や、セルが帯の外にしかない行には触れない。どちらもテストがある。
- `delete_rows`: 帯の中の行は行ごと消え、残る行のセルは `band.cell` が `Some` を返すので `drop` に入らない。空になって残る行は生じない。
- 適用の順序: strip → 式 → renumber（消える行の `spans` 書き換えも、消す前の添字で行う）→ `remove`（`drop_cells` の後で `drop_rows`）。添字はずれない。`RowMove.removed_rows` は `Axis::Row` のときだけ作られるので、列の削除で `drop_rows` に入った行は渡らない。
- Journal: `journal/op.rs` の Structural は、シャドウ上で同じ `ws.delete_cols` を呼ぶ。そのため逐次実行と一致する。
- `removed` に入る `row N` を読む利用側: Rust・バインディングのどちらにも、文字列を解析する箇所は見当たらない。
- 行の要素を指す参照: 改ページ（`brk`）・条件付き書式・アウトラインは、行番号か行の属性で持つ。属性を持つ行は残るので影響しない。
- 局所性: `nothing_else_changes` が、消える行以外がバイト単位で変わらないことを押さえている。
- 他の open PR で、`grid.rs`・`test_openpyxl_compat_mr.py`・ADR-0018 に触るものは無い。
- CI はレビュー時点で Rust と Python のジョブが pending だった。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）

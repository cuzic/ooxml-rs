# PR #987 レビュー（Opus, round 1）

対象: perf/xlsx-984-sst-append @ 0d99c5d92ce72a342469eeacef67a0e5978dbb2c

## 結論（先に）
キャッシュした `check_insertable` は健全で、末尾から求めた位置と `insert_at` の組み合わせは、
検査を通った表では旧 `insert` とバイト単位で同じ位置に入る。`Err ⇒ byte-identical` と初回の拒否も保たれる。
Blocker と Major は無い。Minor 1 件（速度の性質を固定するテストが無い）と nit 2 件。converged: yes。

## 前ラウンドの解消状況
round 1 のため、なし。

## 確認したこと（根拠）
- **キャッシュの寿命**: `insertable` は `SharedStrings` を有効にするたびに `false` から始まり、`check_insertable` を通ったときだけ `true` になる。
  登録簿が生き続ける経路を 1 つずつ確認した。
  - `apply` は `si` の追加と count 属性の更新だけを行う。
  - 圧縮（`compact_sst_inner`）は `si` の削除と並べ替えだけを行う。`reset_part` で戻す Base は「検査済みの表から、追加した `si` を除いたもの」なので、順序は正しいまま。
  - 構造操作の `rebuild_keeping_with(keep.strings)` は、`sheet_ops/mod.rs` で `count` 属性だけを書き換える。
  - Journal の park と復元は generation が同じときに限る。generation が同じなら文書も変わっていない。
  - replay は `open_shadow` で登録簿を新しく作り、fast truncate は `restore_cell` だけを行う。
  - 保存後と reopen のときは新しく有効にする。テスト用の `keep_registries` でも `activate` をやり直す。
  - 途中で panic した場合、追加された `si` の並びは正しいまま、workbook は poison される。
  - 公開 API で sst の `XmlDocument` を書き換えられるのは `#[doc(hidden)] ts_pkg_mut` だけ。オラクルでの使い道は sst 以外の part。
  - 拒否された場合、`insertable` は `false` のまま残る（登録簿を忘れる経路と park の経路のどちらも同じ）。
  そのため、登録簿が生きている間に、表が「追加以外の変更」で順序違反になる経路は見つからなかった。
- **位置の一致**: sst のスロットは `si*`、`extLst?` で、ワイルドカードは無い。旧 `insert`（APPEND）の位置は「順位が `si` より大きい最初の子、なければ末尾」。
  `append_index` は末尾から最後の `si` まで遡り、その間で一番前にある上位の子を選ぶ。検査済みの表（`si` がすべて `extLst` より前）では、この 2 つは一致する。
  次の場合も結果は同じになった。
  - 未知の名前空間の子が `extLst` の前後にある場合
  - `extLst` が 2 つある場合
  - `si` が無い場合
  - 空白、コメント、PI が末尾にある場合（要素ではないので、どちらも飛ばす）
  - 自己終了タグの `sst` の場合（`insert_at` も `mark_own_dirty` を呼ぶ）
  `mc:AlternateContent` は初回の検査で拒否されるので、この高速経路には届かない（届いた場合も、`insert_at` は AC を含む親を全体走査する）。
  順序違反の表は初回の検査で拒否される。
- **他の `build_si` 呼び出し元**:
  - `render` は空の表に対して呼ぶ。
  - `share` は `Table::read` の `stable` で `si` 以外の子をすべて拒否する。
  どちらも旧来と同じ挙動になる。
- **層の分け方**: `LensMut::insert_at` と、近い隣だけを見る検査は、core に既にある公開 API（文書化された用途どおり）。core には手を入れていない。
- **手元の実行**:
  - `cargo test -p ooxml-xlsx --all-features --lib append_tests` と `--test sst_append_tail` はすべて通った。
  - 下の m1 の変異を入れた状態で、`--lib`、`--test sst_append_tail`、`--test workbook_writes`（471 + 2 + 11）もすべて通った。
  - CI はレビュー時点で、Rust（test, clippy, codegen）と libreoffice が pending、ほかは緑。
- 同じファイルに触れる open PR は無い。

## Findings
### m1（Minor）: 高速化そのもの（検査を 1 回にすることと `insert_at` を使うこと）を固定するテストが無い
- 根拠: `edit.rs` の `reg.insertable.set(true);` を消し、`build_si` の `insert_at(at)` を `insert()` に戻した変異（main と同じ二乗の挙動）でも、
  `ooxml-xlsx` の lib テスト、`sst_append_tail`、`workbook_writes` がすべて通った。
  `append_tests` は高速経路を `insert` と比べるだけなので、両方が `insert` になっても通る。
  PR 本文の変異 A と B は正しさ側の変異で、速度の退行は検出できない。
- 修正案: test-support のカウンタで `check_insertable` の呼び出し回数を数え、1 回の有効化の中で N 回書いても 1 回になることを assert する。
  あわせて `append_index` が `Some` を返すことを単体テストで確かめる。follow-up でもよい。

### n1（nit）: `plan_registries` が、キャッシュが効いているときにも `self.pkg.xml_part(&reg.part)?` を取得する
- 根拠: `edit.rs:1541` の `doc` は、`!reg.insertable.get()` の分岐の中でしか使われない。
- 修正案: 取得を分岐の中に移す（取得が失敗したときの挙動を変えたくないなら、今のままでもよい）。

### n2（nit）: `append_index` が末尾の要素ごとに `Vec` を確保する
- 根拠: `ranks: Vec<usize>` を末尾の子の数だけ作る。通常は 1〜2 個なので、実害は無い。
- 修正案: 必要なら、`position` と `rposition` で 1 個か複数かを判定する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）

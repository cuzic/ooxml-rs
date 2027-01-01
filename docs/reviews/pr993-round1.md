# PR #993 レビュー（Opus, round 1）

対象: perf/docx-942-batch-notes @ aa0d8ac9ec727793562c4a5f127591f701f1066c

## 結論（先に）
ooxml-docx の `add_notes_at` は健全。拒否は書き込み前（clone 上）に決まり、書き込み段階の拒否（`NoteIdsExhausted` を最後の item で起こす）でも
バイト同一で、index も正しい。id・参照の位置・注記 part・separator は逐次呼び出しと同じバイトになる。
ただし ooxml-docx-wasm の分類器は、ページ区切りか段区切りを持つ run の後ろに参照がある計画を一括処理の経路に回してしまう。
このとき `After` の位置決めが `RunNotTextOnly` で拒否され、main で `Ok` だった計画が `Err` になる（M1）。converged: no。

## 前ラウンドの解消状況
round 1（該当なし）。

## Findings
### M1（Major）: 参照の直前の run がページ区切りか段区切りを持つと、main では成功した計画が拒否される
- 根拠: プローブ（wasm の tests に一時追加し、コミットはしていない）で `build_with(batch=true)` と `build_with(batch=false)`（= main と同じ逐次処理）を比べた。
  inlines が `[run, {"kind":"break","type":"page"}, footnoteRef, run]` のとき、一括処理は `Err(RunNotTextOnly, /sections/0/blocks/0/inlines/2)` を返し、逐次処理は `Ok` を返す。
  `"type":"column"` でも同じで、base がある場合とない場合の両方で再現する。
  原因は次のとおり。`note_batchable` は参照が run の後ろにあれば一括処理に回す。`write_batch_notes` はその参照を `RunPosition::After(run)` で置く。
  core の `prepare_note` は、`After` の対象の run に `check_settable` → `check_text_only` をかけ、`w:br type=page|column` を持つ run を拒否する。
  逐次処理は常に `EndOf` で置くので、この検査を通らない。
  docx-js でいえば `[TextRun, PageBreak, FootnoteReferenceRun, TextRun]` がこの形になる。
  line 区切り・tab・区切りだけの run の後ろ・段落末尾の参照は、同じバイトになることを確かめた。
- 修正案: `note_batchable` で、段落の途中にある参照の直前の run が `RunPiece::Break(Page|Column)` を持つときは逐次処理に回す
  （より広く「`check_text_only` を通らない run」で判定してもよい）。
  `notes_batch_matches_one_by_one` の形に `["r", "pagebreak", "#", "r"]` と column 区切りを加える。

### m1（Minor）: 同じ run への `After` の重複検査が O(N²)
- 根拠: `write_notes_batch` の `jobs.iter().any(|j| j.para == job.para && j.after == job.after)` は、`After` の item ごとにそれまでの全 job をなめる。
  wasm の一括処理では段落の途中の参照がすべて `After` になるので、10,000 注記では約 5×10⁷ 回比べる。
  ADR にある残りの二乗項（`check_path`）より小さいが、ADR には書かれていない。
- 修正案: `HashSet<(ParaRef, usize)>` で検査するか、ADR の note にこの項を書き足す。

### nit
- 複数の拒否があるとき、一括処理は逐次処理と違う拒否を返すことがある。これは ADR-0038 の note に書かれているが、JS 側の `docxjs.d.ts` には書かれていない。
  JS 側は最初の拒否を返すとは約束していないので、問題はない。

## 確認したこと（問題なし）
- 書き込み段階の拒否: 既存の参照 id を 2147483646 にし、4 item の一括処理（足注と文末脚注の混在、part なし）で 3 番目か 4 番目の item を `NoteIdsExhausted` にした。
  `index` は 2 と 3 で正しく、`to_bytes` は入力と同一だった。
  styles・settings・注記 part・rels は、`pkg.apply(plan)` より前は clone だけに書かれる。
- 参照の置き方: `(para, Reverse(after))` で並べ、`EndOf` は安定ソートで item 順のまま最後に置く。
  逐次処理で `EndOf` を先に置いた場合も同じ並びになる（段落末尾の run の後ろに `After` で挿入する場合も同じ）。
- `make_note` の `next`: 最初の 1 件だけを schema 位置に挿入し、以降はその直後に置く。逐次処理の `insert_with_ns` も直前に入れた注記の直後に置くので、同じになる。
- 本文以外の story は `prepare_note` が拒否するので、`target` を常に MAIN にしてよい。
- wasm: tab が先頭にある段落、line 区切りだけの run の後ろの参照、段落末尾のページ区切り、base に既存の注記がある場合は、同じバイトになった。
  run の `InvalidXmlChar` は、どちらの経路でも同じ path で拒否された（plan の段階で拒否されるため）。
- 性能の主張と、残りの二乗項（`check_path`）の記述は妥当（長い計測は回していない）。
- PR #991 との干渉: `git merge-tree` は衝突なし。
- 手元で回したもの: `cargo test -p ooxml-docx -p ooxml-docx-wasm --lib`（batch / notes で絞った）が通過。CI は、レビュー時点で docx の Node・harness・python-docx が緑、Rust と python は実行中。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）

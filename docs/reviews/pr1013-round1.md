# PR #1013 レビュー（Opus, round 1）

対象: perf/docx-997-note-path-check @ a5cd1ae4d393b996ba3a29c86444fb44dc44312d

## 結論（先に）
キャッシュは `prepare_note`（`&self`、文書を変えない）の間だけ有効で、書き込みは `prepared?` の後に始まる。キーは
(story, 経路の接頭辞) で、同じ文書の上では接頭辞が 1 つのノードを指すので、判定・最初のエラー・item index・バイトは
`check_path` と同じになる。入れ子の形を足したプローブでも一致した。Blocker と Major はない。
指摘はテストの穴（キャッシュを消す処理が無くても既存テストがすべて通る）、panic 時の後始末、ADR の数値の食い違いの 3 つで、
いずれも Minor。converged: yes。

## 前ラウンドの解消状況
初回のため無し。

## 確認したこと（問題なし）
- **古い判定を使わないか**: `write_notes_batch` は `Some(Default)` → prepare の closure → `None` → `prepared?` の順で、
  Ok と Err のどちらでも後始末される。`prepare_note` は `&self` で、`&mut self` の書き込み（source の clone、id の走査、
  再 index）はすべて後始末の後に行う。`add_notes_at(&mut self)` なので、別スレッドが同じ時にキャッシュを読むこともない。
  キャッシュは 1 つのバッチの中で変更されていない木だけを見るので、前の item が後の item の index をずらすことはない。
  次のバッチは最初に `Some(Default)` で作り直す。
- **同じ判定になるか**: `first_context(node)` は `check_nodes(once(node).chain(property_revisions(node)))` と同じ項目を同じ
  順に調べ、`check_path_cached` は根から順に同じ順で判定するので、最初に見つかる文脈も同じになる。
  キャッシュが当たっても木の降下（`children()[item]`）は毎回行う。
  プローブ（コミットしていない。notes.rs の一時テスト）で次の形を試した: 表 > セル > 入れ子の表 > sdt > 段落、
  `trPr/w:del` の行の中の sdt > 表 > 段落、段落記号の `rPrChange`、`moveFromRangeStart/End`、複数の段落にまたがる
  複合フィールド、run の `rPrChange`。EndOf と After のどちらでも、(a) 成功した item をすべて逆順に並べ、最後に各段落の
  item を足したバッチの拒否が、単独で呼んだときと同じ item index とエラーになり、Err のときはバイトが同一、
  (b) 成功した item のバッチと 1 つずつ呼んだ結果がバイト単位で同一、(c) バッチの後は `path_cache` が `None`。
  どれも合った。
- **story**: キーに story が入る。本文以外の story は `check_structure_neighbour` の後で `UnsupportedContext` で止まるので、
  キャッシュが story をまたいで使われることはない。
- **Mutex**: ロックは `check_path_at` の中だけで取り、その中から `check_path_at` を呼び直すことはないので、デッドロックは起きない。
  `Document` は元々 `Clone` でなく、`Send + Sync` のまま。wasm は panic=abort、Python 束縛に note の API は無い。
- **変異**: `first_context` から `property_revisions` を外すと、`cached_path_check_matches_the_plain_check` と
  `batch_path_check_is_linear` が落ちる（PR 本文の 2 つの変異に加えて確認）。
- 手元: `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features -- --test-threads=2` は全部成功。
  CI はレビュー時点で docx 系（harness、Node、python-docx、Python ubuntu）が成功し、Rust・libreoffice・Python windows は実行中。
- 他の open PR: #1011 も ADR-0038 に触るが、別の節（1448 行付近）なので衝突しない。

## Findings
### m1（Minor）: キャッシュを消す処理を、どのテストも確かめていない
- 根拠: `write_notes_batch` の `*self.path_cache.lock()... = None;` を消す変異を入れても、`cargo test -p ooxml-docx --all-features`
  は、レビュー用に足したプローブ（`path_cache.is_none()` を直接確かめるもの）以外すべて通る。消さないままだと、バッチの後に
  `check_structure_neighbour`／`check_settable` を使うほかの編集 API が古い判定を読む。その後の編集で段落がリビジョンの中に
  入っても `Ok` になってしまう。いまのコードは正しいが、その安全を支える 1 行にテストが無い（AGENTS の「新しいコードを壊す変異」）。
- 修正案: バッチ（Ok と Err の両方）の後に `path_cache` が `None` であることを確かめるテストを足す。例えば、バッチで note を付けた後に
  前の段落を追跡付きで挿入するなどして経路をずらし、その位置への `add_footnote` が単独で呼んだときと同じ拒否になることを確かめる。

### m2（Minor）: `prepare_note` の途中の panic でキャッシュが残る（catch_unwind する Rust の呼び出し側だけ）
- 根拠: 後始末が closure の戻り値の後にあり、unwind 中は実行されない。`check_path_cached` の中（ロックを持っている間）で
  panic すると Mutex が poison され、以後の `lock().expect("path cache")` は、その `Document` の構造チェックのたびに panic する。
  ほかの場所の panic ではキャッシュが `Some` のまま残り、m1 と同じ古い判定になる。wasm（abort）と Python（note の API が無い）では
  起きず、panic の経路も `expect("indexed element")` のように index が壊れたときだけなので、Minor とする。
- 修正案: `Drop` で `None` にするガードにし、`lock()` を `unwrap_or_else(PoisonError::into_inner)` にする。または、この 2 か所
  （`check_paragraph_mark`、`check_run_revision`）だけにキャッシュを引数で渡し、Mutex をやめる（任意）。

### m3（Minor）: ADR-0038 の数値が #997 の計測と合わない
- 根拠: ADR-0038 の note は「10,000 notes 2.8 s after」（#993、Rust `build` 全体の計測）のままで、その直後に「Linear since #997」と
  続き、新しい数値は「in its PR」とだけ書いている。この PR の計測では main の 10,000 notes が 0.58 s（`add_notes` だけ）で、
  同じ「after」の数値が 5 倍違って見える。計測の範囲が違うことが書かれていない。
- 修正案: #997 の数値（`add_notes` のみ、10,000 notes で main 0.58 s、PR 0.24 s、1,600→10,000 で 6.9 倍）と、#993 の 2.8 s は
  `build` 全体の時間であることを 1 文で書く。

### n1（nit）: `para_location` の doc コメントが `check_path_at` に付いている
- 根拠: structure.rs 755–757 行。新しい関数を既存の `/// The item index of a paragraph…` と `para_location` の間に入れたので、
  2 つの doc コメントが `check_path_at` にまとめて付き、`para_location` には doc コメントが無くなった。
- 修正案: `check_path_at` を、既存の doc コメントより前に移す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）

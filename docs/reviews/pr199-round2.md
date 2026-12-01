# PR #199 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j1c1 @ f7cc1378fde8048b967233157836ecd0d192070d

範囲: round 1（71c398f8）以降の差分と、origin/main（PR #182、PR #198 J1a）を取り込んだマージ f7cc1378 の手での衝突解消（`git show --remerge-diff`）。

## 結論（先に）
converged: yes。衝突の解き方はどれも両側を残しており、J1c1 の workbook-scoped 判定は J1a の `accept_inner` に正しく移っている。
バリア op を J1a の `Tracked`（`base_p`, `content_seq`, `style_seqs`）に載せた変更をプローブで確かめた。merge_clearing で消した数式入力の
従属セルの strip と `fullCalcOnLoad` は sequential と一致し、`save()` の出力は P で sequential と等しい。m1/m2 は直っており、
どちらのテストも手書きの変異で落ちる。

## 前ラウンドの解消状況
- m1（範囲外シートの `add_differential_format` で panic）: 解消。`op_of` は workbook-scoped な呼び出しのときシートを引かない。
  修正を戻す変異（早期 return を無効化）で `add_dxf_with_an_out_of_range_sheet_matches_sequential` が `mod.rs:1020` の panic で落ちる。
- m2（生成した列の replay 確認が無い）: 解消。`the_generator_hits_every_op_family_and_some_refusals` が生成した列ごとに `rebuild()` し、
  shadow のバイト列を比べる。replay が最後のバリア op を飛ばす変異で "replay changed the shadow" になって落ちる。
- n1: 対応済みとみなす（挙動の変更なし）。
- PR #182 を待っていた回避策（生成器の `StyleIndex(0)` 置き換えと `#[ignore]`）は外され、`fixed_known_s_less_…` は ignore なしで通る。

## 確認したこと
- **remerge-diff**: `Journal` の struct と `open()` には `barrier_mutant` と `save_fault`/`mutant` の両方が残っている。`tests/mod.rs` には
  `mod barrier` と `mod commit` の両方がある。`accept()` の R3 (c) の `style_sensitive` は `OpKind::Cell` だけで計算するので、
  シート番号が範囲外の AddDxf がシートを引くことはない。
- **proptest-regressions**: 両方の親（a9b5a9d0 と 233449f3）にある `cc` 行はすべてマージ後のファイルにある（全ファイルを機械的に照合した）。
  `poi.txt` に 1 行増えている（コミットメッセージにある flaky seed）。
- **J1a の save とバリア op**（プローブ。コミットしていない）: oracle と group の fixture に対して、merge_clearing（A1:A2、A1:A3、
  キー付き書き込みの後、数式セルを消す場合、shared group の入力 A2:A3、C1:E1）、テキスト付きのハイパーリンク（値セル、数式セル）、
  バリア＋キー付き書き込み＋add_dxf を混ぜた列を流した。どの場合も `first_diff(project(save), project(sequential))` は `None` で、
  C2/H1/D2/E2/G2/B4 などの strip と `fullCalcOnLoad` は sequential と同じだった。シート XML の差は C7 の
  `<c r="A2"/>` と `<c r="A2"></c>` の違いだけ。save の後に開き直して続けたセッションも P で一致した。
- merge_clearing → unmerge → 元の値を書き戻す場合、Journal は C2 のキャッシュを残し、sequential は strip する。これはキー付き書き込みだけの
  `num A2 5 → num A2 2` でも同じで、J1a の「Base に戻したら seed を落とす」という設計どおり（P では等しい）。J1c1 に固有の問題ではない。
- バリアのターゲットは `style_seqs` を持たない。ハイパーリンクを含めどのバリア呼び出しもセルの `s` を変えないので、これで正しい。

## 検証
- 手元: `cargo test --workspace --all-features`（113 個の test result がすべて ok）、clippy `-D warnings`、`codegen --check` が通った。CI は f7cc1378 で全緑。

## Findings
### n1（nit）: J1b（#206）が同じ journal テストに触る
- 根拠: #206 は `journal/tests/oracle1.rs` の save 側の述語を変える。このマージで oracle1 の生成器と regressions ファイルが変わった。
- 修正案: どちらか後からマージするほうで、`oracle1.txt` の `cc` 行が全部残っていることを確かめる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

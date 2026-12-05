# PR #515 レビュー（Opus, round 1）

対象: fix/xlsx-464-spill-stale-cache @ 074d762271e8278bf9b20f1e2a354dde721ee410

## 結論（先に）
「hand-off の新しい master は style の種ではない」はコードで裏づけられる。hand-off は `f` の `ref` と本文だけを書き換え（`edit.rs` の apply (iv)）、`s` もセルの有無も変えない。名前の付かない target は hand-off の master だけである（`report_master` が唯一の `named: false`。barrier の target はすべて `named: true` で `style_sensitive: false`）。したがって、この変更で落ちる種は「その呼び出しが style を変えていないセル」の分だけで、strip が足りなくなる経路は見つからなかった。converged: yes。

## 前ラウンドの解消状況
初回。

## 検証
- **ADR との対応**: §7.1 R3 の種は「content-changed のセル」と「style-sensitive のときの style-only changed のセル」。C3a note (c) は style の種を append 時の感度で絞り、round 5 の契約修正で、style 書き込みの seq が `style_seeds` に入る。ADR には「hand-off の master は style の種ではない」という明文がないが、hand-off は style write ではないので、(c) の「style 書き込みだけが種になる」から導ける（m1）。
- **hand-off が master の解決後 style を変えるか**: 変えない。新しい master は `f` を持つ既存の `c` なので（`plan_handoff` は `f` が無ければ `Malformed`）、セルを作らず、行や列の既定 style も当たらない。同じ呼び出しで名前の付いたセルと hand-off の master が重なれば、`report` は named として 1 回だけ報告するので、種は残る。
- **`style_seqs.last()` の意味の変化**: `calc_inputs_before` と構造操作の carry は `last()` を読む。修正前は、hand-off の seq が master の最後の style seq になっていた。いまは、その前の名前付き書き込みの seq になる。間に供給された session キャッシュは残るが、逐次側もその hand-off では strip しない。つまり変化は、過剰な strip を減らす方向だけである。
- **Journal 側で古い `<v>` を作るプローブ**（コミットしない）: SEQUENCE で style-sensitive にしたあと、C2 への sensitive な style（Font/Fill/NumFmt/Index/Named/Format）を hand-off（TwoHalf k=0..3）の前後に置いた。C2 の revert、E3 への書き込み、C2 に数式を置いてからの style の各組み合わせ、計 144 ケースを試した。さらに、Group/Sensitive fixture 上で Style・TwoHalf・SEQUENCE・Content・Write・Bait・SheetOp を混ぜた小さな proptest を 3,000 ケース回した。どれも `finish_live`（保存 = replay、両側の述語）を通った。truncate と epoch の分岐（`truncate.rs` は `style_seqs.clear()` のあと write_back で積み直す。carry は `last()`）は、同じ write_back を通るので別経路は無い。
- **変異**: `style_written && named` を `style_written` に戻すと、固定ケースと、コミットした seed による `oracle1_with_chart_sheets` が落ちる（全 feature と既定 feature の両方。`OOXML_J2B_CASES=1` なので seed だけが走る）。Pair から `!id_handed_off` を外すと、どちらも `[cache/deps]` で落ちる。固定ケースは issue #464 の shrink と同じ 9 op である。コミットした seed は失敗を再現するので、正しい seed である。
- **oracle 1**: `journal::tests::oracle1` 全体（proptest は既定の件数）は release・全 feature で 34 passed / 3 ignored。
- **PR #513（impl/xlsx-ej-j3e-c @ 5ecfa995）との干渉**: 使い捨てのブランチでマージすると、衝突なしで入る。マージ後の `cargo test -p ooxml-xlsx --lib --all-features --release -- journal` は 580 passed / 23 ignored。ただし文面が食い違う（m1）。

## Findings
### m1（Minor）: #513 の ADR 文面が #464 を「逐次側の古いキャッシュ」「open」「seed 未コミット」と書き、この PR の結論と食い違う。R3 の注記も無い
- 根拠: マージ後の `docs/adr/0024-xlsx-edit-journal.md` の J3e-c の段落。「The seed is not committed … until #464 is fixed」と「(e) … #464 (the sequential workbook keeps a stale cache …; open) … C6 may proceed once #464 is judged separate from it」の 2 か所。この PR の結論では、原因は逐次側ではなく、oracle 1 の記録と Journal の R2 の過大な種である。「hand-off の新しい master は style の種ではない」は PR 本文にしか書かれていない（AGENTS.md の記録義務は、PR 本文への記載で満たしている）。
- 修正案: 後からマージされる側（たぶん #513）で、#464 の記述を「原因は oracle と R2 の過大な種、#515 で修正、seed はコミット済み」に直す。R3 の種の段落か C3a (c) に「hand-off の新しい master（名前の付かない target）は style の種ではない（#464）」と post-acceptance note を足す。

### n1（nit）: コメントと型の説明が古い
- `Planned` の doc（`journal/tests/mod.rs` の `type Planned` の上）は 2 要素のままで、3 つ目の集合（hand-off の master）を説明していない。
- `write_back` の先頭に置いたコメントは、3 か所の `&& named` から離れている。
- `net_style.extend(...)` の 1 行が長い（rustfmt 外。CI に fmt は無い）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

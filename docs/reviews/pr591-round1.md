# PR #591 レビュー（Opus, round 1）

対象: fix/xlsx-journal-fullcalc-sequence @ f93fd64d

## 結論（先に）
#585 はオラクル 1 の述語の誤りで、Journal 本体は ADR どおり。逐次側（fresh open）も Journal 側も、種の出力は
`fullCalcOnLoad="1"` で `C2` の `<v>` を落としていて、両者は一致している。食い違っていたのは述語の期待だけだった。
新しい述語は Journal の実装（`edit.rs` `calc_strip_deps` の `others`）と ADR の J1a note / C3a (b) の文言に一致し、
旧述語が捕まえていた誤りを見逃す方向の緩みは無い。Blocker と Major は無い。converged: yes。

## 前ラウンド（PR #583 round 1）の解消状況
- m1: 解消。新しい固定ケース `a_carried_cell_restored_by_a_sensitive_style_write_keeps_its_seed` は、
  `write_back` の carried 分岐の `t.style_seqs.push(seq)`（journal/mod.rs:1582）を消す変異 MA で落ちる
  （`Journal side: [cache/deps] cache: Sheet1!C1 keeps a <v> but Sheet1!A1 changed in content`）。ほかの spill 4 件は通る。手元で確かめた。
- n1: 解消。`calc_inputs` の doc に carried mark の例外が書かれた。

## 確認したこと

### 1. 述語の変更は緩めていない
- Journal 側のフラグ節は、旧が `deps_all ∖ changed ≠ ∅`、新が `deps_all ∖ content_changed ≠ ∅`。
  `deps_all` は同じ集合（どちらも `changed` = 内容変化 ∪ sensitive な style 種の依存先）で、`content_changed ⊆ changed`。
  したがって新しい期待値は旧の期待値以上（旧が true なら新も true）。フラグ節は if and only if なので、
  - 旧で通り新で落ちる: 出力のフラグが false で、`changed` の外には依存先が無いが、style だけ変わったセル（`style_seed`）が依存先にある。
    例: #585 の種で `C2` を落としながらフラグを立てない出力。`<v>` を落としたのに Excel が再計算しない誤りで、新述語が正しく落とす。
    sensitive な style 種 `W` の依存先が別の style 種 `X` の場合（`X` が無キャッシュでも）も同じで、R3 の strip set に `X` が入るので立つのが正しい。
  - 旧で落ち新で通る: 出力のフラグが true で、依存先がすべて `changed` の中にあり、うち少なくとも 1 つが style だけ変わったセル。
    R3（§7.1 の「strip set has a cell」、C3a (b) の「dependents beyond the written cells」、R3 contract fix の「`written` は content-written だけ」）
    はこのとき立てる。逐次側も、その依存先を style 書き込みでしか触っていない（style だけの書き込みは written にしない、J1b (a)）ので立てる。
    よって旧述語はこの場合に誤った false を要求していた。
- 実装との一致: `edit.rs` L1546 `others = deps.cells.iter().any(|k| !written_keys.contains(k))`、`written_keys` は内容の種の seq の鍵だけ
  （style 種は入らない）。新述語の `content_changed`（`content_differs` ∪ carried content mark）はこの `written_keys` に対応する。
- 依存先をたどる起点（`changed`）は変わっていないので、`cache/deps`（`<v>` が残ってはいけない）節の強さは変わらない。
- 「Journal のフラグ ⇒ 逐次のフラグ」（tests/mod.rs:1045）も従来どおり効いている。

### 2. 種のトレース（一時プローブ、コミットしていない）
`Fx::Oracle("A1:C5")` の Base は `A2=2`、`C2=SUM(A1:A3)`（`<v>6</v>`）、`calcPr` にフラグ無し。
Reopen・Rebase の両方で、逐次と Journal の出力はどちらも:
- `calcPr fullCalcOnLoad="1"`
- `A2` は空（ClearValue）、`C2` は `s="4"`（Font）、`<f>SUM(A1:A3)</f>` だけで `<v>` が無い
- `C1` は `SEQUENCE(3)` の配列式で `<v>` 無し

`C2` は内容を書かれておらず、入力 `A2` の内容が変わったので strip され（R3、review round 7 B1: style だけ変わったセルも他の依存先と同じく落とす）、
フラグが立つ。Base に無かった `<v>` の欠落をフラグ無しで出すと Excel は `C2` を再計算しないので、立つのが正しい。
旧述語は `C2` を `changed`（style 種）に数えて「書いたセル」扱いにし、false を要求していた。作者の説明どおり。

### 3. その他
- ライブラリのコードの変更は `commit.rs` の doc コメントだけ。新しい `Err`・拒否は無く、`Instant::now` / `SystemTime::now` も無い。
- 他の open PR で `journal/tests/predicates.rs`・`oracle1/spill.rs`・`commit.rs`・`oracle1.txt` に触るものは無い。

## 手元で回したもの（`--all-features`、`CARGO_BUILD_JOBS=8`、`tools/heavy.sh` 経由、debug ビルド）
- `journal::tests::oracle1::spill`: 全部通る。変異 MA で新しい固定ケースだけ落ちる（上記）。
- `OOXML_J0_CASES=500 OOXML_J2B_CASES=500 OOXML_J3C_CASES=500` で `journal::tests::oracle1` と `journal::tests::bisim`（oracle 1/12/13 系）: 63 passed、0 failed、3 ignored（20k）。

## Findings
### n1（nit）: `p_cache` の `deps_all` のコメントと違反メッセージが「内容の変化」と言い続けている
- 根拠: predicates.rs の「the dependents (transitively) of the net content-changed cells」は、実際には `changed`（style 種を含む）の依存先。
  違反メッセージ `… changed in content` も、style 種が起点のときに出る（変異 MA での `Sheet1!A1 changed in content` は style だけの変化）。
  この PR で `content_changed` と `changed` を分けたので、読み違えやすくなった。
- 修正案: コメントを「the net content-changed cells and the sensitive style-only ones」に、メッセージを `changed` に直す（任意）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

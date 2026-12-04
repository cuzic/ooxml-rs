# PR #425 レビュー（Opus, round 2）

対象: docs/merge-pr-test-only-exception @ 86083f784418a834c737b638e6d371580603ef29

## 結論（先に）
round 1 の 5 件はすべて挙動で解消を確かめた。1 本目は補集合方式になり、逆依存の crate も `$P` の外も拾う。
`--no-renames`、`B=$(git merge-base …)`、`${SHA:?}` も効いている。新しい指摘は、手順 2 の本則（「同じ crate や生成物」）が
例外の新しい文言と範囲で食い違う Minor 1 件と nit 2 件で、どれも危険側に新しく倒すものではない。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`c77b0130..99d78844` で `crates/ooxml-docx/src/insert_field.rs` を拾い、例外にならない。`c896e8ec..a17ba1b2`（現在の origin/main）でも `bindings/python/src/errors.rs`、`codegen/`、core・docx・pptx の `src` などを拾う。
- m1: 解消。使い捨て repo で main が `c/src/edit.rs` を `c/tests/edit.rs` に移すと 1 本目に `c/src/edit.rs` が出る。main が PR の触った `c/src/lib.rs` を `c/src/core.rs` に移すと、`comm` に `c/src/lib.rs` が出る（`--no-renames` なしでは空、`merge-tree` は「衝突なし」）。
- m2: 解消。`SHA` を打ち間違えると `merge-base` が失敗して `exit 1`。`$P` は無くなった。`B=$(git merge-base "$SHA" origin/main)` は、main を何度も merge した実在の PR ブランチ（#206 `impl/xlsx-ej-j1b`: head 5245f1d8・main 5a260692 → 4596bbfd、head 8e75dfaa・main 4596bbfd → 73994243、head 2f00424b・main 73994243 → 6257d57a）で「最後に取り込んだ main」と一致した。使い捨て repo（main → PR へ merge 後に main が進む）でも同じ。
- m3: 解消。「`#[cfg(test)]` で宣言されていることを前提にする」と書かれた。
- n1: 解消。括弧から「生成物」が消えた。
- 正しく例外になる側: `c77b0130..26dfc033` は 1 本目が空（core の tests、pptx の oracle `check.py`、`docs/reviews/` だけ）。

## Findings

### m1（Minor）: 本則の「同じ crate や生成物」と、例外の「crate を問わず」が食い違う
- 根拠: 手順 2 の本則は「main で同じ crate や生成物が変わっているなら取り込む」で、他の crate の本体コードだけが変わったときは
  取り込みを求めない。例外は「crate を問わず本体コードが変わっていれば例外にしない（依存する crate の変更もビルドを壊しうる）」と書く。
  このため、(a) core の PR で main が `ooxml-docx/src` だけを変えたときは、本則が発火せず取り込みなしでマージされる（例外の括弧書きが
  危ないと言っている当の場合。round 1 M1 と同じ種類の食い違いが本則側に残る）。(b) 同じ状況で main が core の `tests/` も 1 つ変えると、
  本則が発火し、例外は `ooxml-docx/src` で外れるので、取り込みになる。実在の `c77b0130..99d78844` がこの (b) の形
  （`ooxml-core/tests/registry.rs` と `ooxml-docx/src/insert_field.rs`）で、`registry.rs` の変更が無ければ (a) になる。
  テストを足すと判定が厳しくなるのは筋が通らない。本則は main の既存の文言で、この PR が持ち込んだ危険ではないので Minor にする。
- 修正案: 本則を例外の補集合にそろえる（「前回の取り込み以降に main でテストと文書以外が変わっていれば取り込む」）か、
  本則の「同じ crate」を「PR の crate とそれに依存する crate」にする。取り込みの回数が変わるので owner 判断。follow-up でよい。

### n1（nit）: PR 本文が修正前の範囲のまま
- 根拠: 本文は「PR の crate とその依存のテストと文書だけ」「#354 で `ooxml-xlsx` の本体コードを拾った」と書くが、修正後は crate を問わない。
- 修正案: 本文を「main の変更がテストと文書だけ」に直す（マージコミットのメッセージにも残るので）。

### n2（nit）: `set -o pipefail` が失敗の目印にならない
- 根拠: `grep -v` は出力が空のとき終了コード 1 を返すので、パイプの終了コードは `git diff` の失敗でも正常な空でも 1 になる。
  `comm` のプロセス置換の中の失敗は拾わない。実際の失敗の主な経路（`SHA` の誤り、共通祖先なし）は `B=… || exit 1` で止まるので害はない。
  「`git diff` が失敗したときは例外にしない」は stderr の `fatal:` を見て判断することになる。
- 修正案: `pipefail` を外すか、「`fatal:` が出たら例外にしない」と書く。

## 確認したが問題なしのもの
- 積み上げ PR の付け替え後や criss-cross では `merge-base` が古い点を返しうるが、範囲が広がるだけで安全側（`B` は `SHA` の祖先なので main 側の変更は欠けない）。
- `comm` の右側を `git diff "$B" "$SHA"` にしたのは、round 1 の `git merge-base "$SHA" origin/main` と同じ値。
- `merge-tree` の失敗（不正な `SHA` など）では「衝突なし」が出ず、安全側。
- `merge-pr/SKILL.md` に触る open PR はほかに無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）

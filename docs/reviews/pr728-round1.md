# PR #728 レビュー（Opus, round 1）

対象: perf/xlsx-u4-move-copies @ 8108c91ea78683630e373b9efc0590883666db34

## 結論（先に）
`stage_copies` を `impl IntoIterator<Item = PartCopy>` にし、preview は `copies.iter().cloned()`、live は `copies` を move する変更。
preview と live は同じ `Vec` を同じ順で消費し、move 後に `copies` を使う箇所は無い（コンパイラが保証）。出力・拒否・公開 API は不変で、
性能の主張も「効果の大きさは確かめられていない」と書いており過大ではない。converged: yes。

## 確認したこと
- **同じ内容が stage されるか**: `copies` の使用は 116（作成）/177（push）/186（preview, `iter().cloned()`）/305（live, move）だけ。
  preview と live の間（stage_sheet_insertion、invalidate、sst count など）で `copies` を参照する箇所は無い。
  順序はどちらも `Vec` の先頭から。`PartCopy` の各フィールドの値は、以前の `.clone()` と同じ値がそのまま渡る。
- **`#[derive(Clone)]` の影響**: `PartCopy` は private で、`stage_copies` と `PartCopy` の参照はこのファイルの中だけ。
  clone の呼び出しは 186 の `cloned()` 1 か所で、以前の preview 側の `content.clone()`・`name.clone()`・`source.clone()` と同数。
  `content_type` は preview でも clone されるようになったが（以前は `&str` で借用）、短い文字列で無視できる。
- **Err ⇒ byte-identical**: live の `stage_copies` が `Err` を返すと、`plan` は `finish` 前に drop され `self` は変わらない。move したのは
  捨てられる `copies` だけで、以前と同じ経路。preview の `Err` も同じ。
- **局所性・出力**: `RegistryPlan::add_part` は `impl Into<PartContent>` を値で受けるので、渡る中身は以前と同一。
- 手元: `tools/heavy.sh cargo test -p ooxml-xlsx --all-features copy` → 52 + 13 passed（負荷平均 27〜36）。
- 変異（手書き、コミットせず戻した）: live だけ `copies.into_iter().rev()` にして preview と順序を変える → **生き残った**（下の m1）。
  PR 本文の変異（live に空の worksheet）は 19 件落ちると報告されており、内容の取り違えは捕まる。
- 他の open PR: #720（U2）が ADR-0031 の同じ note 節に触る。U1 の項目の前に入れてあり、行は重ならない。

## Findings
### m1（Minor）: preview と live の順序の一致がテストで守られていない
- 根拠: live を `copies.into_iter().rev()` にしても `copy` のテストは全部通る。同種の part が 1 つずつの fixture では
  `Numbered` の採番が順序に依存しないため。この PR は順序を変えていないので回帰ではない（以前から同じ穴）。
- 修正案: 必要なら follow-up で、drawing や comments など同種の part を 2 つ以上持つシートの copy で、preview と live の
  part 名・rId が一致することを見るテストを足す。この PR では不要。

### n1（nit）: 性能の書き方
- 本文の計測節は「run 3 は負荷 57〜60 で意味が無い」「効果の大きさは確かめられていない」と明記しており、主張は過大ではない。
  ADR note は性能の数値を書いておらず、それで良い。再計測は求めない（owner 決定 2026-12-27）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

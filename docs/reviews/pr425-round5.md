# PR #425 レビュー（Opus, round 5）

対象: docs/merge-pr-test-only-exception @ 8c988bc4a5f92afba42b6525c8ebe1a3e2b84c88

## 結論（先に）
round 4 の M1・m1・n1 は直った。手順 4 の新しいシェルの塊を使い捨てのリポジトリで bash 5.2 / git 2.43 で動かし、
衝突・同じファイルの変更・`git diff` の失敗・`B` が取れない・空の `SHA`・fetch の失敗のどれでも `gh pr merge` の前で止まり、
止まるべきでない場合（main 不変、別ファイルだけ、PR が main を取り込んだ後に別ファイルだけ）は通ることを確かめた。
残るのは文言と、手順 6 の条件の読み違いの余地（Minor 2、nit 1）。converged: yes。

## 前ラウンドの解消状況
- round 4 M1: 解消。fixture と `Journal side:` の接頭辞、縮小後の最後の op、`crates/ooxml-xlsx/src/`・`crates/ooxml-core/src/`・`crates/ooxml-schema/` に触れないこと、の 4 条件になった。
  round 4 の例（`setters.rs` の回帰、`sequential side:`）は、接頭辞とファイルの条件の両方で落ちる。条件 3 の書き方に曖昧さが残る（下の m2）。
- round 4 m1: 解消。確認が手順 4 のマージのコマンドの中に入り、`both` が空でなければ `gh pr merge` の前に `exit 1` する。手順 2 は説明だけになった。
- round 4 n1: 解消。「付け替えてから head への push が無い」になり、「手順 1 の時点では…」の文は消えた。

## 確かめたこと（問題なし）
手順 4 の塊を SKILL.md からそのまま抜き出し、`gh pr merge` の行だけを `echo` に置き換え、bare の origin と使い捨てのクローンで実行した。

| 場面 | 結果 |
| --- | --- |
| main 不変 / main が別ファイルだけ / PR が main を取り込んだ後に main が別ファイルだけ | マージの行まで進む（rc=0） |
| main が PR と同じファイルの別の行（衝突なし） | `…同じファイルを変えた` とファイル名を出して rc=1 |
| main が PR と同じ行（衝突） | `衝突あり` で rc=1 |
| 空の `SHA` | `${SHA:?}` で rc=1 |
| 無関係の履歴の `SHA` / 存在しない `SHA` | `merge-base` が失敗して rc=1（前者は何も出さない。n1） |
| `git diff` の失敗（shim で 128 を返す） | `main_files=$(…) \|\| exit 1` で rc=1 |
| `git fetch` の失敗 | rc=1 |

- 両方の一覧が空のとき、here-string が空行を 1 つ渡すので `comm` は空行を出すが、`$(…)` が落とすので `both` は空になる（誤停止しない）。
- `poi.rs` の fixture 名は `file_name()` なので、メッセージは `MatrixFormulaEvalTestData.xlsx: Journal side: …` の形で出る（`poi.rs:629`、`journal/tests/mod.rs:853`）。
- 手順 6 の「手順 2〜4 をやり直して」は、確認が手順 4 に入ったので、再実行の後の main も見る。
- `merge-pr`・`review-pr`・`AGENTS.md`・`CLAUDE.md` に触る open PR はほかに無い。

## Findings

### m1（Minor）: 手順 2 と止まるときの文言は「CI の後の main」だが、塊は `B` 以降のすべての main の変更で止まる
- 根拠: 手順 2 は「CI を待つ間に main が PR と同じファイルを変えていないかは、手順 4 … で確かめる」、手順 4 のメッセージは
  `CI の後に main が PR と同じファイルを変えた`。塊が比べるのは `B..origin/main`（PR が最後に取り込んだ main 以降）なので、
  CI がすでに合わせて試した main の変更でも止まる。使い捨てのリポジトリで、main が `a` の 15 行目を変えた後に PR へ push
  （CI はこの main と合わせて走る）、その後 main は動かない、という場面でも `CI の後に…` と出して止まった。
  安全側（取り込みを依頼するだけ）だが、読み手は「CI の後に main が動いた」と誤解し、owner 決定より取り込みが増える理由が書かれていない。
- 修正案: 手順 2 とメッセージを「PR が最後に取り込んだ main（`B`）以降に、main が PR と同じファイルを変えた」にし、
  CI が試した main の変更でも止まる（CI が走った時点の main は手元で特定できないので、厳しい側に倒している）と 1 文書く。

### m2（Minor）: 手順 6 の条件 3 がどちらの `ops` を指すか曖昧で、条件 4 に依存とテストの入力が入っていない
- 根拠:
  - 失敗の出力には `ops:` が 2 つある。内側は `mod.rs:853` の `self.applied`（解決後の `CellCall`。`StyleIndex(n)` と出る）、
    外側は `poi.rs:629` の縮小後の `GenOp`（`Style(Ws(..), .., Index(true, ..))` と出る）。条件 3 の「`StyleIndex` の書き込みか
    `Style(…, Index(true, …))`」は「か」で両方を許すので、内側で読むと `StyleK::Session(k)`（`poi.rs:515` で `StyleIndex(formats + k)` になる）も通り、
    round 4 で求めた `Index(true, …)` への絞り込みが効かない。
  - 条件 4 は `src/` だけを除外していて、バグの通る経路に入る `Cargo.toml`/`Cargo.lock`（quick-xml などの版）と、
    テストの入力の `reference/fixtures/xlsx/poi/` が残る。どちらも 1 回の再実行で緑になる回帰を入れる可能性は低いが、
    上の箇条の「そのバグが通るコードにまったく触れていない」とは合わない。
- 修正案: 条件 3 を「外側（`poi.rs` が出す縮小後の `GenOp`）の最後が `Style(…, Index(true, …))`」と書き、
  条件 4 に `Cargo.toml`・`Cargo.lock`・`reference/fixtures/xlsx/poi/` を足す。

### n1（nit）: 手順 2 の「CONFLICTING なら」を見るコマンドが無く、`merge-base` の失敗は何も出さない
- 根拠: 手順 2 にはコマンドが無く、`mergeable` を見るのは手順 3 の最後の行だけ（そこで止まっても取り込みの依頼には誘導しない）。
  手順 4 で `SHA` が main と無関係の履歴のとき、`git merge-base` は何も出さずに 1 を返すので、塊は無言で止まる。
- 修正案: 手順 3 の `MERGEABLE でない` を「CONFLICTING なら取り込みを依頼する」にし、`B=$(…) || { echo "merge-base が取れない"; exit 1; }` にする。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

# PR #425 レビュー（Opus, round 3）

対象: docs/merge-pr-test-only-exception @ e32b42f7446e93b2ee0213968631ce490cd52a06

## 結論（先に）
手順 2 の前提（PR の CI は `refs/pull/NN/merge` を試す）と、`B=$(git merge-base …)` と `comm -12` による重なりの判定は、
実在の PR で確かめて正しく動いた。取りこぼしは見つからなかった。ただし、確認を行う位置が手順 3 の CI 待ちより前なので、
待っている間に main に入った変更を見ないままマージする（M1）。手順 6 の例外は、#319 と同じメッセージを出す別の回帰を
見分けられない（M2）。converged: no。

## 前ラウンドの解消状況
- round 1・2 の指摘は前の案（テストと文書だけなら省く）に対するもの。round 2 m1（本則と例外の範囲の食い違い）と n1（本文）は、
  手順 2 の置き換えで対象が無くなった。
- round 2 n2（`set -o pipefail` が失敗の目印にならない）: 残っている（下の n1）。

## 確かめたこと（問題なし）
- 前提: `ci.yml` と `libreoffice-check.yml` は `pull_request`（既定の type）で、`actions/checkout` の既定は `github.sha`（テスト用のマージコミット）。
  #354 の head 73c9a30d の CI（run 47206502273）は `Merge 73c9a30d… into 8e1f1f16…` を checkout していて、`8e1f1f16` は
  `git merge-base 73c9a30d <当時の main>` と一致した。PR の head に対する run は `pull_request` だけ（`push` は main だけ）なので、
  `gh pr checks` は必ずマージ結果を試した run を見る。再実行（`gh run rerun`）は元の `GITHUB_SHA` を使うので、`B` より古い main にはならない。
- #354: head 73c9a30d と、実際のマージ直前の main 9b37ff1c で、`merge-tree` は衝突なし、`comm` は空（main 側 40 ファイル、PR 側 11 ファイル）。
  現在の origin/main は #354 を含むので `B = SHA` になり、空になるのは当然。
- #286: 過去の head 6 つ（d192973d, cec303cd, e037f95e, cca55ed5, 9e6222e7, cfb1360d）を、それぞれ次に取り込んだ main と比べると、
  6 つとも `merge-tree` 衝突なし・`comm` 空で、新しい規則なら最初の時点でマージできた。
- 重なりの判定の取りこぼし: main がファイルを移す、PR がファイルを移す、main が PR の変えたファイルを消す、同じパスを両方で追加する、
  の各場合で、`--no-renames` により旧パスが両側に出るか、`merge-tree` が衝突を返す。criss-cross や他の PR ブランチの取り込みで
  `merge-base` がどちらの点を返しても、両側の差分が広がるだけで重なりは欠けない（取り込みが増える側に倒れる）。
- `B` が取れないとき（`SHA` の誤り、未 fetch）は `merge-base` が失敗して止まる。`merge-tree` の失敗は衝突と同じく止まる側。
- `merge-pr/SKILL.md` や `codex-task`・`AGENTS.md`・`CLAUDE.md` に触る open PR はほかに無い。`CLAUDE.md` と `AGENTS.md` の「取り込みは Codex」とも食い違わない。

## Findings

### M1（Major）: 手順 2 の確認が手順 3 の CI 待ちより前にあり、待っている間の main の変更を見ずにマージする
- 根拠: 手順 2 は手順 1 の `git fetch` 時点の origin/main で `comm` を取り、その後に手順 3 が `gh pr checks --watch` で CI を待ち、
  手順 4 がマージする。手順 2 以降に main を fetch し直す手順も、重なりを見直す手順も無い。収束の直前にレビューファイルを
  PR ブランチに push するので、マージ手順を始める時点では CI が走り始めたばかりであることが多い。PR 本文のとおり CI は約 40 分、
  main への `ooxml-xlsx` 本体の取り込みは 15〜20 分おきなので、その間に PR と同じファイルを変える main のコミットが入るのが普通の流れになる。
  そのコミットは CI のマージ結果にも手順 2 の `comm` にも入らず、規則の 2 つ目の条件「CI の後の main の変更が PR の触ったファイルと重ならない」が
  確かめられないままマージされる（テキスト衝突だけは手順 3 末尾の `MERGEABLE` と GitHub の拒否で止まる）。
  手順 6 の例外も「緑になればマージし」とだけ書き、再実行を待った後に手順 2 を通し直すとは書いていない。
- 修正案: 手順 2 の確認（`git fetch origin` を含めて）を、手順 3 の CI 全緑の確認の後、手順 4 の `gh pr merge` の直前に行う
  （同じ Bash 呼び出しにまとめるのが確実）。手順 6 の「緑になればマージし」は「手順 2〜4 をやり直してマージし」にする。

### M2（Major）: 手順 6 の例外が、#319 と同じメッセージを出す別の回帰を見分けられない
- 根拠: 例外の条件は「既知のバグのテストだけが、Issue と同じメッセージで落ちた」で、文言はテスト名と `fullCalcOnLoad` で #319 を特定している。
  しかし `sequential_equals_shadow_on_the_poi_fixtures` は proptest（`crates/ooxml-xlsx/src/journal/tests/poi.rs:574` の `TestRunner`、乱数の seed）で、
  落ちるときのメッセージは `crates/ooxml-xlsx/src/journal/tests/mod.rs:863` の
  `the Journal sets fullCalcOnLoad and the sequential side does not` という汎用のもの。#319 の中身（同一の `cellXfs` を指す
  `StyleIndex` による誤った R3 判定）に限らず、Journal 側が余計に `fullCalcOnLoad` を立てる回帰ならどれも同じメッセージになる。
  Journal や calc 入力に触る PR がそうした回帰を入れても、乱数の入力で時々しか落ちないので、1 回の再実行で緑になればマージされ、
  main に入った後に「既知の flaky」として扱われ続ける。手順 6 の本文は「原因が PR と無関係なら」だが、例外の条件だけではそれを確かめられない。
- 修正案: 例外の条件に、(a) PR が `crates/ooxml-xlsx/src/journal/` とスタイル・calc の入力（R3 の判定に関わるファイル）に触れていないこと、
  または (b) 失敗ログの `ops:` の最後の op が #319 の形（Base と同一の XF を指す `StyleIndex`）であること、を足す。(a) の方が機械的に確かめやすい。

### m1（Minor）: 手順 5 で付け替えた積み上げ PR では、前提の一文が成り立たない
- 根拠: `pull_request` の既定の type は `opened`・`synchronize`・`reopened` で、base の変更（`edited`）では CI が走らない。
  付け替えの後に push が無ければ、head の checks は下の PR のブランチとのマージ結果を試したもので、main との組み合わせは一度も CI を通っていない。
  実在の #174・#214 は付け替えの後に main の取り込みを push していたので CI が main で走り直したが、新しい規則ではその push が要らなくなる。
  `comm` は `B`（main 上の、下の PR の head）から測るので重なりは拾うが、ファイルをまたぐ食い違いを見ない範囲が「下の PR が最後に main を取り込んで以降」まで広がる。
- 修正案: 前提の文に「base が最初から main で、最後の CI の checkout が `Merge <SHA> into <main のコミット>` であること」を足すか、
  付け替えた PR は取り込み（または空でない push）を 1 回してから扱うと書く。

### n1（nit）: `set -o pipefail` が何も守っていない
- 根拠: パイプはプロセス置換の中だけで、`comm` の終了コードはその中の `git diff` の失敗を反映しない。失敗は「出力が空でもマージしない」の文で人が拾う。
- 修正案: `pipefail` を外すか、2 つの `git diff` を先に変数へ取り、`|| exit 1` を付ける。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 1 / nit 1）

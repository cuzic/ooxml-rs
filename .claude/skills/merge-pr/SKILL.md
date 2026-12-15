---
name: merge-pr
description: レビューが収束した ooxml-rs の PR を安全にマージする（head の固定、収束した SHA 以降の全コミットと衝突解消の確認、CI 全緑の確認、マージ後の積み上げ PR の付け替え）。「マージして」「収束したので入れて」と頼まれたときに使う。
---

# 収束した PR のマージ

Claude（または owner）が行う。main の取り込みや衝突解消は自分でせず、Codex に戻す。

## 前提（1 つでも欠けたら止める）

- 最新ラウンドのレビュー（PR ブランチにコミット済みの `docs/reviews/prNN-roundK.md`）が
  converged: yes で、`対象: <branch> @ <sha>` が書かれている。
- PR の base が main: `gh pr view NN --json baseRefName --jq .baseRefName` が `main`。
  積み上げ PR は、下の PR がマージされて付け替わってから扱う。
- レビュアーが「マージ前に直して」と書いた項目があれば、作者（Codex）が直している。

## 手順

シェルの変数は Bash の呼び出しをまたいで残らない。各コードブロックは 1 回の呼び出しで実行し、
先頭の `PR` `R` `SHA` には**リテラルの値**を書く（手順 3・4 の `SHA` は手順 1 で表示された値を書き写す）。

1. **マージする head を固定し、収束後のコミットをすべて確認する**。`R` はレビューファイルの対象 SHA:

   ```sh
   PR=NN; R=<reviewed sha>
   SHA=$(gh pr view "$PR" --json headRefOid --jq .headRefOid) || exit 1; echo "SHA=$SHA"
   git fetch origin || exit 1
   git merge-base --is-ancestor "$R" "$SHA" || { echo "レビューした SHA が head の祖先でない"; exit 1; }
   git log --no-merges --stat --format="%h %s" "$R..$SHA" --not origin/main     # PR 側の全コミット（マージの第 2 親も含む）
   for m in $(git log --merges --format=%H "$R..$SHA" --not origin/main); do git show --remerge-diff --stat "$m"; done  # 手書きの衝突解消
   ```

   - 列挙されたコミットとして許されるのは、レビューファイルのコミットと、指摘 ID を挙げた Minor/nit の修正だけ。
     指摘 ID が付いていても、`--stat` が指摘の範囲より明らかに大きければ再レビューに回す。
   - マージコミットの `--remerge-diff` は空であること。ただし生成物の再生成だけなら CI の `codegen --check` で可。
   - それ以外（新機能、Major 級の変更、説明の無いコミット、手書きの衝突解消）があれば、マージせずに
     `$R..$SHA` の差分だけを短く再レビューする。
2. **main との関係を確認する**（owner 決定 2026-12-03）。`gh pr view NN --json mergeable --jq .mergeable` が CONFLICTING なら、Codex に main の取り込みを依頼し
   （`codex-task`）、取り込み後は手順 1 からやり直す。そうでなければ、その後に main が進んでも取り込まずに手順 3 へ進む。
   PR の CI は、push した時点の main と PR を合わせたマージ結果（`refs/pull/NN/merge`）を試している。
   PR が最後に取り込んだ main（`B`）以降に main が PR と同じファイルを変えていないかは、手順 4 のマージのコマンドの中で確かめる
   （CI が既に試した変更でも止まる。安全側に倒れるだけなので、そのまま取り込みを依頼する）
   （衝突するか、同じファイルが変わっていれば、そこで止まるので、取り込みを依頼して手順 1 からやり直す）。
   - **積み上げ PR を main に付け替えてから head への push が無い**とき、checks は下の PR のブランチとのマージ結果を
     試したままで、base の変更だけでは CI が走り直さない。この場合は取り込まずに進めず、Codex に main を取り込んでもらい、
     その head の CI を待つ。
   - これで見えないのは、別々のファイルにまたがる食い違い（PR が変えた API を、main に入った別のコードが使う、など）。
     それはマージ後の main の CI で見つかる。マージしたら main の CI の結果を確かめ、赤ならマージした側が原因を調べ、
     直す PR を出す。
3. **CI 全緑を確かめる**。`gh pr merge` は CI が赤でも通るので、必ずこのゲートを通す。
   CI は 10 分近くかかるので、Bash ツールの `timeout` を 600000 にするか、バックグラウンドで実行して完了通知を待つ:

   ```sh
   PR=NN; SHA=<手順 1 の SHA>; : "${PR:?}" "${SHA:?}"
   gh pr checks "$PR" --watch --interval 30 >/dev/null 2>&1   # 待つだけ。判定は下で行う
   n=$(gh pr checks "$PR" --json bucket --jq 'length') || { echo "checks を取得できない（0 件など）"; exit 1; }
   bad=$(gh pr checks "$PR" --json bucket --jq '[.[] | select(.bucket != "pass")] | length') || exit 1
   [ "$n" -ge 10 ] && [ "$bad" -eq 0 ] || { echo "CI が全緑でない（pass 以外 $bad / 全 $n）"; exit 1; }
   [ "$(gh pr view "$PR" --json mergeable --jq .mergeable)" = MERGEABLE ] || { echo "MERGEABLE でない"; exit 1; }
   ```

   - checks が 0 件（push 直後の "no checks reported"）、取得失敗、pending、`UNKNOWN` はすべて止まる側に倒れる。
     少し置いてからやり直す。
   - `n -ge 10` は PR で回るチェックの数（`ci.yml` の 9 件と `libreoffice-check.yml` の 1 件）。ジョブや matrix を増減したら、同じ PR でここも直す。
4. **固定した head でマージする**（`--delete-branch` は付けない）:

   ```sh
   PR=NN; SHA=<手順 1 の SHA>; : "${PR:?}" "${SHA:?}"
   git fetch origin || exit 1
   B=$(git merge-base "$SHA" origin/main) || { echo "merge-base が取れない"; exit 1; }   # PR が最後に取り込んだ main
   git merge-tree --write-tree "$SHA" origin/main >/dev/null || { echo "衝突あり: 取り込みを依頼する"; exit 1; }
   main_files=$(git diff --name-only --no-renames "$B" origin/main) || exit 1
   pr_files=$(git diff --name-only --no-renames "$B" "$SHA") || exit 1
   both=$(comm -12 <(sort <<<"$main_files") <(sort <<<"$pr_files"))
   [ -z "$both" ] || { echo "PR が最後に取り込んだ main 以降に、main が PR と同じファイルを変えた: 取り込みを依頼する"; echo "$both"; exit 1; }
   gh pr merge "$PR" --merge --match-head-commit "$SHA"
   ```

   確認とマージを 1 回の呼び出しで続けて行い、間を空けない。

   `SHA` が空だと gh は head を固定しないので、`${SHA:?}` で必ず止める。
   手順 1 の後に head が動いていればマージは拒否されるので、手順 1 からやり直す。
5. **積み上げ PR を付け替えてから、ブランチを消す**。このブランチを base にしている PR を main に向ける:

   ```sh
   for n in $(gh pr list --base <branch> --json number --jq '.[].number'); do gh pr edit "$n" --base main; done
   git push origin --delete <branch>
   ```

   GitHub の自動付け替えに頼らず、明示的に付け替えてからブランチを消す（以前、付け替え前の削除で
   積み上げ PR が close されたことがある）。マージが拒否されたときは付け替えない。
6. CI が落ちた原因が PR と無関係（flaky など）なら、マージせずに原因を直す PR を別に作る。
   **例外（owner 決定 2026-12-03）**: 次のすべてを満たすときだけ、失敗したジョブを 1 回だけ再実行してよい
   （`gh run rerun <run> --failed`）。
   - 落ちたのが、Issue になっている既知のバグのテスト 1 つだけで、失敗のメッセージ・fixture・縮小後の入力がその Issue と同じ。
   - PR が、そのバグが通るコードにまったく触れていない（同じ文言で落ちる別の回帰を通さないため）。

   再実行で緑になれば、手順 2〜4 をやり直してマージし、そのことと Issue 番号を PR のコメントに書く。再実行でも落ちたら、マージしない。
   いま該当するのは #319 だけで、条件は次のとおり。
   - テストが `journal::tests::poi::sequential_equals_shadow_on_the_poi_fixtures` で、ほかに失敗が無い。
   - 失敗のメッセージが `MatrixFormulaEvalTestData.xlsx: Journal side:` で始まり、`fullCalcOnLoad: true in the output, expected false` を含む
     （`sequential side:` なら別の回帰として扱う）。
   - 失敗の出力の最後にある `ops:`（proptest が縮小した生成器の入力。内側の `OpInput` の列ではない）の最後の要素が
     `Style(…, Index(true, …))`。
   - PR が `crates/ooxml-xlsx/src/`、`crates/ooxml-core/src/`、`crates/ooxml-schema/`、`reference/fixtures/xlsx/poi/`、
     `Cargo.toml`、`Cargo.lock` のどれにも触れていない。

   #322 が入ったら、この例外を消す。
7. **マージ後の片付け**（手順 5 でブランチを消した後に行う。ストレージが逼迫するので必ずやる）。
   作業中のものを消さないよう、次の条件を**すべて**満たすものだけを消す:
   - **worktree**: マージしたブランチが checkout されていて、そのブランチの上流が**同じ名前の**リモートブランチ
     （`branch.<name>.merge` が `refs/heads/<name>`。`git worktree add -b X origin/main` で作っただけなら上流は main なので該当しない）で、
     そのリモートブランチは消えており、HEAD が `origin/main` に含まれ、未コミットの変更も untracked のファイルもないもの。`git worktree remove <path>` のあと `git branch -d <branch>` を実行する。
     `-d` が拒否したら `-D` は使わず、残したものとして報告する。
     作ったばかりの worktree（HEAD が main のまま）や、一度も push していないブランチは消さない。
   - **クローンと一時ディレクトリ**（レビュー用・Codex 用のクローン、`/tmp/ooxml-*`）: どの ref（ブランチ、detached HEAD、stash）にも未 push のコミットがない
     （`git log --all --not --remotes` が空）、未コミットの変更も untracked のファイルもない、
     24 時間以上どのファイルも変わっていない、どのプロセスも使っていない。中に複数のクローンがあるディレクトリは、すべてのクローンが条件を満たし、ディレクトリ全体も 24 時間変わっていないときだけ消す。
     git でないもの（build target やログ）は、最後の 2 つだけで判断する。
     エージェントのコマンドは呼び出しの合間に動いていないので、「プロセスが使っていない」だけでは作業中でないとは言えない。
     そのため、更新されていない期間を条件にしている。

   owner の環境では、リポジトリの外にあるユーザー設定の hook が、`gh pr merge` と `git push origin --delete` の直後にこの片付けを自動で行う。
   残したもの（未マージ、未 push、未コミット、使用中、最近の更新あり）は一覧で返ってくる。
   hook がない環境では手で行う。残ったものは報告に書き、消すかどうかは owner に聞く。

## 報告

マージした PR、付け替えた PR、残った follow-up（Minor）、片付けで消したものと残したものを 1 行ずつ。

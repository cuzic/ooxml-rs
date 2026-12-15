# PR #425 レビュー（Opus, round 4）

対象: docs/merge-pr-test-only-exception @ c5e6d2e39b9cc473698223f7441adc1effc0e89d

## 結論（先に）
round 3 の M1（CI 待ちの間の main）は、確認に `git fetch origin` が入り、手順 3 の後に行うと明記されたので、
手順どおりに動かせば拾える（使い捨てのリポジトリで確かめた）。m1・n1 も直った。ただし M2 の修正は穴が残る。
例外の条件は失敗の接頭辞（`Journal side:` / `sequential side:`）を区別せず、除外するファイルの一覧に、
通常の Workbook 側の `set_style_index`（`setters.rs`）や R3 の入力（`formula/`、`census.rs`、`sheet_ops/` など）が無い。
そのため、StyleIndex で起きる別の回帰が同じ文言と同じ形で落ちて、例外を通る（M1）。converged: no。

## 前ラウンドの解消状況
- round 3 M1: 解消。使い捨てのリポジトリで、PR が `f.rs` の 1 行目、CI 待ちの間に main が同じファイルの 7 行目を変える場合を作った。
  手順 2 のブロック（fetch → `merge-base` → `merge-tree` → `comm`）は、衝突なしのまま `f.rs` を出して取り込みに回した。
  手順 6 の「手順 2〜4 をやり直して」も入った。ただし、手順の並び順と別々の呼び出しに分かれていることが残る（下の m1）。
- round 3 M2: 一部だけ解消。ファイルの条件と入力の形の条件は入ったが、どちらも #319 を特定できていない（下の M1）。
- round 3 m1: 解消。付け替えた積み上げ PR には規則を使わず、Codex の取り込みと CI を待つ。言い回しは n1。
- round 3 n1: 解消。`pipefail` を外し、`git diff` の失敗はエラー出力で見ると書いた（`B` が取れないときは `|| exit 1` で止まる）。

## 確かめたこと（問題なし）
- 手順 2 のブロックは `git fetch origin` の後に `origin/main` を読むので、手順 3 の後に実行すれば、CI 待ちの間の main のコミットが `B..origin/main` に入る。
  `B..origin/main` には CI がすでに試した main の変更も入るので、判定は厳しい側に倒れる（取りこぼしは無い）。
- 再実行（`gh run rerun --failed`）は同じ check run の新しい attempt になるので、手順 3 の `gh pr checks` がその結果を読む。元の `GITHUB_SHA` を使う点は round 3 で確認済み。
- #319 の Issue の症状（Base false、通常の Workbook true、Journal true、Oracle は Journal 側だけ false を期待）と、
  手順 6 に書いた文言 `fullCalcOnLoad: true in the output, expected false`（`journal/tests/predicates.rs:1132`）は合っている。
  #322 が触るのは `crates/ooxml-xlsx/src/journal/` 以下だけで、手順 6 の除外の一覧に含まれる。
- `merge-pr/SKILL.md`・`review-pr`・`AGENTS.md`・`CLAUDE.md` に触る open PR はほかに無い。

## Findings

### M1（Major）: 手順 6 の例外が、まだ #319 と同じ文言・同じ形で落ちる別の回帰を通す
- 根拠:
  - 文言 `fullCalcOnLoad: true in the output, expected false` は `predicates::check_side_in` が両側に出す。
    `journal/tests/mod.rs:822` は `sequential side: {e}`、`:853` は `Journal side: {e}` を付けて panic し、
    `poi.rs` は `{name}: {reason}` で fixture 名を前に付ける。手順 6 はどちらの接頭辞かも、fixture 名も見ない。
    #319 は Journal 側だけの不一致で、通常の Workbook 側は true が許される（Issue の本文）。
  - 除外の一覧（`journal/`、`edit.rs`、`graph.rs`、`registry/styles.rs`）に、通常の Workbook 側の書き込み経路
    （`setters.rs:578` の `set_style_index`、`worksheet.rs`、`workbook.rs`）が無い。Journal 側の R3 の入力も、
    `graph.rs` が使う `formula/parse`・`formula/precedents` と `census.rs`、`edit.rs` が使う `cell_state.rs`・`workbook.rs`（`CalcPolicy`）、
    構造編集の `needs_full_calc` を出す `sheet_ops/` が無い（`git grep needs_full_calc` で `sheet_ops/mod.rs`・`grid.rs`）。
  - 形の条件「縮小後の `ops` に `StyleIndex` か `Style(…, Index(…))` の書き込みがある」は、その op が原因であることを求めていない。
    また `StyleK::Index(false, _)` は範囲外で拒否される op で、`StyleK::Session` も `CellCall::StyleIndex` になる（`poi.rs:512-516`）。
  - 例: `setters.rs` の `set_style_index` に、同じ内容の XF への付け替えでもフラグを立てる回帰を入れる PR。
    同じ内容の `cellXfs` と依存セルが揃う乱数の入力でだけ落ちるので #319 と同じく時々しか落ちず、
    メッセージは `…: sequential side: fullCalcOnLoad: true in the output, expected false`、縮小後の ops は StyleIndex 1 つ、
    PR は除外の一覧のどのファイルにも触れていない。2 つの条件を満たし、1 回の再実行で緑になればマージされる。
- 修正案: 条件を次のように絞る。(1) 失敗が `MatrixFormulaEvalTestData.xlsx: Journal side: fullCalcOnLoad: true in the output, expected false`
  で始まる（`sequential side:` や他の fixture なら例外にしない）。(2) 縮小後の ops の最後が `Style(…, Index(true, …))`。
  (3) ファイルの条件は列挙ではなく、PR が `crates/ooxml-xlsx/src/`・`crates/ooxml-core/src/`・`crates/ooxml-schema/` のどれにも触れていない、にする
  （列挙は依存が増えるたびに漏れる）。

### m1（Minor）: 手順 2 の確認が番号どおりの位置に残り、手順 3・4 から戻る道筋が無い
- 根拠: 手順 2 のコードブロックは手順 2 の位置にあり、手順 3 と手順 4 の本文やブロックは手順 2 に触れない。
  番号どおりに 2 → 3 → 4 と実行すると、確認は CI 待ちの前に 1 回だけ行われ、round 3 の M1 と同じ状態になる（太字の 1 文だけが防いでいる）。
  また手順 2 のブロックと手順 4 の `gh pr merge` は別の呼び出しで、`--match-head-commit` は head しか固定しないので、
  その間に入った main のコミットは見ない（窓は数秒〜数分）。round 3 の修正案の「同じ Bash 呼び出しにまとめる」は採られていない。
- 修正案: 手順 4 のブロックの `gh pr merge` の前に、手順 2 の fetch・`merge-tree`・`comm` を入れ、`comm` の出力が空でなければ
  `exit 1` する（`o=$(comm …); [ -z "$o" ] || { echo "$o"; exit 1; }`）。手順 2 は条件の説明だけにする。

### n1（nit）: 「付け替えた直後」と「手順 1 の時点では CONFLICTING でないことだけ」
- 根拠: 「直後」は時間の長さとも読める。条件は「付け替えた後、head に push が無い間」。
  また手順 1 のブロックには `mergeable` を見るコマンドが無い。
- 修正案: 言い回しを「付け替えてから head に push が無い間」にし、手順 1 に `gh pr view "$PR" --json mergeable` を足すか、その文を消す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 1）

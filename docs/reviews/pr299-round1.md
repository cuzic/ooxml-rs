# PR #299 レビュー（Opus, round 1）

対象: chore/build-load @ bc94370e16aad450911ea232eb136540220e475a

## 結論（先に）

converged: no。`tools/heavy.sh` は通常の使い方では正しく直列化する。ただし、待ち側ではなく実行側の `heavy.sh` の PID だけを止めると、
中のコマンドが走り続けたままロックが外れ、次の重いコマンドが重なる（M1）。数行で直る。
AGENTS.md の「CI は 3 ゲートを workspace 全体で回す」は `ci.yml` と一致する。3 つの方針そのものは owner の決定なので対象外。

cargo の build・test・clippy は実行していない（マシンの負荷のため）。プローブは、ロックのパスだけを変えた `heavy.sh` のコピーと `sleep`/`echo` で行った（flock は util-linux 2.39.3）。
CI はレビュー時点で pending（9 件中 1 件が pass、残りは pending）。

## 前ラウンドの解消状況

なし（round 1）。

## Findings

### M1（Major）: 実行中の `heavy.sh` の PID を止めると、コマンドは走り続けるのにロックが外れる
- 根拠: `tools/heavy.sh:14` の `exec flock -o "$lock" "$@"`。`-o` はコマンドを起動する前にロックの fd を閉じるので、ロックを持つのは親の `flock` だけになる。
  `heavy.sh sleep 6.25 & p=$!; sleep 1; kill $p` の後も `sleep 6.25` は残り、次の `heavy.sh echo` は待たずに 7 ms で走った。
  AGENTS.md はバックグラウンド実行を勧めているので、`kill $!` で止める場面はありうる。そのとき「1 本ずつ」が黙って破れ、孤児の cargo も残る。
- 範囲: `timeout 1 heavy.sh sleep 5.5` では子も止まり、問題は出なかった。プロセスグループごと止める環境では起きない見込み（試したのは `timeout` だけ）。
  同じ理由で、コマンドがバックグラウンドに残した子もロックの対象外になる（`sh -c 'sleep 4.4 &'` の後、次は 7 ms で走った）。
- 修正案: fd を開いてロックし、コマンド自身に持たせる。
  ```sh
  exec 9>"$lock"
  flock -n 9 || { echo "heavy.sh: waiting for another heavy command" >&2; flock 9; }
  exec "$@"
  ```
  この形で `kill $p` を試すと `sleep` も一緒に止まった。`exec flock` から `-o` を外すだけでも、次のコマンドは残った `sleep` の終了まで待った（2764 ms）。ただし孤児は残る。
  注意: どちらの形でも、コマンドの中で起動した常駐プロセス（sccache など）が fd を継承し、ロックを持ち続ける。リポジトリの `.cargo/config.toml` に wrapper の設定は無い。`-o` がそのための選択なら、理由をコメントに書く。

### m1（Minor）: 「並列数も 8 になる」は、テストの実行と設定済みの値に当てはまらない
- 根拠: AGENTS.md「手元のビルドの負荷」の 2 項目め。`CARGO_BUILD_JOBS` が制限するのは cargo のビルドジョブで、libtest のスレッド数ではない（cargo の仕様による。テストを走らせて測ってはいない）。
  `RUST_TEST_THREADS` はリポジトリのどこでも設定していないので、`cargo test --workspace` の実行中は既定の論理 CPU 数（このマシンでは 32）まで使いうる。
  また、設定済みなら上書きしない: `CARGO_BUILD_JOBS=32 heavy.sh …` は 32 のまま（スクリプトのコメントと PR 本文には書いてあるが、AGENTS.md には無い）。
- 修正案: 「cargo のビルドジョブは、未設定なら 8 になる」と書く。テストのスレッドも抑えるか（`RUST_TEST_THREADS`）は owner の決定に含まれないので、Open questions に書く。

### m2（Minor）: 衝突している PR では CI が走らないことが、AGENTS.md に無い
- 根拠: 「CI は毎 PR、この 3 つを workspace 全体で回す」。`ci.yml` の `pull_request` に branches・paths の絞り込みは無く、積み上げ PR でも走る。ただし main と衝突している PR では GitHub が実行しない。
  実例は `docs/reviews/pr264-round2.md`（「PR はまた衝突している」「CI はまだ一度も走っていない」）。手元の workspace ゲートを省くと、その間は全体の検証が無い。マージは `merge-pr` の MERGEABLE と checks の確認で止まる。
- 修正案: 「衝突している PR では CI が走らない。main を取り込んでから CI の結果を見る」を 1 行足す。

### m3（Minor）: `merge-pr` の checks 件数の下限が古い
- 根拠: `.claude/skills/merge-pr/SKILL.md` の `n -ge 2` と「現在の CI のジョブ数（Rust と python-pptx）。ジョブを増減したらここも直す」。この PR の checks は 9 件（`ci.yml` 8、LibreOffice 1）。
  この PR より前からのずれだが、CI が workspace ゲートの唯一の実行場所になるので、意味が重くなる。
- 修正案: 件数ではなく、`test, clippy, codegen --check` のジョブが pass していることを名前で確かめる。少なくとも件数と説明を直す。別 PR でもよい。

### n1（nit）: ロックファイルを開けないときも「waiting」と表示する
- 根拠: 13 行目の `||` は、`-E 75`（競合）とほかの失敗を区別しない。開けないパスでは「cannot open lock file」の後に「waiting for another heavy command」が出て、終了コード 66 で止まる。コマンドは走らないので安全側。
- 修正案: M1 の形なら、開けない時点で `set -e` により止まるので消える。

## 確認したこと（指摘なし）

- 2 秒のコマンド 2 本の同時起動は直列になった（計 5 秒）。8 本の同時起動もすべて終わった。入れ子はデッドロックしない。終了コード 7 はそのまま返り、引数なしは 2。実行ビットも付いている。
- `.cargo/config.toml` に `jobs` は無く、CI にも `CARGO_BUILD_JOBS` は無い。方針どおり。
- ほかの文書: README.md の「Checks (as in CI)」と docs/process.md の「Verification」は CI の内容の説明で、手元での実行を義務づけていない。CLAUDE.md、`review-pr`、`codex-task` とも矛盾しない。
- ほかの open PR で、AGENTS.md・`tools/`・`.claude/skills/`・docs/process.md に触るものは無い（`gh pr list` で確認）。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）

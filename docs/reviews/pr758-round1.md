# PR #758 レビュー（Opus, round 1）

対象: test/journal-dt7-dt9 @ dc37cc7bfce070dade518472fcbdb9a2f1fc121f

## 結論（先に）
DT-7・DT-8・DT-9 の期待値は ADR-0024（§6.1、§7.1 R2、J1d (a)、J3a (a)(b)）と ADR-0029 §1/§5 から導けて、引用も合っている。
名前を挙げた mutant は表の行で実際に落ちる。3 つの mutant を非テストのコードで無効化すると、対応する mutant 行のテストが落ちた（下）。
非テストのコードの変更はなく、既存テストの挙動も変わっていない（`law_case` は `law_case_with(.., None, None)` と同じで、`drive` が渡す `norm_mutant` の既定は `None`）。
converged: yes。Minor が 3 つあり、follow-up でよい。

## 前ラウンドの解消状況
round 1 なのでなし。

## 確かめたこと
- `cargo test -p ooxml-xlsx --all-features --lib dt79 -- --nocapture`（heavy.sh 経由）: 6 本とも通る（15.9 s）。DT8 SURVIVORS は `[]`。DT9 の各 mutant は ADR の筋どおりの行で落ちる（`NoStyleSeeds` は Sensitive、`DropRestoredCache` は restore、`NoStructural` は structural、`PublishEarly` は step 4 の Err）。
- 殺した理由が mutant にあることの確認。次の 3 つの mutant の分岐を `false && …` にして無効化し、同じテストを回した（変更は戻した）:
  - `DropRecordsAtCompaction`（`view.rs`）: `dt7_mutant_rows` が「DropRecordsAtCompaction survived its row」で落ちた。
  - `RebaseKeepsTableRegistry`（`commit.rs`）: `dt8_mutant_rows` が「no row kills [RebaseKeepsTableRegistry]」で落ちた。生き残ったのはこれだけ。
  - `NoStyleSeeds`（`normalized.rs`）: `dt9_mutant_rows` が「NoStyleSeeds survived every row」で落ちた。
- DT-8 の基本の 15 行は、mutant 行で使う `run_case` と同じ経路（`drive` のあと `bisimulate`）を `run8` が mutant なしで通している。extra の 7 行は `dt8_mutant_rows` の中で mutant なしの実行を確かめている。行が mutant なしで落ちて全部の mutant を「殺した」ことにはならない。
- DT-7 で `a = 0` が session 1 のキーを指すこと: 各状態に Replaced か Gone を期待する行があるので、キーの取り違えがあればその行が落ちる。
- 他の open PR: #752 が `oracle1.rs` に触るが、`StyleK` に variant を足すだけで、dt79 には `StyleK` の網羅 match がない。テキストの衝突もない（`oracle1.rs` は自動マージされる）。

## Findings
### m1（Minor）: `fault-injection` なしでは DT-9 の step × {Err, panic} の軸が消える
- 根拠: `normalized.rs` の `law_case_with` は、失敗する save を `#[cfg(feature = "fault-injection")]` の中でしか回さない。feature がないと 14 行は fixture ごとの 4 通りに縮み、`rows9` のコメントにある「the two modes recover by different paths」は確かめられない。CI は `--all-features` なので、PR の CI では軸は効いている。
- 修正案: `rows9` か `dt9_reload_law_steps` に、step の軸は `fault-injection` のときだけ効くと 1 行書く（またはその軸の行を cfg で絞る）。

### m2（Minor）: 生成器の reach 系テストを PR で skip すると、PR では固定されない分岐が残る
- 根拠: PR 本文が自分で書いているとおり、`sheet_refused`、「何もしない sheet の draw」、unforced の save が自然に full rebuild に落ちる経路（`full <= rebased` だけ）は、どの行でも固定していない。main では全数で回るので挙動は守られるが、PR の CI では落ちない。
- 修正案: Issue #739 の残りか follow-up に、拒否される sheet op の L2 行（例: 唯一の sheet の delete）と「何もしない sheet」の行を 1 つずつ足す項目を書く。

### m3（Minor）: DT-7 の `none` 行は自分では何も確かめていない
- 根拠: `run7` は `key = None` のとき分岐全体を飛ばし、`check_compaction` しか回さない。session 2 の op が受理されたかも見ていない（`session_two` は `let _ = j.append` で捨てる）。コメントの「then the same save/replay checks」は `check_compaction` の中の検査だけを指す。
- 修正案: `none` 行でも `log().len()` が s2 の分だけ増えることを確かめるか、コメントを実際の検査に合わせる。

### Open questions への判断
- (1) 置き場所 `oracle1/dt79.rs`: 問題なし。
- (2) `dt8_mutant_rows` 15.7 s / `dt9_mutant_rows` 11.3 s: 全 mutant × 全行の総当たりで、殺した最初の行で打ち切っている（`find`）。殺した行だけを凍結すれば短くなるが、そうすると行を変えたときに「どれかの行が殺す」という性質が見えなくなる。今のままでよい。指摘にしない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 0）

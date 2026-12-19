# PR #639 レビュー（Opus, round 2）

対象: `impl/xlsx-journal-copy-sheet` @ `98090e3c2c4f6b07c349ae82a97f590e34b79821`
（round 1 は `04611db8`。読んだのは `git log 7c602ea2..98090e3c`。中身は main の取り込み（#637 D4）と修正コミット `98090e3c`）。
CI は `test, clippy, codegen --check` がまだ pending で、ほかのジョブは緑。手元では `journal::tests::copy` と手書き変異 3 つを回した。

## 結論（先に）

round 1 の M1 は塞がった。`STATE_GUIDS` は既定で off になり、twin を比べる oracle（7、8、13、14）の harness でだけ on になる。
replay がログの GUID を使わない変異（R3）は、新しいテストを含む 5 本で落ちるようになった。修正中に直された「replay で GUID が
足りないと `Op` になる」の修正（`sheets.rs` の `replayed ||`）は、logged GUID が渡るのが replay の中だけなので、ユーザーの誤りを
`Internal` にすることはない。Err ⇒ byte-identical も保たれている。新しい Major は無い。
**converged: yes**（Blocker 0 / Major 0 / Minor 1 / nit 0）。ただし、マージは CI の `test, clippy, codegen --check` が緑になってから。

## 前ラウンドの解消状況

- M1: 解消。`threads.rs` の `STATE_GUIDS` の既定が `false` になった。`StateGuids::on()` は `bisimulate`（oracle 13）、`check_compaction`（oracle 7）、
  `oracle8`、`oracle14_on` の先頭にある。`a_rebuild_with_os_guids_takes_the_logged_ones` が、OS から引いた GUID で rebuild したときの
  bytes、`comment_guids`、ログの GUID を確かめる。変異 R3 は 5 本で killed（下の表）。
- m1: 解消。`a_replayed_copy_with_guids_left_over_or_short_is_internal` は、GUID が余る場合と足りない場合の両方を見る。どちらも
  `Internal`、broken にならない、`Draw` に戻る、twin と同じ save になる、正しい GUID で append し直せる、ことを確かめる。ログを書き換えた
  rebuild が `Internal` になり broken になることも確かめる。変異 R2 と R4 はこのテストで killed。
- m2: 解消。C1 note の 3 s の内訳が、`R4` の再集計 約 1.5 s（C2 の item 3）と、新しいシートの rebase 約 2 s に直った。
- m3: follow-up として ADR に書かれた（oracle 11 の F/noise の op は Base の id でシートを指し、コピーのセルはどちらも持たない、という理由）。
  妥当と判断する。C2 か follow-up の Issue に入れること。
- m4: 解消。floor テストは `drive` の前後でカウンタを読み、rebuild の分を数えない。
- n1: 解消。常に真だった filter を削り、`close_epoch` と同じ規則だというコメントを付けた。

## 確かめたこと（指摘なし）

- **`replayed ⇒ Internal` の範囲**: `Journal::replay_guids` に値を入れるのは、本番では `replay.rs:330`（`replay_log` がログの `Copy` を
  replay するとき）だけ。ほかはテストの `Pair::finish`（`tests/mod.rs:1135`）で、受理されたコピーの番号にだけ値を入れる。
  live の append では `replay_guids` は `None` なので、`guid_source` は `Record` になる。そのため、ユーザーの誤り（重複名、範囲外の
  position、`NoSuchSheet`）は今までどおり `Op` になる。replay 中は、ログにある op は一度受理されたものなので、失敗はすべてログか replay の
  不整合であり、`Internal` が正しい。なお本番の `replay_log` は `Op` も `Internal` も `as_error` で同じ `Error` にするので、修正前でも rebuild と
  recover の結果（`Internal`、broken）は同じだった。違いが出るのは、`replay_guids` を入れた append（テストの経路）だけ。
- **broken の条件**: append が `Internal` を返すと `recover` が走り、replay が `Ok` なら broken にはならない。rebuild が失敗したときだけ broken に
  なる。新しいテストが両方を確かめている。Err ⇒ byte-identical は `Workbook::copy_sheet` の fork で守られている（失敗は fork 上で起き、
  `guid_source` は戻される）。テストは twin の save と比べている。
- **`StateGuids::on()` は漏れない**: `STATE_GUIDS` は `thread_local!` で、guard は drop で前の値に戻す（panic で巻き戻るときも戻る）。
  libtest は 1 テストを 1 スレッドで回すので、ほかのテストには見えない。`STATE_GUIDS` を guard を通さずに書くコードはもう無い（`grep`）。
  別スレッドを起こすテストは `poi.rs` の `thread::scope` だけで、これは twin を比べる oracle ではない（oracle 1 で、GUID は OS から引く）。
  逆に、twin の harness の中でスレッドを起こすと、その子スレッドでは off になる。今はそういう harness は無い。
- `the_structural_generator_draws_copies` は、カウンタの差を `drive` の前後でとる。`finish` の replay（JOURNAL_SAVE の twin）は `drive` の中で
  走るので、そこは数に入るかもしれない。ただし下限の意味は live の append の分だけ緩んでいて、round 1 の倍数のずれは無くなった。

## Findings

### m1（Minor）: replay が `replay.rs:330` と `sheets.rs:169` の間で失敗すると、`replay_guids` が残る。次の live の copy がそれを使う
- 根拠:
  - `replay_log` は `self.replay_guids = Some(..)` を入れてから `accept` を呼ぶ。`accept_sheet` が `take()` するのは、
    `formula_echo_texts()?`（`sheets.rs` の 165 行目付近。copy でも走る）の後。そこで失敗すると、replay は `Err` になり Journal は broken になる。
    しかし `replay_guids` は `Some` のまま残る。`truncate` は `broken = false` にして fast path か replay で戻る。残った truncate 後のログに
    copy が無ければ、値はそのまま残る。
  - 残った値は次の live の `copy_sheet` で `GuidSource::Replay` になる。プローブ（コミットしていない。前提の残った値は手で入れた）:
    `replay_guids = Some([1 つ])` の状態で既存の名前への copy（ユーザーの誤り）を append すると、
    `Internal { seq: 2, source: DuplicateSheetName("Sheet1") }` が返った（本来は `Op`）。数が合う正しい copy なら、OS から引かずに
    残った GUID を使い、`Record` にも残らない。
  - 起きるのは、replay 中の内部エラー（fault か panic）の後に truncate したときだけ。そのため Minor とする。
- 修正案: `replay()` の先頭と `truncate` で `self.replay_guids = None` にする。または `replay_log` で `accept` の後に、結果によらず
  `self.replay_guids = None` にする。そのうえで「`accept` の前に失敗した replay の後の live copy が `Record` を使う」ことを確かめる。

## 手書き変異（PR とは別）

`journal::tests::copy` に当てた。

| 変異 | 結果 |
| --- | --- |
| R3: `replay.rs` の `self.replay_guids = Some(guids.clone())` を消す（replay がログの GUID を使わない） | **killed**（5 本が落ちる。round 1 では偶然の 1 本だけだった） |
| R2: `sheets.rs` の `Replay(left) if left.is_empty()` を `if true \|\| ..` にする（GUID の使い残しを受け入れる） | **killed**（1 本） |
| R4: `sheets.rs` の `if replayed \|\| projection_failed ..` から `replayed \|\|` を外す（GUID 不足が `Op` に戻る） | **killed**（1 本） |

## 他の open PR との干渉

#641（ADR-0032 G2）が `journal/commit.rs`、`journal/mod.rs`、`journal/replay.rs`、`mutant_hooks.rs`、`workbook.rs`、`workbook/state_diff.rs` に触っている。
後からマージする側は main を取り込み直すこと（landing re-merge rule）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

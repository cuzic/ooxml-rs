# ADR-0029 レビュー（Opus, round 3）

対象: `plan/xlsx-drop-reopen` @ `84371d39bb04465070218d2b4ec18bb987abab11`
（`docs/adr/0029-xlsx-journal-drop-reopen.md`, revision 3）。
照合したもの: round 1・2 のレビュー、ADR-0024 §4.5、core の `package/rebase.rs`（`to_bytes_rebasable`、`rebase_of`、
`rebase_after_save`、`PartPlan`）、`package.rs`（`from_bytes_with`、`read_original_with_limit`、`read_current`、
`ensure_parsed`/`xml_part`、`write_with_compression`、`detached` の扱い）、`package/add.rs`（`Replaced` と `detached` を作る所）、
`error.rs`、xlsx の `rebase.rs`（`to_bytes_rebasable_against`）、`journal/commit.rs`（`save_inner`、`try_rebase`）、
`journal/replay.rs`（`SHADOW_MAX_PART_BYTES`）、`sheet_ops/copy_sheet.rs`、`registry/styles.rs`（`refresh_styles_registry`）、
open な PR #619。spike は回していない（コード読みで決まる論点だけ）。

## 結論（先に）

round 2 の M1 は解消した。`PartPlan` の 3 値はコードと一致する。`Keep` は `Raw` と「clean で detached でない `Parsed`」で、
どちらも元の archive（= Base）の entry を `raw_copy_file` で写す。`Tree` と `Bytes` は保存が書いた entry で、
宣言サイズは書いた長さである。`from_bytes_with` は part ごとの上限を見ず（合計の `max_package_bytes` だけ）、
上限は `read_original_with_limit` が読むときに効く。したがって「写した part が上限超えでも、Base が開けたなら出力も開ける」は成り立つ。
m1〜m5、n1〜n4 も対応した。新しい Blocker/Major は無い。
残りは Minor 1 と nit 3 で、R1/R2 の実装時に拾えばよい。**converged: yes**。

## 前ラウンドの解消状況

- M1: **解消**。§0 の 4、§1、§2（行を 2 つに分けた）、§4 の最後の段落、R2 の受け入れ条件（写した part のテスト、`Keep` も検査する変異）が
  「保存が書いた part（`Tree`/`Bytes`）だけ」で揃っている。コードとの照合:
  - `to_bytes_rebasable` の `match`（`rebase.rs:82–93`）で `Keep` になるのは `Raw` と clean・非 detached の `Parsed` だけ。
    `detached` は `Parsed` にしか付かない（`add.rs:1471`、`:1509`）。`Keep` の entry は `archive.by_index_raw(part.index)` の生コピーで、Base のバイトそのもの。
  - `Tree` の木は Base から上限の下で parse されたもの（`ensure_parsed` → `parse_current`）。`Bytes` は op が作ったバイトで、
    Base の part を写す op（`copy_sheet` の printer settings など）は `read_part`（上限つき）で読むので、上限超えはその op で拒否される。
    したがって、書いた part が上限を超えるのは、セッションが育てたか、上限を超えるバイトを渡したときに限る。ADR の書き方と一致する。
  - `plans` は `self.parts` の順で、出力の entry も同じ順に書かれる。`rebase_of` のループの `i` で plan と entry を対応づけられる。
  - `from_bytes_with` は entry の宣言サイズを合計するだけで、part ごとの上限は見ない（`package.rs:272–280`）。
    上限超えの `Keep` を持つ Base が開け、出力も開ける。R2 の core テスト（上限を下げた `ParseOptions` で開いた package の `Keep`）も作れる。
- m1: 解消。`SaveStep::Serialize` の位置（`commit.rs:829`）では `new_base` ができている。thread-local に記録できる。
  core の `Error` は `PartialEq` ではないので、「field for field」は `assert_matches!` で束縛して比べることになる（実装上の注意のみ）。
- m2: 解消。全域の行（`Malformed`）と、「ループは覚えるだけ、decline は Strict の後」が書かれた。core の順序テストも足された（ただし n2）。
- m3: 解消。R1 で「`sst_after` が `None` なら `full`」、R2 で「failed count read は full の経路の `base_counts_and_memo`」と揃った（ただし n3）。
- m4: 解消。hook を残したままの再試行と、hook を外した新しい Journal の 2 段にした。written part は「Base では上限以下」と明記した。
  comments は open で読まれない（`comment_guids_scanned` は遅延）ので、例として成り立つ。
- m5: 解消。代わりの道（plan の assert + 別 op での 2 回目の保存）と、作れない場合の扱いが書かれた。
- n1: 解消（#619 を名指しし、`outcomes().1` の扱いを書いた。#619 はまだ open）。
- n2: 解消（3 回まで、超えたら印を付けて報告）。
- n3: 一部（§6 に一覧を足したが、直前の文が残っている。下の n1）。
- n4: 解消。

## Findings

### m1（Minor）: §0 と §3 は ADR-0024 §4.5 を例外のない規則として引くが、§2 は到達できる「バグでない」保存の失敗を残す。例外を明文化する
- 根拠:
  - §0 の 4 は、写した part を検査しない理由を「failure without a bug, which §4.5 does not allow」とする。§3 も「the failure is a bug」と §4.5 を引く。
  - 一方で §2 の `PackageTooLarge` と、書いた part の `PartTooLarge` は、公開 API から到達でき、バグなしに受け入れた Journal の保存を失敗させる。
    `PackageTooLarge` は今もあるが、`PartTooLarge` はこの ADR が新しく足す。
  - 二つを分けているのは「セッションが育てたもので、`truncate` やログを減らせば直せる」か「何をしても直せない」かである。
    ADR の本文はこの区別を書いておらず、§4.5 の文面だけを読むと、書いた part の拒否も §4.5 に反するように読める。
  - §3 の「The reachable failure, `PackageTooLarge`, pays the same today」は、到達できるもう一つの失敗（`PartTooLarge`）を挙げていない。
- 修正案: R2 の ADR-0024 への post-acceptance note に「§4.5 の例外: 保存が書く出力のサイズ上限（`PackageTooLarge`、書いた part の `PartTooLarge`）。
  ログを減らせば保存できる。Base から写すだけの part は例外にしない」と書く。§3 の文に `PartTooLarge` を足す。R2 の中で直せる。

### nit
- n1: §6 R1 の「After R1 only core declines and the Reopen policy reopen.」（`outcomes()` の段落）が、すぐ後の round 2 n3 の一覧
  （core の decline、失敗した `rebase_after_save`、失敗した refresh、Reopen の policy）と食い違う。前の文を消すか、一覧を参照させる。
- n2: §4 の最後の段落は core の decline が「メタデータの検査の後」と読めるが、それが言えるのは `PartTooLarge` だけである。
  `SpanLimit` と `DeferredNodes` は `to_bytes_rebasable` の `serialize_for_rebase` で `rebase_of` より前に decline する。
  Journal の `source` はメタデータの open が決めるので影響は無い。`RebaseDeclined::reason` の順序の記述を `PartTooLarge` に限ると書けば足りる。
- n3: R1 の「`sst_after` が `None` のとき、plan を serialization の前に `full` に格上げする」は、plan が `to_bytes_rebasable_against` の戻り値なので文字どおりにはできない
  （`sst_after` はその前に分かるので、引数で渡すか、戻った plan に印を付ける）。また R1 の時点では、この保存で旧順序の refresh
  （`commit.rs:840` の `sst_after.is_none()`）が serialization と core rebase の間に走る。`refresh_styles_registry` は `xml_part`（`Raw` → `Parsed`、generation は上げない）しか使わないので
  `rebase_after_save` の `fits` 検査は通るが、R1 の実装者がこの組み合わせを意識するよう一言あるとよい。§2 のとおり到達しない経路なので、テストは要らない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 3）。m1 と n1〜n3 は R1/R2 の実装時に拾う
（m1 と n2 は R2、n1 と n3 は R1）。

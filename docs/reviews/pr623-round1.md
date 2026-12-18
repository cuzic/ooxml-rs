# PR #623 レビュー（Opus, round 1）

対象: `impl/xlsx-drop-reopen-r1` @ `f97870127261b75702eb9b1cda1202ca9ff737d5`
照合したもの: ADR-0029（§1、§2、§3、§6 R1、post-acceptance note R1）とその review round 1〜3、ADR-0024 の R1 note、
`rebase.rs`（`to_bytes_rebasable_against`、`rebase_after_save`、`rebuild_from_package`）、`journal/commit.rs`
（`save`、`save_inner`、`try_rebase`）、`journal/replay.rs`（`open_shadow`、`configure_shadow`、`recover`）、
`journal/mod.rs`（`settle`、`Journal::open` の counts）、`journal/public.rs`（`enter`）、`workbook.rs`（`load_package`）、
`registry/strings.rs`（`base_counts_and_memo`、`sst_counts_after_compaction`、`compact_sst_with`）、Python binding の `handles.rs`。
手元: `journal::tests::rebase::`、`full_rebuild_forced`、`journal::tests::read_counts`（92 passed）と手書き変異 3 つ。CI は全緑（読んだだけ）。

## 結論（先に）

full rebuild は reopen と同じ読み方をしている。`from_package` は `Workbook::from_bytes` の後半そのもので、続く
`configure_shadow` → `base_counts_and_memo` → `sst_scan = shared` は reopen 分岐（`open_shadow` + `base_counts_and_memo`）と同じ。
placeholder は、失敗時は `poisoned` で塞がれ、Journal が reopen（失敗すれば `recover` の replay）で shadow ごと捨てる。panic 時は
`save` が先に置く stale mark を次の呼び出しの `settle` が replay するので、公開 API から placeholder には届かない。
エラーの種類と順序は main と同じ（下の「確認したこと」）。手書き変異 2 つ（PR 側と別）はどちらも殺された（3 つ目の n3 の格上げを消す変異は、到達しない経路なので生き残る）。
Blocker/Major は無い。Minor 2、nit 3。**converged: yes**。

## 前ラウンドの解消状況

PR の round 1 なので無し。ADR round 3 から R1 に回された n1（§6 の文）と n3（`sst_after` が `None` の格上げ）は対応済み
（n3 の扱いは下の「確認したこと」3）。

## 確認したこと

1. **full rebuild = reopen**: `load_package(pkg, false)` は `from_bytes` と同じ `allow_empty = false`。`*self = wb` で消える
   shadow 固有の状態（`fault`、`removed_sheet_ids`、`table_high_water`、`objects`、memo）は reopen でも消える。`configure_shadow` は
   `if full` の前に走る。shadow の package は `open_shadow` と同じ `ParseOptions` で作られている（テストの `SHADOW_MAX_PART_BYTES` も同じ）。
2. **placeholder と poisoned**: `Package::from_bytes(TEMPLATE)` が失敗したら `self.pkg` は置き換わらない。`from_package` が失敗したら
   `poisoned` が立ち、`try_rebase` は `None`、save は reopen に落ちる。reopen が成功すれば shadow は置き換わり、失敗すれば `?` で
   `save` の `Err` → `recover` が旧 Base から replay する。`settle` は `check_poisoned` も見るので、どの公開 API も先に回復する。
   `from_package` が panic した場合、`poisoned` は立たないが、`save` の手順 2 で置いた `stale` が残るので、次の呼び出しの `settle`
   （読み取り API も `enter` 経由で通る）が replay する。Python binding では panic で mutex が poison され、トランザクション外は
   `HandlePoisoned` で止まる。
3. **round 3 n3**: `sst_after` が `None` になるのは `sst_counts_after_compaction` が `Err` のときだけ（part が `sst` でない、読めない）。
   同じ part は直前の R4（`compact_sst_with`）が読んでいるので、ADR §2 のとおり到達しない。serialization は `full` に依存しないので、
   戻った plan に印を付けるのは「前に格上げ」と同値。旧順序の refresh を `plan.is_none()` のときだけにした結果、full の保存では refresh が
   走らないが、その refresh のエラーは reopen の activation が同じテキストで出す（main の `try_rebase` のコメントと同じ前提で、vouched
   の deferred 経路が既に頼っている）。したがって Err の種類は main と同じ。
4. **Err ⇒ byte-identical**: 保存の `Err` は今までどおり reopen（`open_shadow`、`base_counts_and_memo`）か R3〜serialize から出る。
   full 経路は失敗を飲み込んで reopen に落ちるだけで、新しい `Err` を作らない。Base・ログ・mark は swap まで変わらない。
5. **固定ケース**: shadow を直接いじる方法（media の `set_part`、`census.block` の注入、`calcChain` の `force_rerender`、
   `metadata.xml` の書き換え、OLE 関係の追加）は ADR §6（round 2 m5）の代替手順に沿う。各ケースで同じ inject を「前の出力で開いた新しい
   Journal」にも掛けて比べ、Reopen とのバイト一致も見ているので、inject が保存の結果を作っていないことも確かめられている。
   census block のケースは「出力に block が無い」形しか作れない（出力に block が残る形は、どの op も `check_editable` で拒否される）。
   PR 本文と ADR note にその旨がある。
6. **計測**: マシンは 32 コアなので、負荷 14.7 は半分以下。ADR の再計測の閾値（16）を超えた行は無い。5.14× の行は負荷が上がった
   区間で、同じプロセスの 2 回目（3.81×）と逆順（4.09×）が spike と一致する、と note に書いてある。判断（full は reopen より安い）は
   どの組み合わせでも変わらない。

## 変異テスト（手書き、コミットしない）

| 変異 | 結果 |
| --- | --- |
| A: full 経路で `configure_shadow` を呼ばない（`if !full { configure_shadow }`） | **killed**（16 件。固定ケース全部、forced oracle 4 本、`the_forced_switch_makes_a_vouched_save_full` など） |
| H: full 経路で core rebase を飛ばし、旧 original のままの package を `from_package` に渡す | **killed**（17 件。2 回目の保存が core に断られて reopen し、「reopen しない」の assert で落ちる） |
| C: round 3 n3 の格上げ（`p.full = true`）を消す | **survived**（92 passed）。到達しない経路なので想定どおり（n1） |

PR が「同値」とした変異（full 経路で `sst_scan = shared` を落とす）について: `sst_scan` は次の `SharedStrings::activate_with`
（`compact_sst_with`、`edit.rs` の activation）に渡るキャッシュで、`None` なら全シートを数え直す。数え直しと共有スキャンの一致は
`VERIFY_OPEN_COUNTS` の assert が見ているので、**出力については同値**という判断は正しい。ただし読み取り回数は変わる（m1）。

## Findings

### m1（Minor）: full 経路の「open と同じキャッシュ」（`sst_scan`、style memo）を見るテストが無い
- 根拠: `try_rebase` の full 分岐は `self.shadow.sst_scan = shared` と memo（`save_inner` の `if defer || full { new_memo = memo }`）を
  open と同じにする。どちらを落としても出力は同じで、次のセッションが全シートを読み直すだけになる（#605/#613/#616/#617 で直した類の
  退行）。PR は `read_counts.rs` の保存を「vouched 経路に留まる」と固定したので、full 経路の読み取り回数を測るテストが無い。PR 本文の
  変異（`sst_scan` を落とす）が生き残るのはこのため。
- 修正案: `read_counts.rs` に `force_full()` の下で 1 ケース（full の保存の後、次のセッションの文字列 activation と次の保存が読む
  シート数が reopen 後と同じ）を足すか、full の保存の後に `shadow.sst_scan.is_some()` と `style_scan.is_some()` が fresh open と
  一致することを `full_sessions` で assert する。

### m2（Minor）: 「エラーは変わらない」という記述が、R1 で走らなくなる reopen の検査を書いていない
- 根拠: ADR-0029 note R1 (a) と PR 本文は「No public API, error or output byte changes」とする。ADR §6 R1 自身は「reopen だけが
  走らせていた検査（§1 "What `Ok` guarantees"）は、これらの出力ではもう走らない」と書いている。つまり unvouched の保存で、open 時に
  読まれる part が `max_part_bytes` を超えるように書かれた場合、main は reopen の `PartTooLarge` で `Err`、R1 は `Ok`（R2 の core の
  検査で `Err` に戻る）。到達には 1 GiB 超の part が要り、vouched の保存は main でも `Ok` なので、挙動の穴としては既知のもの。
- 修正案: note R1 (a) の最後の文を「output bytes は変わらない。reopen だけが走らせていた検査（§1）は unvouched の保存でも走らなく
  なり、R2 の `PartTooLarge` まで `Ok` になる」に直す。PR 本文の同じ文も。

### nit
- n1: round 3 n3 の格上げ（`sst_after` が `None` → `full`）を通るテストが無い（変異 C）。ADR §2 と round 3 が「到達しない経路なので
  テスト不要」としているので、そのままでよい。R2 でこの分岐が `Err` の経路になるときに、`sst_counts_after_compaction` を失敗させる
  test hook を足すと R2 の受け入れ条件と揃う。
- n2: full 経路の失敗（`from_package` の `Err` → poisoned → reopen）を通すテストが無い。R1 では reopen が救うので挙動は main と同じ。
  R2 でこれが `Err` ⇒ byte-identical の経路になるので、`RebaseFails` と同じ形の hook（`from_package` の直前で失敗）を R2 で足す。
- n3: ADR note R1 (d) の「agree with S2's spike figure」の 3.83× は S3 の provisional 表の値。「S3's provisional figure」に直す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 3）。m1・m2 は CI 通過で可の修正か、R2 での follow-up でよい。

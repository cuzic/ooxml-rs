# PR #639 レビュー（Opus, round 1）

対象: `impl/xlsx-journal-copy-sheet` @ `04611db8962964637f00443bf49d4450c1cba755`
（base `6c35b6ae`。ADR-0031 §0、§6、§7、§8、§9 C1、round 1 B1・round 2 M1・round 3 m1、post-acceptance notes と照合）。
CI（`test, clippy, codegen --check` ほか全ジョブ）は緑。長い oracle は回していない（PR の報告と CI を読んだ）。

## 結論（先に）

古い値が読み取りや保存に出る経路は見つからなかった。確かめたのは次のとおり。編集済みシートのコピーが carried marks を引き継ぐこと、
コピー元の記録済み strip（配列の結果セルを含む）がコピーに写ること、コピーのコピー、コピー後の元の編集・改名・削除、truncate、replay。
どれもプローブで保存結果と `read_range` を確かめた。`Workbook::copy_sheet` の分割は既定の出力・戻り値・エラーを変えない。
ただし、テストビルドだけで使う状態ハッシュ由来の GUID（`STATE_GUIDS`）は、既定で全テストに効いている。そのため GUID の replay
経路（owner 決定 Q4 (A)）を肯定側から確かめるテストが無い（M1）。replay がログの GUID を使わなくなる変異は、ほかの変異を確かめる
assert 1 つが偶然殺すだけだった。**converged: no**（Blocker 0 / Major 1 / Minor 4 / nit 1）。

## 前ラウンドの解消状況

初回のため無し。ADR の round 1 B1・round 2 M1・round 3 m1 は実装で守られている。B1 は `copy_inputs` が `structural_inputs(.., Some(seq))` を
コピー元に絞って写す。M1 は全位置を写し、`CopySkipsResultCells` が kill される。m1 はセル状態を読まない `structural_inputs` で、
呼び出しの前に読む。

## 確かめたこと（指摘なし）

- **プローブ**（`journal/tests/copy.rs` に一時的に追加し、コミットしていない。すべて通った）:
  - `num(F7)` → 名前の定義（epoch を閉じる。F7 は carried だけになる）→ `copy`: コピーの F7 に mark が付き、`dimension` が `A1:F7` になり、
    oracle 1 と replay も通る。
  - `copy(0→C1)` → C1 の H9 に書く → `Sheet2!A1` に書く → `copy(C1→C2)`: C2 の `dimension` が `A1:H9` になり、
    `Sheet2!A1+1` のキャッシュは消える。oracle 1、replay、cut 0..=4 での truncate の save も一致する。
  - 名前の定義 → `copy` → 元の A1 を書く → 元を改名 → `copy(copy→Copy2)`: 両方のコピーで `C2`/`C4` が `read_range` で Blank になり、
    oracle 1 と replay も通る。
- 引き継ぐ mark の条件は、`close_epoch`（`structural.rs` の carried の作り方）と同じ規則になっている。content は
  `t.content_seq ∪ c.content_seq`、style は live な `style_seqs` か carried の `style_seq`。
- `Identities` と `parts::collect` は `BTreeMap` を順に回すので、GUID を引く順序は決定的。GUID を引くのは `threads::guid` だけ
  （`condfmt::new_extended_rule_id` はコピーの経路に無い）。
- `copy_sheet` の fork より前のエラー（`NoSuchSheet`）では `guid_source` に触れない。fork の後はすべての経路で書き戻す。
  `the_product_change_keeps_the_default_output` と `the_guid_source_changes_no_byte_of_a_workbook_copy` が出力を固定している。
- 生成器の delete を「セッションで作ったシートだけ」に絞ったのは、以前の「n>2 なら末尾は追加したシート」という前提を、任意位置の
  コピーの下で保つためで、Base シートの delete の範囲は以前と同じ。
- CI 時間: `test, clippy, codegen --check` は 35.4 分（main の `6c35b6ae` では 32.5 分）。floor の引き上げ（180/200/320）と
  新しい floor テスト（256 ケース）で +3 分。許容範囲と判断する。

## Findings

### M1（Major）: `STATE_GUIDS` が既定で全テストに効くため、GUID の replay 経路（§6.3、Q4 (A)）を肯定側から確かめるテストが無い
- 根拠:
  - `threads::STATE_GUIDS` の初期値は `true` で、`Record` の GUID を `(comment_guids, これまでに引いた GUID, attempt)` のハッシュから作る。
    replay がログの GUID を使わずに `Record` で引き直しても、同じ前置きの状態から同じ GUID が出る。そのため、1 つの Journal と
    その replay を比べるテストは、すべて GUID の取り違えを見られない。該当するのは `replays()`、
    `a_copy_of_a_sheet_with_a_thread_logs_its_guids_and_replays_them` の rebuild と truncate のループ、
    `the_structural_generator_draws_copies` の rebuild、生成器の oracle 12/14。
  - 変異 R3（`replay.rs` の `self.replay_guids = Some(guids.clone());` を外す。つまり replay がログの GUID を使わない）を
    `journal::tests::copy` と `the_structural_generator_draws_copies` に当てた。落ちたのは `two_copies_take_their_own_guids_in_one_replay`
    だけで、それも `CopyForkConsumesQueue` で壊れるはずだという assert が成り立たなくなったための偶然の kill だった。
    replay の等価性を肯定側で確かめる assert は 1 つも落ちなかった。
  - OS から引く GUID で replay を確かめるテストは `mutant_copy_redraws_guids_is_killed_by_replay` だけで、これは mutant switch
    （`sheets.rs` の `redraw`）を通る経路しか見ていない。`replay.rs` から `accept_sheet` へ GUID を渡す経路を見るテストは無い。
- 修正案:
  - `STATE_GUIDS` の既定を `false` にし、twin を比べる oracle（7、8、13、14、compaction）の harness でだけ `true` にする（Open question 1 への回答）。
    1 つの Journal とその replay を比べる検査（`replays()`、floor テスト、oracle 12）は OS から引いた GUID で回す。
  - そのうえで、`a_copy_of_a_sheet_with_a_thread_…` に「OS から引いた GUID で rebuild しても bytes と `comment_guids` が同じ」という
    assert を足し、変異 R3 が落ちることを PR に書く。

### m1（Minor）: Journal 側で「replay がログの GUID を使い残した」ときの `Internal` を確かめるテストが無い
- 根拠: 変異 R2（`sheets.rs` の `GuidSource::Replay(left) if left.is_empty() =>` を `GuidSource::Replay(_) =>` にして、使い残しを受け入れる）は
  `journal::tests::copy` と floor テストをすべて通った。`the_guid_source_changes_no_byte_of_a_workbook_copy` が見ているのは
  `Workbook` だけ。不足の側（`Malformed` → `Internal`）も、Journal の水準では確かめられていない。
- 修正案: ログの `guids` を 1 つ増やしたものと 1 つ減らしたものを作って `rebuild()` を呼ぶ fixed case を足す。
  `Err` になること、Journal が `broken` か回復可能かという既存の規則どおりであること、`guid_source == Draw` に戻ることを確かめる。

### m2（Minor）: Journal 保存の 3,057 ms のうち約 1.5 s は C1 自身の `sst` 再集計で、note の「epoch の rebase」という説明は半分しか合っていない
- 根拠（手元で計測。release、`OOXML_KR_ONLY=copy_sheet,add_sheet OOXML_J1G_ROWS=100000 OOXML_C6_RUNS=1 OOXML_PHASES=1`、
  負荷平均は前 7.4、後 8.6 で高め。比率だけを使う）:

  | 計測 | copy_sheet | add_sheet |
  | --- | ---: | ---: |
  | save+rebase | 3,162 ms | 413 ms |
  | 逐次の `to_bytes` | 268 ms | 122 ms |

  copy_sheet の save の phase 別内訳:

  | phase | 時間 |
  | --- | ---: |
  | `R4` | 1,107 ms |
  | `scan:scan_sheet` | 408 ms |
  | `serialize` | 292 ms |
  | rebase 側の `formula_census` | 717 ms |
  | `rebase_after_save` | 836 ms |
  | rebase 側の `scan_sheet` | 399 ms |
  | `refresh_styles_registry` | 435 ms |

  `R4` と最初の `scan_sheet` は、`commit.rs` の `writes` に `SheetLogged::Copy => true` を足したことで起きる。コピーの `t="s"` を数えるため、
  全シートを数え直している。rebase 側の約 2 s は、10 万行の新しいシートの census と style registry で、行の多いシートを足せば必ずかかる。
  `add_sheet` の空シートでは出ない。
- 判断: C1 の退行（正しさ）ではない。コピーの `t="s"` はコピー元と同じ数なので（§8 の item 3 の議論と同じ）、C2 の item 3 に
  「Journal の R4 もコピー元の数を足すだけにする」を含めれば 1.1〜1.5 s は消える。rebase の census は §8 item 4 の
  「copy の census slice を一度だけ」と同じ種類の問題。
- 修正案: post-acceptance note の「(the epoch's rebase over the copied sheet)」を上の内訳に直し、C2 の Issue に R4 の項目を書き足す。

### m3（Minor）: Open question 2: oracle 11 across epochs（`AOp`）にもコピーを入れるべき
- 根拠: ADR §9 が「生成器に入れる」と名指ししているのは `case_s` と `structural_case_s` で、この PR はどちらも満たしている（規則違反ではない）。
  ただし N と R は `AOp::Names` / `AOp::Table` を足している。さらにコピーは、Base の無いシートに carried mark を作る最初の epoch-closing op で、
  「epoch をまたいでコピーのセルに書き戻す」（R2 が Base の無い carried セルの snapshot へ戻す）という形は oracle 11 でしか生成されない。
  `CopyNoEpoch` の fixed case はコピー元への書き戻しだけを見ている。
- 修正案: `AOp::Copy`（`Sheet1` を末尾へコピーし、以後の F/noise の op がコピーのセルにも当たる）を足す。この PR で入れるのが重ければ、
  C1 の follow-up の Issue にする。

### m4（Minor）: floor テストの `pending` / `marks` は rebuild の replay も数えるので、実際の約 2 倍になる
- 根拠: `COPIES` は `copy_marks` と `accept_sheet` が呼ばれるたびに増える。floor テストは各ケースで `rebuild()` を呼ぶので、
  同じコピーが 2 回以上数えられる（PR 本文の「with recorded source strips」「with inherited marks」の数も同じ）。
  下限の 5 / 10 は、半分にしても今の生成器なら満たしそうだが、下限の意味がずれる。
- 修正案: rebuild の前後でカウンタを読み、live の append の分だけを数える。

### n1（nit）: `copy_inputs` の style 条件の `.filter(|_| t.differs || c.is_some())` は、直前の `continue` と同じ条件なので常に真。
削るか、`close_epoch` と同じ規則だとコメントに書く。

## 手書き変異（PR とは別）

| 変異 | 当てたテスト | 結果 |
| --- | --- | --- |
| R1: `copy_inputs` が `carried` を見ない（`tracked.keys()` だけ） | `journal::tests::copy` と `the_structural_generator_draws_copies` | **killed**（`a_copy_then_truncate_before_it_replays_without_it`、floor テスト、プローブ） |
| R2: Journal が replay の GUID の使い残しを受け入れる | 同上 | **survived**（m1） |
| R3: replay がログの GUID を `accept_sheet` に渡さない | 同上 | 偶然の kill だけ（`two_copies_…` の `CopyForkConsumesQueue` の assert）。M1 |

## 判定
converged: no（Blocker 0 / Major 1 / Minor 4 / nit 1）

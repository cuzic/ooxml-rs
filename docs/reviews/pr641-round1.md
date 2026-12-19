# PR #641 レビュー（Opus, round 1）

対象: impl/xlsx-text-memo-g2 @ 9a005b666681197006986104b02b30a9d0550d0d

## 結論（先に）

Blocker・Major は見つからなかった。同じ `SourceId` が別のバイトを指す経路を探したが、見つからなかった。
Base の代入は `publish` の 1 か所（`commit.rs:918`）だけで、id は `WorkbookRebase::archive_id()` から取る。
replay はすべて `open_shadow(base.0, base.1)` を通る。`rekey` は新しい archive 以外の entry を落とす。
このため、id の付け替え忘れが 1 つあっても、古い entry に届く経路は残らない（下の変異 A）。
Minor 1 件と nit 2 件。**converged: yes**。ただし Open question（性能）は owner の判断が要る。
推奨は **(B)**（根拠と計測は下）。

## 前ラウンドの解消状況

初回。ADR round 1 の m5（Base を 1 つの値で持つ）と n2（`TextScan` の `Option` フィールド）は実装に入っている。
`base: (Arc<[u8]>, ArchiveId)` と `TextScan { ids, max_s, shared }` のすべてが `Option`。

## 確かめたこと

- **同じ id が別のバイトを指す経路（重点 1）**
  - `self.base` に代入しているのは `publish`（`commit.rs:918`）と `open` だけ（grep）。`open_shadow` の呼び手は
    `open` と `replay_inner` で、どちらも Base の id を渡す。テスト用の `SHADOW_MAX_*` の経路でも `from_bytes_under`
    を通る。`recover`、`rebuild`、`truncate` の replay はすべて `replay()` → `replay_inner` を通る。
  - rebase 後の付け替え: `output_scans` は C7 の後、シリアライズの前に取る。その後、shadow を変えるのは
    `set_deflate_level` だけ。`rekey` は core の rebase の後に `current()` で新しい id を読む。
    full rebuild では `rebuild_from_package` が memo を移し、`rekey` は rebuild 後の package で動く。
  - fork は memo と archive id をそのまま複製する。entry はテキストをキーにしているので、fork 側で編集しても正しい。
  - 失敗した save: `rekey` より前の失敗では、Base の entry がそのまま残る（正しい）。`rekey` より後の失敗は m1 を参照。
  - 部分的な entry（n2）: `ids` が無い entry は `kept` の条件（`ids.is_some()`）で読み直しになり、`max_s` だけが delta に
    使われる。後続の refresh は `merge` で `ids` を埋める。`shared` が無い clean な entry では `shared_now` が `None` を
    返し、シートを読む。
  - M4 の `edited_shared`: 変異 D（下）で、`VERIFY_SST_SCAN` と `VERIFY_OPEN_COUNTS` が次のセッションの誤りを捕まえることを確認した。
- **退役させた変異（重点 2）**: `KeepScanMemoOnError` が守っていた「出力の memo が Base のテキストに使われる」誤りは、
  キーがテキストなので起こらない。退役は妥当。`ScanMemoIgnoresDetached` と `OutputMemoIgnoresDetached` は
  `TextMemoByName` で表現し直されている（clean で detached な木も、source id が同じなら同じテキストなので正しい）。
  `views_only` の 2 つの変異は、`restaged_views_only_save_is_right` が変異なしで `true` を返すことを確かめたうえで
  `false` を期待している。殺す経路の付け替えは妥当（nit n2 を参照）。
- **read_counts の固定値（重点 3）**: 既存の行は変わっていない。新しい `full:` の 5 行は手元で一致した
  （`read_counts`、`views_only`、`style_scan`、`sst_scan` の 44 件が通った）。`full: save after num` = `[1,3,1,1,4,0,0,0]`
  は、M4 の count delta があって初めて `sheet_scan`/`sst_sheet` が 0 になる（(B) では `0 -> 2` になる。下を参照）。
- **他の open PR**: #639 が `journal/{commit,mod,replay}.rs`、`mutant_hooks.rs`、`workbook.rs` に触る。後からマージする側が取り込むこと。
- **CI**: レビュー時点で `test, clippy, codegen --check (Rust 1.99)` は pending。それ以外の 12 ジョブは緑。

## 変異（PR とは別、手書き、コミットしない）

| 変異 | 結果 |
|---|---|
| A. `publish` が rebase した出力に古い Base id を付ける（`self.base = (new_base, old_id)`）。PR が「テストしていない」とした変異 | **死ぬ**: `sst_scan::a_string_write_takes_the_open_counts`（ヒット数）、`style_scan::a_failed_save_keeps_the_text_memo`（`archives() == {base.1}`）。`VERIFY_*` の panic は出なかった。`rekey` が古い archive の entry を落とすので、この変異で起きるのはヒットの減少だけで、古い値は返らない |
| B'. `output_scans` が、再描画したシートの `shared` を delta なしで元のテキストの値のまま運ぶ | **死ぬ**: `rebase.rs` の 5 件（`VERIFY_SST_SCAN` `strings.rs:220`、`VERIFY_OPEN_COUNTS` `strings.rs:599`） |
| プローブ: `SaveStep::Rebase`（`rekey` の後）で save を失敗させる | Base は変わらない。memo には未公開の出力の archive の entry しか残らず（`archives={53}`、`base=28`）、次の save の memo ヒットは 0。古い値は返らないが、m1 を参照 |

## Findings

### m1（Minor）: `rekey` の後で save が失敗すると Base の entry が消える。「A failed save changes no entry」と食い違う
- 根拠: `try_rebase` は、`rebased?` の直後（`commit.rs:359`）に `rekey` を呼ぶ。`rekey` は新しい archive 以外の entry を落とす。
  その後に失敗しうる処理が本番にもある: full の `base_counts()`、deferred refresh、`base_style_counts()`。そこで失敗すると
  `recover` は Base を Base の id で開き直すが、memo には公開されなかった出力の entry しか無い。プローブ
  （`SaveStep::Rebase`）では、次の save の `SCAN_MEMO_HITS` が 0 だった。正しさは保たれる（その id は二度と開かれない）が、
  ADR note と PR 本文の「A failed save changes no entry」と合わず、失敗の後の save は全部を読み直す。
- 修正案: `rekey` では落とさず、出力の entry を足すだけにして、古い archive の entry は `publish` で落とす
  （`retain(archive == shadow.pkg.archive_id())`）。または、note の文言を「rekey の後の失敗では Base の entry を失う
  （性能だけ）」に直す。どちらにしても `SaveStep::Rebase` のテストを 1 本足す。

### n1（nit）: PR 本文の「古い id のまま publish はテストしていない」は事実と違う
- 変異 A は既存の 2 件で死ぬ。しかも `rekey` が落とすので、古い値を返す経路にはならない（2 つの防御が重なっている）。
  note に「`publish` と `rekey` のどちらか一方が正しければ古い値は返らない」と書いておくと、次の変更で片方を外しやすい。

### n2（nit）: `restaged_views_only_save_is_right` は `catch_unwind` で、どの panic も「殺した」と数える
- 変異なしで `true` を assert しているので誤検出にはならない。ただし、変異と関係のない panic でも合格する。
  期待する panic の文言（`VERIFY_VIEWS_ONLY` か `check_shadow` の Err）を確かめると、殺す経路が固定できる。

## Open question（性能）への推奨: **(B)**

計測（release、`tools/heavy.sh`、`save_fixed_cost`、100,000 行、1 回あたり median of 3。3 つのバイナリを交互に実行。
1 分平均の負荷は 11.6。2 巡目は負荷 96 になったので捨てた）:

| 変種 | no-op | one write | insert_rows |
|---|---|---|---|
| PR head (A) | 146.3 | 252.0 | **1,387.9** |
| (C) 試作: `SharedDelta::walk` で、`<` の後に `t` を含まないタグでは `old_tag` を呼ばない | 152.9 | 271.4 | 1,223.5 |
| (B) `output_scans` で `shared` を `None` にする（1 行） | 140.9 | 257.3 | **1,059.1** |

（PR 本文の main は 1,071 ms。）

根拠:
1. **コストは毎回、得は条件付き**: count delta は、大きなシートを再描画するすべての save（行・列の挿入と削除）で
   約 330 ms かかる（head と (B) の差）。得をするのは、次のセッションが文字列 registry をもう一度起動して
   （構造操作、replay、full rebuild）、しかもそのシートがその時点でほとんど編集されていない場合だけ。よくある
   「同じシートに insert → save → insert → save」では、2 回目の R4 でどのみち同じシートを delta で歩く。
   `save_fixed_cost` の insert ケースがまさにこの形で（最初の save の count が、insert save の R4 で使われる）、
   それでも (B) が速い。delta の walk（`old_tag` が再描画したタグごとに quick_xml を回す）が、`scan_sheet` と同じくらい重いためである。
2. **(C) だけでは戻らない**: 試作の絞り込みで約 160 ms 縮むが、main より +14% 遅いまま。`old_tag` 以外の部分
   （ノードの走査、`keep`、gap の読み取り）が残るため。ADR §8 の「text memo の読み取りは今と同じ」と、G2 の受け入れ条件の
   計測（before/after）は満たさない。
3. **(B) の影響は小さく、局所的**: 手元で (B) を当てると、変わるのは新しく足した phase の固定値だけだった。
   `full: save after num` と `full: string` が `sheet_scan 0 -> 2, sst_sheet 0 -> 2`、`sst_scan.rs` の `second` が
   `[…,2,…,2,…] -> […,1,…,1,…]`。main の固定値はどれも上がらない（full rebuild は main では 9 part・3 シートを読んでいた）。
   正しさの検査（`VERIFY_SST_SCAN` など）は (B) でも通った。

やること（(B) の場合）: `output_scans` の `shared` を `None` にする。ADR-0032 の G2 note に「§3 の count delta は運ばない
（計測: insert save +24%、得は次のセッションの再起動に限られる）」と書く。上の 3 か所の固定値を直す。
`TextScan.shared` と `edited_shared` の R4 での使い方（同じセッション内の delta）はそのまま残る。

follow-up（任意）: (C) の絞り込みは、(B) と別に R4 の `edited_shared` も速くする。`old_tag` を飛ばすと、名前が食い違うときの
`opaque` 判定も飛ぶ。ただし `t` を持たないタグは数え方に影響しないので、数は変わらない。手元では、`sst_scan`・`style_scan`・
`rebase`・`read_counts` の検査はこの試作で通った。入れるなら、この論証と `a_prefixed_t_in_an_old_tag_is_not_counted` の
仲間（`t` を持たない接頭辞付きタグ）のテストを付ける。さらに、StyleDelta と SharedDelta を 1 回の walk にまとめれば、
count delta を運ぶ案 (A) をもう一度測り直す価値が出る。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）。マージの前に Open question（性能）への owner の判断が要る。推奨は (B)。

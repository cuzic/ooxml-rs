# PR #544 レビュー（Opus, round 1）

対象: perf/xlsx-ej-rebase-sheetrels @ d204f77421e9e2d72f8cfe044a16517f1f06a8e6

## 結論（先に）
converged: yes。Blocker も Major も見つからなかった。規則（Base とのあいだで hyperlink 以外の関係が Id・型・target・mode まで等しいこと）は保守的で、
シートの rels から派生状態を作るのは `SheetContext` だけだった（`load_context`。読むのは table・pivot・queryTable の関係だけで、どれも規則で Base と同じことが保証される）。
rId の割り当ては core の `RegistryPlan::add_relationship` が行い、入力は現在の rels、`removed_rel_ids`（rebase で消える）、
シート XML の `r:id` だけ。このため rebase 後の割り当ては Reopen 後と同じになる。プローブでも出力は Reopen とバイト単位で一致し、各保存後のホワイトボックス比較も通った。

## 前ラウンドの解消状況
なし（round 1）。

## 確かめたこと
- **差分の取り方**（`hyperlink_only_sheet_rels`）: hyperlink 以外の関係を Id 順に並べて `Relationship` の `==`（id, rel_type, target, target_mode）で比べる。
  - 同じ Id を hyperlink 以外の型に付け替えたら: hyperlink 以外が増えるので拒否。
  - 削除した drawing や comments の Id と hyperlink の Id がぶつかったら: 割り当ては同じセッションで消した Id を使わない。消した関係がもともと hyperlink 以外なら差分になって拒否。
  - TargetMode が変わったら: hyperlink 以外なら差分になる。hyperlink ならそれを読む派生状態はない。
  - 関係が 1 つもなかったところから rels part を作ったら: `relationships()` は空を返す。プローブで rebase されることと、Reopen と一致することを確かめた。
  - どちらかの rels が読めなければ `continue`（保証しない）。Base が開けなければ何も保証しない。どちらも安全側。
- **割り当ての状態**: `Package` が rels について持つ状態は `removed_rel_ids` だけで、rebase で消える（core の mutant `RemovalHistoryKept` で確認済み）。
  hyperlink の関係を消す経路はシートの rels には無い（`remove_hyperlink` は関係を残す。`images/mod.rs:925` の削除は drawing の rels に対してだけ）。
- **プローブ**（ローカルで実行し、コミットはしていない）。どちらも `SavePolicy::Reopen` と `Rebase` で同じ操作を流し、各保存の出力をバイト比較し、`check_shadow` と `compare` を各保存後に確かめた。全部一致した。
  1. 2 つの Base（a: oracle。b: シートに外部リンクがあり、さらに内部向けの hyperlink 関係 `rId9 Target="#Sheet2!A1"` を足したもの）で、次の 12 回の保存。
     リンクを追加。Sheet2 を改名してリンク（`set_relationship_target` で rId9 の付け替えが起きる）。Sheet1 と Sheet2 の両方にリンク（Sheet2 には rels を新しく作る）。
     同じセルで remove→link を 2 回。値だけ。行挿入とリンク。表とリンク（fallback）。表のあとにリンク。改名だけ。値とリンク。画像とリンク（fallback）。画像のあとにリンク。
     rebase は 10 回、fallback は 2 回で、どちらも想定どおり。
  2. 画像が 1 つある Base で、`RemoveImage` とリンク（drawing 関係を失うので fallback）、次にリンク（rebase）、次に画像（fallback）。画像に割り当てた Id は Reopen と同じだった。
- **mutant**: `VOUCH_ANY_SHEET_RELS` は ADR の注記どおり方針を固定するだけのもの（hyperlink 以外の関係が増えるときは、必ず保証されない part も増える）。
  ただし関係が「消える」場合は規則だけが頼りになる。たとえば最後の画像を消すと drawing part は削除になって rerendered に入らない。
  この場合は `the_rebase_vouches_a_sheet_rels_part_only_for_hyperlink_relationships` の「a Base relationship lost」ケースが規則を固定している。
  `BASE_RELS_EMPTY` と `RebaseKeepsOldPackage` は名前の付いたテストで落ちる。
- `cargo test -p ooxml-xlsx --lib journal::tests::rebase`: 43 passed（debug）。
- 干渉: open PR #491（Cache Journal resolved XF comparisons）が journal 側に触れている。衝突は merge 時に確認すること。

## Findings
### m1（Minor）: シート改名で既存の hyperlink 関係が付け替わる経路に、コミットされたテストが無い
- 根拠: 既存の関係が書き換わったうえで保証される唯一の経路は、`sheet_ops` の `set_relationship_target`（L71、内部 target `#Sheet!A1`）。
  PR のテストは関係の追加しか通っていない。プローブ 1(b) では挙動が正しかった。
- 修正案: プローブ 1(b) と同じく、内部向けの hyperlink 関係を持つ Base を改名し、Reopen と一致することを `hyperlink_sheet_rels_across_saves_are_rebased` 系に足す。

### n1（nit）: 並べ替えだけの変化を同じとみなしている
- 根拠: `others` を Id 順にしてから比べているが、`load_context` の `query_table` は文書順で最初の関係を取る。ただ API には rels を並べ替える操作が無く、到達できない。
- 修正案: 文書順のまま比べるか、到達しない理由をコメントに書く。

### n2（nit）: テストに死んだ行がある
- 根拠: `sheet_rels_plan` の `let _ = RegistryPlan::new; let _ = Target::External;` と、その `use`。
- 修正案: 削除する。

### n3（nit）: Strict 名前空間の hyperlink 関係を「hyperlink 以外」として扱っている
- 根拠: hyperlink かどうかは Transitional の型 URI だけで判定している。そのため Strict 型の hyperlink を改名で付け替えると fallback になる。安全側で、損なうのは性能だけ。
- 修正案: 必要になったら、Strict 型の URI も hyperlink として扱う。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 3）

# PR #614 レビュー（Opus, round 1）

対象: perf/xlsx-delete-sheet-save @ 1c2c4f84d00b5e2af93aa51ae0f47575fb4b290d

## 結論（先に）
Blocker と Major は見つからなかった。`views_only` が古くなる経路はどれも、再構築（`rebuild_narrow`）、
`apply_registry_edit`、rebase、またはリプレイ（新しい shadow）で消えるか、`is_detached` / `Parsed` の判定で
旧規則に戻る。プローブと `VERIFY_VIEWS_ONLY` / `VERIFY_SCAN_MEMO` でも食い違いは出なかった。
open の memo は Base を記述しており、保存の refresh と同じ `scan_parts` で作られる。Base が変わる経路
（rebase、reopen、失敗した保存、リプレイ）では、どれも差し替えられるか捨てられる。
指摘は Minor 1 件と nit 1 件だけ。converged: yes。

## 前ラウンドの解消状況
（round 1 なので無し）

## 確かめたこと

- **手元**: `cargo test -p ooxml-xlsx --all-features`（lib 1,219 passed / 0 failed、ほかの test バイナリも全部通過）、
  `cargo clippy -p ooxml-xlsx --all-targets --all-features -- -D warnings`（警告なし）。どちらも head 1c2c4f84。
  CI の Rust ジョブはこの時点で pending。ほかのジョブは緑。
- **記録が古くなる経路**（`zz_probe` は一時的なテストで、コミットしていない。4 シートのブックで、`Sheet1` に
  `Extra!A1` を参照する式がある。Rebase と Reopen の両方で、毎回の保存で `check_shadow` と `compare` を通し、
  両ポリシーの出力がバイト一致することを確かめた。検証は on）:
  削除の後の行挿入、削除→書き込み→2 回目の削除、削除→rename→move→式、保存を挟んで add→delete、
  削除を `truncate` で巻き戻した後の保存、削除したシートを参照する式の書き換え（`Sheet1` は `change.docs` に
  先に入るので記録されない）、削除→style→値の書き込み、保存をまたいだ 2 回の削除。すべて通過した。
  views-only を取った rebase は 3 回あった。
- **コードを読んで確かめたこと**:
  - `select_tab` は `fresh`（op がまだ stage していないパート）だけを記録する。`commit_with_views` は、op の前に
    detached だったパートを除く。
  - パートを stage しなおす経路は 2 つだけ。`finish` は必ず `rebuild_narrow` を通る（rebuild 系はすべてここを通る）。
    `apply_registry_edit` は `pkg.apply` の前に集合を消すので、StalePlan の `Err` でも安全側に倒れる。
  - hyperlink の `add_rel` は rels パートだけを stage する。`set_part` はパートを `Replaced` にするので、
    `views_only_original` は false になる。それ以外の `apply` は fork した出力パッケージに対するもので、
    `self.pkg` は変わらない。
  - truncate と recover は `open_shadow(&self.base)` で shadow を作り直すので、集合は空になる。
    `Workbook` の clone は集合を pkg と一緒に複製する。
- **open の memo**: open の activation は `scan_parts(memo=None)` で、全パートを `read_part`（サイズ上限つき）で
  読む。そのため、保存時に memo を取るパートは open の時点で上限を通過している。保存の refresh も
  `parse_options` も同じものを使う。memo は保存の最初に `take` され、失敗すると捨てられる。リプレイした shadow は
  Base から開き直すので、memo の前提（original が Base）は変わらない。#611 の clean tree 読み込みは、memo に
  当たったパートでは通らないので、上限の検査が抜ける経路は無い（上限は open で済んでいる）。
- **Err ⇒ byte-identical / 出力**: パッケージは変わらない（集合と、scan / rebase に渡す入力が変わるだけ）。
  エラーを返す箇所の増減は無い（`apply_registry_edit` の clear は `Err` を変えない）。公開 API の差分は無い。
  ライブラリに `Instant::now` / `SystemTime::now` の追加は無い（diff 中の一致は既存コメントのみ）。
- **`style_scan::saves_with_the_scan_memo_equal_saves_without_it`**: 「memo なし」の実行で open の memo も捨てる。
  これは `none == 0` の主張を成り立たせるための変更で、比較の相手（memo を一切使わない実行）は main と同じ
  意味のまま。テストは弱まっていない。
- **手書き変異**（どれもコミットしていない）:
  - B: `select_tab` の `fresh &&` を外す（op が書き換えたシートも記録する）。`journal::tests::sheets` と
    `journal::tests::rebase` の 10 件で落ちる（narrow の検証と `VERIFY_VIEWS_ONLY`）。**killed**。
  - A: `rebuild_narrow` の `self.views_only.clear()` を消す。views_only / sheets / style_scan / rebase /
    sheet_ops とプローブの 197 件が通る。**survived**（m1）。
  - D: rebase の `replaced` で、`views_only_original(n)` の代わりに「detached な `Parsed` はすべて replaced から
    外す」とする。`journal::` と `rebase` の 818 件が通る。**survived**（n1）。

## Findings

### m1（Minor）: rebuild による `views_only` の clear を落とす変異がどのテストでも落ちない
- 根拠: 変異 A（`workbook.rs:494` の `self.views_only.clear()` を削除）が views_only / sheets / style_scan /
  rebase / sheet_ops の 197 件とプローブを通る。今ある op では、rebuild の後に stage されるワークシートは
  どれも現在の木の clone（source は original のまま）なので、記録が残っても結果は正しいままになる。
  つまり今は、この clear は防御のためのもので、テストで固定されていない。将来、新しいテキストからワークシートを
  stage しなおす op が `commit` 経由で入ったときに、この clear が外れても気づけない。
- 修正案: white box を 1 本足す。削除の直後に、`Sheet1` の行挿入か `wb.rebuild()` を行い、`views_only` が空で
  あることを確かめる。あるいは、`restage` と同じ「新しいテキスト」の木を `commit` 経由で stage するテスト
  フックを用意して、memo つき activation と全走査を比べる。

### n1（nit）: rebase 側の判定（census の流用）は、テストからは防御と区別できない
- 根拠: 変異 D（detached な `Parsed` をすべて rebase の `replaced` から外す）が、`journal::` の 818 件を通る。
  rebuild の後の census は木を記述しているので、rebase で census を流用しても `check_shadow` は崩れない、
  ということ。正しさは style 側（`original_lost`）にかかっていて、そちらは
  `mutant_views_only_*` で固定されている。
- 修正案: ADR note (b)(i) か `views_only_original` の doc コメントに、census 側の除外は安全側の条件
  （判定を外しても census は正しい）であり、正しさを支えているのは style delta の前提だと一文書く。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

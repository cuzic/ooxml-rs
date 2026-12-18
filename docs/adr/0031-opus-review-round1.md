# ADR-0031 レビュー（Opus, round 1）

対象: `plan/xlsx-journal-more-ops` @ `09f923b31a7b38469fd4b2113be986770c7adf9c`
（`docs/adr/0031-xlsx-journal-more-ops.md`, revision 1。baseline `8f159641`）。
照合したもの: ADR-0024 の §3.2、§4.1〜§4.5、§5.1、post-acceptance notes（J2a、C3c、J3a、J3d、J2d、J2c、J2b）、
ADR-0009 §9 と #597/#602 の notes、ADR-0029。コードは baseline の `journal/mod.rs`（`accept_barrier`、`barrier_targets`、
no-op の sheet call）、`journal/view.rs`（`end_rewritten_echoes`）、`journal/read_range.rs`、`journal/commit.rs`（`calc_inputs`）、
`sheet_ops/copy_sheet.rs` と `copy_sheet/identities.rs`、`comments/threads.rs`、`sheet_ops/name_edit.rs`、
`sheet_ops/table_rename.rs`、`sheet_ops/mod.rs`（`record_structural`、`set_tab_color_attributes`、`set_print_references`）、
`rebase.rs`（save 後に揃える状態）、`workbook.rs`（`fork`、`CalcPolicy`）。
数字の再計測はしていない。spike は 1 本だけ（B1 の確認、下記。コミットしない）。

## 結論（先に）

5 つの操作の分類（名前・印刷範囲・テーブル名変更・`copy_sheet` は epoch を閉じる、タブ色は barrier）は round 9 M1 の判定基準と
コードに合っており、`Err ⇒ byte-identical` を「逐次呼び出しの拒否」に寄せる構成、`SheetId` での記録、`truncate_fast` 対象外も妥当。
ただし読み取りが古い値を返す経路が 2 つ残っている。(B1) `copy_sheet` が、コピー元に**記録で**保留されている strip
（先行する名前変更・シート操作・行列操作などの `StructuralCalc`）をコピー先に引き継がないので、コピー先のキャッシュが古いまま
`read_range` に出て保存もされる。(B2) `rename_table_column` が見出しセルを書き換えても、そのセルの `Content` echo が終わらない。
加えて GUID ログの設計が fork と oracle 1 の扱いで閉じていない（M1）。**converged: no**（Blocker 2 / Major 1）。

## 前ラウンドの解消状況

初回のため無し。

## Findings

### B1（Blocker）: `copy_sheet` がコピー元の「記録で保留中の strip」を引き継がず、コピー先の古いキャッシュが読み取りと保存に出る
- 根拠:
  - §6.2 の 2 つ目の箇条は「コピー元で保留中のキャッシュ」を R3 の入力（セッションで変わったセル）経由のものだけで論じている
    （接頭辞なしの参照ならコピー規則、接頭辞付きなら最終グラフでの R3）。しかし Journal の shadow には、もう 1 種類の保留がある。
    **先行する op の `StructuralCalc` が id で名指ししている strip**（`calc_inputs().structural`、J2b (b)、J2c (e)）。
    名前の再定義（本 ADR の N）、テーブル名変更（R）、`move_sheet` の 3-D 所属変更、`rename_sheet` で新たに解決する名前、
    `delete_sheet` の依存先、行列操作の §3.7 の strip、`set_autofilter`（#602）がこれに当たる。`Deferred` ではどれもキャッシュを
    消さずに残し、記録は**コピー元のセルの id**だけを名指す。
  - `copy_sheet` はコピー元の shadow のノードをそのままコピーする（`copy_sheet.rs:90-112`）。コピー先で strip されるのは
    `invalidate(&seeds, [コピー先の全面], …)`（`:200`）の結果だけで、seeds は 3-D / `SHEET()` 呼び出し、コピー先の位置依存式、
    以前 `Everything` だった式（`:161-199`）。コピー先の全面を書き込み範囲とするので、**コピー先のセルを読む式**は落ちるが、
    他のシートだけを読む式（`SUM(N)` で `N` が `Sheet2!$A$1`、`SUM(Sheet2:Sheet4!A1)`、`Sheet3!A1` が消えた `#REF!` の式）は落ちない。
  - 逐次側（`StripDependentCaches`）ではコピー元のキャッシュはその op の時点で消えているので、コピー先にも無い。Journal 側では
    コピー元のキャッシュが残っていて、それがコピーされる。記録はコピー元の id しか名指さず、コピー先のセルは R3 の入力でもない
    （その式の入力は何も変わっていない）。結果、保存はコピー先に古いキャッシュを書き、`read_range` も同じ経路
    （`PendingCacheMask` は `calc_inputs` を読む）でその古い値を返す。oracle 1 の「逐次側の strip ⊆ Journal 側の strip」も破れる。
  - spike（`position_workbook_flat`、`Sheet1!C4 = SUM(MyRange)`、キャッシュ 9。`set_defined_name("MyRange", "Sheet1!$A$1:$A$2")` →
    `copy_sheet(Sheet1, "Copy", 2)` → `to_bytes`、ポリシーごと）: `StripDependentCaches` では元の `C4` もコピー先の `C4` もキャッシュ無し。`Deferred` では名前の記録が `(0, C2)`, `(0, C4)` など元のシートだけを名指し、コピーの `invalidate` の結果（`retain` の前、§6.2 が「2 つ目のリスト」として記録に入れると言うもの）はコピー先の `B1`〜`B6`, `C1`, `C3` で、コピー先の `C2`（`ROWS(MyRange)`）と `C4`（`SUM(MyRange)`）を含まない。コピー先の `C4` は `<v>9</v>` のまま（名前の新しい範囲では 3）。§6.2 の product change を入れても、R3 を足しても落ちない
  - Q3 (B)（「変更集合が空でなければ拒否」）もこれを防がない。変更集合が空でも、記録による保留は残っている。
- 修正案: §6.2 に「コピーの op は、コピー元のシート上にある生きた記録の strip（`structural` の各エントリと、記録された結果セルを覆う
  anchor）を、コピー先の同じ位置のセル（コピーの fresh id）に写して自分の記録に加える。seq はコピーの op のもの」を足す。
  C1 の固定ケースに「名前の再定義の後のコピー」「`move_sheet` で 3-D 所属が変わった後のコピー」、変異 `CopyDropsPendingRecords`、
  生成器では構造 op の後に `copy_sheet` が来る列の coverage floor を付ける。Q3 (B) の条件にも「コピー元に記録の保留が無いこと」を足す。

### B2（Blocker）: `rename_table_column` が見出しセルを書き換えても、そのセルの `Content` echo が終わらない
- 根拠:
  - §5「The header cell」は見出しセルを target として snapshot と carried mark の規則を決めるが、echo には触れていない。
    §2.8 は「`end_rewritten_echoes` を呼ぶ。新しい key の種類は無い」だけで、`end_rewritten_echoes`（`journal/view.rs:267`）は
    **式のテキスト**が変わった key しか終わらせない。さらに §5 は「セッション中の見出しへの `set_string`（`Staged::Headers`）は
    通常の content op で、そのまま（stays as it is）」と書いている。
  - 再現手順（設計上）: 見出しセルに `set_string("h9")`（header sync で列名も `h9` になる。echo が live）→
    `rename_table_column("Sales", "h9", "h10")`（見出しセルが `h10` になる）→ adapter が `echo_seq` で読むと `set_string` の seq が返り、
    `h9` を echo する。§6.1 の「key が書き直されたら echo は終わる」に反し、View が古い値を返す。
  - barrier では `accept_barrier`（`journal/mod.rs:1392-1408`, `1507-1515`）が target の状態の前後を比べて echo を終わらせているが、
    epoch を閉じる op の経路（`accept_structural` / sheet op）にはこの処理が無い。
- 修正案: §5 に「見出しセルは target なので、呼び出しの前後で状態が変わったらその `Content` echo を終わらせる（`accept_barrier` と同じ規則）」
  を足し、R の固定ケース（上の手順で echo が終わり、P と normalized read が `h10`）と変異 `HeaderEchoKept` を加える。

### M1（Major）: GUID ログ（§6.3）が fork と oracle 1 の扱いで閉じておらず、Q4 の推奨理由が成り立たない
- 根拠:
  - GUID を引くのは live の `Workbook` ではなく **fork**（`copy_sheet.rs:60` の `self.fork()` → `Identities::prepare(&mut shadow, …)`、
    `identities.rs:347-351`）で、結果は `copy_sheet.rs:219-220` で `comment_guids` だけが live に書き戻される。`fork()` は
    `comment_random`（今は `#[cfg(test)]`）を値でコピーする（`workbook.rs:294-295`）。§6.3 の「`comment_random` を実フィールドにし、`Some(queue)` なら取り出す」を
    そのまま実装すると、fork が自分のコピーのキューから取り、live のキューは減らない。1 回の replay にコピーが 2 つあれば、2 つ目は
    1 つ目の GUID を取り直す。live の呼び出しで「引いた GUID をログする」側も、fork から回収する手順が要る（§6.3 には無い）。
  - どの層で記録するかも決まっていない。`threads::guid` は `comment_guids` との衝突で引き直す（`threads.rs:220-236`）ほか、
    最初の呼び出しで `known_ids` を走査して `comment_guids_scanned` を立てる。`random_bytes` の層で記録するなら棄却された分も含めて
    全部、`guid()` の結果の層で記録するなら走査と `comment_guids` への挿入はそのまま行う、のどちらかを書かないと、replay した
    shadow の `comment_guids`/`comment_guids_scanned` が live と一致しない（state_diff の比較対象）。ログが余った場合も
    `JournalInternal` にすべき（§6.3 は「足りない」場合しか書いていない）。
  - Alternatives と Q4 は (B)（決定的 GUID）の欠点を「oracle 1 が P で `xr:uid` を比べるので許容が要る」としているが、(A) でも
    逐次側の参照は自分で乱数を引くので、oracle 1 は同じように一致しない。(A) で oracle 1 を通すには、テスト側の逐次参照にも
    Journal がログした GUID を流す仕掛けが要り、それは (B) でも同じく作れる。(A) を推す本当の理由は「GUID がファイルをまたいで
    一意であること（決定的 GUID は別のファイルで同じ値になる）」で、oracle 1 ではない。
- 修正案: §6.3 に (1) キューは op ごとに設定し、fork へ渡して fork が消費した分を live に戻す（または fork が live の source を借りる）、
  (2) 記録の層（`guid()` の結果を推奨。走査と挿入はそのまま）、(3) 余りも `JournalInternal`、(4) oracle 1 の逐次参照にはログした GUID を
  流す、を書く。Q4 の理由を一意性に直す。C1 の固定ケースに「1 回の replay で GUID を引くコピーが 2 つ」を足す。

### m1（Minor）: S1 の内訳と C2 の見込み（1.2〜1.5 s）が表の数字から出ない
- 根拠:
  - 内訳の表（no session、run 2）の各行を足すと約 7.17 s で、total「≈ 7,300」、実測 7.58〜7.61 s に約 0.4 s 足りない。after the session も
    約 6.59 s 対「≈ 6,900」。Appendix A は「the preview apply」のタイマーを挙げているが、表にその行が無い（`shadow.pkg.apply(preview)`、
    `copy_sheet.rs:168`）。
  - 1〜4 を全部効かせても残る行は、fork 0.13、guards と ids 0.10、staging 0.12、`formerly_everything` 0.06、seeds 0.05、
    `invalidate` 0.55（これは 5 番で、1〜4 には入らない）、live plan の staging 0.24〜0.29、コピーの census 走査 約 0.5、
    preview apply（表に無い約 0.3〜0.4）で、約 2.0〜2.3 s になる。「with 1–4 … about 1.2–1.5 s」は、5 番で `invalidate` がほぼ消え、
    preview apply も消える場合にしか届かない。
- 修正案: 表に preview apply の行を足し、見込みを「1〜4 で約 2 s、5 番次第で 1.5 s」と書き直す。Q7 の 1.5 s もそれに合わせる。

### m2（Minor）: Consequences の「`Deferred` の `Workbook` は今まで落としていたものを strip する」は誤り
- 根拠: `structural_calc` を読むのは Journal だけ（`journal/structural.rs:64`、`journal/mod.rs:622`、`:1498`）。`CalcPolicy::Deferred` は
  `#[doc(hidden)]` で「finish の段が無いとキャッシュは古いまま」（`workbook.rs:95-100`）。記録を足しても、Journal 以外の `Deferred` の
  `Workbook` の出力は変わらない。§5 の「既定のポリシーでは出力が変わらない（記録は読まれない）」の主張自体は正しい。
- 修正案: 「Journal（`Deferred` の shadow）が、今まで落としていた strip を保存時に行う」と書き直す。

### m3（Minor）: タブ色の no-op の判定方法が無く、固定ケースが §2.5 と食い違う
- 根拠: `set_tab_color_attributes` には同値なら何もしない分岐が無く、常に sheet を stage して `commit` する
  （`sheet_ops/mod.rs:1441-1488`）。名前（`set_defined_names` の `staged` が `None`、`:473`）や印刷範囲（`:536-537`）と違い、
  §2.5 の「the same tab colour … is not logged」を判定する手掛かりが逐次呼び出しに無い。また T の固定ケース「colour set and removed
  (no-op detection when it returns to the Base)」は、状態を変える 2 回目の呼び出しを no-op とするように読め、§2.5（逐次 API が
  byte-for-byte の no-op とする呼び出しだけ）と食い違う。
- 修正案: T では、呼び出し前に今の `tabColor` の属性と比べて同じなら no-op とする（または no-op 規則を T から外す）と決め、
  固定ケースを「同じ色をもう一度」と「付けて外す（2 op とも記録され、保存は Base と P で同じ）」に分ける。

### m4（Minor）: タブ色の narrow 化の根拠に、既にある読み手が抜けている
- 根拠: `set_tab_color_attributes` は `Keep::ALL.unless_style_scan_text(…)`（`sheet_ops/mod.rs:1464`）で、値に `numFmtId` などを含むと
  style registry を落とす。§4 は「census、context、index は `sheetPr` を読まない」だけを論拠にしている。`views_only` 扱いにするときも
  この `Keep` を保つ必要がある。
- 修正案: §4 の Rebuild に「`Keep` はそのまま渡す」を一文足す。

### m5（Minor）: 見出しセルを呼び出し前に target として特定する方法が書かれていない
- 根拠: §5 は「呼び出しの前に見出しセルの snapshot を取る」とするが、見出しの位置はテーブルの範囲から決まる。今の
  `barrier_targets`（`journal/mod.rs:1250`）にテーブル範囲の参照は無く、`set_table_column_total` はまさに「target にテーブルの範囲が要る」
  ことを理由に拒否されている（`op.rs:254`）。
- 修正案: R に「shadow の `table_for_rename` 相当（crate-private）で見出しの位置を引き、列名が一致しない・見出し行が無いときは target 無し」
  を書く。

### m6（Minor）: §6.2 で引き継ぐ `Carry` の各フィールドが決まっていない
- 根拠: J2a の `Carry { content_seq, base_formula, style_seq, base_s }` のうち、§6.2 は `base_formula = false` と `base_s = None` しか
  決めていない。`content_seq` は R3 の strip-later の判定に、`style_seq` は style seed に使われる。
- 修正案: 「`content_seq` と `style_seq` はコピーの op の seq（コピー元のセルが style だけ変わっていたら `content_seq` は `None`）」の
  ように決める。content mark は「中身を持つとき」ではなく「コピー元が content mark か現在の content 差を持つとき」にする方が、
  逐次側の strip ⊆ の議論と合う（style だけ変えたセルの依存先を content seed で落とさない）。

### m7（Minor）: `set_autofilter` の固定ケースが失敗した場合は、今の main のバグである
- 根拠: §3 の Interactions と Q5 (A) は、`_FilterDatabase` の round 9 M1 型のケースが失敗したら N で class を移すとしている。
  `set_autofilter` は既に Journal の barrier op なので、失敗すれば main で今起きている不具合である。
- 修正案: 失敗したら N を待たずに Issue を立てる、と書く。Q5 の選択肢はそのままでよい。

### n1（nit）: `rename_table` / `rename_table_column` は入口で `structural_calc` を消していない
- 根拠: `copy_sheet`（`copy_sheet.rs:43`）と `commit_name_edit`（`name_edit.rs:41`）は入口で `None` にする（C3c (a): 拒否された呼び出しは
  記録を残さない）。`table_rename.rs` には無い。記録を足すときに入口の reset も要る。
- 修正案: R の product change に入口の reset を書く。

## owner の判断事項（Q1〜Q8）について

- Q1（順序）、Q2（P をまとめる）、Q8（他は対象外）: 推奨は妥当。
- Q3: (A) を推すこと自体は妥当。ただし B1 の修正が (A)(B) どちらにも要る。(B) の条件も B1 のとおり足りない。
- Q4: 推奨 (A) は妥当だが、理由は M1 のとおり一意性に直す。oracle 1 の扱いは (A)(B) で同じ。
- Q5: m7。選択肢はこのままでよい。
- Q6: 選択肢は妥当。
- Q7: 目標値を m1 に合わせて直してから聞く。

## 判定

converged: no（Blocker 2 / Major 1 / Minor 7 / nit 1）

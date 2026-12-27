# ADR-0039 レビュー（Opus, round 2）

対象: `plan/openpyxl-compat-adr` @ `5ddc5199`（PR #731, draft 2）

## 結論（先に）

round 1 の M2、M3、M6、m1–m8 は本文で解消した。M1、M4、M5、M7 は方向は正しいが、draft 2 で足した仕組みに 2 つ穴がある。
(1) G-R1/G-R5 は `xf` index で読む設計で、ADR-0024 F12（session の `xf` index は save まで出さない）に反する。
そのため、セッション中に書いたセルの font や number format を読めず、§4 の範囲代入の近道も成り立たない。
(2) §2.1 はセルの読み書きで `_state_lock` を native 呼び出しの間持たない。そのため、§2 の `StaleCell` の判定と
シート名の解決が別スレッドの構造編集や rename と競合し、黙って別のセルに書く。
**converged: no**（Blocker 0 / Major 2）。

## 前ラウンドの解消状況

- M1: 書き込みは解消（G-W5 と Q3。それまでは拒否）。読み取りは、G-R1 の「グループごと、欠落は `None`」で意図は満たす。
  ただし index で引く形が F12 と合わない（新 M1）。
- M2: 解消。§3 は upstream の `is_date_format` で書式を選び、値と書式を 1 op で書く（G-W6）。受け入れ条件 7 もある。
  G-W6 は「既存 op の薄い公開」ではない（新 m1）。
- M3: 概ね解消。`append` は stored と touched の大きいほうを使う。ただし touched を外接矩形で持つ点に穴がある（新 m2）。
- M4: 解消（`StaleCell`、受け入れ条件 9、Q4）。ただしスレッドがあると判定が効かない（新 M2）。
- M5: 一部解消。ロック、世代の順序、複合操作は書かれた。プレーンなセルの読み書きを例外にした点が新 M2。
- M6: 解消（`record()` ログの比較と、`data_only=True` の規則）。構造編集後の規則の適用に小さな穴がある（新 m3）。
- M7: P2 の記述は解消（`journal/mod.rs` L555–586 を確認）。G-R5 を足した点が新 M1 につながる。
- m1: 解消（G-W1b、受け入れ条件 2）。m2: 解消（G-R3 は範囲で返す。upstream の `C`/`min=3,max=5` と、`D` の既定エントリ、
  重なる `<col>` の書き出しをプローブで確認した）。m3: 解消。m4: 解消。m5: 解消（§10）。m6: 解消。m7: 解消。m8: 解消（§8）。

## 確認した前提（問題なし）

- upstream は名前付きスタイルのセルでも `cellXfs` の font を読み、named style を重ねない
  （`NamedStyle(font=Font(bold=True,size=20))` を付けたセルを再読込すると `xfId=1`、`b=True`、`sz=20.0`）。§4 の記述と一致する。
- `Font(bold=True)` は再読込で `name=None`、`sz=None`（Q3 の前提どおり）。
- P2: `append_inner` は Base の数以上の `StyleIndex(i)` を `StyleXf` に変換し、内容で記録する（`journal/mod.rs` L555–586）。
- Q3 と Q4 の推奨は妥当（Q3 (A) は回答が出るまで fail-closed。Q4 (A) から (B) へは、エラーが成功に変わるだけなので互換を壊さない）。
  ただし Q4 (A) の保証は新 M2 を直してはじめて成り立つ。

## Findings

### M1（Major）: G-R1/G-R5 は `xf` index で読む設計で、ADR-0024 F12 に反する。セッション中に書いたセルのスタイルが読めず、§4 の近道も成り立たない

- 根拠:
  - ADR-0024 F12（L230、L2128–2135）は「session の `xf` index は save まで View に出さない」と決めている
    （dedupe で復活した `xf` が後ろの番号を変えるため）。実装では `View::style_index`（`journal/view.rs` L365–389）が
    session の `xf` に対して `StyleRead::Session` を返し、index を出すと mutant 28 `mutant_expose_session_xf` が落ちる
    （ADR-0024 L1511）。
  - G-R5 は `style_indices(sheet, range) -> Vec<u32>` を「sequential `Cell::style_index` over the View」で作るとしている。
    このとおりに作ると F12 違反になる。F12 に従えば、`cell.font = f` の直後のセルの index は `Session` になる。
  - そのため、§4 の範囲代入（最初のセルの結果の index を G-R5 で読み、残りに `set_style_index` する）は、
    最初のセルが必ず session の `xf` になるので、一度も使えない。「現在の `xf` が最初のセルの元の `xf` と同じセルだけ近道する」
    という判定も、session スタイルのセルでは index が取れない。
  - G-R1 `xf_groups(xf_index)` も index を入力にするので、このセッションでスタイルを書いたセルの `cell.font` と
    `cell.number_format` が読めない。§3 の日付書き込みも「現在の書式を G-R5/G-R1 で読む」ので、同じセッションで
    `number_format` を設定した後に日付を書く、というよくある流れで書式を決められない。
  - 一方で、F12 に沿った**セルごと**の解決済み読み取り `View::resolved_style`（`journal/view.rs` L391–414、
    `ResolvedStyle { num_fmt, font, fill, border, alignment, protection }`）がすでにある。ただし font は
    `Font`（name と size が必須）で読むので、M1 の「欠落は `None`」には `DeclaredFont` 版が要る。
- 修正案: G-R1 をセルごとの読み取りにする（`resolved_style` を拡張し、font を `DeclaredFont`、`xfId` は無視、
  グループごとに表せないものは表せないと返す）。G-R5 は Base の index だけを返す既存の F12 の形にする。
  §4 の範囲代入は、P2 の index の近道をやめて内容で 1 op ずつ書く（S1 で測る）か、`set_font` などに範囲を渡す形
  （G-W1 の `cells` 引数）だけにする。どちらでも F12 には触れない。

### M2（Major）: §2.1 で、セルの読み書きが `_state_lock` を native 呼び出しの間持たないため、`StaleCell` の判定とシート名の解決が競合し、黙って別のセルや別のシートに書く

- 根拠: §2.1 は「プレーンなセルの読み書きは native 呼び出しの間ロックを持たない（native のロックが直列化する）」と書く。
  しかしセルの書き込みは、Python 側の状態を読む段階（proxy の世代が最新か、シートの現在名）と native 呼び出しの 2 段に分かれる。
  - スレッド A: `c.value = 1`。世代の確認をロックの中で通り、ロックを放す。
  - スレッド B: `ws.insert_rows(1)`。ロックを取り、native で行を挿入し、構造の世代を進める。
  - スレッド A: native で A5 に書く。挿入後の A5 は元の A4 なので、`StaleCell` で防ぐはずだった「別のセルへの黙った書き込み」が
    そのまま起きる。
  - rename でも同じことが起きる。A が現在名 `"S"` をロックの中で読み、B が `"S"` → `"T"` に rename してから
    `create_sheet("S")` すると、A の書き込みは新しい別シートに入る。受け入れ条件 8 の「no call reaches the wrong sheet」は、
    この規則のままでは保証できない（rename だけのテストでは `NotFound` になるだけで、競合を検出しない）。
  - 日付の書き込み（§3）も「現在の書式を読む → 値と書式を書く」の 2 段で、途中に別スレッドの `number_format` 変更が入る。
  - native のロックは各呼び出しを直列化するが、Python 側の状態とその呼び出しの組は直列化しない。
- 修正案: proxy の状態（シート名、構造の世代、現在の書式）を使う native 呼び出しは、セルの読み書きも含めて、
  状態の確認から native 呼び出しが返るまで `_state_lock` を持つ、と §2.1 に書く。native はどうせ直列化しているので失うものは小さい
  （逆順のロックは起きない。§2.1 の lock order のとおり）。受け入れ条件 8 に、構造編集と古い proxy への書き込みの競合、
  および rename と同名シートの作成の競合を足す。

### m1（Minor）: G-W6 は既存 op の薄い公開ではなく、新しい op である。oracle の要求が無い

- 根拠: `CellCall::DateTimeWithFormat(ExcelDateTime, Format)`（`journal/op.rs` L465）は `set_datetime_with_format` を通り、
  `StyleRequest::Format`（`registry/styles.rs` L217。設定しないグループは既定値になる）で書く。「number-format group に限る」には、
  値と `StyleRequest::NumFormatOnly` を組み合わせた新しい `CellCall` が要る。G-W1b と同じ種類の追加である。
  また、oracle 1 は `DateTimeWithFormat` を `skip_twohalf` で数えている（`journal/tests/oracle1.rs` L1414）。
  §7 の冒頭（「すべて既存の `pub(crate)` op の薄い公開」）と受け入れ条件 2（新しい op は G-W1b だけ）とも合わない。
- 修正案: G-W6 を「新しい Part A op（値と NumFormatOnly）」と書き、受け入れ条件 2 に oracle 1 の対象として加える。

### m2（Minor）: touched box（§5）は外接矩形なので、削除の後と merge の後で upstream の `max_row` と合わない

- 根拠（プローブ、openpyxl 3.1.5）:
  - 新規ブックで `ws["A1"]=1; ws["A20"].value; ws.delete_rows(15, 10)` → upstream の `max_row` は 1。外接矩形
    （行 1–20）を「セルと同じようにずらす」と、上端と下端しか持たないので 14 になる。そのため、その後の `append` は
    upstream なら 2 行目、compat なら 15 行目に書き、エラーも出ない。
  - `ws["A1"]=1; ws.merge_cells("A1:D10")` → upstream の `max_row` は 10（`MergedCell` が数えられる）。
    一方 `_current_row` は 1 のままで、`append` は 2 行目に書く（結合範囲の中）。再読込後も `max_row` 10、
    `_current_row` 1。§5 の stored ∪ touched は merge を数えないので、`max_row` は 1 になる（`record` ログで fail）。
    `append` の行は偶然一致する。また、upstream の `append` は `max_row + 1` ではなく `_current_row + 1` であり、
    §3 の「`max_row + 1` に書く」はこの場合に成り立たない。
  - `iter_rows(..., values_only=True)` も upstream ではセルを作る（`max_row` 20 になるのをプローブで確認）。
    §5 は「Cell proxy を作った座標」を数えるとしているので、`values_only` の経路でも記録すると明記しておく必要がある。
- 修正案: touched は矩形ではなく、触った行の集合と列の集合で持つ（削除は集合から除いてずらす）。
  merge の扱い（`max_row` は数える、`append` は数えない）を own ケースにするか、§10 に書く。

### m3（Minor）: §9 の `data_only=True` の規則が、構造編集の後にどのセルを比べるかを決めていない

- 根拠: 規則は「compat の値が入力のキャッシュ値と等しければ equal」とする。`insert_rows` の後は数式セルが移動するので、
  同じアドレスで入力と比べると fail になる。また、参照が書き換えられた数式は「スクリプトが変えた数式」に当たるかどうかが
  決まっていない。
- 修正案: 入力側のアドレスを構造編集でずらしてから比べる（ADR-0018 の写像を使う）、と書く。または、構造編集を含むケースでは
  この規則を使わないと書く。

### n1（nit）: §9「Compare」の段落の書式

- L392 の「A difference listed in `known-differences.toml` …」が、リストの項目 2 の続きに入っている。項目 1 と 2 の両方にかかる文なので、
  リストの外に出す。

## Owner への質問

新しい質問は無い。Q3 と Q4 の推奨は上の「確認した前提」のとおり妥当。

## 判定

converged: no（Blocker 0 / Major 2 / Minor 3 / nit 1）

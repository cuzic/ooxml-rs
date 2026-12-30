# PR #904 レビュー（Opus, round 1）

対象: impl/adr0041-move-seq @ 46a570cdded48d3044e7a53b1bb8f179cd2f970f

## 結論（先に）
converged: no。規則 F/X/U/E/I の実装、スパイクとの照合、拒否時に出力が入力とバイト単位で同一になること（`Err ⇒ byte-identical`）、
重なりのある移動は、プローブで見た範囲ではすべて正しかった。
Major は 2 件ある。`<row>` に `extLst` がある行へセルが移ると、スキーマに反する行を書く（M1）。
§ 1.4 の XX/X とクエリテーブルによる拒否に、ADR のテスト oracle 1 と 4 が求めるテストが無い（M2）。
移動中はプランナーの `own()` が false になるため、これらの拒否を守るのは `scan_sheet` と `value_move` だけで、それを固定するテストも変異も無い。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: `extLst` を持つ `<row>` にセルが移ると、`<c>` が `extLst` の後に書かれる（CT_Row は `c*, extLst?`）
- 根拠: `move_range.rs` L282–285 は、子のループが終わってから、残りの移入セルを末尾に追加する。そのため、`extLst` などの `c` 以外の子より後ろに入る。
  プローブ: `<row r='1'><c r='A1'><v>1</v></c><extLst><ext uri='{X}'/></extLst></row><row r='2'><c r='A2'>…` で
  `move_range(A2, -1, 3)` を実行すると `Ok` になり、出力は `<row r='1'><c r='A1'>…</c><extLst>…</extLst><c r='D1'><v>3</v></c></row>`
  になる。スキーマ違反なので、Excel は修復ダイアログを出す。
- 修正案: 最初の `c` 以外の子の直前で `arriving` を全部書き出す（あるいは extLst のある行を `StructureBlocked` で拒否する）。上のケースのテストを付ける。

### M2（Major）: § 1.4 の「XX が移動元シートにある／X が変わる」とクエリテーブルによる拒否に、テストも変異も無い（テスト oracle 1「every refusal of 1.4 byte-identical」、oracle 4「each refusal」）
- 根拠: `features.rs` では移動中に `own()` が false を返す（`self.ctx.mv.is_none() && …`）。そのため、G1 プランナーの
  scenarios/dataConsolidate/webPublishItems/AlternateContent による拒否は、移動では動かない。
  代わりに `scan_sheet`（`move_range.rs` L66–76）が拒否する。X（L30 `linkedCell`/`listFillRange`、L48 `cx:f`）は
  `value_move` の `MoveRule::Refuse` が、クエリテーブルは L363 が拒否する。どれも PR 本文の「Not covered by a test」に挙がっていて、
  `tests/move_range_refusals.rs` にも無い。挙動はプローブで確認した。scenarios はシート 1 で `StructureBlocked`、
  `controlPr linkedCell='A1'` は `StructureBlocked`、`linkedCell='Z9'` と `oleObjects` は `Ok` で、いずれも ADR どおり。
  ただ、`scan_sheet` の XX 拒否を消してもどのテストも落ちないので、そこが唯一のガードになっている。
- 修正案: `tests/move_range_refusals.rs` に、次の各ケースで拒否時に出力が入力とバイト単位で同一になることを確かめるテストを足す。
  scenarios・dataConsolidate・webPublishItems・ルートの `mc:AlternateContent`、`controlPr/@linkedCell` が S∪D を指すもの
  （S∪D の外を指すものは `Ok`）、`cx:f` が移動するセルを指すもの、クエリテーブルを持つシート。それぞれ手で変異を入れて落ちることを確かめ、PR 本文に書く。

### m1（Minor）: 2 行目のメモを 1 行目へ移すと、VML アンカーが負になり `StructureBlocked` で拒否される
- 根拠: `comments/grid.rs` の `plan_note_move` は、アンカーの 4 隅にオフセットをそのまま足し、`u32` にならなければ拒否する。
  Excel 既定のアンカー（A2 のメモは `1, 15, 0, 2, 3, 15, 4, 16`、TopRow = 0）の場合、`move_range(A2, -1, 0)` が
  `StructureBlocked { part: vmlDrawing1.vml, place: "note anchor" }` になる（プローブで確認）。
  安全側に倒れているが、よくある操作で拒否される。
- 修正案: 隅を 0 で止める（G1 の `plan_note_grid` と同じ扱い）か、ADR の post-acceptance note にこの拒否を書く。

### m2（Minor）: `row/@spans` を更新していないが、ADR § 1.1 の書き方と食い違う
- 根拠: プローブで、`<row r='1' spans='1:2'>` に J1 が移ると `spans='1:2'` のまま残った。§ 1.1 には
  「`row/@spans` as ADR-0018 §3 renumbering does」（範囲規則で書き直す）とあり、L2 には「`spans` as a cell write sets it」
  （セル書き込みは spans に触らない）とあって、ADR の中で矛盾している。実装は L2 の読み方に従っている。spans はヒント（§18.3.1.73）なので、
  ファイルが壊れることはない。
- 修正案: post-acceptance note に「spans はセル書き込みと同じく触らない」と書く（または移入先の行の spans を広げる）。

### m3（Minor）: `sst/@count` の減算（§ 1.1）にテストが無い
- 根拠: `change.removed_shared_refs += scan.overwritten_strings` を検証するテストが無く、この行を消す変異が生き残る。
  `two()` には sharedStrings の part が無い。
- 修正案: sst を持つブックで D \ S の `t="s"` セルを上書きし、`count` が減り `uniqueCount` は変わらないことを確かめる。

### m4（Minor）: 動的配列（`cm`）のセルが移動ブロックの外にある経路、ハイパーリンクの `location`（L14 P）、`Print_Area` の API テストが無い
- 根拠: `plan_cell_formulas` の `!cell.dynamic` は書き換え器の単体テスト（c18 の Dynamic）でしか確かめていない。
  `location` を書き換えないこと（プローブでは正しかった）と、`_xlnm.Print_Area` が追従すること（プローブで `Data!$C$5:$D$6`、
  `_FilterDatabase` は変わらず、どちらも正しい）を確かめる API テストも無い。いずれも一般の経路と同じコードを通るので Minor とした。
- 修正案: `tests/move_range.rs` に 3 ケースを足す。

### m5（Minor）: ランダムなグリッドモデルの照合範囲が A1:H8 に限られ、モデルに s・メモ・ハイパーリンクが入っていない
- 根拠: `random_moves_match_a_grid_model` は A1:H8 の位置しか見ない。移動先は最大で J 列・10 行目まで届くので、
  I/J 列と 9/10 行目に落ちたセルは照合されない。テスト oracle 1 はモデルに「position → value, formula, `s`, note, hyperlink」を求めている。
  機能ごとの表形式テスト（`cell_features_travel_…`）があるので Minor とした。
- 修正案: 照合範囲を 10×10 に広げる。モデルに `s` と、セル 1 つ分のハイパーリンクを加える。

### m6（Minor）: PR 本文と ADR note の記述のずれ
- PR 本文には、c20 H3（`=A:A`）について「Excel keeps the old text」とあるが、`spikes/adr-0041/mvspike5.out` の 21 行目では Excel は
  `=C:C` に書き換えている。テストの `Implicit` は規則 I（「multi-cell、S∪D に触れる、関数の引数そのものではない」）どおりなので正しい。直すのは文言だけ。
- Open questions の「L63 not evaluated」が post-acceptance note に入っていない。ADR の表では L63 は X だが、G1 の行・列の挿入削除でも
  評価していない（`copy_sheet/guards.rs` だけが見ている）。note に一行書く。

### nit
- `bindings/python/src/errors.rs` の 1 行（`("xlsx","MoveRefused") → Refused`）は、カバレッジテストのために必要で、正しい。
  § 5 の `RefusedError` kind `("move", reason)` は、レイヤーの op を入れる Delivery 4 で行う。そのことを Delivery 4 のタスク仕様に入れておく。
- `move_range.rs` L388 の `ambiguous_group` の判定は、`_ => continue` の後にあり、配列・動的配列のセルにしか届かない。
  実際には L629 の groups ループで拒否されているので、L388 はほぼ死んだコードになっている。消すか、groups 側に一本化する。

## Open questions の判定
| 問い | 判定 |
|---|---|
| 規則 I をテーブル列の数式（L37）に適用する | § 2.1 の規則 I は「cell formula / CF or DV formula」を対象にしていて、L37 は対象外。適用すると拒否が増えるだけ（その後の ADR で変わるのは拒否された移動だけ）。note に記載済みで、それでよい。 |
| x14 `xm:f`（L20）に規則 I を適用する | x14 の CF/DV の数式は「CF or DV formula」そのものなので、ADR どおり。note は不要。 |
| クエリテーブルのあるシートを丸ごと `Table` で拒否する | 拒否しすぎ（クエリテーブルは常にテーブルに結び付いていて、テーブルの判定ですでに拒否される）だが、安全側。note に記載済みで、それでよい。テストは M2 に含める。 |
| 接頭辞の無い名前参照は `UnrewritableReference`、`_xlnm._FilterDatabase` は飛ばす | 前者は ADR-0018 と同じで安全側（S∪D に触れなくても拒否する点は拒否しすぎ）。後者は § 2.2 R-n の「`_FilterDatabase` stays (P)」どおり。どちらも整合している。 |
| L63 を評価しない | G1 の行・列の挿入削除も評価していないので、実質は「as G1」。ただ ADR の表は X なので、note が要る（m6）。 |
| メモのアンカーをオフセット分ずらす。メモの part をプランナーも書き換える場合は `StructureBlocked` | § 1.2 の「VML anchor's row and column move likewise」と整合する。負になる場合の拒否は m1。 |
| ActiveX を `BinaryReferencesPossible` で拒否する | ADR-0018 §2.4 の「Refusals common to all operations」と、§ 1.4 の「returned unchanged」どおり。整合している（L30 の「a control elsewhere does not block」はフォームコントロールについての規定）。 |

## スパイクの読み方の判定
- c18 E7（`$A$1:$B$1`）と c19 K1（`A1:B1`）: 規則 I は構文で決まる（関数の引数そのものかどうか）ので、Excel の `@` 出力の有無に左右されない。
  `ImplicitIntersection` で拒否するのは ADR どおり。c20 H3 も規則 I で拒否するのが正しい（Excel は `=C:C` に書き換えた。m6）。
- c2（`SUM(A1:A10)`、`SUM(A3:A12)`）、c3a–g、c5 の H5/H7/H8: どれも、上下左右いずれかの端の行または列が丸ごと S∪D に入るので、
  § 2.1 の規則 E に当たる。ADR 自身も c3 と c4 H7 を規則 E の例に挙げている。`PartialReference` で拒否するのが正しい。

## § 1.1 との突き合わせ（テキストでの手術）
セルの移動は、`sheetData` を文字列として組み直して行う。`@r` 以外はバイト単位でそのまま残る。触らない行はソースの切り出しをそのまま使うので、
局所性（T1/T1b）も保たれている（`a_move_outside_changes_only_what_it_must` とプローブで確認）。問題は `extLst` の順序（M1）と spans（m2）だけ。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 6 / nit 2）

# PR #216 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j1e @ 842f630da8dda21d40e90c009df9dc5d7fc00537

## 結論（先に）
round 1 の M1（oracle 4 が緩い）は直っており、round 1 で手で改竄した 5 種の出力はすべて正しい理由（局所性の違反）で落ちる。
changed set は op 列から独立に計算され、variant 2 は `write_cells` にも前置書き込みを入れている。oracle 11 は 2000 ケースで失敗なし。
一方、oracle 4 は §9.1 の行のうち row/col プロパティ op とバリア op（#199 で main に入った）の行を持たないため、それらの op を含む正しい出力を拒否する。
oracle 11 の生成器もそれらの op を出さないので、main にある J1 の op 種のうち 2 つが oracle 4/11 で検査されていない。converged: no。

## 前ラウンドの解消状況
- M1: 解消。`locality_rejects_hand_edited_outputs` の 6 ケース（A5 の式の書き換え、Sheet1!A1 の値、Sheet2!D3 の新規作成、
  行 5 と行 6 の属性、`dimension`）は、エラー文を出力して確かめたところ、どれも p4 の「許可外のバイト差」か `dimension` の述語で落ちる（パースエラーではない）。
  セルはシートごと（`part!A1`）、changed set 以外の式セルはキャッシュの除去だけ（`~A1`）、行タグは changed のセルを含む行だけ（`#N`）。
- m1: 解消。許可集合は `expected()` が op 列（F は F の op、L はノイズ・Pre・Rt を含む）から計算し、`changed ⊆ named` を検査する。Journal の `tracked_differs` は検査される側になった。
- m2: 解消。`It::Pre` が `Single` の全 full content op と `write_cells` の Number/String/Formula 各エントリの前に入る（API が拒否するセルを含むバッチは除く）。前置値 `"pre"` は `STRS` と重ならない。
- m3: 一部解消。`OutOfOrder` fixture と Group の `B6`（スタイルブロックのみ）を追加。oracle 1 の述語の接続は J1b に回す（Open questions に記載）。
- n1: 解消（`#[allow]` を削除、clippy 通過は CI で）。
- J1e-3（Base に無いセルの値→クリアで空の `<c/>` が残る）は設計判断どおり生成器から除外され、ignored の固定ケースとして残る。指摘にしない。

## 確認したこと（問題なし）
- 正しい出力を通すこと（厳しすぎないこと）: `OOXML_J1_CASES=2000` の `history_independence`（release）で失敗 0（oracle 4 を F と L の両方に掛ける strict 分岐を含む）。J1e-1/J1e-2 は現れなかった。
- 個別プローブ（oracle_workbook A1:C5、Journal の出力に `locality`）: `Sheet1!A1` の書き込みで別シートの依存 `Sheet2!A1` の strip、新しい行 8 のセル作成、`E5` の文字列（sst 追加と `dimension` 拡大）、`A5` の式の変更（calcChain 削除と `fullCalcOnLoad`）、`A1` の太字（styles 追加）はすべて `Ok`。
- journal テスト 126 件 green（8 ignored）。

## Findings

### M1（Major）: oracle 4 が §9.1 の row/col プロパティ op とバリア op の行を持たず、それらを含む正しい出力を拒否する。oracle 11 の生成器もそれらを出さない
- 根拠: §9.1 の許可行は「the row or column of each row/col property op … and each structural and barrier op」を含む。
  `allowed.rs` の `ROWS` にも `expected()` にも対応が無い（`expected` は `OpKind::Row` / `Cols` / `Barrier` を `_ => {}` で捨てる）。
  プローブ（Journal の正しい出力をそのまま `locality` に渡す）で次がすべて `Err`:
  `merge("E1:F1")`（`mergeCells count`）、`cf("A1:A3", …)`（`conditionalFormatting`）、`validation("A1:A3", …)`（`dataValidations`）、
  `Row { row: 1, Height(30) }`（`<row r="2" ht="30" customHeight="1">`）、`Cols { 4..=4, Width(20) }`（`cols` に `col` 追加）。
  これらの op は main にあり（row/col は J0 から、バリアは #199）、ADR oracle 11 は「Barrier ops are not noise」と F にバリアが入ることを前提にしている。
  現状 oracle 4/11 はどちらもこれらの op を一度も走らせないので、たとえばバリア op の保存がノイズ（同じ範囲のセル書き込みと書き戻し）で変わる履歴依存や、row プロパティ op が他の行の属性を変える局所性違反は検出されない。
- 修正案: (i) `expected()` が Row/Cols/Barrier から許可を作る（Row は `#N` の行タグ、Cols は `cols`、バリアは op 種ごとの要素
  `mergeCells`/`conditionalFormatting`/`dataValidations`/`hyperlinks`＋シートの rels/`autoFilter`/`dxfs`、およびバリアの target セル）。
  (ii) F の生成器に row/col プロパティ op とバリア op を足す（ノイズにはしない）。(iii) 上のプローブ 5 つを `locality(..).is_ok()` の固定ケースにする。
  owner がこれを J1e の範囲外と決めるなら、ADR の post-acceptance note に follow-up として名前付きで記録すれば Minor に下げてよい。

### m1（Minor）: strip の許可が「Base の全式セル、op が 1 つでもあれば」で、R3 の strip 集合（seeds の推移的依存）より広い
- 根拠: `locality` は `writes_content = !ops.is_empty()` のとき Base の全式・`ref` セルに `~A1` を許す。
  `D3` だけを書いた出力で依存の無い `A5` のキャッシュを剥がしたものは `Ok`（テスト自身が `"a strip of a formula cell is allowed"` で固定している）。
  スタイルだけの op（style-sensitive でないブック）でも strip が許される。また `strip_cache` を入出力の両側に掛けるため、出力が Base に無い `<v>` を足しても通る。
  oracle 1 の「Journal の strip 集合 ⊆ 逐次の strip 集合」が過剰 strip を捕まえるので Minor。
- 修正案: J1b 合流時に、seeds（content-changed、style-sensitive なら style-only も）から ADR-0003 の依存を推移的に辿った集合に `~` を絞る。`~` は出力側で「`v`/`is`/`t` が無い」ことも要求する。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）

# ADR-0041 レビュー（Opus, round 1）

対象: `docs/adr-0041-move-range` @ `2e4f856c59e29565cf09ff1187655f48e0dbf1c3`（PR #895, draft 1）

## 結論（先に）

converged: **no**。§ 1.1–1.2 の「`<c>` を属性・子・注記・リンクごと動かす」は、ADR-0024 Q3（決定済み (A)）の
P6 行（h1・h5 を drop、数式の h3 を drop）と正面から矛盾しており、しかも § 3 はその行が D に「適用される」と書いている。
upstream の記述にも事実誤りがある（3.1.5 の `move_range` はハイパーリンクを旧位置に残す。プローブで確認）。
Q1 は owner が決めることだが、推奨の (B) は実装できる形まで仕様が詰まっておらず、決めるための選択肢から
fail-closed の案（ADR-0018 と ADR-0024 Q2 の先例）が抜けている。

## 前ラウンドの解消状況

初回のため無し。

## Findings

### M1（Major）: § 1.1/1.2 の「すべてを運ぶ」が ADR-0024 Q3 (A) の P6 行に反し、§ 3 の「Hints」はその行を適用すると書いて自己矛盾している

- 根拠: ADR-0024 Open questions **Q3**（決定 (A)、L3273–3301）の表で、
  `copy cells/rows inside the session (P6)` 行は **h1（未知の属性・拡張子）drop、h3 は数式なら drop、h5（注記・
  ハイパーリンク・DV/CF 所属）drop、h6 drop** と決まっている。§5.6 は「cut/paste = copy + clear at the source」で、
  move はこの行に乗る。ADR-0041 は反対に、§ 1.1 で「attributes and children kept byte for byte except `@r`」
  「`cm`/`vm` and cached values travel」、§ 1.2 で注記とハイパーリンクを運ぶと決め、§ 3 の Hints では
  「(§6, the "copy cells/rows inside the session (P6)" row) apply to the cells of D」と書いている。その行を
  そのまま適用すると、§ 1.2 の注記とリンクは消え、未知の属性も落ちる。どちらの規則で実装しテストするのかが決まらない。
  （引用先も誤り。その表は ADR-0024 §6 ではなく Q3 にある。）
- Q3 (A) の根拠は「hidden data follows identity; a copy creates a new identity」。ADR-0024 の id モデルでは、
  D に来た内容は D の `(RowId, ColId)` を持つので新しい identity にあたる。「同じシート内の cut は identity を保つ」
  と扱うなら、それは Q3 の決定を変えることになる。
- 修正案: Q3 の P6 行を「within-sheet move（cut）: h1–h6 keep（cell と一緒に移る）」と「copy: 現行どおり」に
  分ける ADR-0024 post-acceptance note を、owner への問い（Q2）として ADR-0041 に加える。§ 3 の Hints 行は
  その新しい行を引用するように直す。

### M2（Major）: upstream はハイパーリンクを動かさない。Context 3 は誤りで、§ 10 の行が抜けている

- 根拠: `cell/cell.py` L243 で `Hyperlink.ref` は代入時に固定され、`_move_cell`（`worksheet.py` L808–816）は
  `cell.row/column` しか変えない。`_writer.py` は `cell.hyperlink` をその `ref` のまま書く。
  プローブ（openpyxl 3.1.5）: A1 にリンク、A2 に注記を付けて `move_range("A1:A2", rows=2, cols=1)` → 保存した
  ファイルは `<hyperlink ref="A1" …/>`（値は B3）、注記は B4。再読込すると `{'A1': 'http://e.com/'}`。読み込んだ
  ブックで動かしても同じだった。ADR-0039 § 10 には、insert_rows の同じ現象が c82 の行として既にある
  （L615, `known-differences.toml` L363）。
- 影響: § 1.2 の「リンクは移る」は ooxml-rs の選択としては妥当（decision 4 と c82 に揃う）。ただし ADR は
  それを upstream どおりと書いており、§ 4 の「upstream が受理する拒否と (B) だけが § 10 の行」から
  この差分が漏れる。§ 4 と Test oracle 2 の「a moved hyperlink」ケースは upstream 出力との差分になるので、
  known-difference に載せないとスコアボードで fail になる。
- 修正案: Context 3 を「in memory the link travels; the saved `ref` stays where it was assigned (L243), so
  the file keeps the link at the old position; a destination cell's link is lost」に直す。
  § 4 に § 10 / `known-differences.toml` の行（c82 と同じ根拠）を加える。

### M3（Major）: 推奨案 (B) が実装できるところまで決まっていない

- **translate=True との合成**: (B) は「a reference wholly inside S is moved by the offset」を全登録場所に適用する。
  移動した数式自身にも適用すると、S 内を指す相対参照は translate で 1 回、(B) でもう 1 回ずれる。適用しないと、
  S 内を指す絶対参照の扱いが Excel の cut と食い違う。適用の順序と範囲が書かれていない（u20 の 2 回目の move は translate=True）。
- **相対参照の族**: ADR-0018 §3.2 の書き換えは軸方向の単調なシフトなので、CF/DV/x14/スパークライン、テーブル列の
  式（L17, L19–L21, L37）、相対名の相対参照を anchor で 1 回書き換えれば済んでいた（§3.3.4）。ブロック写像は平行移動と
  可換ではない。sqref の各セルで参照先が「wholly inside S」「部分重複」「外」に分かれるので、anchor 1 点の判定は
  他のセルに対して誤る。共有数式は ADR-0018 §3.3.2 のメンバーごとの手順で扱えるが、ADR はそれも書いていない。
- **登録簿**: ADR-0018 §2.2 は「every row has, per operation, exactly one of the rules」で、ADR ↔ data テストもある。
  move は新しい操作なので、`LOCATIONS` の L1–L74 と `EXTENSIONS` に列が要る（L30 `linkedCell`、L42/L56 の
  コントロール式、L48 `cx:f`、L52 ピボット、L54、L55、L65、L70 の規則など）。「reuses ADR-0018's one-plan rewrite
  with a block mapping」の一文と「roughly doubles the unit」という見積もりは、この量を数えていない。
- 修正案: (B) を残すなら、少なくとも (1) translate と (B) の順序、(2) 相対参照の族の規則（例: 族のうち 1 セルでも
  境界をまたげば拒否）、(3) 登録簿の move 列（または「(B) の対象行」の表）を書き、(2) を Excel spike の項目に入れる。
  見積もりはそのうえで出し直す。

### M4（Major）: Q1 に fail-closed の案が無く、(B) を推す理由が実際の差より強く書かれている

- 根拠: ADR-0024 Q2 の決定理由は「Silent wrong references are the failure ADR-0018 was written to prevent …
  ooxml-rs fails closed rather than reproduce a data-losing behaviour」、ADR-0018 の原則は「places it cannot
  rewrite refuse instead of going stale」。ここから素直に出てくる **(C) 外部から S ∪ D を参照する場所があれば拒否**
  （ADR-0003 §3.2 の依存集合と登録簿の読み取りで判定できる。Excel spike は要らず、書き換え経路も要らない）が
  選択肢に無い。(C) でも u20 は通る。u20 の数式は A–C 列しか参照せず、S ∪ D を外から指す参照が無いため。
- 推奨の理由「a moved total that silently sums empty cells」について:
  - (A) でも 1.5 によって依存先のキャッシュは剥がされ、再計算される。古い値が残るのではない。
  - (B) でも部分的に重なる参照（`SUM(A1:A10)` で A1:A5 だけ動かすなど）は「unchanged」なので、同じように
    空のセルを足す。
  - (B) は失敗を狭めるだけで無くしはしない。そのことが owner に見えるように書くべき。
- 修正案: Q1 に (C) を加え、(A)/(B)/(C) それぞれについて u20 の結果、実装量、Excel spike の要否、
  部分重複のときの挙動を並べる。推奨は owner が比べられる形で書き直す（どれを選ぶかは owner が決める）。

### m1（Minor）: 拒否の表と § 5 の reason 列挙が閉じていない

- translator の失敗は `OutOfBounds` のほかに `Lex` と `NameCollision` がある（`formula/translate.rs` L12–17）。
- 1.5 の「as for a write」を取ると ADR-0003 §3.3 の `IterativeCalculation`、セル索引の `MissingReference`
  （`index.rs` L218/226）、VML が XML でないときの `PartNotEditable`、`sheetData` や行の中の `mc:AlternateContent`
  （ADR-0018 L31）も返る。
- 「既存の書き込みと ADR-0018 §2.4 の共通の拒否はそのまま返る」と一文書き、`MoveRefused` の reason に
  `Lex`/`NameCollision` を足す（あるいは translator のエラーをそのまま返すと決める）。下端・右端のはみ出しは
  upstream が受理する（`TranslatorError` は上と左だけ。行番号の正規表現は 7 桁まで通る）。これも § 10 の行にする。
  upstream は失敗の時点までに移したセルを戻さない（非原子的）。これも同様。

### m2（Minor）: ピボットテーブルの領域（ADR-0018 L52）の扱いが書かれていない

- テーブルは「header cells must equal the column names」で拒否しているが、ピボットの `location/@ref` も
  ADR-0018 G1 では「X if the edit crosses or moves it」になっている。今のセル書き込みはピボット領域を拒否しない
  ので、「書き込みと同じく受理」でもよい。ただ、どちらにするかを表に書く。L54 `singleXmlCell`、L65 RTD の
  `tp/tr/@r`、L26 `cellWatch` は位置に残る（(A) の「Everything else stays」）ことも明記する。

### m3（Minor）: § 1.1 と § 1.5 の食い違いと、書かれていない付随規則

- 1.1 は「cached values travel」、1.5 は移動した数式を書き込み扱いにしてキャッシュを剥がす。数式セルについてはどちらかに揃える。
- `sst/@count`: 上書きされて消える `t="s"` のセルの分だけ減る（「nothing is added」だけでは足りない）。
- `dimension` が D まで広がるか（cell write の規則で広がる、と書く）。
- 中身が空になった `<row>` が `ht`/`s`/`hidden` を持つときは残すこと。

### m4（Minor）: Journal 節の分類と changed set の書き方

- 「epoch-closing」は ADR-0024 §4.1 の class ではなく ADR-0031 §2.2 の分類。引用先を直す。
- (A) では他の場所の式を書き換えないので、`merge_clearing` と同じように **targets を持つ barrier op**
  にすれば、R2（同じエポック内で動かして戻すとバイト同一に戻る）を保てる。それを捨てて epoch-closing にする
  理由を (A)/(B) で分けて書く。Alternatives の「bulk だから」は `write_cells` と `merge_clearing` にも当てはまる。
- 「every position of S ∪ D is in the changed set」をそのまま読むと、列全体の move（`A1:A1048576`）で 100 万件の
  snapshot が要る。「S ∪ D で前後どちらかにセルがある位置」に限る。
- §6.1 の echo: D の既存 echo が終わるか、moved content の echo が付いてくるかが書かれていない。

### m5（Minor）: sequential op の意味を独立に確かめる oracle が無い

- Journal の oracle 1 は sequential op を参照にするので、sequential op 自体の誤り（重なりの扱い、注記とリンクの
  付け替え）は検出されない。「disjoint、上下左右の重なり、斜め」をランダムに生成し、単純な格子モデル
  （位置 → 値・数式・s・注記・リンク）と照合する差分テストを oracle 1 に足す。translate=True の数式は
  openpyxl の `Translator` とも照合できる。
- 手書き変異に「translate と (B) の二重適用」（M3 を (B) で決めた場合）を加える。

### m6（Minor）: P6 から外れるのはシート内の move だけ

- § 3 の「P6 leaves Part B」は言い過ぎで、copy と cross-sheet の cut/paste は Part B に残る。ADR-0024 §4.1 の
  P6 行への note として範囲を書く。ADR-0039 L459（`move_range` refused）、`docs/compat/openpyxl.md` の u20 行、
  `u20_editing_move_range.py` の `KNOWN_UNSUPPORTED` を更新する作業を Delivery 4 に入れる。

### n1（nit）

- § 4 の「if the layer exports it」: 層には `ooxml_rs/openpyxl/formula/translate.py` が既にあるので、
  どの例外を投げるかを言い切る。

## Q1 について（決定はしない）

選択肢の組み立てには M4 の欠けがある。推奨の (B) は M3 を埋めるまで見積もりも可否も評価できない。
(A) は実装できる状態にある。ただし decision 4（参照を古いまま残さない）との関係は owner の判断として明記が要る。

## 判定

converged: **no**（Blocker 0 / Major 4 / Minor 6 / nit 1）

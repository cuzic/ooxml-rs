# PR #849 レビュー（Opus, round 1）

対象: impl/opx-m2-n @ b8ccf5edc8b2305f56026165bdc95a64b68843e1

## 結論（先に）

ADR-0024 post-acceptance note「Three ops for ADR-0039 M2」(b) の (i)〜(iv) は実装どおりに動く。
C4 の根（session `cellStyleXfs` を表の順に先に歩く）、同じ写像での id の書き換え、Base ノードへの戻しの拒否、
2 回目の save で session の項目が Base になり件数が更新されることを、プローブで確かめた。
拒否はどれも `Err` ⇒ byte-identical だった。Blocker と Major は無い。
Minor は、新しい拒否のテストが足りないこと、§ 10 に載っていない差分、Python の `cell.style = NamedStyle` の同一性判定の 3 件。
**converged: yes**。ただし PR は main と衝突していて（`bindings/python/src/workbook.rs`、`docs/compat/openpyxl.md`）CI が 1 本も走っていない。
マージの前に main の取り込みと CI の全緑が要る。

## 前ラウンドの解消状況

初回のため無し。

## 確認したこと（プローブ。コミットしていない）

`journal/tests/named_style.rs` に一時的なテストを足して走らせた（`cargo test -p ooxml-xlsx --lib`、3 件とも通過）:

- **2 回の save**: `add(Gen0 bold)` → save → `add(Gen1 italic)`、`A1←Gen1`、`B1←Gen0` → save → 何もせず save（バイト一致）→ `A1` を `s=0` に戻す → save。
  1 回目の出力は `cellStyleXfs count="2"`、font 2 = `<b/>`。2 回目は Base になった Gen0 の font 2 が動かず、Gen1 の font 3 が後ろに付き、
  `cellStyleXfs` の id は 2/3。`try_rebase` が `base_style_counts()` を読み直すので（`journal/commit.rs:455`）、2 回目の C4 は Gen0 を Base として扱う。
  4 回目でも `cell_style_name(B1) == "Gen0"`。
- **Base の font を使う named style**（`fields` に name と size を宣言した太字 = Base の font 1）と session の `numFmt` "0.000"。
  適用したあとセルを戻して save → font は 1 のまま再利用、`numFmt 164` は csx の根として残る。
- **拒否が byte-identical**（`refuse` で sequential と shadow の両方、さらに `Journal` の save も Base と一致）:
  `cellStyles` に `mc:AlternateContent` がある（`NotExpressible`）、`cellStyleXfs` が無い（`NotExpressible`）、
  Base の `cellXfs` に範囲外の `xfId="3"` がある（`DanglingReference`）。
- (2) の「session の項目があるときだけ」の条件（`registry/styles.rs:2277-2283`）は**穴ではない**。
  `StyleXf` は append のときに今の shadow から作られる（`journal/mod.rs:606-623`）ので、session の `xfId` を持つなら、それを作った add はログでその前にある。
  replay も truncate も先頭からの prefix なので、add が無いまま `StyleXf` だけが再生されることはない。
  session の項目が無いのに `xfId ≥ Base の件数` になるのは、ファイル自身のぶら下がりを写したときだけ。
  そのときは add の側が `xfs` の最大 `xfId` を見て拒否する（`registry/styles.rs:1991-1996`）。
  このため、ぶら下がりが後から新しい項目を指すようになることはない。ADR の文（i）より条件が 1 つ多いことは、PR 本文に書いてある。
- P 射影の緩和（`journal/project.rs:583-593`）は、`cellStyleXfs` を `resolve_xf` で中身に解決して比べるもので、隠れるのは font・fill・border・numFmt の番号だけ。
  `apply*`、`alignment`、`protection` の子は比較に残る。allowed diff（`allowed.rs:609-615`）は `cellStyleXfs/xf` と `cellStyles/cellStyle` の Create と count に限られ、既存の項目の変更は許していない。
  R4 の述語が csx を使用側に足していること（`predicates.rs:930,944`）も問題ない。Base の csx は Base の項目しか指さない。

## Findings

### m1（Minor）: 新しい拒否のうち 4 つに Err ⇒ byte-identical のテストが無い

- 根拠: `n02`/`n03` が押さえるのは、同名、case folding、空の名前、空の表、`cellStyles` が無い場合だけ。
  次の拒否にはテストが無い（AGENTS.md「新しい拒否には必ずこのテストを付ける」）:
  - `registry/styles.rs:1985-1987`: `has_ac || !stable`（ADR が名前を挙げている `mc:AlternateContent`）
  - `registry/styles.rs:1991-2001`: `DanglingReference`（PR で増えた拒否）
  - `registry/styles.rs:1975-1977`: XML として不正な文字
  - `check_limits`: 合算の `StyleTableFull`

  `cellStyleXfs` 要素そのものが無い場合も無い（n03 は `count="0"` だけ）。上のプローブで挙動は正しいと確かめた。
- 修正案: n03 に「`cellStyles` の `mc:AlternateContent`」「`cellStyleXfs` 要素なし」「Base の `xfId` が範囲外」の 3 件を足し、`refuse` で確かめる。
  `StyleTableFull` は、既存の上限テストの fixture（`cellXfs+cellStyleXfs` を上限ちょうどにしたもの）で 1 件足す。

### m2（Minor）: 2 回目の save の固定ケースが無い

- 根拠: n04〜n07 はどれも 1 回の save で終わる。session の csx が save のあと Base になること
  （`base_style_counts` に `cell_style_xfs` と `cell_styles` が入り、C4 の根から外れ、拒否が Base の件数で判定される）は、プローブでしか確かめていない。
- 修正案: 上の「2 回の save」のプローブ（add → save → add と適用 → save → 空の save が一致）を n10 として入れる。
  「`base_style_counts` が `csx.count` を読み直さない」変異で落ちることを確かめる。

### m3（Minor）: Open questions のうち 3 つの差分が ADR-0039 § 10 に無い

- 根拠: (a) 名前の比較で大文字と小文字を区別しない（ADR-0024 note (b) が `Planner::named` の folding を指定しているので、仕様どおり）。
  (b) 追加したあとの `NamedStyle` はスナップショットで、属性に代入すると `UnsupportedFeatureError` になる。
  (c) どの `cellStyle` も指していない `xfId` のセルで `cell.style` を読むと `UnsupportedFeatureError` になる。
  3 つとも upstream と挙動が違うが、PR 本文の Open questions にしか書かれていない。
- 修正案: 3 つを ADR-0039 § 10 の表に 1 行ずつ足す。いま直す必要は無く、どれも known difference でよい。
  (a) は ADR が指定した挙動、(b) と (c) は fail closed。c72/c73 の fill の差分（`bgColor indexed=64`）は既存の差分で、TOML に入っているのでこのままでよい。

### m4（Minor）: `cell.style = NamedStyle(...)` を同一性で判定していて、upstream が通す書き方で `ValueError` になる

- 根拠: `bindings/python/python/ooxml_rs/openpyxl/_core.py:225` は `wb._named_objs.get(value.name) is not value` で判定している。
  upstream（`styles/styleable.py` の `NamedStyleDescriptor.__set__`）は `style not in coll`、つまり `Serialisable.__eq__` による値の比較で判定する（`NamedStyle.__iter__` が返すのは name、builtinId、hidden、xfId で、font などは比較に入らない）。
  そのため、ループの中で毎回同じ内容の `NamedStyle(name="h", font=Font(bold=True))` を作って代入するスクリプトは、upstream では通る。
  こちらでは 2 回目に `add_named_style` に入り、`ValueError("Style h exists already")` になる。黙った誤りではないが、互換性が落ちる。
- 修正案: upstream の等価判定に合わせる（最小なら、既存の名前と builtinId と hidden が一致すれば add をせずに名前で適用する）。どこまで揃えるかは、openpyxl 3.1.5 の `NamedStyle.__iter__` を読んで決める。
  test_openpyxl_compat_n.py に「同じ内容の別オブジェクトを 2 回代入」を 1 件足す。

### n1（nit）: `Journal::named_style_names` がシート 0 を経由する

- 根拠: `journal/public.rs:725-728` は `with_sheet(0, …)` を使う。シートが 0 枚の workbook（ADR-0022 のテンプレート、upstream の `wb.remove` で全部消した場合）ではエラーになる。
  `add_named_style` の側は workbook-scoped なので通る。
- 修正案: シートを経由せずに styles part を読む（`cell_style_read.rs:255` の本体は `self.wb` しか使っていない）。後続でよい。

### n2（nit）: 組み込みスタイルを使うと `builtinId` が重複しうる

- 根拠: 日本語の Excel が書いたファイルでは、`builtinId="0"` の名前が「標準」になっている。
  このファイルで `cell.style = "Normal"` とすると、`_builtin_style` が `builtinId=0` の "Normal" を 2 つ目として足す。
  「良い」（26）と "Good" でも同じことが起きる。upstream も同じ動きなので互換性は崩れていないが、Excel がこれを修復の対象にするかは確かめていない。
- 修正案: Excel VM で一度開いて確かめる。修復されるなら、§ 10 に載せるか、同じ `builtinId` の既存スタイルに名前で寄せるかを owner に聞く。

## Open questions の扱い

| 項目 | 判断 |
| --- | --- |
| 名前の case folding | ADR どおり。§ 10 に載せる（m3） |
| c72/c73 の fill 差分 | 既存の差分。TOML に入っているのでこのまま |
| NamedStyle のスナップショット | § 4 の値のスナップショットと同じ方針。§ 10 に載せる（m3） |
| 名前の無い `xfId` で `cell.style` を読むと例外 | fail closed。§ 10 に載せる（m3） |
| `#[expect(clippy::large_enum_variant)]` の削除 | 問題なし（unfulfilled expect を外しただけ） |

## マージ前に要ること

- main と衝突している（`bindings/python/src/workbook.rs`、`docs/compat/openpyxl.md`。`git merge-tree` で確認）。
  CI のチェックは 0 件。main を取り込み、CI が全緑になってからマージする。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 2）

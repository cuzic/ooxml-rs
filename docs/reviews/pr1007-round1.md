# PR #1007 レビュー（Opus, round 1）

対象: docs/pptxgenjs-m2-citations @ 16301aa6143395f4d809192665dd4c1e30f7728d

## 結論（先に）
converged: yes。差分はテストのコメントと ADR の note だけで、テストの期待値・コードは変わっていない（`+//` 以外の追加行なし）。
上流 v4.0.1 の `src/*.ts`（GitHub タグ）と突き合わせ、18 本すべての引用を確認した。規則と違う場所を指す引用は無い。Minor 2 件と nit 1 件のみ。

## 確認したこと
- 引用: 18 本すべてについて、引用した行を上流 v4.0.1 の src で読んだ。
  - `pptxgen.ts` の layout setter（119-128）、`defineSlideMaster`（743-756）、masterName の探索（671-674）。
  - `slide.ts` の slideNumber（77、146-153）、`addTable`（229-233）。
  - `gen-objects.ts` の master 目的語（67-83）、slot の照合（1022-1026）、表の既定値と autoPage（830、847-854、962-982）。
  - `gen-xml.ts` の表（168-335）、run の継承（1292-1296）、段落分割（1231-1256）、bullet（884-930）、枠線（354-361）、色（`gen-utils.ts` 136-159）。
  - `gen-tables.ts` の分割処理（21-22、117-161、197-211、319-346、355、412-470）。
  - `core-enums.ts` の `MASTER_OBJECTS`、`PLACEHOLDER_TYPES`、scheme 列挙。
  - ずれ・別関数を指すものは見つからなかった。
- テスト: `node --test test/pptxgenjs-model.test.mjs` は 193 本すべて通過（wasm は他 worktree のビルド済みを一時コピー）。
- 食い違いの記述（align があると bullet で段落を分けない）: 正確。
  - `gen-xml.ts:1231-1241` は align（run か親）があれば align 分岐に入り、bullet 分岐（`else if`）を見ない。
  - 'one' と 'two' は同じ align なので段落が分かれず、`:1287` で run ごとに `a:pPr` が出る。したがって「第二の a:pPr」の記述も正しい。
  - `-342900` は `DEF_BULLET_MARGIN` 27pt × 12700 と一致する。
  - Issue #1008 が立っており、この PR では直していない。
- ADR-0013 note: 拒否の順序は `table.rs:1133-1139` と `tcpr_edit:1148-1150` に一致する（validate → CellNotFound）。
  - `InvalidSchemeColor` と `CellNotFound` は `add_table.rs:326-342` の Err ⇒ byte-identical で検証されている。
  - 削除する fill の 6 種は `remove_fills` に一致する。
  - `set_fill` は未変更。
- ADR-0037 note: #693（S1a）と #724（S1b）はどちらも merged で題名が合う。
  - 閾値（mean ≤ 0.01、changed-pixel ≤ 0.03、LibreOffice 25.2.7.2、1281×720）は「Rendering threshold (fixed)」の節（572-576 行）と一致する。
  - 「§8 items 1–5 は S1a」「未測定は per-demo build time・50 枚の load・WebKit」も 597-600 行と合う。

## Findings
### m1（Minor）: ADR-0013 note の「局所性」を裏づけるテストが無い
- 根拠: note は「`a:tcPr` の他の子（margins、borders）はバイトを保つ」と書く。`set_solid_fill_writes_transforms_and_refuses_unchanged` が見るのは書かれた `solidFill` と Err 時の不変だけ。変換の拒否（`validate` の別エラー）も、この test では通っていない。
- 修正案: note の文言を `set_fill` と同じ経路によるもの、と明示するか、隣接 child を持つセルのテストを follow-up で足す。

### m2（Minor）: 閾値の根拠は「上の節」で足りるが、`gen-utils.ts:77` の引用が「100 以上」と食い違う
- 根拠: rowH のテスト注釈は「`gen-utils.ts:25,77` は 100 以上を EMU とみなす」と書く。25-27 行は `< 100` が inch、`>= 100` が EMU。77 行の `inch2Emu` は `> 100` で、ちょうど 100 は inch として掛け算される。
- 修正案: 「100 超（`inch2Emu`）」と書くか、77 の引用を外す。

### n1（nit）: ADR-0037 note の数え方
- 根拠: 「Three sentences of this ADR still say…」のあとで、本文の 2 文を指して「Both body sentences」と書いている（1 つ目は header で、更新済み）。
- 修正案: 「The other two」にする。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

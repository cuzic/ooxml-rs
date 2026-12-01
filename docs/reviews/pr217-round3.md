# PR #217 レビュー（Opus, round 3）

対象: impl/xlsx-ej-j1-attr-order @ 91799845697bcf3ca42a24e08e5e2bdcfb038ec9

## 結論（先に）
round 2 の M1・M2・M3・m1 は、指摘した入力では挙動で直っている。新しい `LensMut::sort_attrs_by_key` は
並べ替えだけをする。属性の値は変えず、順が変わらなければ dirty にしない。docx/pptx からは呼ばれていない。
ただし m1 の修正（「属性の集合が Base と等しければ並べ替えない」）で、別の履歴依存ができた。
属性を消してから同じ値で付け直すと、その属性が末尾に移る。集合は Base と等しいので、Base の順にも schema の順にも戻らない。
Excel が書く schema 順の行（`x14ac:dyDescent` 付き）で起きる（M1）。**converged: no**。

## 前ラウンドの解消状況
- M1: 解消。Base が前回 session の出力（`cellXfs` の xf 2 が `numFmtId="2" … fillId="2" … applyNumberFormat applyFill`）のとき、
  Journal の 2 履歴（B5 を Fill→NumFormat と NumFormat→Fill。H5 は逆順。間に bold の C5/G5 と border の I5 を挟む）で、
  styles と sheet1 はバイト単位で同一。B5/H5 は `s="2"` になり、Base の xf 0〜3 のバイトは変わらない。
  新しい xf は 4（bold）と 5（border）で、番号は連続し、`count="6"`。`merged_base` は `new_xf` を通るので、参照する `s` はすべて書き換わる。
- M2: 解消。`x14ac:dyDescent` 付きの行に Hidden/Outline を逆順で当てても同一（PR のテストと同じ結果をプローブでも確認）。
  行に `xmlns:q` を宣言し `q:z` を持つ Base 行でも、2 履歴は同一。宣言は `q:z` の前に残り、出力は開き直せて、`XmlDocument::parse` も通る。
  宣言が後ろに移っても、XML では要素上の宣言の位置は prefix の有効範囲に関係しない。
- M3: 解消。並べ替えは解析済みのエントリを動かすだけで、`set_attr` しないので、panic も `Err` も起きない。
  re-render した `&#1;` を生の U+0001 で書くのは既存の挙動。`xml/write.rs` の `escape_attr` は main から変わっておらず、
  dirty なタグはこの PR の前から同じように描画される。この PR の指摘ではない。
- m1: 解消（自己終了の Base 行にセルを足しても、属性の順は Base のまま）。ただし下の M1 を参照。

## Findings
### M1（Major）: 属性を消して同じ値で付け直すと、その属性が末尾に残る。集合が Base と等しいので並べ替えず、出力が履歴に依存する
- 根拠（Journal のプローブ。最終状態は Base と同じで、どちらも A1 に `Number(5)`）:
  Base 行 `<row r="1" spans="1:2" ht="20" hidden="1" customHeight="1" x14ac:dyDescent="0.25">`（Excel が書く schema 順）
  - 履歴 A: `num(A1)` → `<row r="1" spans="1:2" ht="20" hidden="1" customHeight="1" x14ac:dyDescent="0.25">`
  - 履歴 B: `Hidden(false), Hidden(true), num(A1)` → `<row r="1" spans="1:2" ht="20" customHeight="1" x14ac:dyDescent="0.25" hidden="1">`

  `Outline(0), Outline(1)` でも同じ（Base `<row r="1" outlineLevel="1" spans="1:2">` が `… spans="1:2" outlineLevel="1">` になる）。
  セルでも起きる。Base `<c r="A1" t="b" s="1">` に `Bool(true)` と、`Number(3), Bool(true)` を当てると、
  前者は `t="b" s="1"`、後者は `s="1" t="b"` になる。RowEdit の `put` と `remove_attr`/`set_attr` は、消した属性を付け直すと末尾に足す。
  `attrs_touched` は集合で比べるので、B は「触っていない」と判定されて並べ替えない。結果は Base の順でも canonical な順でもない。
  ADR note の「Base node whose attributes equal the Base's … is untouched」と、Base 行のバイトを保つという局所性の主張は、この形では成り立たない。
  oracle 11 の生成器は Base 行に `hidden`/`outlineLevel` を持たせないので、この形を作らない。
- 修正案: own_dirty で `attrs_touched` が false のノードは、Base の開始タグでの位置をキーにして `sort_attrs_by_key` する
  （`source_attrs` の添字。Base の順に戻り、属性の集合が同じなのでタグは Base と同じ順で再描画される）。
  行・列・セルの 3 経路に入れ、上の 3 つの 2 履歴（hidden・outline・セルの `t`）を固定ケースにする。

### m1（Minor）: `sort_attrs_by_key` の「順が変わらなければ dirty にしない」を確かめるテストが無い
- 根拠: `changed` を常に true にする変異を入れても、ooxml-core と ooxml-xlsx の lib テストはすべて通る
  （xlsx の呼び出し元はすでに dirty なノードにしか使わないので、観測されない）。ADR note はこの性質を Layer 1 の raw copy の前提として書いている。
- 修正案: ooxml-core に、並び済みのノードで `false` を返し、`serialize` が元のバイトのまま（own_dirty も subtree_dirty も立たない）であるテストを足す。

## 確認したこと（問題なし）
- `sort_attrs_by_key` は `(key, 元の添字)` で安定ソートし、エントリを動かすだけ。名前・prefix・値の文字列は変えない。
  順が変わったときだけ `mark_own_dirty` と `mark_path` を呼ぶ。`node_mut` は dirty を立てない。
- 呼び出し元は `canonical.rs` の `reorder_attrs` だけ（`grep -rn sort_attrs_by_key crates xtask`）。docx/pptx の出力は変わらない。
  CI の pptx T3 read-back（python-pptx 1.0.2）、docx registry read-back、libreoffice、openpyxl は pass
  （Rust の test/clippy/codegen と Python binding (windows) はレビュー時点で pending）。
- `attrs_touched` は op ごとに見て正しい。Height は同じ値なら `set_attr` がその位置で値を変え、集合も同じなので触っていない扱い。
  Hidden/Outline の付け外し、style（`s`/`customFormat`）の付け外しは、集合が変わるので並べ替える（集合が Base に戻る場合は上の M1）。
  分割された列は span が無いので、新規として並べ替える。
- セルで StyleIndex(0)→StyleIndex(1) を挟む履歴は、`canonicalize_at` が `s` をその位置で書き直すので、Base と同一。
- `merged_base` は Base 側の最小番号を選び、Base の xf のバイトは変えない。session 内のマージより先に Base と比べるので、
  Base と等しい survivor が session の代表にならない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）

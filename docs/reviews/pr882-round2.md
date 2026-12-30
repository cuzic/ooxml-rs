# PR #882 レビュー（Opus, round 2）

対象: impl/opx-m3-hyperlinks @ d57b7f5d3（diff 31722546..d57b7f5d）

## 結論（先に）
M1・M2・m1–m3・n1 は直っている。`fill` の判定は `Journal::set_hyperlink` の 1 呼び出しの中で、その時点のセルに対して行われ、
Python 側は upstream の `val.target or val.location` に当たる文字列を渡すだけ（古い読み取りに頼っていない）。
ただし B1 の修正は `CellRef::formula()` を使っており、これは `t="normal"` 以外（`shared` / `array` / `dataTable`）で `None` を返す。
キャッシュ値の無い共有数式セルは今も「空」と判定され、数式が URL 文字列で上書きされる。共有数式（Excel のフィルダウン）は
普通のファイルにあり、前のセルを書くと依存セルの `<v>` は ooxml-rs 自身が消すので、正常な編集の流れで起きる。converged: no。

## 前ラウンドの解消状況
- B1: **一部だけ直った**。通常の数式（`t` なし）は守られる（Rust・Python のテストあり。`&& c.formula().is_none()` を外すと
  `formula_cell_keeps_its_formula_and_empty_cell_is_filled` が落ちる）。共有数式は B1-r2 として残る。
- M1: 直った。`#` で始まる target は `location`（`#` を外したもの）になり、空セルの値は `"#Sheet2!A1"` のまま（upstream と同じ）。
  `check_location` は数式パーサーで読むので、`#'My Sheet'!A1`（`Prefix::Sheet` で存在確認）と `#MyName`（接頭辞の無い
  `Expr::Name`、存在確認なし。Excel と同じく開くときに解決）はどちらも通る。存在しないシートは `UnknownSheet` で § 10 に記載。
- M2: 直った。`remove_hyperlink` は、そのセルを含む複数セルのリンクがあれば `HyperlinkOverlap` を返し、byte-identical（Rust・Python のテストあり）。
- m1: § 10 に行が追加された。
- m2: c95 が追加され、known-differences に fragment の分割が入った。
- m3: URL の target と location の組み合わせは `target#location` に組み直して受け付ける。file target + location は拒否で § 10 に記載。
- n1: 直った（`range_boundaries` の例外を飛ばす）。

## Findings

### B1-r2（Blocker）: キャッシュ値の無い共有数式セルにリンクを付けると、数式が URL 文字列で上書きされる
- 根拠: `journal/public.rs` `set_hyperlink` の空判定は `c.value()? == Empty && c.formula().is_none()`。
  `CellRef::formula`（`worksheet.rs` L130–135）は `<f>` の `t` が無いか `normal` のときだけ `Some` を返し、
  `<f t="shared" si="0"/>` の member と `<f t="shared" ref=… si="0">…</f>` の master では `None`。
  `<v>` が無ければ `value()` は `Empty` なので「空」になり、`LinkOptions.text` が入る。`set_hyperlink_inner` の text 書き込みは
  `plan_cell_write`（`set_string` と同じ）で、共有 member・master への値の書き込みは拒否されず（hand-off して上書き）、そのセルの数式が消える。
  `<v>` の無い共有数式は、Excel のファイルでも前のセルに書いた後に普通に起きる: `plan_strip`（`edit.rs` L1932–）は census の
  依存数式（共有 member を含む）の `<v>` を消す。
  再現の流れ（コードからの推論。手元ビルドはしていない）: Excel で `B1:B10 = A1*2` をフィルダウンしたファイルを読み、
  `ws["A5"] = 1` → `ws["B5"].hyperlink = "https://example.com/"` → B5 は URL 文字列になり、数式が消える。
  upstream は共有数式を各セルの `"=…"` に展開して読むので `_value` は None ではなく、値は変わらない。
- 修正案: 空判定を `formula()` ではなく生の `<f>` 要素の有無にする（例: `c.raw().elements().any(|e| e.is(sml::CellFormula::QNAME))`）。
  共有 member・共有 master それぞれで `<v>` を持たない fixture を作り、数式が残るテスト（Rust）と、判定を `formula()` に戻す変異を足す。

### m1（Minor）: キャッシュ値の無い配列数式の anchor と、配列・spill の結果セルへのリンクは拒否される
- 根拠: 上と同じ判定で「空」となり、text 書き込みが `ArrayAnchor` / `ArrayResultCell` で拒否される（Err ⇒ byte-identical は
  `multi_op_call` の巻き戻しで保たれる）。upstream は anchor では値が `ArrayFormula` なので埋めずにリンクを付け、結果セルには値を書く。
  安全側の拒否で、B1-r2 の修正（`<f>` の有無）で anchor の件は直る。結果セルはそのまま拒否でよいが § 10 に 1 行足す。

### n1（nit）: `"#"` だけ、または数式として読めない `#…`（`#Sheet 2!A1` など）は `InvalidFormula` になる
- upstream はそのまま書く（Excel では開けない）。拒否で問題ないが、Python でどの例外になるかをテストか § 10 に書くとよい。

## 確認したこと（問題なし）
- `fill` は空のときだけ使われ、判定・remove・set は 1 回の `Journal` 呼び出しの中（古い Python 側の読み取りに依存しない）。
- `"#Sheet2!A1"` の `fill` は `#` 付きの元の文字列で、upstream の値と一致する。
- `remove_hyperlink` の拒否は `HyperlinkOverlap` → `UnsupportedFeatureError`。merge と同じ `A1:B2` のリンクのアンカーへの `= None` も
  拒否になる（round 1 で挙げた形。黙った no-op ではなくなった）。
- CI（`gh pr checks 882`）はレビュー時点で pending（Rust・Python とも）。

## 判定
converged: no（Blocker 1 / Major 0 / Minor 1 / nit 1）

# PR #881 レビュー（Opus, round 2）

対象: impl/opx-m3-defined-names @ 34632815（round 1 からの差分 adc383e7..34632815）

## 結論（先に）
M1 は直っている。`replace_defined_name` は常に 1 つの in-place edit になり、`NameEdit` の新しい `clear_comment` と
`hidden: Some(false)`（属性の除去）は staging・log・reopen・`apply_seq` の全経路に渡っている（構造体リテラルなので漏れはコンパイルで落ちる）。
新しい名前に `Some(false)` を渡しても何も書かず、拒否はどれも stage より前か stage 中の `Err` で返る。修正コミットに新しい Blocker/Major は無い。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。remove+add は消え、既存要素に `set_text`、comment は `set_comment` / `clear_comment` なら `remove_comment`、hidden は
  `Some(true)` で set・`Some(false)` で `remove_hidden`。`names_dn.rs` の新テストは `function`/`vbProcedure`/`description` の保持、
  位置（First < Macro < Last）、comment と hidden の除去を確かめる。手書き変異（`clear_comment` を無視、`Some(false)` を無視、remove+add に戻す）は
  どれもこのテストの assert で落ちる（読みで確認）。
- m1: 解消。ADR-0031 末尾に `hidden` と `clear_comment` の note がある。
- m2: 解消。ADR-0039 § 10 の行に「`hidden="0"` は `None` で読む」が入った。順序の記述も in-place に合わせて直っている。

## Findings
### m3（Minor）: 属性保持のテストが Rust だけで、layer（`wb.defined_names["x"] = d`）側に無い
- 根拠: round 1 は Rust と layer の両方を求めた。差分に `bindings/python/` の変更は無い。layer は `replace_defined_name` を
  そのまま呼ぶだけ（`defined_name.py` L159）なので挙動は Rust のテストで押さえられており、Minor とする。
- 修正案: `function="1"` 付きの名前を持つファイルを開き、`d.comment = "x"; wb.defined_names[name] = d` で保存して属性が残ることを見る pytest を 1 本足す（follow-up 可）。

## 確認したこと（問題なし）
- staging の no-op 判定に `(!clear_comment || raw.comment.is_none())` が足され、comment を消すだけの置換も stage される。
  `hidden="0"` の名前に `Some(false)` は no-op（属性はそのまま）。
- 新しい名前の枝は `clear_comment` を見ず、`hidden == Some(true)` のときだけ書く。`replace_defined_name` も新規なら `hidden.then_some(true)`。
- `replace_defined_name` の空 formula と大文字小文字違いの拒否は `append` より前。staging の範囲外スコープと不正な名前の拒否は
  `staged` の clone 上で起き、commit 前に返る。
- oracle1 の `NameG` は `Some(false)`（k % 11 == 8）と `clear_comment`（k % 13 == 5）を生成する。同じ名前に comment を付けてから消す列にも届く。
- `NameEdit` の生成箇所は `public.rs`（2 箇所）・`names.rs`（log と reopen）・`op.rs`・テストのみで、すべて新フィールドを渡している。
- CI: レビュー時点で Rust（test/clippy/codegen）、Python Windows、libreoffice は pending。ほかは緑。マージ前に全緑を確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

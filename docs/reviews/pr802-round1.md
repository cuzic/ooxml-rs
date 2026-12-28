# PR #802 レビュー（Opus, round 1）

対象: loop-dg12 @ fcf08c08ba010e2b22995add080ca83f3736570f

## 結論（先に）
converged: yes。`insert_dirty_field` は spec どおり、begin に `w:dirty="true"`、instrText、separate、end の 4 run を書き、結果の run は書かない。
最初に `write_gate_for(Operation::Text)` を通るので W1/W3/base の W2 は変わらず、dirty_code の無い spec は `InvalidValue { what: "dirty field" }` で拒否する。
拒否 6 種は byte-identical で、spec の変異 (a)〜(d) はすべてテストで落ちる（レビュー側で確認）。残るのは PR 本文の記録漏れだけ。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- 受け入れ条件: 4 種とも updateFields なしで `Ok`、settings.xml 不変、FieldScan の key が REF/PAGEREF/SEQ/TOC、開き直すと `write_gate()` が `StaleFieldRisk`
  （`insert_field.rs` の `dirty_fields_have_empty_results_and_reopen_gated`）。既存 `insert_field` の opt-in なし拒否の回帰も同テストにある。
- Err ⇒ byte-identical: `tests/dirty_field.rs` が trackRevisions / 保護 / base の `fldSimple TOC` / `Page` / 存在しないブックマーク / `InsideField` を `to_bytes() == source` で確認。
  拒否はすべて `stage_part` の前に返る。
- フィールドの形とエスケープ: ブックマーク名 `A&B<` で dirty PAGEREF を挿入するプローブで
  `<w:instrText xml:space="preserve"> PAGEREF "A&amp;B&lt;" \h </w:instrText>`、separate と end が隣接、開き直し可。
- 局所性: 同じプローブで、触っていない段落はシングルクォートの属性まで元のまま。
- 既存フィールドとの相互作用: W2 のスキャンは変えておらず、base に依存フィールドがあれば opt-in なしでは従来どおり拒否。
  dirty REF でも `field_bookmark_text` を通るので、自己参照 REF の拒否と `UnknownBookmark` は cached モードと同じ（安全側）。
- `insert_field_runs` は `Run: ChildOf<E>` の汎用で切り出され、cached モードの 5 run も同じ関数で書く（既存テストは全部緑）。
- ADR-0015 の note は spec の 4 点・基準 9 未了・Word が更新しない場合の扱いを書いている。ADR-0007 の note は §6.3 と Alternative 7 の例外を書いている。
- 変異（レビュー側で手で入れて確認）: (a) dirty モードで `w:dirty` なし → lib テスト失敗、(b) 結果を書く → lib テスト失敗、
  (c) `write_gate_for` を飛ばす → `dirty_field` 失敗、(d) `Page` を受け付ける → `dirty_field` 失敗。
- `cargo test -p ooxml-docx --all-features` と `cargo clippy -p ooxml-docx --all-targets --all-features -- -D warnings` は手元で緑。
- `git merge-tree --write-tree origin/main HEAD` は衝突なし。manual_check は触っていないので lo-check の manifest は不要。

## Findings
### m1（Minor）: PR 本文に spec が求める記録が無い
- 根拠: spec の受け入れ条件は、変異 (a)〜(d) が落ちることと、Word での確認（ADR-0038 基準 9）を owner-inbox に入れる項目として PR 本文に書くことを求めている。本文は loop の定型だけ。
- 修正案: 本文に、上の変異の結果と owner-inbox 項目「dirty-only の TOC と PAGEREF を Word で開き、確認の後に更新されること」を追記する（マージ時に owner-inbox へ転記でもよい）。

### n1（nit）: PR #801（loop-dg11）も ADR-0007 の末尾に note を追記している
- 根拠: 両 PR とも `docs/adr/0007-docx-phase1-template-filling.md` の末尾に節を足す。後からマージする方は文書の衝突になる（両方残すだけ）。
- 修正案: なし。後に入る方の main 取り込みで両方の note を残す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

# PR #798 レビュー（Opus, round 1）

対象: loop-dg4b @ d68c4977d439aad1727845fd8eb8bf3162182f9e

## 結論（先に）
タスク仕様 docs/tasks/dg4b.md の API・検査・受け入れ条件のテストは揃っており、worker が needs_input で止まった後の
未実装部分は見つからなかった（manual_check.rs は `..SectionFormat::default()` の 1 行だけで、新しいファイルは無い）。
CT_SectPr の順序（pgNumType → cols → … → docGrid）、Clear、Err ⇒ byte-identical（編集は clone の上で行い、
検査はすべて plan 段階）は正しい。ただし、`w:cols` の no-op 判定の属性比較を消す変異が全テストを通る。
段数だけを変える（等幅 2 段 → 3 段）呼び出しが黙って何もしなくなる退行を捕まえられないので Major とする。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## 確かめたこと
- `cargo test -p ooxml-docx --all-features --test structure section_format`: 14 passed。
- プローブ（コミットしない）:
  - 順序外の `<w:cols w:num="2" w:equalWidth="true"/><w:pgNumType/>` に `Set` → `w:pgNumType` の後ろへ `w:equalWidth="1"` で書き直し。Set が要素ごと置き換えるという仕様どおりで、変更は sectPr の span の中だけ。
  - `start` だけの `w:pgNumType` に `start: Clear` → 要素ごと消える。子（`x:a`）がある場合は既存テストで残ることを確認済み。
  - 段落内の sectPr で `<w:cols w:num="3"><!--c--></w:cols>` に同じ値を Set → 書き直す。Clear → `w:cols` が消える。
- 手書きの変異:
  - `count == 0` の検査を消す → `section_format_invalid_columns_and_start` が落ちる。
  - `start > i32::MAX` の検査を消す → 同じテストが落ちる。
  - `replace_property` の Cols 属性比較を `true ||` にする → **全部通る**（M1）。
  - `matches_attr` の `(Kind::PgNumType, "start")` の数値比較を消す → 全部通る（m1）。
- 干渉: #799（dg7a）が wml.toml、report.txt、生成物の wml.rs、manual_check.rs、ADR-0011 に触る。生成物は後からマージする側が再生成すればよい。

## Findings
### M1（Major）: `w:cols` の no-op 判定の属性比較にテストが無い
- 根拠: format.rs `replace_property` の `kind != Kind::Cols || (属性数と値の一致)` を `true || (…)` にしても、ooxml-docx の structure テストが全部通る。等幅（`w:col` の子が無い）の `w:cols` で `count`・`space`・`separator` だけを変える `Set` を、このガードだけが no-op 扱いから守っている。既存テストの 2 回目の Set は子の数が変わる（等幅 2 段 → 幅指定 3 段）ので、子の比較で検出されてしまい、ガードを通らない。
- 修正案: 等幅 2 段を Set した後に、等幅 3 段、`separator: false`、`space` の変更をそれぞれ Set し、出力が変わることを確かめるテストを足す。

### m1（Minor）: `w:pgNumType/@w:start` の数値比較による no-op にテストが無い
- 根拠: `matches_attr` の `(Kind::PgNumType, "start")` を消しても通る（`w:start=" 9"` に `Set(9)` を書いたとき no-op になることが確かめられていない）。挙動は正しい。
- 修正案: 空白付きの既存 `w:start` に同じ値を Set し、バイトが変わらないことを確かめる。

### m2（Minor）: PR 本文に変異の記録が無い
- 根拠: タスク仕様の共通項「新しい検査ごとに、それを壊す手書きの変異を…PR 本文に書く」。本文には手元で回したコマンドしか書かれていない。
- 修正案: 上の変異の結果（M1 のテストを足した後のもの）を本文に足す。

### n1（nit）: `apply_section` は `op.children` が `Some` なら Cols と決め打ちしている
- 根拠: format.rs `apply_section` の `if let Some(children) = &op.children { sect.remove::<wml::Columns>() … }`。今は節で子を持つ種類が Cols だけなので正しいが、`apply_ppr` のように `match op.kind` で分け、それ以外は `unreachable!` にしておく方が、将来の種類追加で黙って壊れない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）

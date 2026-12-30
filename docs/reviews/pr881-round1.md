# PR #881 レビュー（Opus, round 1）

対象: impl/opx-m3-defined-names @ b539b76506b0260ba1998f141d3ef3f79a4059da

## 結論（先に）
`hidden` の追加は replay・log・reopen・`apply_seq` の全経路に通っており（`NameEdit` は構造体リテラルなので漏れはコンパイルで落ちる）、
`_xlnm.*` の拒否、`del` の `KeyError`、大文字小文字だけ違う名前の拒否、`move_sheet` に追従するシートスコープは仕様どおり。
ただし `replace_defined_name` は、comment か hidden が少しでも違うと名前を remove+add で作り直す。このとき、ネイティブが読めない属性
（`function` `vbProcedure` `xlm` `shortcutKey` `description` など）は `Ok` のまま黙って消える。同じ置換でも
comment と hidden が同じときは in-place 更新なので、これらの属性が残る。Major 1 件。converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## Findings

### M1（Major）: `replace_defined_name` が comment/hidden の違いだけで remove+add し、ネイティブが表せない属性を `Ok` で黙って消す
- 根拠: `journal/public.rs` の `replace_defined_name` は `old.comment == comment && old.hidden == hidden` のときだけ in-place で、
  それ以外は `(name, "", …)` + `set` の 2 edit にする。`set_defined_names_staged` は 1 つ目の edit で `<definedName>` 要素ごと
  `remove_at` し、2 つ目で name/localSheetId/text/comment/hidden だけの新しい要素を作る。読み込んだファイルの名前に
  `function="1" vbProcedure="1" shortcutKey="q"`、`description`、`customMenu`、`publishToServer`、拡張属性などがあると、
  - Rust: `j.replace_defined_name("Macro1", same_formula, None, Some("new note"), false)` は `Ok` を返し、それらの属性は保存結果から消える
    （マクロ名が普通の名前になる）。
  - layer: `d = wb.defined_names["x"]; d.comment = "…"; wb.defined_names["x"] = d` でも同じ。upstream 3.1.5 はこれらを読んで書き戻すので残る。
    § 10 の行が書いているのは「読むと `None`」と「代入時に値があれば拒否」だけで、置換で消えることは書いていない。
  - 同じ置換でも comment と hidden が同じなら in-place（`set_text` だけ）なので、属性は残る。どちらになるかは、ユーザーに見えない
    old の comment/hidden で決まる。comment を `"a"` から `"b"` に変える（新しい側に足りないものが無い）場合も remove+add になり、
    コード中のコメント（"an attribute the new name lacks must go"）より広い。名前がファイル末尾へ移る § 10 の「順序」の差も、ここから来ている。
  - ADR-0001 のロスレス原則と「局所性」に反する。M3 scope 行 3 が求めているのは「名前の削除と `hidden`」だけで、要素を作り直すことではない。
- 修正案: 置換は常に in-place で行う。既存要素の text を置き換え、comment は set か `remove_comment`、hidden は `Some(true)` なら
  set、それ以外は `remove_hidden` にする（`NameEdit` に「comment を消す」を表す 3 値か削除フラグを足す。`hidden: Some(false)` は属性の除去とする）。
  remove+add は使わない。そうすれば読めない属性と位置が残り、§ 10 の順序の行も一部不要になる。テストとして、`function`/`vbProcedure`/`description`
  付きの名前を持つ fixture で comment を変える置換をし、属性が残ることを確かめるもの（Rust と layer）と、oracle1 の `NameG` に comment/hidden を
  消す edit を足すことを求める。

### m1（Minor）: op の形の変更が ADR-0031 §3 に記録されていない
- 根拠: `NameEdit { name, formula, scope, comment }` は ADR-0031 §3（`0031-xlsx-journal-more-ops.md` L278）が定義している。
  `hidden` の追加は ADR-0039 の M3 DN note にしか書かれていない。新しい op kind ではないので ADR は不要だが、ログの形の定義元に追記が要る。
- 修正案: ADR-0031 に post-acceptance note を 1 行足す（「ADR-0039 M3 DN: `NameEdit.hidden: Option<bool>`、`None` は触らない」。M1 の修正で comment の削除を足すなら、それも書く）。

### m2（Minor）: `hidden="0"` を読むと `None` になる（upstream は `False`）
- 根拠: `_snapshot` は `hidden=True if d.hidden else None` で、ネイティブの `bool` からは「属性なし」と「`"0"`」を区別できない。
  `bool(d.hidden)` で比べる harness では差が出ないが、§ 10 の行に書かれていない。
- 修正案: § 10 の `hidden=False` の行に「読むと `None`」を加える。

## Open question への判断
- `hidden=False` を属性なしで書くことは許容する。スキーマの既定値は `false` で、Excel と openpyxl の読み戻しでも区別がつかない。§ 10 に書いたままでよい
  （m2 で読み側も書き足す）。
- `description`/`help`/`function`/… を新しい名前に書けるようにする必要は、今は無い。代入時に拒否するのは安全側で、§ 10 にも載っている。
  問題は既存の名前の属性を置換で消すこと（M1）。M1 を直せば、読めない属性はファイルに残り続けるので、ネイティブに書き込みを足さなくてよい。

## 確認したこと（問題なし）
- `hidden` は `names.rs` の staged・log・reopen（id → index）と `op.rs` の `apply_seq` の全経路に渡されている。oracle1 の `NameG` は `Some(true)` を生成する。
- remove+add を 1 回の `Set` で行っても、`commit_name_edit` は前後の `definitions` を比べるので、formula が同じなら strip も無効化も起きない
  （削除扱いでセルの式が消えることはない）。
- 拒否（空の formula、大文字小文字だけの違い、不正な名前、範囲外のスコープ、`_xlnm.*`、書けない属性）は、どれもネイティブの stage より前か、
  stage 中の `Err` で返る。Rust と Python の両方に byte-identical のテストがある。
- upstream の `DefinedNameDict` は `dict` のサブクラスなので、存在しない名前の `del` は `KeyError` になる。`TypeError`/`ValueError` の文言も一致している。
- CI はレビュー時点で pending。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）

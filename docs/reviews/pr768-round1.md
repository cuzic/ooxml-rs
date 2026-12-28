# PR #768 レビュー（Opus, round 1）

対象: docs/adr-0039-c1-note @ 17c4b7ba21c6d5c921418dce4c15ee0273ac049a

## 結論（先に）
例外クラスの訂正（`InvalidInputError` は `xlsx/DateOutOfRange`・`InvalidFormula` の Category::InvalidInput、負の `timedelta` は
`xlsx_map.rs` の `PyValueError`）、`"==x"` の拒否、日付の型、整数値の float、`data_only` の保存拒否（`_core.py` `save` の
`unsupported(...)`）は、impl/opx-c1 @ 594180de の実装と `known-differences.toml` に合っている。
ただし、新しい行のうち「`data_only` セッションで書いた数式の読み取り」は、`Ok` で黙って `None` を返すことを既知の違いとして認めており、
§ 6（never approximated）と § 3 の `FormulaUnavailable` の理由づけと食い違う。
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 2）。

## 前ラウンドの解消状況
- 初回。

## Findings

### M1（Major）: `data_only=True` セッションで書いた数式を「native の読み取り（新しい数式なら値なし）」として § 10 に認めるのは § 6 に反する
- 根拠: 新しい行 `Formula written in a data_only=True session, read back` は、ooxml-rs 側を「cached value, none for a new formula」とする。
  c34（`ws["Z1"] = "=1+1"` の直後の読み取り）は compat が `(None, "n")`、upstream が `("=1+1", "f")` で、`known-differences.toml`
  がこれを `known` にしている。セッションの数式を追跡しない（未実装）ために、エラーにせず別の値を返している。
  § 6 は「実装しないものは access で `UnsupportedFeatureError`、never approximated」、§ 3 は `FormulaUnavailable` で
  「cached value を返すと script が黙って数式を定数に変える」として拒否を選んでいる。この行はそれと逆の扱いを ADR に固定する。
  また、`data_only` のブックは保存も拒否される（同じ PR の行）ので、そのセッションで数式を書くことに使い道が無く、拒否しても失うものが無い。
- 修正案: C1（PR #766）で、`data_only` のブックへの `Formula` の書き込みを `UnsupportedFeatureError` にし（変更なし。
  `Err ⇒ byte-identical` のテスト付き）、c34 を unsupported にする。この PR はその行を削り、note に「`data_only` のブックでは
  数式の書き込みと保存を M1 では拒否する」と書く。認めるなら、§ 6 の例外である理由と、`data_type` も `"f"` でなくなる点を書く。

### m1（Minor）: PR #766 r1 m2 の c16（G-W7 までの保存 `activeTab`）と、C1 round 1 修正で増えた c38 が note にも § 10 にも無い
- 根拠: m2 は c16（新しいブックでシート操作をすると保存される `activeTab` がシートに追従する。§ 5 の note は「`Workbook()` では先頭の
  シートで正しい」とだけ書く）の記録を求めた。c38（`b.copy_worksheet(a["Sheet"])` で upstream は空の `"Sheet Copy"` を残してから
  `ValueError`、ooxml-rs は変更なしで拒否）も `known-differences.toml` にあるが § 10 に無い。
- 修正案: 2 行を足すか、note に一言（c16 は G-W7 で消える一時的な違い）。

### m2（Minor）: `"==x"` の拒否が § 10 最終行の規則（「Rust が拒否する入力は決まるまで fail」）のどの判断で既知になったかが書かれていない
- 根拠: 最終行は upstream が受け付けて Rust が拒否する入力を、個別に決めるまで harness の fail とする。`"==x"` と日付の 2 つの拒否は
  `known` 扱いだが、note は「the refusal is kept」とだけ書き、誰がいつ決めたか（owner 決定か、この note による決定か）が無い。
  「Excel does not accept」も確認方法が書かれていない（native の数式検査が拒否する、が実際の根拠）。
- 修正案: note に「この note で決定（拒否は無変更で、出力は Excel が受け付けない数式なので失うものが無い）」と書き、Excel の主張は
  確かめたものだけにする。

### n1（nit）: 負の `timedelta` の行の Why が「the Rust date type」だが、拒否しているのは binding の変換（`xlsx_map.rs` L391）
- 修正案: 「the binding's duration conversion」。

### n2（nit）: 「Date read back after a write」の upstream 列は、整数値の float の行と同じく「in the session」と書くと、保存後の読み戻しと混同しない。

## 確認したこと（問題なし）
- `InvalidInputError(OoxmlError, ValueError)`（`_errors.py` L54）。`DateOutOfRange` と `InvalidFormula` は `errors.rs` で InvalidInput。
  負の `timedelta` は書き込み前の変換で `PyValueError`。どちらも `RefusedError` ではない、という訂正は正しい。
- `"==x"`: c02 の toml は `record|0|A4 write = "InvalidInputError"` と A4 が `<absent>`（変更なし）。
- `data_only` の保存: `_core.py` `save` が `_data_only` で `unsupported(...)`（`UnsupportedFeatureError`）。§ 6 と矛盾しない。
- 整数値の float（c20/c36）、日付の型（c25）、ミリ秒の丸め（c30）は toml と一致。既存の行（decision 4、§ 9 の cached 値の規則）とも矛盾しない。
- 同じ ADR に触る open PR は無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 2）

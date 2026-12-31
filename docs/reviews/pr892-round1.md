# PR #892 レビュー（Opus, round 1）

対象: impl/opx-m3-data-validation @ a8fe7efcdbbd9fa4ea3dc1f9504e5a1a90ba2b3b

## 結論（先に）
Blocker・Major は見つからなかった。`replace_validation` は既存の `RemoveValidation`/`AddValidation` barrier を
`multi_op_call` で 1 call にまとめるだけで、拒否時は `truncate` で削除ごと戻り、Rust テストでバイトとログの
不変を確かめている。live DV の `_recorded` は native の成功後にだけ更新され、構造編集のあとは `_sgen` で切り離す
ので、古い sqref で別の規則を消す経路は見つからなかった。指摘は安全側の過剰拒否と文書の穴（Minor 4、nit 1）。
**ただし PR は main と衝突している（NOTICE、ADR-0039、docs/compat/openpyxl.md）ため CI が走っていない。**
マージ前に main を取り込み、CI を全部緑にすること。
converged: yes。

## 前ラウンドの解消状況
round 1 のため、なし。

## 確認したこと
- Err ⇒ byte-identical: `multi_op_call` が失敗したとき `truncate(entry)` で RemoveValidation も戻る。
  `a_refused_replacement_keeps_the_bytes_and_the_log_and_the_old_rule` が overlap、カンマを含む項目、不正な sqref の
  3 つで `to_bytes` と `current_seq` を比べている（テスト本文を読んで確認した）。
- 削除の対象: native の `remove_validation` は、sqref が完全に一致する 2007 形式の規則と x14 規則を両方消す。
  一方、`add_validation` は 2007 形式とも x14 とも重なりを拒否する。そのため、記録した sqref と一致する別の規則は、
  登録した後には作れない。シートの proxy は名前ごとにキャッシュされ（`_proxy`）、削除されたシートは `_dead` になる。
  別の proxy から構造編集して切り離しをすり抜ける経路はない。
- live の意味: 上流 3.1.5 は保存のとき sqref を読み、空の sqref は `DataValidationList.to_tree` で落とす。
  `dv.add` は `MultiCellRange` に含まれていれば何もしない。この PR はこの 2 点を同じにしている。
  属性の代入は `_change` で native に成功してから `__dict__` に入る。
- 他の open PR: #890（CF）と #891（IM）も `_core.py`、`workbook.rs`、`public.rs`、ADR § 10 に追記している。
  内容は互いに別だが、追記する位置が同じなので、後からマージするほうで衝突する見込みが高い。

## Findings

### m1（Minor）: `imeMode` を持つ規則の読み取りが `ws.data_validations` 全体を拒否する
- 根拠: `Worksheet::validations`（`crates/ooxml-xlsx/src/validation.rs`）は `imeMode` があると `unsupported = Some("imeMode")`
  を設定する。`_read` はその時点でシートの読み取り全体を `UnsupportedFeatureError` にする。
  `DataValidation` 自体は `imeMode` を持てる（`__init__` が受け取る）。ADR § "M3 scope" 決定 3 が
  拒否を求めるのは「値クラスが表せない規則」だけなので、`imeMode` の読み取りは拒否の対象にならない。日本語の
  ファイルでは IME 制御のよくある設定なので、読み取りできないシートが出る。
- 修正案: `ValidationRead` に `ime_mode: Option<String>` を足す（11 値の範囲外は `unsupported` のまま）。binding の
  dict を通して `DataValidation(imeMode=…)` に入れる。書き込みの拒否はそのままでよい。§ 10 の該当行も直す。

### m2（Minor）: 拒否された構造編集でも live DV が切り離される（§ 10 に記載なし）
- 根拠: `_structural` は native を呼ぶ前に `_sgen` を進める（`_core.py`、"advanced even if the call refuses"）。
  そのため `insert_rows` が拒否されても、それより前に登録した DV はその後の変更で `UnsupportedFeatureError` になる。
  共通規則が求めるのは「refusal leaves the session usable」と `Err ⇒ byte-identical` で、どちらも守られている。
  黙った不整合もないので fail-closed ではある。ただし利用者には見える差で、§ 10 にも PR 本文の Open questions
  にしか書かれていない。
- 修正案: § 10 の c99 の行に「拒否された構造編集でも切り離す（StaleCell と同じ世代）」と書き足す。
  move_range（unit 8）のタスク仕様には、`_structural` を通すか `_sgen` を進めることを入れる。

### m3（Minor）: sqref が空の DV でも、型と式の組み合わせ検査で属性の代入が拒否される
- 根拠: `_change` は live（sqref が空でも登録済み）なら必ず `_write` を呼ぶ。`_write` は書く内容がなくても
  型・式・演算子の組み合わせを検査する。binding の `ValidationFields::build` も `new` が空でも呼ばれる。
  そのため `dv = DataValidation(); ws.add_data_validation(dv); dv.type = "list"` は
  `UnsupportedFeatureError` になる（`formula1` をあとで代入する順番の書き方ができない）。上流は保存までに
  揃っていればよい。ファイルは変わらないので安全側の誤り。
- 修正案: `sq` が空で `_recorded` も `None` のときは native を呼ばずに `__dict__` だけ更新する。記録があって新しい
  sqref が空のとき（削除だけ）は、組み合わせ検査を飛ばす。

### m4（Minor）: § 10 に載っていない差: 同じ DV の二重登録と、複数シートへの登録
- 根拠: `_register` は `dv._ws is not None` なら `UnsupportedFeatureError` にする。上流の `add_data_validation` は
  リストに追加するだけなので、同じ DV を 2 枚目のシートに登録すれば両方に書く。テスト
  （`test_descriptors_aliases_and_errors_as_upstream` の末尾）はこの拒否を確かめているが、§ 10 に行がない。
  ファイルの sqref が不正な規則は `validation_rules` では省かれる。一方、新しい `validations` はそれを含めるので、
  `_read` で `CellRange` が `ValueError` を出す（`UnsupportedFeatureError` ではない）。これも記載がない。
- 修正案: § 10 に 1 行足す（二重登録と別シートへの登録は拒否）。不正な sqref は `unsupported` を設定するか、
  `validation_rules` と同じく省く。

### n1（nit）: `strip_prefix('"').and_then(|t| t.strip_suffix('"'))`（`bindings/python/src/workbook.rs`）
- AGENTS.md の表に従い、`str::strip_circumfix` を使う。

## Open questions への判断
1. **型だけで式のない whole/decimal/date/time/textLength、演算子か formula2 を持つ list/custom**: § 10 の
   既知の差として認めてよい。黙って落とさずに拒否し、何も変えないので fail-closed になっている。ただし u42 のコメントと
   § 10 の「Excel does not accept」は検証されていない。owner が Excel VM で確かめるか、「the native writes only the
   forms ADR-0014 §5 defines」のような出典つきの文に直す（Minor の文書修正。必須ではない）。
2. **先頭の `=` を落とす**: 既知の差として認めてよい。ファイルの形式では、式は `=` なしで持つのが正しい。
3. **拒否された構造編集でも `_sgen` が進む**: 共通規則（Err ⇒ byte-identical、session usable）の違反ではない。
   fail-closed なので、§ 10 に書いて受け入れる（m2）。move_range でも `_sgen` を進めることを unit 8 の仕様に入れる。
4. **`imeMode`、x14、ECMA の範囲外の値で読み取りが例外になる**: x14 と範囲外の値は決定 3 どおりなので受け入れる。
   `imeMode` は値クラスで表せるので、読み取りを通す修正を勧める（m1）。

## 検証
- 手元: 実行していない。`journal::tests::validation_dv` を heavy.sh で回そうとしたが、負荷平均が 46 前後で別の重いコマンドの
  順番待ちが続いたため取りやめた。Rust と Python のテストは CI に任せる。
- CI: main と衝突しているため（`gh pr view 892 --json mergeable` = CONFLICTING）、チェックが 1 つも報告されていない。
  main を取り込んだあとの全緑がマージの条件。Python の DV テストと harness は CI に任せる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 1）

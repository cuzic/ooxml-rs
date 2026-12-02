# PR #267 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j2c @ 6a34a01c87c06dbe351fb1ef0c2e23974a00ee96
（範囲は J2c 自身の変更 `git diff origin/impl/xlsx-ej-j2d HEAD`。J2d の差分は #266 で別にレビューする）

## 結論（先に）
converged: **no**（Major 1）。シート操作の P・拒否・id・epoch・replay は堅い。手書きの
ランダムプローブ（シート操作・セル書き込み・3-D 参照の数式・行の挿入削除を混ぜた 1,500 ケース、途中で replay と save）で、
P の不一致、Ok/Err の食い違い、replay のずれは 0 件だった。
ただし、セッション文字列を持つシートを削除した後の **save が `Internal` で失敗する**（M1）。
no-op のシート操作が記録されて epoch を閉じる件は、設計者の判断どおり Minor（m1）とする。

## 前ラウンドの解消状況
（round 1 のため無し）

## Findings

### M1（Major）: セッションの共有文字列を書いたシートを `delete_sheet` すると、Journal の save が `Internal` で失敗する
- 根拠: テスト用ブック（`tests/sheets.rs` の `book()`）で
  `append(cell(1, "A3", CellCall::String("s")))` → `append(del("Sb"))` → `j.save()` が
  `Err(Internal { seq: 2, source: Core(Package("part \"xl/sharedStrings.xml\" is detached and has no original bytes")) })`
  を返す。同じ呼び出しを順に行う逐次の `Workbook::to_bytes()` は `Ok`。
  `add("Q",0)` → 新しいシートに文字列を書く → `del("Q")` → save も同じエラーになる。
  文字列を書かない場合、別のシートを削除する場合、行の削除で文字列を消す場合は `Ok`。
  ランダムプローブでも、途中で save した 1,500 ケースのうち 19 回がこのエラーだった（ほかのエラーは無い）。
  原因の見立て: `delete_sheet` の commit が part plan を通して `xl/sharedStrings.xml` を
  `detached` の part として入れ直す（`ooxml-core/src/package/add.rs:1454`）。save の R4
  `compact_sst_inner` は、セッション項目がなくなり `counted == base.refs` になると
  `reset_part` を呼ぶ（`registry/strings.rs:441`）。`reset_part` は detached な part を拒否する（`package.rs:510`）。
  J2c 以前は Journal でシートを削除できなかったので、このエラーは J2c で初めて到達できるようになった。
  ブリーフで J2b に回したのは strips・flags・calcChain だけで、sst はこれに含まれない。
  PR のテストでシート削除の後に save するのは `ids_survive_a_save_and_a_replay` だけで、そこでは文字列を書いていない。
- 修正案: R4 の sst リセットを detached な part でも成り立つようにする（Base の bytes に戻すか、
  リセットせずに parsed tree を書き出す）。上の 2 つの固定ケース（save が Ok、出力が逐次と P 等価）と、
  修正を戻すと落ちる変異を足す。J2b で直すと決めるなら、ADR の J2c note と J2b のタスク仕様に、
  この固定ケースと一緒に明記する。

### m1（Minor）: no-op のシート操作（`move_sheet(i, i)`、同じ名前への rename）が記録され、epoch を閉じる
- 根拠: `num("A3", 9.0)` の後に `mv(1, 1)` を append すると、log が 1 → 2、epoch が 1、開いている snapshot が 0 になる。
  `ren("Sc", "Sc")` でも同じ。シェードウの bytes は変わらない（逐次の呼び出しも `Ok` で何もしない。
  `sheet_ops/mod.rs` の `from == to` と `old == new_name` の早期 return）。
  設計者の判断（§9.2: no-op は跡を残さない）では、記録せず epoch も閉じない。
  現状では `Key::Barrier(seq)` も積まれ、`carried` も作られる。
- 修正案: `accept_sheet` で、逐次の呼び出しが no-op になる条件（`Move` で `input.sheet == to`、
  `Rename` で現在名と `new_name` がバイト単位で同一。大文字小文字だけの rename は no-op ではない）のとき、
  逐次の検証（範囲外なら拒否）だけ行って何も記録しない。ADR note (c) の「conservative」の文と PR の Open question を更新する。
  テストを 1 本足す（log 長、epoch、snapshot、carried、keys が変わらないこと）。

### nit1: `sheets.rs` の `#[allow(unused_mut)]`
- AGENTS.md の方針は `#[expect]`。`#[cfg_attr(not(test), expect(unused_mut))]` にするか、mutant の適用を関数に出す。

### nit2: `replay_reproduces_vectors_records_and_bytes` に何もしないコードがある
- `twin` を作って `input_of` の結果を捨てるループと `drop(twin)` は検証に効いていない。消すか、`input_of` の往復を assert する。

## 確認して問題が無かったもの
- P と拒否の等価: 3-D 参照（`SUM('A:B'!A1)` の両端と内側への add/move/delete、反転する move の拒否）、
  シートスコープの名前、strict delete、大文字小文字だけ違う名前（`sheet_index` と `sheet_pos` は同じ解決）、
  `add_worksheet`（開いたファイルでは `from_template == false` なので、逐次でも常に `SheetAdditionUnsupported`。Journal の扱いは正しい）。
  拒否のたびに Journal の状態が変わらないことは `Pair::step` で確認した。
- id: シートベクタは shadow と同じ長さで重複せず、dead sheet id が生き返ることも無い（全ステップで assert）。
  新しいシートは `New` の run を 1 本ずつ持ち、replay は logged `fresh` を再利用する。
- epoch・carried: 全シートの snapshot を閉じる。移動したシートの carried mark は SheetId で残る。
- replay: 途中で `rebuild` すると bytes が一致し、受理された op を新しい Journal に流し直すと `same()`（log、keys、maps、epoch、calcs、carried、tracked）が一致する。
- 記録: strips は op 前の index（C3c の `invalidate` は sheets ベクタを変える前に走る）を op 前のベクタで id に変換している。
- save 後に逐次側と P が違う（新しいシート part の名前 `sheet4.xml`/`sheet5.xml`）のは、(A′) で save 後の shadow を開き直していることによる。逐次側も開き直して比べれば一致するので、指摘ではない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 2）

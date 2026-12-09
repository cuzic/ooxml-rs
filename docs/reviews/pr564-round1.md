# PR #564 レビュー（Opus, round 1）

対象: impl/pptx-template-t2b @ 6d74f0754831acd7a19005dd3a099fd18e5b1ab8

## 結論（先に）
`validate` は §6 手順 1 の全検査を打ち切らずに、決まった順序で JSON Pointer 付きで返す。厳格さ（欠け・余分・重複キーがどの深さでもエラー）、`\r` の正規化、`\v`・U+FFFE/FFFF・C0 制御文字の `InvalidChar`、layout 名の大文字小文字の区別をプローブで確かめた。
`json_schema` は許可キーワードだけで §6 の例と一致し、`info_json` → `from_info_json` の往復で `validate` の結果が変わらない。
feature なしでもビルド・テスト・clippy が通る。Blocker・Major は無く、**converged: yes**。Minor は 4 件で、どれも follow-up でよい。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと（プローブ。コミットしていない）
- `cargo test -p ooxml-pptx --all-features --test template`: 42 passed。feature なし: 38 passed。
  `cargo clippy -p ooxml-pptx --all-targets`（`--all-features` あり・なし）: 警告なし。
- `Data::from_json`: `\ud800` や `\udc00` の単独サロゲートは serde_json が拒否し、`InvalidJson` になる。
  末尾のゴミ → `InvalidJson`。`[]` → `""` で `WrongType`。`{"slides":null}` → `/slides` で `WrongType`。
  TextList 内の数値やネストしたオブジェクト内の数値 → `/slides/0/a/1` と `/slides/0/a/2/k` の 2 件がどちらも出る。
- `validate`: `"￿\u0001\t\f"` → `InvalidChar`（U+FFFF。報告は 1 文字列につき最初の 1 文字）。`\t` は通る。
  `"a\rb"` と `"a\r\nb"` は single-line で拒否され、普通のフィールドでは通る。`"Points"` は `UnknownLayout`。
- JSON Pointer: `a~/b` → `a~0~1b`、日本語キーはそのまま、配列は添字。
- 変異はテストを読んで確かめた。余分なキーを許す → `validates_every_path…` の `UnknownKey`、
  `\r` の正規化を消す → `single_line_checks_all_line_endings` の `"a\rb"`、
  `additionalProperties` を落とす → `schema_matches_adr…` の完全一致、
  最初のエラーで返す → 複数件の期待列、重複検査を外す → `DuplicateKey` の期待。どれもテストで落ちる。PR 本文の 6 変異とも合う。
- 他の open PR（#497 #276 #196）は `ooxml-pptx/src/template` にも ADR-0028 にも触れていない。
- `serde_json` の `preserve_order` は workspace の `--all-features` ビルドでは docx の dev-dep と xtask にも効く。
  ただし、どちらも型付きの deserialize か `Value` のキー参照だけで、キーの順序には依存していない。問題なし。

## Findings

### m1（Minor）: `from_info_json` が壊れた info を受け付ける
- 根拠: 次の info でも `Ok` を返した。同名のレイアウトが 2 つ（`[{"name":"x"…},{"name":"x"…}]`）、
  1 つのレイアウトに同名のフィールドが 2 つ（`f: text` と `f: bool`）、未知のキー（`"bogus":1`、トップレベルの `"zzz"`）、`"schema": null`。
  同名のレイアウトがあると `validate` は先頭のレイアウトで判定し、2 つ目の定義は黙って無視される。
  `info_json` の出力からはこうした info は作られない。ただ T4 の `validateData(info, data)` は、ページの JS が持つ info を受け取る。
- 修正案: `#[serde(deny_unknown_fields)]` を付ける。レイアウト名とフィールド名（各階層）の重複は `Err` にする。`schema` は無視するのでなく `object` であることだけ確かめる。どれも拒否のテストを 1 つずつ付ける。

### m2（Minor）: `from_info_json` のエラーが I/O エラーとして返る
- 根拠: `json.rs` の `from_info_json` は、serde のエラーを `Error::Core(ooxml_core::Error::Io(InvalidData))` に包む。
  呼び出し側（T4 の Wasm）からは、パッケージの読み込み失敗と区別できない。
- 修正案: info 専用のエラー型（`Error::InvalidTemplateInfo(String)` など）を用意するか、少なくともメッセージに "template info" と分かる文言を入れる。ADR の T2b note にも書く。

### m3（Minor）: `Data::from_json` が形のエラーを返すと、`validate` のエラーが同時に出ない
- 根拠: `{"slides":[{"layout":"points","title":1}, {"layout":"nope"}]}` を渡すと、`from_json` は `/slides/0/title` の `WrongType` だけを返して終わる。
  `/slides/1/layout` の `UnknownLayout` と `/slides/0/vip` などの `MissingKey` は、モデルが直して再送した次の回まで出ない。
  §6 と note の「全エラーを一度に」は `validate` についての規則なので、違反ではない。ただ T4 の
  `validateData(info, string)` の再試行ループは、そのぶん遅く収束する。
- 修正案: T4 の仕様に「`from_json` の形のエラーと、読めた部分への `validate` の結果を合わせて返す」かどうかを owner の判断として書く。
  たとえば `from_json` の内部関数で、`Unsupported` を除いた部分 `Data` と形のエラーを両方返す。T2b では note に 1 行書くだけでよい。

### m4（Minor）: フィールド `layout`（ReservedName）があるテンプレートの schema で、レイアウトの `enum` が消える
- 根拠: `{{layout}} {{b}}` のスライドは `ReservedName` の error になる。`json_schema` の `properties.layout` はそのフィールドの `{"type":"string"}` で上書きされ、`enum: ["slide1"]` が無くなる（`layout_schema` は `Map` に後から同じキーを入れている）。
  テンプレートが error なので `validate` は必ず `TemplateProblem` を返し、黙った誤りにはならない。それでも、壊れた schema がプロンプトに載る。
- 修正案: `layout_schema` では、トップレベルの `layout` という名前のフィールドを properties に入れない。または `enum` 側を優先する。テストを 1 つ付ける。

### n1（nit）: 情報から作った Template での render 拒否は T3 のテストに回す
- `from_info_json` の Template は `fingerprint: None`、`bodies` が空。T3 の `render` はこれを `TemplateMismatch` などで拒否しなければならない（Issue #553）。
  T3 のタスク仕様の受け入れ条件に、そのテストを明記しておく。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 1）

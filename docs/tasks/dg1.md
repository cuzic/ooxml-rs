# ooxml-docx: 文書プロパティ（core / app）の読み書き API

親: #726 G1（ADR-0038 § "Rust gaps"）。

## 目的
ADR-0038 の plan の `props`（title、creator、description、keywords ほか）と `created`（blank では `dcterms:created` と
`dcterms:modified`、`load` では `dcterms:modified` だけ）を ooxml-docx の公開 API で書けるようにする。
xlsx（`crates/ooxml-xlsx/src/core_props.rs`）と pptx（`crates/ooxml-pptx/src/doc_props.rs`）が既に使っている
`ooxml_core::doc_props` を docx にもつなぐだけで、新しい XML 処理は書かない。

blank base 自体（upstream の `new Document({ sections: [{ children: [] }] })` の出力を正規化したもの）は spike S1 が作る。
それを `crates/ooxml-docx-wasm/blank/` に置く作業は後の JS 側の unit で、この unit の範囲外。

## スコープ
- 新しいファイル `crates/ooxml-docx/src/doc_props.rs` に、pptx の `doc_props.rs` と同じ形の 4 つのメソッドを `Document` に足す:
  ```rust
  impl Document {
      pub fn core_text_property(&self, key: &str) -> Result<Option<String>>;
      pub fn set_core_text_property(&mut self, key: &str, value: &str) -> Result<()>;
      pub fn app_text_property(&self, key: &str) -> Result<Option<String>>;
      pub fn set_app_text_property(&mut self, key: &str, value: &str) -> Result<()>;
  }
  ```
  キーは `ooxml_core::doc_props::{CoreProperty, AppProperty}::from_key` に任せる（`created` / `modified` を含む）。
  part が無ければ doc_props の作成プランで relationship と content type ごと作る。
- 未知のキーは `Error::InvalidValue { what: "document property", value: key }` にする。ooxml-docx に `UnsupportedContent` は無いので、
  新しい variant は足さない。XML 1.0 で書けない文字は `Error::InvalidXmlChar` にする（`add_style` と同じ検査）。
  どちらの拒否も byte-identical。
- 日付（`created` / `modified`）の書式は検査しない。xlsx と pptx も検査していない。
  docx 側は値をそのまま書き、`SystemTime::now()` や `Local::now()` を呼ばない（ADR-0038 受け入れ基準 11）。
- 書き込みのゲート: 下の Open question 1 の答えに従う。答えが出るまで、この unit はキューで todo にしない。
- Word で開いたときの app.xml の統計（`Pages`、`Words` ほか）は変えない。書くのは指定した要素だけ。
- S1 の正規化した blank base がリポジトリに入っていれば（`spikes/0038-docxjs/` の下）、`crates/ooxml-docx/tests/` のテストで
  `Document::from_bytes` で開く。`write_gate()` が `Ok` になることと、上の 4 つのメソッドが通ることを確かめる。
  base はコピーせずパスで参照する。base がまだ無ければこの項目は飛ばし、PR 本文にそう書く。
  開けなかった場合は直さずに止め、原因を PR の Open questions に書く。
- ADR-0004 に post-acceptance note「文書プロパティ（ADR-0038 G1）」を書く。中身は API、キーの表が core にあること、ゲートの扱い。

## 受け入れ条件
- AGENTS.md の完了の定義。
- テスト: core と app の読み書きの往復。part が無いパッケージ（`src/test_package.rs` の `docx`。doc_props.rs の単体テストから使う）では part、relationship、content type が作られる。
  core.xml の、書いた要素以外の span は変わらない（ほかのプロパティの bytes を比べる）。
  未知のキー、不正な XML 文字、Open question 1 で決まったゲートは、それぞれ拒否が byte-identical であることを確かめる
  （`tests/phase2_registries.rs` の `refusals` と同じ形）。
- 手書きの変異を 1 つ以上用意し、テストが落ちることを PR 本文に書く。例: 未知のキーを無視して `Ok` を返す。
- cargo fmt は実行しない。git も使わない（ドライバが verify の後に commit する）。既存の `#[test]` を減らさない。

## 触ってよいファイル
- `crates/ooxml-docx/src/doc_props.rs`（新規）、`crates/ooxml-docx/src/lib.rs`
- `crates/ooxml-docx/tests/**`（新規ファイル、または既存ファイルへの追加）
- `docs/adr/0004-docx-phase0.md`（post-acceptance note だけ）

## 決定（Claude、2026-12-27。worker は変えない）
- 書くプロパティを表示するフィールド（`TITLE`、`AUTHOR`、`SUBJECT`、`KEYWORDS`、`COMMENTS`、`LASTSAVEDBY`、`REVNUM`、
  `DOCPROPERTY <名前>`、`INFO <名前>`）が文書にあり、`enable_update_fields_on_open` していなければ `StaleFieldRisk { codes }`
  で拒否する（fail closed、byte-identical のテストつき）。W1（変更履歴）と W3（保護）はかけない。core のプロパティに
  データバインドしたコンテンツコントロールは拒否しない。ADR-0015 か ADR-0004 の note に書く。

## manual_check のファイルを足すとき（2026-12-28 追記）

`crates/ooxml-docx/examples/manual_check.rs` に新しいファイルを足すときは:
- 名前は `NN-<内容>.docx`。NN は main と open な `loop-dg*` PR で使われていない次の番号にする（55 と 56 は使用済み）。
- 同じ名前で `tools/lo-check/expected.json` に項目を足す（`text` と、必要なら `xml` の件数）。無いと CI の libreoffice ジョブが `manifest coverage: missing` で落ちる。
- python-docx の読み戻しを足すなら `crates/ooxml-docx/tests/oracle/phase2_registries.py` も同じ名前にする。

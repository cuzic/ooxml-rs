# PR #425 レビュー（Opus, round 1）

対象: docs/merge-pr-test-only-exception @ 97546f113c9c02dda613e8659db45a8988f4d789

## 結論（先に）
確かめ方の 1 本目のコマンドが `$P` の中しか見ないため、PR の crate に**依存する側**（逆依存）の本体コードの変更を取りこぼす。
`ooxml-core` の PR では、main で `ooxml-docx/src` が変わっても例外が成立してしまい、PR が変えた API を main の新しい本体コードが
使っていれば、マージ後の main がビルドできない。文言（「main で変わったのが…テストと文書だけ」）とコマンドも食い違っている。
converged: no。

## 前ラウンドの解消状況
なし（round 1）。

## 実在の履歴での確認
- `c896e8ec..a17ba1b2`（現在の origin/main）、`$P` = xlsx/core/schema/codegen: `ooxml-core/src/opc.rs`、`package.rs`、
  `ooxml-schema/src/generated/pml.rs`、`ooxml-xlsx/src/error.rs` などを拾う。正しく「例外にしない」。
- `c77b0130..26dfc033`、同じ `$P`: 出力は空。変更は `ooxml-core/tests/registry.rs`、pptx の oracle `check.py`、`docs/reviews/` だけで、正しく例外になる。
- `5464ff47..9627ff60`、`$P` = pptx/core/schema/codegen: `ooxml-core/src/package.rs`、`package/add.rs` を拾う。正しい。
- `c77b0130..99d78844`、`$P` = `crates/ooxml-core`（core の PR を想定）: 出力は空で例外になる。ただし main では
  `crates/ooxml-docx/src/insert_field.rs`（core に依存する crate の本体コード）が変わっている。これが M1。

## Findings

### M1（Major）: 逆依存の crate と `$P` の外の変更が検査されず、本体コードが変わっても例外になる
- 根拠: 1 本目は `git diff --name-only "$B" origin/main -- $P Cargo.toml Cargo.lock` なので、`$P` の外は見えない。
  `$P` は「PR の crate とその依存」なので、PR の crate を使う側（core なら xlsx/docx/pptx/bench/robustness/xlsx-wasm/bindings/python、
  xlsx なら bindings/python・ooxml-bench・ooxml-robustness・ooxml-xlsx-wasm）が入らない。PR が公開 API を変え、main がその API を使う
  本体コードを足していれば、テキスト衝突も同じファイルへの変更も無いまま、マージ後の main がコンパイルできない。
  これはまさに「本体コードが変わったら例外にしない」で防ぎたかった種類の食い違いである。上の `c77b0130..99d78844` で再現した。
  また、文言は「main で変わったのが…テストと文書だけ」と書いているのに、コマンドは `$P` の外（`xtask/`、`reference/`、`.cargo/config.toml`、
  `.github/workflows/`、`fuzz/`、他の crate の tests など）を全く見ないので、文言とコマンドも食い違っている。
- 修正案: `$P` で絞るのをやめ、許すものを除いた残りが空であることを確かめる。例:
  `git diff --name-only --no-renames "$B" origin/main | grep -vE '(^|/)tests(/|\.rs$)|^docs/'`（空なら例外の候補）。
  `$P` を残すなら、依存だけでなく逆依存も含めると書く。ただし、手で列挙すると漏れやすいので、上の補集合方式がよい。

### m1（Minor）: リネームで本体コードの変更を取りこぼす
- 根拠: `git diff --name-only` は既定でリネームを検出し、新しい名前しか出さない。スクラッチの repo で `c/src/edit.rs` を
  `c/tests/edit.rs` に `git mv` すると、1 本目の出力は空になった（本体モジュールが消えたのに「テストだけ」と判定）。
  `--no-renames` を付けると `c/src/edit.rs` が出る。2 本目の `comm` も、main で PR のファイルがリネームされたとき、
  古い名前が出ないので重なりを見落とす（`merge-tree` はリネームを追って衝突なしにするので、ここでも検出されない）。
- 修正案: 2 か所の `git diff --name-only` に `--no-renames` を付ける。

### m2（Minor）: 失敗や未設定の変数が「空＝例外 OK」に見える
- 根拠: パイプの左の `git diff` が失敗しても（`B` の打ち間違い、fetch 前など）、`grep -v` の出力は空になる。`$P` を設定し忘れると
  pathspec が `Cargo.toml Cargo.lock` だけになり、本体コードを全部見落とす。どちらも「空なので例外」と読める。
  また、`B` を「前回取り込んだ main の SHA」として手で選ぶ書き方なので、選び間違えると範囲が欠ける。
- 修正案: `B=$(git merge-base "$SHA" origin/main)` で決め（2 本目と同じ値になる）、`set -o pipefail` を付けるか、
  `git diff … > f || exit 1` の後に `grep` する。`$P` を残すなら `${P:?}` にする。

### m3（Minor）: 「`#[cfg(test)]` のモジュール」をパスで判定している
- 根拠: grep は `src/**/tests/` と `tests.rs` をパス名だけでテスト扱いにする。現在の該当（`ooxml-xlsx/src/journal/tests/`、
  `src/comments/tests.rs`）はどちらも宣言側が `#[cfg(test)] mod tests;` で問題ない。しかし、`#[cfg(test)]` を付けずに宣言した
  `tests` モジュールや、本体から `#[path]` で `tests/` 以下を取り込むコードが将来入ると、本体コードを見落とす
  （現在は `examples/` から `tests/oracle/*.rs` や `tests/common/*.rs` を `#[path]` で取り込んでいる。CI の oracle に使われるが、
  分類はテスト側でよい）。
- 修正案: 文言に「宣言側が `#[cfg(test)]` であることが前提」と一言足す。気になるなら、`src` 下の該当ファイルは宣言を目で確かめる。

### n1（nit）: 依存の例に「生成物」を挙げた直後に、生成物の変更を除外している
- 根拠: 「PR の crate とその依存（`ooxml-core`、`ooxml-schema`、生成物）の**テストと文書だけ**」は、生成物がテストや文書を持つように読める。
- 修正案: 括弧内から「生成物」を外す。

## 確認したが問題なしのもの
- `build.rs`、`benches/`、`examples/`、`README.md`（doctest に入りうる）は grep で除外されず、本体扱いになる（安全側）。
- `proptest-regressions/journal/tests/*.txt` は除外される。中身はテストのシードなので、テスト扱いでよい。
- `foo_tests.rs` のような名前は `(^|/)` があるので除外されない（安全側）。
- 生成物（`ooxml-schema/src/generated/`、`ooxml-core/src/generated/`、`codegen/report.txt`）に `tests` を含むパスは無く、拾われる。
- 削除されたファイルは `--name-only` に旧名で出るので拾われる。
- `git merge-tree --write-tree` は git 2.38 以降で使え、衝突時は終了コード 1。ここでの使い方は正しい。
- `merge-pr/SKILL.md` に触る open PR はほかに無い。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 1）

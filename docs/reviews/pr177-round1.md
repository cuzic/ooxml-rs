# PR #177 レビュー（Opus, round 1）

対象: impl/0023-u6b-deprecate-defined-name-nodes @ 657f1d574b1854f0992db0837a8cc7ae91a1ed62

## 結論（先に）

ADR-0023 revision 8 の Q10 と U6b のとおりに実装されている。`#[deprecated(note = "use defined_names")]` を付け、挙動は変えていない。
呼び出し元は 2 箇所とも仕様どおりに扱っている。1 箇所目は `defined_names()` に移し（`DefinedName.formula` は `RawNode::text()` と同じテキスト）、2 箇所目は文単位の `#[expect(deprecated)]` で旧経路を残している。
新しい拒否も公開 API の挙動変更も無い。**converged: yes**。

## 前ラウンドの解消状況

初回のため無し。

## 確認したこと

- 呼び出し元: PR head と、その後の main（#175、#176 を含む）を `git grep` で調べた。`crates`、`bindings`、`fuzz`、`xtask` に、定義と `phase3_smoke.rs` 以外の呼び出しは無い。Wasm adapter は U6 で `defined_names` に移っている。
- 変異: `#[deprecated]` を外すと、`#[expect(deprecated)]` が unfulfilled になって `-D warnings` の clippy が落ちる。PR 本文の記録と、Muse 側の rustc 1.99 でのプローブで確認されている。逆向き（expect を外すと deprecated の警告で落ちる）も同じプローブで確認済み。
- 局所性・`Err ⇒ byte-identical`: 挙動の変更が無いので対象外。
- 干渉: 同じファイルに触る open PR は無い。`git merge-tree` で、現在の main と衝突なしで取り込める。

## Findings

### n1（nit）: doc comment の 1 行目が要約ではなくなった

- 根拠: `sheet_ops/mod.rs:164` で `/// Deprecated: use [`Workbook::defined_names`] instead.` を既存の要約の前に置いたため、rustdoc の一覧ではこれが要約として表示される。rustdoc は `#[deprecated]` の帯を別に出すので、内容も重なる。
- 修正案: 要約（`Reads the workbook's defined names, …`）を 1 行目に戻し、移行先は 2 段落目に書く。直さなくてもマージしてよい。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

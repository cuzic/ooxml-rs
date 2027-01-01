# PR #991 レビュー（Opus, round 1）

対象: fix/docx-935-toc-bookmarks @ 40e8e2c6e6b7241638ba6bf1baf704eef6bfc377

## 結論（先に）
`_` で始まる href を受け付けても、新しいぶら下がり参照や重複は生まれない。cached entries は変更前から
「対象のブックマークが存在しなくてよい」方針で、ブックマークを作らない（upstream も検証なしで `w:anchor` に書く）。
拒否は従来どおり `refuse` ヘルパーでバイト同一を確かめている。Rust と JS の規則は JS が厳しい側にずれるだけで、
長さはどちらもコードポイントで数える。converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- ぶら下がり参照: `insert_table_of_contents` の Cached 経路はブックマークを挿入しない（`toc.rs` の検証は構文だけで、
  変更前のコメントも "without requiring an existing target"）。FromHeadings 経路の `_Toc{n}` 生成（`toc.rs:566`、
  既存名を避ける）は変わらない。利用者のブックマーク `_Toc1` を指す cached href は意図どおりの参照で、id も名前も増えない。
  upstream `table-of-contents.ts:235-237` は href を検証せずにそのまま書く。
- Err ⇒ byte-identical: `invalid` → `refuse`（`tests/toc.rs:143-149`）が `to_bytes() == 入力` を確かめる。新しい拒否ケース
  `_bad!` `_a b` `_1☃` もここを通る。
- 変異: Rust の `c == '_' ||` を消すと `invalid_arguments` が落ちる（13 pass / 1 fail）。JS 側の変異は PR 本文どおり。
- Unicode: `\p{L}` ⊂ Alphabetic、`\p{N}` ⊂ Numeric なので JS で通る名前は必ず Rust でも通る（JS で受けて Packer で
  落ちる経路はない）。`/u` の `{0,39}` と `chars().count()` はともにコードポイント数（`_` + `𝐀`×39 は両方で 40 として受理）。
- 手元: `cargo test -p ooxml-docx --test toc`（14 pass）、`packages/docx` build + node tests（160 pass）。

## Findings
### m1（Minor）: ADR-0038 du12 の "Known differences" 本文が古いまま
- 根拠: `docs/adr/0038-docxjs-compatible-api.md:973-974` はまだ「a name outside the ADR-0011 bookmark syntax is refused」。
  末尾の post-acceptance note が上書きするが、du12 の節だけ読むと `_Toc…` が拒否されると読める。
- 修正案: 973 行に「leading `_` allowed (#935, see note)」と一言足す。

### m2（Minor, 既存）: Rust と JS の文字クラスが一致しない（JS が厳しい側）
- 根拠: Rust は `is_alphabetic`/`is_alphanumeric`（Other_Alphabetic の Mn/Mc、Nl を含む）、JS は `\p{L}`/`\p{N}`。
  `_\u093E`（Mc）と `Ⅻ`（Nl）は Rust で受理、JS で拒否。安全側で、変更前から同じずれ。新しい ADR note は両方を
  `^[\p{L}_][\p{L}\p{N}_]{0,39}$` と書いており、Rust については正確でない。
- 修正案: follow-up で Rust 側を `\p{L}`/`\p{N}` 相当にそろえるか、note に「Rust は Alphabetic/Numeric」と書く。

### n1（nit）: Rust の受理テストが `unwrap()` だけで `w:anchor` の値を見ていない
- 修正案: `_Toc001` のケースで書かれた `w:anchor="_Toc001"` を 1 つ確かめる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

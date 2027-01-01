# PR #1019 レビュー（Opus, round 1）

対象: fix/docxjs-981-load-followups @ 0b6048043f727b39d23d5d5161b6f110dbcbe0ad

## 結論（先に）
n2（名前空間）と n3（`/base` への統一）は正しく、普通の base の出力バイトも変わらない。n4 の「起こりえない」は
誤りで、base のスタイル名が大文字小文字違いで重なると `styles.default.<id>.basedOn` の `STYLE_AMBIGUOUS` が出る（Minor）。
converged: yes。

## #981 の各項目
- n2 (r2): `is_w` は `RawNode::is(w(local))` になり、名前空間 URI とローカル名で比べる（プレフィックスは無視）。
  プローブ: 別プレフィックス（`ww:`）で `w` 名前空間の `bookmarkEnd` と `w:proofErr` を末尾に置くと carrier なし（2 段落）。
  他の名前空間の同名要素は carrier になる（PR のテスト）。既定の名前空間も URI 比較なので同じ扱い。Strict は open で拒否されるので
  対象外（`is::<Body>`/`is::<P>` も Transitional の QName なので、どちらにしても挙動は揃っている）。`mc:AlternateContent` は
  フィルタの対象外なので中身に関係なく carrier（安全側）。`is_w` と `body_ends_in_paragraph` の呼び出し元はそれぞれこの関数と
  `section_tail` だけ。
- n1 (r2): ADR の du13 note に書かれた。
- n3 (r1): 追加したチェックは `write_gates()` から `StaleFieldRisk` 以外を取り出すだけ。`TrackRevisionsOn`/`DocumentProtected` の
  `error_for` は操作によらず `Some` なので、opt-in 無しで `section_tail` の `format_section` が返す拒否と同じ種類になる。
  styles や lists を持つプランでは、どちらの場合もその前の `apply_styles`/`write_numbering` で止まる（チェックはその後ろ）ので、
  パスは opt-in の有無で揃う。`Err` ではバイトを返さない。`inspect` には触れておらず、`/settings/updateFields` を
  期待する呼び出し元（JS と docs）は無い（JS は `info.writeGate` で先に止める）。
- n4 (r1): 下の m1。
- n2 (r1): 見送りが ADR に書かれた。妥当。

## Findings
### m1（Minor）: n4 の「upstream の定義は正しいので起こりえない」は誤り
- 根拠: `packages/docx/src/docxjs/normalize.mjs` の `define` は `refer(ref, path + '.basedOn', false)` を呼ぶ。`strict` が false でも、
  同じ名前（大文字小文字を無視）の style が base に 2 つあれば `ambiguous` を投げる。プローブ（`loadedDocument` に偽の `inspect`、
  styles = 段落 `Normal`/"Normal" と文字 `normal2`/"normal"、段落は `heading: 'Heading1'`）で
  `STYLE_AMBIGUOUS at Document.load.styles.default.Heading1.basedOn`。Word 自身はこういう base を作らないが、他のツールが作った
  base なら起こりうる。拒否なので出力は壊れない。
- 修正案: ADR の note を「base のスタイル名が重なるときだけ起こる」に直すか、`define` に参照元の段落のパスを渡して再パスする。

## 確認したこと
- `cargo test -p ooxml-docx-wasm --all-features --test load`: 32 passed。
- 普通の base: 名前空間の変更は `w` の marker と `proofErr` では前と同じ判定、n3 のチェックはゲートがあるときだけ効く
  （前も拒否していた）。ゲートの無い base の出力バイトは変わらない。
- 同じファイルに触る open PR は無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

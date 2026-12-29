# PR #830 レビュー（Opus, round 1）

対象: loop-dg7b @ ad83a36f3193b21f304370483442aa7d0615c667

## 結論（先に）
タスク仕様 `docs/tasks/dg7b.md` の受け入れ条件はすべてテストで確かめられており、拒否の byte-identical、
styles.xml 内の局所性、残す子（aliases / autoRedefine / hidden / locked / personal / rsid / tblPr）と
置き換える子の区別、docDefaults の置き換えはプローブでも期待どおりだった。Claude の手直し（`fallback_default`）は
ECMA-376 §17.7.2 / §17.7.4.3 に合っている。Blocker / Major は無い。converged: yes。

## 前ラウンドの解消状況
初回（loop 内レビューの P1 は、PR 本文のとおり `replace_style_inherits_from_doc_defaults_not_the_discarded_definition` で塞がれている）。

## 確かめたこと
- `cargo test -p ooxml-docx --all-features` は手元で全件通過。
- remove_style の参照走査（プローブ）: 本文 pStyle、header pStyle、footer rStyle、footnotes pStyle、numbering の lvl/pStyle、
  settings の clickAndTypeStyle、`w:sdt` 内の `w:pPrChange` の pStyle、別スタイルの basedOn は、すべて `StyleInUse`。
  stylesWithEffects も走査対象に入っている。
- 削除はその `w:style` 要素だけを外し、前後のスタイルのバイトは変わらない。
- replace_doc_defaults: 既存の rFonts（theme）/ sz / spacing を消して `Prop::Set` の値だけを書く。`Prop::Clear` は書かない。
  `w:pPrDefault` だけがある styles part では rPrDefault を slot 順に作り、空の pPrDefault には `<w:pPr/>` を足す。
  plan_paragraph の inherited を `Ok(None)` にしているので、docDefaults に余分な autospacing の上書きは出ない。
- `fallback_default` の add_style への影響: Normal が `beforeAutospacing='1'` のとき、basedOn の無い新しいスタイルは
  `w:before` だけを書き、`basedOn='Normal'` のスタイルは `beforeAutospacing="0"` を書く。basedOn を省いたスタイルは
  ほかのスタイルを継承せず（§17.7.4.3）、既定の段落スタイルは pStyle の無い段落にだけ適用される（§17.7.2）ので、
  この変化は正しい。以前の挙動は無害な `="0"` を余分に書いていただけで、既存テストも通る。段落側の
  `inherited_ppr_attr`（未定義 pStyle → 既定スタイル）は `fallback_default = true` のままで変わらない。
- default スタイルの扱い: replace は `w:default` を残し、remove は `InvalidValue` で拒否する（テストあり）。
- manual_check は変更なし（`tools/lo-check/expected.json` の追記は不要）。

## Findings
### m1（Minor）: remove_style が対象スタイル自身の `w:next` / `w:link` / `w:basedOn` を参照に数える
- 根拠: `<w:style w:styleId='TOC1'><w:next w:val='TOC1'/></w:style>` だけの styles part で `remove_style("TOC1")` が
  `StyleInUse` になる（`collect_style_ids(false)` が対象の定義の子も数える）。安全側の過剰拒否。
- 修正案: 走査で styles part の対象 `w:style` の内側を飛ばす。

### m2（Minor）: replace_style で customStyle のスタイルを latent の組み込み名に改名できる
- 根拠: latentStyles に `heading 1` がある文書で、`w:customStyle='1'` の `Mine` を `replace_style("Mine", name = "heading 1")`
  にすると `Ok`。add_style では同じ名前が `BuiltInStyleName` になる（`replace.is_none() && !builtin && latent`）。
  Word は名前で組み込みスタイルを識別するので、customStyle と組み込み名が混在する。
- 修正案: 対象が customStyle のときは add と同じく `BuiltInStyleName` にするか、ADR-0011 の note に挙動として書く。

### m3（Minor）: 仕様が求める変異の記録が PR 本文に無い
- 根拠: 仕様の「新しい検査ごとに手書きの変異」（story 走査を外す、輪の検査を外す、ゲートを `write_gate_w1_w3` に弱める、
  rsid を消す）の結果が PR 本文に無い（P1 の回帰テストの変異だけが書かれている）。テスト側は
  `remove_style_references`（header）、`replace_style_refusals`（StyleCycle）、`replace_style_gates`（StaleFieldRisk）、
  `replace_style_locality`（rsid）で落ちる形になっている。
- 修正案: PR 本文に 4 つの変異と落ちるテスト名を書く。

### n1（nit）: replace_doc_defaults は `w:docDefaults` 内の `mc:AlternateContent` を見ない
- 根拠: replace_style は spec の子を含む AlternateContent を拒否するが、docDefaults 側は検査が無く、
  分岐の中の rPrDefault / pPrDefault が残ると MCE 処理後に二重になりうる。実ファイルではまず見ない形。
- 修正案: follow-up で replace_style と同じ拒否に揃える。

### n2（nit）: remove_style は stylesWithEffects の同じ id の定義を残す
- 根拠: 参照の走査には stylesWithEffects を含めるが、削除は styles.xml だけ。Word 2013 以降は読まないので実害は小さい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）

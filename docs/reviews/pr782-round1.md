# PR #782 レビュー（Opus, round 1）

対象: loop-m1u4 @ c4e5067b5d3e000f55870932f5a9714c4afd6429

## 結論（先に）
仕様（docs/tasks/m1u4.md）の 3 項目（rtlMode、theme の head/body フォント、write の compression）は ADR-0037 に沿って入っており、
拒否は `PptxGenJSCompatError`（JS）と `{code, path}`（Rust、`ThemeOnLoad` を ADR note に記録）で fail closed になっている。
Rust の `build` は base を借用するだけで、拒否テスト（`refuse`/`reject`）は base 不変を確かめている。
既存テストの削除は、契約に入ったオプション（rtlMode/theme/compression）の「拒否」テストと、意味が変わった `rtl: false` の InvalidPlan ケースだけで、弱めたものはない。
Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確かめたこと
- compression × outputType: PptxGenJS v4.0.1 の exportPresentation（STREAM と outputType 無しだけが compression を使い、明示の outputType は既定＝STORE）と一致。
  `writeFile` は Node で `nodebuffer` 明示（stored）、ブラウザで outputType 無し（compression を使う）で上流と一致。
  e2e が実 Wasm の出力の全 ZIP エントリの方式を読んでいる。compression 未指定時の `to_bytes()`（DEFLATE）は仕様どおりで、既知の差として note にある。
- `pres.rtlMode` は代入時だけ plan に入る（§4 M4）。未代入／false／true の単体テストと python-pptx の読み戻しあり。
- `ThemeOnLoad` は `{}` を含む themeFonts + base で拒否。空文字は InvalidPlan、`+mj-` 系は公開 API の `ValueOutOfRange`、NUL は `InvalidXmlChar`。
- `set_major_font` は latin だけを変え、ea/cs は触らない（`ThemeFonts` の `None` は不変）。
- wasm の `build` の 3 番目の引数は `Option<bool>` で、`pptxgenjs.js` は `build` をそのまま渡すので `undefined` が `None` になる。他の呼び出し元は無い。
- 他の open PR: #784（loop-m1u7）が deck.rs / plan.rs / ADR-0037 note / model・e2e テスト / readback.py に触れる。後でマージする側で衝突解消が要る。

## Findings

### m1（Minor）: `pres.theme` の Proxy が不変条件違反の TypeError を投げ、しかも状態を変える
- 根拠: プローブ `p.theme = {headFontFace:'Arial'}; Object.defineProperty(p.theme,'headFontFace',{value:'Verdana',configurable:false})`
  は `TypeError`（`PptxGenJSCompatError` ではない）を投げるが、次の `write` の plan は `{"major":"Verdana"}`。
  `defineProperty` トラップが `current[key] = descriptor.value` の後に `true` を返し、空の target との不変条件で落ちるため
  （`packages/pptx/src/pptxgenjs/index.mjs` の `defineProperty` トラップ）。`Object.freeze(p.theme)` も TypeError（状態は不変）。
  反射 API を `pres.theme` に使う利用はまず無いので Minor。
- 修正案: `defineProperty` で `configurable === false` / `writable === false` / `enumerable === false` / アクセサを変更前に `INVALID_VALUE` で拒否し、
  `preventExtensions` トラップで `UNSUPPORTED_OPTION` を投げる。拒否後の plan 不変をテストする。

### m2（Minor）: 読み戻しが theme を `ppt/theme/theme1.xml` の固定名で読む
- 根拠: `packages/pptx/test/pptxgenjs-readback.py` の `theme_fonts`、Rust の `theme_xml`（tests/plan.rs）とも固定名。
  master が別の theme を参照する出力でも通る。今のテンプレートでは master 0 → theme1 なので挙動は正しい。
- 修正案: python-pptx で `deck.slide_masters[0].part.part_related_by(RT.THEME)` から blob を読む。

### m3（Minor）: `pptxgenjs.d.ts` に `rtlMode` / `theme` / `compression` の型が無い
- 根拠: `packages/pptx/src/pptxgenjs.d.ts:74-76` の `write`/`writeFile`/`stream` は `compression` を受けず、`rtlMode`・`theme` の宣言も無い。
  TypeScript 利用者は契約に入ったオプションを型エラーなしに使えない。
- 修正案: d.ts に 3 つを足す（#784 が同じ d.ts に触れるので、その後でもよい）。

### m4（Minor）: e2e がローカルで python-pptx を `pip install --target` で自動取得する
- 根拠: `packages/pptx/test/pptxgenjs-e2e.test.mjs` の `pythonArgs()`。`import pptx` が失敗すると、ネットワークから
  `python-pptx==1.0.2` を tmpdir に入れて実行する（300 秒タイムアウト）。AGENTS.md は「pip にネットワークが要る。無ければ CI に任せる」で、
  テストが黙ってダウンロードしたコードを走らせる形は想定していない。CI では venv があるので通る経路は変わらない。
- 修正案: python-pptx が無いときは `t.skip` にするか、`requirements.txt` のピンを読んだ明示のブートストラップに分ける。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 4 / nit 0）

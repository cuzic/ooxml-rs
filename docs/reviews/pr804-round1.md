# PR #804 レビュー（Opus, round 1）

対象: loop-m1u6 @ cb7667708067a784d26647b16d25ba174ec11c24

## 結論（先に）
既存デッキのスライド・レイアウト・マスターは書き換えず（読み込んだ base に背景と番号付きの新スライドを足すプローブで、既存の slide1–3・slideLayout7・slideMaster1 がバイト単位で同一）、拒否は parse/resolve 段階で出て出力なし・base 不変。
色の正規化（`#` 除去、大文字化、`tx1/tx2/bg1/bg2/accent1-6`、transparency → alpha）と sldNum の位置・既定値（x/y=0、w/h=800000/300000、数値 0 も既定）・margin の TRBL 順・valign・`b="0"` は上流 v4.0.1 `src/gen-xml.ts:698-749`・`src/gen-utils.ts:136-214` と一致した。
手書き変異 13 個はすべてテストで落ちた。Blocker/Major は無く、**converged: yes**。Minor は空文字の扱いと `.d.ts` の null、Rust テストの検査範囲。

## 前ラウンドの解消状況
round 1 のため無し。PR 本文の codex P2 2 件は下の m1・m2 として扱う（未修正）。

## 確認したこと
- `cargo test -p ooxml-pptx-wasm --all-features --test background_slide_number`: 2 passed。
- `node --test packages/pptx/test/pptxgenjs-model.test.mjs`: 43 passed。e2e（wasm が要る）は手元に wasm-bindgen が無く未実行。PR は main と衝突していて CI も走っていない。
- 既存デッキ: `build(None, numbered)` の出力を base にして、背景 `scheme:accent2` と slideNumber 付きの 1 枚を足すプローブ。既存 part は同一、新スライドの番号は `4`。
- Err ⇒ 出力なし: 新しい検査（背景色、番号の色・rect・align・anchor・insets・sz・font の XML 文字）はすべて `parse` か `resolve` で返り、`build` は private な `Presentation` だけを触る。後のスライドの背景色の誤りが前のスライドの適用失敗に隠れないことはテスト済み。`dt/ftr/sldNum` placeholder の object は従来どおり拒否（deck.rs:157）なので `SlideNumberExists` は計画内では起きない。
- 変異（すべて落ちた）: JS — margin 順 `[3,0,1,2]→[0,3,1,2]`、`w===0` 既定の削除、sz 1200 既定の削除、`b ?? false` の削除、valign `bottom→ctr`、`alpha→beta`、fontSize 0 既定の削除、align `right→l`（model では生き残り、e2e の `align: 'r'` で落ちる）。Rust — sldNum の `east_asian` 削除、resolve の背景色検査の削除、sldNum の `set_anchor(None)`、`apply_slide_number` を呼ばない、sldNum の `bold: None`。

## Findings

### m1（Minor）: 空文字の `fontFace` / `w` / `h` が上流と違う出力を `Ok` で書く
- 根拠: 上流は `fontFace || fontSize || color`（gen-xml.ts:734）と `w ? … : '800000'`（:711）で空文字を「未指定」と扱う。本 PR の `slideNumberProp` は
  `{fontFace:''}` → `run: { sz: 1200, font: '' }`（Rust 出力は `<a:rPr sz="1200"><a:latin typeface=""/><a:ea typeface=""/><a:cs typeface=""/>`。テーマのフォントを空の書体名で上書きする）、
  `{h:''}` → `cy: 0`、`{w:''}` → `cx: 0`（上流は 300000 / 800000）。
- 修正案: `fontFace === ''` は未指定として sz 既定と font の両方から外す（または拒否）。`w`/`h` の `''` は数値 0 と同じく既定値へ（または拒否）。それぞれ model テストを足す。

### m2（Minor）: `.d.ts` は `slide.background = null` / `slide.slideNumber = null` を型で許すが、実行時は `INVALID_VALUE`
- 根拠: `pptxgenjs.d.ts` の `background: SlideBackground | null;` は setter にも null を許す。`backgroundProp(null)` は `options()` で `INVALID_VALUE`（model テスト :564 も throw を期待）。上流では null 代入は背景・番号の解除（slide.ts:108-112,146-150）。
- 修正案: getter と setter の型を分ける（TS 5.1+ の異なる get/set 型）か、null を「解除」として受け付けて `record.background = null` に戻す。どちらでも imports.mts に型テストを足す。

### m3（Minor）: Rust の `background_and_slide_number` は書式の token をスライド全体の XML で探す
- 根拠: slide1 には `Sample` 図形があり、その run に `b="1"`、`<a:latin typeface="Arial"`、`accent1` がある。sldNum の run からこれらが消えても、この 3 token の検査は通る（今回の変異では `sz="1400"` や `<a:ea` が先に落ちたので実害は出ていない）。sldNum 固有の確認は e2e の readback に頼っている。
- 修正案: `sldNum` 以降の部分文字列（`&first[first.find("sldNum").unwrap()..]`）で token を探す。

### n1（nit）: e2e の `.venv/bin/python3` 優先はこの unit の範囲外
- 根拠: pptxgenjs-e2e.test.mjs の `localPython`。main 側の他のテストは `'python3'` のまま。
- 修正案: 残すなら main 取り込み時に全 `execFileSync` で揃える。揃えないなら外す。

## main 取り込み（Codex）で気をつける点
`git merge-tree` では deck.rs、ADR-0037、option-contracts、e2e、model テスト、readback.py が衝突する。
- deck.rs: import は両方を残す（main の `TabStop` と本 PR の `SlideBackground`）。
- option-contracts: main の `'pres.write': ['outputType', 'compression']` を残し、`slide.background` と `slide.slideNumber` を足す。
- readback.py: main は引数を解析して `path` 変数を使う（`theme_fonts(path)`、`Presentation(path)`）。本 PR の `background_of` / `slidenumber_of` は残し、`Presentation(sys.argv[1])` は main の `Presentation(path)` に合わせる。
- e2e: main の `const { created, rtl, themeFonts, ...result } = …(['-I', reader, path, ...py])` を残し、期待値の各スライドに `background: null, slideNumber: null` を足す。main の段落テストと本 PR の背景・番号テストは両方残す。
- ADR-0037: main の note と「M1 unit 6」の節を両方残す（消さない）。
- 取り込み後に e2e を CI で通すこと（本 PR はまだ一度も CI を通っていない）。同じファイルに触る open PR #803（m1u5）、#808、#809、#811 も順に衝突する見込み。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）

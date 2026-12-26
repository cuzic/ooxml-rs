# ADR-0037 レビュー（Opus, round 1）

対象: `plan/pptxgenjs-compat-adr` @ `c18197c16f78e47249642f94cda354524cdc0365`（PR #690, draft 1）

PptxGenJS の主張は tag `v4.0.1`（`3c9ec1b6`）のソースを読んで確かめた（実行はしていない）。
ooxml-pptx 側は同じ head の `crates/` と ADR-0001/0012/0021/0028/0035/0036 を読んだ。

## 結論（先に）

方針（JS で記録、Rust で 1 回 build、`inspect` で add 時のエラー、fail closed、生成する互換表）は
ADR-0021/0028 の流れと合っており、`Err ⇒ byte-identical` も構造上成り立つ。ただし、上流の挙動の主張のうち
単位換算の 2 つ（`"%"` の基準の時点と表の 20 の閾値）がソースと合っておらず、受け入れ条件 2 がその誤った規則を
テストさせる。読み込んだデッキに対する presentation レベルの設定（既定の docProps、`layout`、`theme`）と
セクションの扱いは、既存デッキを黙って書き換えるか ADR-0012 §5 の不変条件を破る。Rust 側の検証は
base に依存する参照の整合を見ていない。互換判定は自律ループで回すには定義が足りない。
converged: no。

## 前ラウンドの解消状況

初回のため無し。

## Findings

### M1（Major）: `"%"` の基準は「add 呼び出し時」ではなく「`addSlide` 時」のレイアウト
- 根拠: `addSlide` が `presLayout: this.presLayout` を `Slide` に渡し（`src/pptxgen.ts:679`）、`Slide` はそれを
  `_presLayout` に保持する（`src/slide.ts:63`）。text・shape・image の `x y w h` は **export 時**に
  `slide._presLayout` で解かれる（`src/gen-xml.ts:136-139`）。表は add 時に解くが、渡すのはやはり
  `this._presLayout`（`src/slide.ts:231`）。よって `addSlide(); pres.layout = 'LAYOUT_WIDE'; slide.addText(…, {w:'50%'})`
  は上流では**古い**幅の 50%。ADR §2 と受け入れ条件 2（「`"%"` before and after a `layout` change」）は
  add 時の規則をテストさせるので、実装は上流と食い違い、テストはそれを正しいとする。
  さらに `defineSlideMaster` は定義時（`src/pptxgen.ts:750`）、コンストラクタの `DEFAULT` レイアウトと master は
  コンストラクタ時の 16:9（`src/pptxgen.ts:334-347, 369`）を保持する。
- 修正案: 規則を「スライドは `addSlide` 時、レイアウト定義は `defineSlideMaster` 時のサイズ」と書き直し、
  受け入れ条件 2 のテストを `addSlide` と `add*` の間で `layout` を変えるケースに直す。

### M2（Major）: 表の「`< 20` は inch」の主張が誤り（閾値は他と同じ 100）
- 根拠: `addTableDefinition` は先に `getSmartParseNumber` を通し（`src/gen-objects.ts:826-828, 901`。`< 100` → inch）、
  その**結果**に対して `< 20` なら再度 inch とみなす（`:907-910`）。後段が効くのは、既定の幅
  `Math.floor(presLayout._sizeW / EMU - margins)`（`:903`、**inch で floor**）と、ごく小さい値だけ。
  ADR の表（`table x y w h | < 20 → inches, otherwise EMU`）に従うと `addTable(rows, {x: 50})` を 50 EMU にするが、上流は 50 inch。
- 修正案: 表の行を「`getSmartParseNumber` の後、結果が 20 未満なら inch として再変換（既定幅は inch の floor）」に直し、
  受け入れ条件 2 の「20 boundary」を `x: 50`、`x: 19`、`w` 省略（既定幅）のケースに置き換える。

### M3（Major）: セクションの規則が ADR-0012 §5 の不変条件と両立しない
- 根拠: §4 は「新しいスライドは呼び出し順に末尾へ追加」かつ「`sectionTitle` は既存セクションも対象」とする。
  既存デッキのセクションが `[A, B]` のときに `addSlide({ sectionTitle: 'A' })` とすると、`p:sldIdLst` の末尾に足した
  スライドが A に属し、「セクションの `p14:sldId` を連結すると `p:sldIdLst` に等しい」（ADR-0012 §5、#680 の
  `move_slide_to_section` もこれを保つために並べ替える）が破れる。並べ替えれば「追加順」の約束と上流のスライド順が変わる。
  上流自体も `sldIdLst` は作成順、`sectionLst` はセクションごとに書く（`src/gen-xml.ts:1818-1822`）ので、
  白紙でも `addSection A; addSection B; addSlide({sectionTitle:'B'}); addSlide({sectionTitle:'A'})` は不整合なデッキになる。
  ADR はこの場合の扱いも known-differences も決めていない。加えて、`sectionTitle` なしのスライドが作る
  `Default-N`（`src/pptxgen.ts:697-710`）が既存デッキの同名セクションと衝突する場合と、`addSection({order})`
  （`:650`、splice）が既存セクションを含む一覧のどこを指すかが未定。
- 修正案: 「セクションの末尾に挿入（`sldIdLst` も並べ替え）」か「末尾セクション以外への追加は拒否」を選んで書き、
  白紙の上流の不整合ケースを known-differences に入れる。`Default-N` の衝突と `order` の基準も決める。

### M4（Major）: 読み込んだデッキの presentation 設定を黙って書き換える
- 根拠: 上流のコンストラクタは `author/company = 'PptxGenJS'`、`subject/title = 'PptxGenJS Presentation'`、
  `revision = '1'` を既定にする（`src/pptxgen.ts:328-332`）。白紙ではダンプの core properties を一致させるために
  この既定が要るが、ADR は `load` 後に未設定の props を plan に入れるかを決めていない。上流どおりの既定を持つ
  クラスなら、`load` → `write` だけでテンプレートの作成者・タイトルが `PptxGenJS` に変わる。
  `pres.layout` も同様で、上流のデモの前置き（`demos/modules/demos.mjs` の `execGenSlidesFuncs`、`pptx.layout = "LAYOUT_WIDE"`）
  のような定型コードを 4:3 のテンプレートに当てると `set_slide_size` で全既存スライドが位置ずれのまま残る
  （ADR-0035 §2 自身が「そうしたコードはたいてい既定を言い直しているだけ」と書いている）。`pres.theme` は
  `master_theme_mut(0)` で既存スライド全体の見た目を変える。受け入れ条件 7(c) は明示値のダンプしか見ないので検出しない。
- 修正案: `load` 後は「明示的に代入されたものだけを plan に入れる」と書く。`layout` が既存サイズと異なる場合と
  `theme` は拒否を既定にし、許すなら owner への Q として挙げる。7(c) にテンプレートの docProps と theme の不変を加える。

### M5（Major）: Rust の検証が base に依存する参照の整合を見ない
- 根拠: §2 の検査は index の**範囲**だけ。`layout: { existing: [master, layout] }`、`sections[].existing`（タイトルで指すので
  重複時に曖昧）、スライドのプレースホルダの指定、スライド内リンク（上流は `hyperlink: { slide: N }` を持ち
  export 時に解く: `src/gen-objects.ts:507, 1223`、`src/gen-xml.ts:417`。前方参照があるので add 時には検査できない。
  plan のスケッチにはその形も無い）は、`build` に渡された `base` に対して正しいかを確かめない。`load` に渡した
  `Uint8Array` を呼び出し側が後で書き換えた場合や、別デッキの `inspect` 結果で plan を作った場合、範囲内の index が
  別のレイアウトを指して `Ok` で誤ったデッキを書く。リンク先が存在しないスライド番号なら関係がぶら下がる。
- 修正案: `load` はバイト列をコピーして持つ。plan はレイアウトをインデックスと名前の組で持ち、Rust はそれらを base に対して
  解き直して不一致を拒否する。スライド内リンクは plan の最終スライド数に対して Rust で検査する。それぞれに拒否テストを付ける
  （受け入れ条件 3 に追加）。

### M6（Major）: 白紙の build がブラウザの Wasm で panic する
- 根拠: `NewOptions` の既定は `created: SystemTime::now()`（`crates/ooxml-pptx/src/new_deck.rs:29`）。
  `wasm32-unknown-unknown` で `SystemTime::now()` は panic する。§3 の対応表は `new_with(NewOptions { slide_size })` だけで、
  plan にも作成時刻の欄が無い。ADR-0021 の Creation 項目（`Workbook::new` の `SystemTime::now()` を Wasm で確かめる）と
  同じ穴。
- 修正案: plan の `presentation` に `created`（JS の `Date.now()`、ISO 文字列）を入れて `NewOptions.created` に渡すと書き、
  `pptx-node` とブラウザのテストで白紙の build を必ず通す。

### M7（Major）: 互換判定とスコアボードが機械的に決まらない
- 根拠:
  1. 受け入れ条件 5 の「APIs are all M1 のスライド」を決める手順が無い。拒否されたスライドは対象外になるので、
     拒否を増やすほど M1 が「完了」に近づく（拒否が多いほど合格しやすい）。
  2. スライドの対応付け: `addSlide` 自体が拒否された場合（未知の `masterName` など）や、`autoPage` でスライド数が
     ずれた場合、以降のスライドが全部ずれて連鎖的に不合格になる。presentation レベルの拒否（`defineSlideMaster`、
     `pres.layout` の値）を「current slide」に結び付ける規則も無い。
  3. デモの起動手順が未定: 上流のデモは `execGenSlidesFuncs`（docProps 設定、`LAYOUT_WIDE`、`createMasterSlides` = M2 の
     `defineSlideMaster`）の後で動く前提。M1 で前置きのどこまでを両方に適用するかを決めないと結果が実行者によって変わる。
  4. known-differences に入っていない確実な差: 白紙の既定スライドのレイアウト名（上流 `DEFAULT`、こちら `Blank`）、
     SVG のフォールバック PNG（上流はブラウザでは canvas で描き、Node ではローカルの SVG のバイトをそのまま png 関係に使う。
     `src/gen-media.ts:56-60, 104-111`）とダンプの picture SHA-256。
  5. 描画比較で上流の出力が壊れているスライドを「同じ plan から作った修正版」と比べるのは自分との比較で、判定にならない。
- 修正案: テスト用フックでスライドごとに呼んだ API とオプションを記録し、option contract の milestone 欄で分類する。
  M1 の分母は「記録された API・オプションがすべて M1 のスライド」、契約で M1 対応とされたものの拒否は不合格とする。
  スライドは記録順の id で対応付け、拒否された `addSlide` は空スライドとして数える。presentation レベルの拒否は
  モジュール全体を不合格にする。M1/M2 のデモの前置きを固定して書き、上の 2 つの差を known-differences に入れる。
  上流が壊れたスライドは「除外」だけにする。

### m1（Minor）: `write()` の `compression` は上流では `blob` と `STREAM` にしか効かない
- 根拠: `outputType` 指定時は `zip.generateAsync({ type })` で圧縮指定が無い（`src/pptxgen.ts:553-557`）。
  非推奨の `write('base64')`（文字列引数、`:587`）も扱いが書かれていない。
- 修正案: §6 に意図した差として書き、互換表に載せる。文字列引数は受けるか拒否かを決める。

### m2（Minor）: 既存デッキのプレースホルダ名の例と規則が実際の名前と合わない
- 根拠: §Decision の例 `{ placeholder: 'body' }` は、PowerPoint の `Title and Content` では
  `Content Placeholder 2` のような名前（ロケールで変わり、一意でもない）なので見つからない。
- 修正案: 例を直す。名前が重複したら拒否と明記し、型（`title`/`body`）での指定を拡張として検討する。

### m3（Minor）: 複数 master のデッキで同名レイアウトを選ぶ手段が無い
- 根拠: §4 は複数一致を拒否する。`Title Slide` などは master ごとに同名なのが普通で、受け入れ条件 7 の
  「2 つの master」の fixture で衝突しやすい。
- 修正案: master の指定（拡張オプション）か、受け入れ条件 7 で期待する拒否を明記する。

### m4（Minor）: ADR-0028 §7 からの逸脱が明示されていない
- 根拠: ADR-0028 §7 は「Wasm crate は薄く、ロジックは `ooxml_pptx::template`」、初期化は初回使用時の遅延。
  ADR-0037 §3 は plan の型・検証・適用を Wasm crate に置き、§6 は top-level await で `./template` と共有するとする。
  `./bundle`（Wasm をインライン化）とは共有できない。
- 修正案: 逸脱として理由とともに書き、`./bundle` との共有は対象外と明記する。

### m5（Minor）: M1 の根拠が 13 スライドしかない
- 根拠: M1 のデモ（`demo_text` 6、`demo_shape` 2、`demo_image` 5 の `addSlide`）だけでは option の組み合わせの大半が
  比較されない。
- 修正案: option contract から 1 オプション 1 ケースの生成ケースを作り、同じ意味比較に掛けることを M1 の条件に加える。

### m6（Minor）: `existing` レイアウト index の時点が未定
- 根拠: plan の `layouts`（`add_layout`）を先に適用すると master 0 のレイアウト一覧が伸びる。`existing` の index が
  適用前の base を指すことが書かれていない。
- 修正案: 「base のまま（plan の適用前）の index」と明記する（M5 の名前照合と一緒に）。

### nit1: SVG の検査に外部参照が含まれていない
- SVG の `href` による外部 URL 参照は、開いたアプリが取りに行くことがある。拒否するかどうかを書いておく。

## 判定

converged: no（Blocker 0 / Major 7 / Minor 6 / nit 1）

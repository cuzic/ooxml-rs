# PR #994 レビュー（Opus, round 1）

対象: impl/pptxgenjs-m2-verbose @ a7d6d1ff8b65a4ab37cedf2f586c9066cd84ea32（変更は 488befa8 で読み、その後の main の取り込み a7d6d1ff を `git show --remerge-diff` で確認）

## 結論（先に）

converged: yes。`verbose` は PptxGenJS 4.0.1 で出力に影響しないことを実行して確かめ、`false` だけを受けて
ほかを `UNSUPPORTED_OPTION` にするのは §5 と合う。仕分けの各行は上流のソースと実行で裏付けが取れ、
範囲外・拒否のままとした行はいずれも PR 本文の「ADR の変更が要るため止めた点」に挙がっている。
スコアは CI の scoreboard `--check` が緑で、`known-differences.json` は変わっていない。

## 前ラウンドの解消状況

なし（round 1）。

## 確かめたこと

- **verbose は出力に影響しない**: pptxgenjs@4.0.1 で、autoPage の表（40 行、`autoPageRepeatHeader`、9 枚に分割）と
  autoPage なしの表を、`verbose` 未指定・`false`・`true` で書き、zip の全 part（docProps の日時を除く）を比べた。
  3 つとも一致。`dist/pptxgen.es.js` の `verbose` の参照（`getSlidesForTableRows` と `genTableToSlides`）はすべて
  `console.log` だけで、値の書き換えは無い。
- **verbose: true の拒否**: 出力は同じだが、呼び出し側が求めるログを ours は出さない。§5 の「Nothing is silently
  ignored」の読み方として妥当で、安全側。`verbose: undefined` は受け付ける（`!== undefined` の判定）。
  `tablePages` は autoPage の有無に関係なく全 `addTable` で通るので、autoPage なしでも検査される（テストあり）。
- **run の `valign`（demo_master 3）**: 上流は run の options にも `cleanOpts` を通して `_bodyProp.anchor` を作るが、
  書き出しは `slideObject.options._bodyProp` だけを読む（`genXmlBodyProperties`）。run の値は使われない。主張どおり。
- **セルの `colW`（demo_table 13、13.1）**: セル options の継承リスト（`src/gen-xml.ts:302` 相当）にも
  `gen-tables` にも `cell.options.colW` の参照は無い。主張どおり。
- **demo_table 4**: 共有オプションを `addText` の後に書き換えると、上流では 3 つとも最後の `y` になることを実行で確認。
- **demo_table 12**: 同じ `rows` を、`fontFace: 'Arial'` の autoPage 表と `fontFace` なしの autoPage 表に続けて渡すと、
  上流は 2 つ目の表の options 付きセルにも Arial を書く（書き出し時の継承がセルの options を書き換える）。主張どおり。
- **スコア**: 17 枚（8.x 4、11.x 3、12.x 3、16.x 3、17.x 4）の拒否が消え、16 枚が pass、12 が差で fail。16 + 16 = 32。
  scoreboard の差分もこのとおりで、`known-differences.json` は変わっていない。CI の
  「PPTX PptxGenJS harness and scoreboard」が緑。
- **demo_master 4 を範囲外とした根拠**: M2 の行は `defineSlideMaster` を挙げ、画像 placeholder はその機能の一部と
  読む余地もある。ただ PR は M1 unit 12 の「`placeholder` stays refused」を根拠に範囲外とし、その判断を
  「ADR の変更が要るため止めた点」に挙げて owner に返している。黙って範囲を狭めたのではないので指摘にしない。

- **main の取り込み（a7d6d1ff）**: 手で解いた衝突は ADR-0037 の末尾だけで、main の #990 の note を先に、この PR の note を後に
  両方残している（remerge-diff で確認）。取り込み後の scoreboard は demo_table 32 / 39、全 45 / 81 のまま、生成ケースは
  #995 の 2 件が増えて 345 / 356。CI（harness と scoreboard、PPTX package、Rust）は a7d6d1ff で緑。
  note の Result 行も 345 of 356（with #995 merged）に直っている。

## Findings

### n1（nit）: note の表で「left failing」の書き方が行ごとに揃っていない
- 根拠: ADR-0037 の新しい note の表で、demo_master 3 は「left failing」、demo_table 13 は「left failing (§5)」、
  demo_table 4 は「left failing: ours validates …」。demo_master 3 も §5 が理由。
- 修正案: demo_master 3 にも「(§5)」を付ける（任意）。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

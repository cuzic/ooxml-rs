# PR #889 レビュー（Opus, round 2）

対象: loop-m1u11 @ 6a3e39ca298d8f7be3f2a5509c61141d7461e264（main の取り込みは 0842ad8d）

## 結論（先に）
M1 と M2 の修正は PptxGenJS 4.0.1 の実出力と全例で一致した。main の取り込みで、main の機能もテストも落ちていない。
新しい拒否（表セルのリンク）は Err ⇒ byte-identical を満たし、ADR-0037 の note に載っている。
Blocker/Major はない。converged: yes。
ただし CI の `PPTX package tests` が落ちている。bundle の予算超過で、マージ前に m1 を直す必要がある。

## 前ラウンドの解消状況
- M1（1 項目の `colW`）: 解消。上流の実出力と一致する（下の表）。
- M2（表の `x`/`y` の書き出し時の再解析）: 解消。上流の実出力と一致する（下の表）。
- m1（plan スキーマ）: 解消。`Object` に手書きの `anyOf` スキーマ、table 系の型に derive を付けた。
  `plan.schema.json` を再生成し、cargo のスキーマテストも通る。

## 確認したこと
- 上流の確認: `pptxgenjs` 4.0.1 の npm パッケージで LAYOUT_WIDE・2 セルの表を書かせ、slide1.xml を読んだ。
  PR のテストの期待値とすべて一致する。

  | 入力 | 上流 4.0.1 の出力 | PR |
  | --- | --- | --- |
  | `colW: [9]` | frame cx 16,459,200、grid 8,229,600 × 2 | 同じ（model テスト。旧値は 9,144,000） |
  | `colW: [150]` | frame cx 300、grid 150 × 2 | 同じ（e2e テスト。旧値は 9,144,000） |
  | `colW: [0.25]` | frame cx 0、grid 914,400 × 2 | `INVALID_VALUE`（`w`）で拒否。安全側の拒否で、ADR の round 1 note に記載あり |
  | `colW: [3.33]` | frame cx 5,486,400、grid 2,743,200 × 2 | 同じ |
  | `colW: [30]` | frame cx 54,864,000、grid 30 × 2 | 同じ |
  | `x: 0.00003` / `y: 0.00003` | off 24,688,800 | 同じ |
  | `x: -1` / `y: -1` | off -764,554,857,984,000,000（範囲外） | `INVALID_VALUE`。記録前に拒否し、plan は不変 |
  | `x: 50` | off 45,720,000 | 同じ（round 1 から変わらない） |

  コードの根拠: `opt.w = Math.floor(colW[0] * n)`（`src/gen-objects.ts:891-894`）、20 テスト（`:906-909`）、
  書き出し時の `getSmartParseNumber`（`src/gen-xml.ts:136-138`）、grid の `round(w / n)`（`:203-210`）。
  normalize.mjs の `tableCoordinate` と `storedWidth` はこの 3 段をそのまま再現している。
- `git show --remerge-diff 0842ad8d`:
  - deck.rs: main の段落処理（bullet、行間、段落前後の間隔、タブ位置、`marL`、`indent`、ラン単位のリンク）は、
    共通の `validate_paragraphs`/`write_paragraphs` へ移った。中身は main と同じ。
  - deck.rs: placeholder の名前の結び付けは `typed_mut` の中に移り、main と同じ処理をしている。
    Canvas・media・targets・slide number の適用、セクション、`defineSlideMaster`（`def.objects` は `Vec<Shape>` のまま）も残っている。
  - deck.rs: `decoded()` を呼ぶのは 2 か所（targets の解決と適用）だけ。どちらも、全スライドの `resolve` が `collect::<Result<_>>()` を通った後に走る。
  - plan.rs: 配列キーの許可リストは両側の和になっている。`kind: "picture"` も Shape として受ける。
  - JS: d.ts、index.mjs、option contracts、e2e/model テスト、readback.py は両側を保持している。
  - `git diff origin/main...HEAD` で見ると、テストファイルの削除行は 0 で、assert の削除や弱化もない。
    `Cargo.toml` の変更は `serde_json` の `raw_value` 機能の追加だけ。`git merge-tree` で origin/main ともきれいにマージできる。
- 新しい拒否（表セルのリンク）: JS 側の `tableCell` はリンクを出さないので、届くのは plan を直接渡した場合だけ。
  手元のプローブで確かめた（コミットしていない）。セルのランに `link` を入れた plan は
  `UnsupportedInUnit` を `/slides/0/objects/0/rows/0/cells/1/paragraphs` で返し、出力はなく base のバイトも変わらない。
  ADR-0037 の「PR #889 round 1」note に記載がある。
- 手元で回したもの: `cargo test -p ooxml-pptx-wasm --all-features` は全て通過。
  `node --test test/pptxgenjs-model.test.mjs` は 120 通過。失敗した 1 件は esbuild bundle のテストで、手元に wasm のビルドが無いため。
  `generate-compat-table.mjs --check` も通過。
- CI（6a3e39ca）: Rust（test・clippy・codegen）は緑。`PPTX package tests` は赤（m1）。libreoffice は未完了。

## Findings

### m1（Minor、マージを止める）: pptxgenjs の単一ファイル bundle が予算を 972 バイト超える
- 根拠: CI の job 163565661709 で、`dist.test.mjs:44` の「pptxgenjs single-file bundle fits the budget」が
  `Bundle is 4850972 bytes` で落ちた。予算は `BUDGET = 4_850_000`（`packages/pptx/test/dist.test.mjs:21`）。
  main の CI は緑なので、表の機能を足した分で超えた。
- 修正案: CI で測った値を根拠に予算を上げ、過去の再計測と同じ形でコメントに記録する。
  これまでどおり約 14% の余裕を持たせる。修正後は CI が緑になれば足り、再レビューは要らない。

### m2（Minor）: 表セルのリンクの拒否にテストがない
- 根拠: `Table::validate`（deck.rs）の `UnsupportedInUnit` を通るテストが `tests/plan.rs` にない。
  AGENTS.md は、新しい拒否に byte-identical のテストを付けることを求めている。挙動はプローブで正しいと確かめた。
- 修正案: `table_plan()` のセルのランに `link` を入れ、
  `refuse(.., true, "UnsupportedInUnit", "{TABLE}/rows/0/cells/1/paragraphs")` を足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）。マージは m1 を直して CI が全部緑になってから。

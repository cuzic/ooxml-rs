# PR #1016 レビュー（Opus, round 1）

対象: test/pptxgenjs-owner-goldens @ 98bdd129672ba63268d9c7870adb6012befb4a18

## 結論（先に）
golden dump は ours の出力と完全一致で比べ、使われない golden と refusal/dump の重複はエラーになる。
demo_table 4 と 12 の dump は、上流との差が reason に書いた欄だけであることをプローブで確かめた。
refusal golden 3 件は §5（呼び出しで拒否し、何も記録しない）の既存の判定で通っており、ライブラリのコードは変わっていない。
converged: yes（Blocker 0 / Major 0）。Minor 1 は follow-up でよい。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- **golden dump の比較**: `compare(golden.slide, ours, …, 'golden')` の generic path は `golden…` で始まる。
  known difference（すべて `slides.*`/`deck.*`）にも `RECT`（`^slides\.\*…`）にも当たらないので、完全一致で比べる。
  欄はキーの和集合で比べる。ours の refusal、write refusal、出力スライドが無い場合は fail になる。
  使われない golden は `unusedGoldens` で、refusal と dump の両方がある場合は `mergeGoldens` で、壊れたファイルは `readGoldens` で、それぞれエラーになる。
- **dump の中身**（プローブ。`scoreboard.mjs --keep` の deck を `dump.py` に通し、`compare` で比べた）:
  - golden 4 と 12 は、今の ours の出力と差 0。
  - 上流と比べると（known difference を適用）、4 は label 2 つの `rect.y` だけが違う（5577840 対 640080 と 3566160）。
  - 12 は header の run と endPara の `font` 6 つだけが違う（Arial 対 null）。
  - どちらも reason と checklist F2・F4 の記述どおり。
- **refusal golden**: `demo_master` 3 は run の `valign`、`demo_table` 13 と 13.1 はセルの `colW`。
  - 上流の dist（`node_modules/pptxgenjs` 4.0.1 の `dist/pptxgen.cjs.js`）で、上流がこれらを描かないことを確かめた。
    - run の `valign` は、cleanOpts が run 自身の `_bodyProp.anchor` に入れる（2606-2611）。bodyPr が読むのは object の `_bodyProp` だけ（6035）。
    - セルへ渡るキーは 5307 の一覧だけで、`colW` は含まれない。
  - 判定には既存の `goldenRefusal` と `leftover` を使っている。
  - diff にライブラリ（`packages/pptx/src`、crates）の変更は無い。§5 は不変。
- **case_defect_1**:
  - `node_modules` には `src/` が無い（dist のみ）。そのため src の行番号は確かめられず、dist で挙動を確かめた。
    - `addText` が文字列を受けると、`[{ text, options }]` と同じ `options` を渡す（2900-2902）。
    - cleanOpts は、object（2616）と run（2618）でそれぞれ `encodeXmlEntities(objectName)` を呼ぶ（2540-2542）。
    - name はそのまま `p:cNvPr@name` に書く（5403）。
  - 規則は値の組 1 つに限った `equivalent` で、テストには組が少しずれると落ちる 2 例がある。
- **manual_check / checklist**:
  - `PPTXGENJS_MODULES` の追加と、index の行（「M1 and M2 demos」）は合っている。
  - 出力名の網羅テストは新しいモジュールにも効く。項目数を数えるテストは無い（PR 本文のとおり）。
  - ours の `demo_table` は 39 枚で、upstream と同じ（harness 13.1 も ours にある）。そのため A4 の枚数と、F の Slide pane 番号（4, 17, 20, 23–24）は正しい。
  - G の手順は `powerpoint_two_masters` の前提を満たす。
    - master が 2 つ以上あり、section がある。
    - 2 つ目の master の layout 0 を使う。
    - 最後の section にスライドを足す。
    - `blank_slide` 用に、1 つ目の master に Blank layout が必要。
- **ADR note**:
  - 「M2 完了」の記述は無い。基準 5 は「not met」と書いてあり、数（M1 は 10、M2 は 17 = 2+4+9+2）は表と合う。
  - Open question 1（表の `italic`/`hyperlink`/`underline: true` は ours が今は受け付けている）は、note の同じ段落に書いてある。owner 待ち。
- CI（head 98bdd129）: PPTX harness/scoreboard、PPTX package/browser、python-pptx read-back は pass。
  Rust の test/clippy/codegen などは、このレビューの時点でまだ pending。

## Findings

### m1（Minor）: golden dump が上流との比較で通るスライドにも置ける。上流との差を固定していない
- 根拠: `scoreModule` は `golden?.slide` があると、上流との比較をまるごと飛ばす（`scoreboard.mjs:296-302`）。
  - 上流と一致するスライドに golden を置いても、上流との差が reason の欄以外に広がっても、エラーにならない。
  - golden は ours の出力なので、後で作り直すと、その時点の退行をそのまま固定する。
  - 今の 2 件は、上の確認のとおり差が reason の欄だけで、問題は無い。
- 修正案: 上流の dump があるとき、`compare(upstream, golden.slide, …, 'slides.*')` を計算する。
  - 差が空なら、古い golden としてエラーにする。
  - さらに、golden に許す差の generic path（例 `"upstreamDiffers": ["slides.*.shapes.*.rect.y"]`）を書かせ、それ以外の差が出たらエラーにする。

### n1（nit）: `golden/refusals/demo_table/13.1.json` の reason の「no counterpart」が実際と合わない
- 根拠: ours にも 13.1 がある（ours の deck も 39 枚）。中身は残り 2 つの表の続きで、上流の 13.1 は 3 つ。
  - refusal golden なので、この 2 つの表は比べていない（既存の設計。checklist F5 で人が見る）。
- 修正案: 「ours' 13.1 holds the continuation of the two other tables only」に直す。

### n2（nit）: ADR の表で upstream-defect の行が「ours is already right」と言い切っている
- 根拠: golden dump も描画の確認もまだ無い（同じ行で「need golden dumps checked against a rendering」と書いている）。
- 修正案: 「ours' XML is well-formed; whether it renders right awaits the golden dump」程度に弱める。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）

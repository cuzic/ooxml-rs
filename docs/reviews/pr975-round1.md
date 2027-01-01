# PR #975 レビュー（Opus, round 1）

対象: test/pptxgenjs-m1-cases @ 1978b63a165848f3300e692982db73df2ef7cf1d

## 結論（先に）

Blocker と Major は無い。converged: yes。
上流が黙って受け付ける 389 件の拒否から 36 件を選び、pptxgenjs@4.0.1 で実際に書かせた。
契約の範囲内の値を、ADR に書かれていない理由で拒否しているものは見つからなかった。
どの拒否も、次のどれかに当たる。

- d.ts の型の外の値
- 上流の出力がスキーマ違反か、上流が値を無視する
- ADR の unit note に書かれた拒否

ただし、スコアボードの見出し「818 of 834」は 483 件の拒否を pass に含めており、比べた件数が見えない（m1）。
hyperlink の修正では、空文字と 0 のテキストに、上流に無い空のリンク付き run が新しく出る（m2）。

## 前ラウンドの解消状況

round 1 のため無し。

## 検証したこと

- 手元（自分用の target、`tools/heavy.sh`）:
  - `build.sh`
  - `harness.test.mjs`（10 件 pass）
  - `scoreboard.mjs --check`（pass。`M1 10/10, all 10/81, cases 818/834`）
  - `ci-node.sh`（全件 pass）
- CI の `pptx-pptxgenjs` ジョブ（run 53130441232）は約 2 分（11:13:57–11:16:00）。
  - harness のテストは 3.9 秒、`scoreboard.mjs --check` は約 17 秒。
  - 840 ケースを足しても実用上の問題は無い。
  - 上流の出力が壊れているケースで、dump.py の lxml のトレースバックがログに出る。これは雑音で、失敗ではない。

### 拒否の抽出検査（上流が受け付ける 389 件から 36 件）

pptxgenjs@4.0.1 で同じ呼び出しをして `slide1.xml` を読んだ結果と、判断:

| 値 | 上流の出力 | 判断 |
|---|---|---|
| `rotate: "90"`（addShape） | `rot="5400000"`。意味がある | d.ts は `number`。数値の文字列の拒否は unit 8 の note と同じ方針。妥当 |
| `transparency: "50"`（text color）、`fill.transparency: "50"`、addImage `transparency: "50"` | `alpha 50000` / `alphaModFix 50000`。意味がある | d.ts は `number`。同上 |
| `charSpacing: "2"` | `spc="200"` | unit A の note に記録された拒否。妥当 |
| `rectRadius: "0.2"` | `adj 20000` | d.ts は `number`。妥当 |
| `tabStops[0].position: "1"` | `pos="914400"` | d.ts は `number`。妥当 |
| `hyperlink.slide: "1"` | スライドへのジャンプ | d.ts は `number`。妥当 |
| `bold: 1` | `b="1"` | d.ts は `boolean`。妥当 |
| `underline: "sng"` | `u="sng"`（真値ならどれでも sng） | d.ts はオブジェクト。妥当 |
| `strike: "noStrike"` | `strike="noStrike"` | unit A の note に記録済み。妥当 |
| `valign: "t"` | `anchor="t"`（先頭 1 文字で判定） | d.ts の VAlign の外。妥当 |
| `valign: "center"`、`align: "ctr"`、`fit: true`、`sizing: "crop"` | 無視される（既定のまま） | §5 の「黙って無視しない」。妥当 |
| `hyperlink: { url, slide }`（addShape、addImage） | `hlinkClick` が 2 つ、同じ rId | スキーマ違反。unit 9 の note に記録済み。妥当 |
| `bullet: { code, characterCode }` | `characterCode` だけ使う | 曖昧な指定の拒否。unit 7 の方針。妥当 |
| `indentLevel: 1.5` / `9` | `lvl="1.5"` / `lvl="9"` | スキーマ違反。妥当 |
| `shape: "RECTANGLE"` | `prst="RECTANGLE"` | スキーマ違反。妥当 |
| `line.width: -1` | `w="-12700"` | スキーマ違反。妥当 |
| `tabStops[0].alignment: "left"` | `algn="left"` | スキーマ違反。妥当 |
| `line.dashType: "sysDashDot"` | 正しい `prstDash` | 有効な OOXML だが、unit 8 の note に記録済み（上流の 8 種だけ） |
| `line: { type: "solid" }`、addText `line: { width: 1 }` | 線を描く / `a:ln w` だけ | `UNSUPPORTED`。unit 8 の note に記録済み |
| `shadow: {}` | 既定の外側の影を描く | d.ts では `type` が必須。妥当 |
| `shadow.angle: 359.01` | `dir="21540600"`。有効 | 受け入れ基準 2 の「範囲外の angle は拒否」と d.ts の 0–359 に沿う |
| `placeholder: "body"`（Blank レイアウト） | 書式の無いテキストボックスになる | §5 の「fallback しない」。妥当 |
| `paraSpaceBefore: 0.004`、`lineSpacingMultiple: 0.000001` | `spcPts val="0"` / `spcPct val="0"`。有効 | 過剰な拒否（m3） |
| `fill: { color, type: "solid" }` | `type` なしと同じ `solidFill` | 契約に `fill.type` が無い（m4） |
| 改行で終わるテキスト（`"hello\n"`、`"\n"`） | 1 つの `a:t` に LF が入る | 下の「改行で終わるテキスト」を見ること |

### 改行で終わるテキスト（重点 3）

main では、呼び出しは受け付けるが、`write()` で Rust が `line break in run` を返し、デッキ全体が失敗していた。
この PR では、同じ入力をその呼び出しの `INVALID_VALUE`（`text[N].text`）で拒否する。
受け付ける入力は増えも減りもしない。失敗が早くなり、その 1 つの呼び出しに限られるので、互換性は下がらない。

代案は「改行を段落の区切りにして、最後の空行を落とす」。
しかし上流は、1 つの段落の 1 つの `a:t` に LF を入れて書く（`src/gen-xml.ts:1214-1222`）。
PowerPoint が `a:t` の中の LF を改行として描くか、空白として描くかは、まだ確かめられていない。
このため、今どちらの構造で書いても「描画が同じ」とは言えない。
拒否は §5 の fail-closed に沿っていて、上流が受け付けることはケースの Upstream 列（`run.text = "trailing\n"` accepts）に出ている。
Office での確認（owner の予定 ~01-10）で LF の描き方を見てから、`a:br` に対応させるかを決めるのがよい（follow-up）。

### hyperlink の修正（重点 3）

次の 6 通りを上流と比べた。

- `underline: false`
- `underline: { style: 'dbl' }`
- 色つき
- 複数行（`'a\nb'`）
- 空文字
- `0`

文字列のテキストでは、どの形も上流と同じだった。
run にリンク（rId は別。dump では比べない）と `u` が付く。`false` でも `sng` で、明示したスタイルは残る。
unit 9 の known difference を置き換えたことは、ADR の新しい note に書かれており、model のテストも置き換わっている。整合している。
空文字と `0` だけが違う（m2）。

### 上流の出力が壊れている 11 ケース（重点 4）

11 件とも fail（`upstream defect, no golden dump: …`）として数えられ、818/834 の分母に入っている。黙って pass にはなっていない。
ただし ours の出力はまったく検査されない（m5）。

### 生成器と境界（重点 2）

値の表は手で並べている。契約（`pptxgenjs-option-contracts.mjs`）はキーの一覧だけで、値の範囲を持たない。
範囲は normalize.mjs のコードと ADR の note にある。
各値には上流の file:line の注釈が付いている。抽出して確かめた境界は正しかった。

- `margin` 169093/169094: × 12700 が 2^31−1 の前後
- `fontSize` 4000/4000.01
- `charSpacing` ±4000
- `shadow.angle` 359/359.01
- `bullet.startAt` 32767/32768
- `tabStops` 32/33

契約のキーの漏れは、`the cases cover every M1 option of the contract` テストが防いでいる。
このテストを外す変異（`valign` の表を消す）で落ちることを、作者が確かめている。

### PR #976 との干渉（重点 6）

- `git merge-tree` では衝突しない。3 ファイルが重なるが、変更箇所が離れている。
  - `harness.test.mjs`
  - `known-differences.json`
  - `scoreboard.mjs`
- ただし、#976 は `dump.py` に読むフィールドを足し（`bodyPr.other`、表のセル）、次の 3 つの known を足す。
  - `shape-line-solid-dash`
  - `picture-sizing-fill-rect`
  - `body-rtl-col`
- 後から入る側は、生成物 `docs/compat/pptxgenjs-scoreboard.md` のケースの結果を変える。
  - `prstDash` の 5 ケースが pass になる。
- 先にどちらかがマージされたら、もう一方は main を取り込んで `scoreboard.mjs` で再生成してからマージすること。
  「no file overlap ⇒ catch-up 不要」の規則に当たらない。
- 2 つを合わせたツリー（#976 の head を merge）で、wasm をビルドし直して実行した。
  - `scoreboard.mjs --check` は `Stale scoreboard` で落ちる。
  - 結果は `M1 10/10, all 10/81, cases 823/834`。`prstDash` の 5 件が pass になり、新しい fail は無い。
  - 再生成だけで済むが、再生成しないままでは main の CI が赤になる。

## Findings

### m1（Minor）: 見出しの「818 of 834 M1 cases pass」が、483 件の「拒否 = pass」を含み、比べたケースの成績が見えない

- 根拠: `scoreboard.mjs` の render は、`Cases: ${m1Cases.filter(s => s.pass).length} of ${m1Cases.length}` を見出し（scoreboard.md:12）に出す。
  - 834 件の M1 ケースのうち 483 件は、拒否を期待するケースである。dump を比べているのは 351 件で、pass は 335 件。
  - 「上流が受け付ける 389 件」は「Our own cases」節の中にしか出ない。
  - `accepts` の列は、次の 2 つを区別しない。
    - 上流が意味のある出力をする値（`rotate: "90"`、`fill.type: "solid"` など）
    - 無視するか壊れた出力をする値
- 修正案: 見出しを分ける。
  - 例: 「比べたケース 335 / 351 pass。拒否を期待するケース 483 / 483（うち上流が黙って受け付ける 389）」
  - `scoreboard.mjs` の標準出力も同じように分ける。

### m2（Minor）: 最上位の hyperlink と空文字・`0` のテキストで、上流に無い、空のリンク付き run が出る

- 根拠: `addText('', { hyperlink: { url } })` と `addText(0, { hyperlink: { url } })` を両方のライブラリで書いた。
  - 上流: run が無い（`<a:p><a:pPr/><a:endParaRPr/></a:p>`）。
  - ours: `<a:r><a:rPr u="sng"><a:hlinkClick …/></a:rPr><a:t/></a:r>` が出る。
  - 原因: 新しい `else if (scalar && object.link)` の枝で `run.link` が付く。そのため `normalize.mjs:1213` の「リンク付きの空の run は残す」規則（unit 9。run 自身のリンクを Rust に検査させるためのもの）に掛かる。
  - 形のリンクが同じ対象を検査するので、この run を残す理由は無い。
  - 描画は変わらないが、dump の run が 1 つ多く、ケースとしては fail する。main では一致していた。
  - 改行を含む文字列の空行（`'a\n\nb'`）でも同じことが起きる。
- 修正案: 継承したリンクは、空の run を残す条件に数えない。
  - 例: 条件を `r.hyperlink !== undefined` にする。
  - 空文字のケースを `case_combinations` に足す。

### m3（Minor）: 0 に丸まる正の間隔値を拒否する（上流は `val="0"` を書く）

- 根拠: 上流の出力は次のとおりで、どちらもスキーマ上有効。
  - `paraSpaceBefore: 0.004` → `<a:spcBef><a:spcPts val="0"/>`
  - `lineSpacingMultiple: 0.000001` → `<a:spcPct val="0"/>`
- ours は `0` を受け付け（省略する）、`0.004` は `INVALID_VALUE` にする。`paraSpaceAfter`、`lineSpacing` も同じ。
- 安全側の過剰な拒否で、実用上の影響は小さい。生成器のコメント「1..158400」は、この拒否を境界として固定している。
- 修正案: 0 に丸まる値は 0 と同じに扱う（省略）。そうしないなら、unit 7 の note に拒否を記録する。

### m4（Minor）: d.ts の `fill.type`（`'none' | 'solid'`）が契約に無く、拒否を期待するケースとして固定された

- 根拠: `fill: { color: 'FF0000', type: 'solid' }` の出力は、上流では `type` なしと同じ `solidFill`。ours は `UNSUPPORTED_OPTION at slide.addShape.fill.type`。
  - § Milestones の M1 は addShape の「fill」を含み、d.ts の `ShapeFillProps.type` は M1 の fill の一部と読める。
  - これは契約の漏れで、この PR が作った穴ではない。しかし `[{ color: 'FF0000', type: 'solid' }, UNSUPPORTED]` のケースが、この拒否を期待値として固定している。
- 修正案: follow-up の Issue にする。
  - `fill.type` を M1 の契約に入れる。`solid` は無変化で、`none` は `noFill`。
  - 入れない場合は、ADR の note に理由を書く。

### m5（Minor）: 拒否を期待するケースと上流の出力が壊れているケースで、ours の出力を何も検査していない

- 根拠: `expectedRefusal` は code と option だけを見る。
  - 拒否のあとに書いたデッキのそのスライドが空であること（拒否は無変更）は見ない。
  - 上流の出力が壊れている 11 ケースも、ours の dump を見ずに fail にする。
  - 例えば、ours の `objectName: '<&>"'` のエスケープが壊れても、どのケースも気付かない。
- 修正案: 拒否を期待するスライドについて、ours の dump に図形が 1 つも無いことを確かめる。
  上流の出力が壊れているケースは、golden dump ができるまで、ours の dump を人が確認した期待値として持つ。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 5 / nit 0）

# PR #995 レビュー（Opus, round 1）

対象: fix/pptxgenjs-990-table-width @ b1e30ee8c34a940c2ac1de5630b8e53c15aad35b

## 結論（先に）
converged: yes。pptxgenjs@4.0.1 を 7 レイアウト × 7 オプションで動かし、ours のフレーム cx と gridCol は
意図した 4 件の autoPage 拒否を除いて全件一致した。新しい autoPage の拒否は「名前で代入したレイアウト、`w` なし、`colW` キーなし」
だけに掛かり、デモと生成ケースで pass や compared から拒否に変わったスライドは無い（scoreboard の per-slide・per-case 表は
main と同じ行のまま、`--check` も手元で通る）。Blocker/Major は無く、Minor 1 件と nit 1 件。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと
- **上流との一致**（probe、リポジトリ外）: 2 セルの表を `x: 0.5, y: 0.5` で置き、レイアウト {代入なし、LAYOUT_16x9 / 16x10 / 4x3 / WIDE、
  defineLayout 13.333×7.5、名前 `LAYOUT_WIDE` の再定義} × {なし、`w`、`colW`、両方、autoPage+なし、autoPage+`w`、autoPage+`colW`} の 49 通り。
  上流の値は PR 本文と ADR の note どおり（名前で代入: cx=0 / 914,400×2、代入なし: 8,229,600 / 4,114,800×2、defineLayout と再定義: 10,972,800 / 5,486,400×2、
  autoPage+なしの名前付き: cx=0 / 457,200×2）。ours は 45 件一致、残り 4 件（名前付き 4 種の autoPage+なし）が `UNSUPPORTED_OPTION autoPage`。
  main の ours はこの 4 件で 10,972,800 などを黙って書いていた（上流と不一致）ので、拒否は「黙った誤り → 拒否」の変化で、通っていた一致を壊していない。
- **既存の呼び出し**: vendored デモの autoPage 呼び出しはすべて `w` か `colW` を持つ（`demo_table.mjs:576-788`）。
  `scoreboard.mjs --check` は手元で exit 0（M1 10/10、all 29/81、compared 345/356、refused 489/489）。main と比べ、
  per-slide 表と既存 per-case 行に差は無く、増えたのは新ケース 2 行だけ。
- **拒否条件**: `auto-page.mjs:162` は `o.autoPage && size.named && o.w === undefined && !Object.hasOwn(o, 'colW')`。
  `named` は `Object.values(sizes).includes(size)` の同一性判定で、既定レイアウトはコピー（`index.mjs:310`）、defineLayout は新しいオブジェクトなので、
  どちらも false。拒否は `tableObject` の前で、テストが plan の不変を確かめている（Err ⇒ 無記録）。
- **スキーマ**: `p:graphicFrame/p:xfrm` は `a:CT_Transform2D`、`a:ext/@cx` は `ST_PositiveCoordinate`（`minInclusive 0`、
  `reference/ecma-376-transitional-xsd/dml-main.xsd:204-208`）なので cx=0 は妥当。PowerPoint の修復要否は実機未確認（ADR の note に推定として明記済み）。
  上流がそのまま書く形なので、再現の妥当性は受け入れる。
- **Rust**: `Table::apply` は `cx.max(ncols)` で作り、従来どおり最後に `set_rect(rect)` で計画のフレームに戻す。cx ≥ ncols の計画では `sized == rect` で従来と同じ出力。
  フレームと列合計の一致はもともと不変条件ではない（e2e の「heading frame and grid are independent」が既に不一致を確かめている）。
  ooxml-pptx の公開 API は変えていない（wasm クレート内部のみ）ので ADR-0012 の note は不要。`cargo test -p ooxml-pptx-wasm --all-features` は手元で実行。
- **ADR の訂正 note**: 元の文（`0037:1512-1518` の「On LAYOUT_WIDE two cells get 5,486,400 EMU each in a 10,972,800 EMU frame」）の引用、
  各レイアウトの値、autoPage の 457,200 は probe と一致。既存利用者への出力の変化（名前付きレイアウトで `w`/`colW` なしの表がスライド幅から 0 フレームに、
  autoPage は拒否に）も note の Decision に書かれている。

## Findings

### m1（Minor）: 上流が同じ「0 フレーム / 914,400 列」を書く `w: 0` と幅 1 インチ以下の defineLayout は、ours では引き続き `INVALID_VALUE w`
- 根拠: probe。上流は `w: 0`（`if (opt.w)` が偽で既定幅へ、名前付きでは NaN）を LAYOUT_WIDE で cx=0 / 914,400×2、代入なしで 8,229,600 / 4,114,800×2 と書く。
  defineLayout 幅 1 インチ（既定幅が `floor(1 - 1) = 0`）では、`w` なしも `w: 0` も cx=0 / 914,400×2。ours はこれらをすべて `INVALID_VALUE w` で拒否する。
  いずれも main からの既存の拒否で安全側（この PR の退行ではない）。一方で ADR-0037 `:1509-1511` の「frame width below one EMU per column は INVALID_VALUE」
  には今回 `unsized` の例外ができたが、#990 の note はその規則との関係に触れていない。
- 修正案: note に「`:1509-1511` の拒否は名前付きレイアウトの既定幅には適用しない」と 1 文足す。`w: 0` と狭い defineLayout を同じ経路で受けるかは follow-up Issue に回してよい。

### n1（nit）: #994 と ADR-0037 の末尾・scoreboard の件数行が衝突する
- 根拠: #994（impl/pptxgenjs-m2-verbose）も `docs/adr/0037-pptxgenjs-compatible-api.md` の末尾と `docs/compat/pptxgenjs-scoreboard.md` を変える。
- 修正案: 後からマージする側で main を取り込み、scoreboard は再生成する（手で足し合わせない）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

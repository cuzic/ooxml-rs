# PR #811 レビュー（Opus, round 1）

対象: loop-m1u17 @ bb5c0992ab8e0416723f952e6038c8fd7b325317

## 結論（先に）
新 API `Presentation::set_master_text_size` は拒否時に clone した文書を捨てるだけで、Err ⇒ byte-identical と局所性を
プローブでも確かめた。wasm 側の restyle は `base: None` の経路だけにあり、load した deck の theme・master は変わらない
（変異で確認）。配色とサイズは PptxGenJS v4.0.1 `src/gen-xml.ts:1770` と `:1639-1649` に一致する。
converged: yes（Blocker/Major なし。Minor 1 と nit 2 は follow-up でよい）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- 上流照合（v4.0.1 の `src/gen-xml.ts` を読み取り専用で取得）: `makeXmlTheme`（1770 行）の clrScheme 12 色が
  `blank_defaults` とテストの値に一致する。dk1/lt1 の sysClr はテンプレートと同じ。bodyStyle の lvl1–9 は
  3200/2800/2400/2000×6。titleStyle lvl1 は 4400、otherStyle は全レベル 1800 で、テンプレートの otherStyle lvl1 1800 と
  presentation.xml `p:defaultTextStyle` の lvl1–9 1800 から同じ値を継承するので、「title/other は触らない」は正しい。
- 手元: `cargo test -p ooxml-pptx -p ooxml-pptx-wasm --all-features` 全緑。CI は Rust・PPTX package tests（bundle の
  3,000,000 byte 上限を含む）・python-pptx read-back・libreoffice が緑。
- プローブ（コミットしていない）:
  - 既存の `a:defRPr` が単引用符で属性順が違う場合（`kern='1200'   sz='2800' `）: `sz` だけ書き換わり、`kern` の綴りと空白は残る。
  - `p:bodyStyle` の末尾に `a:extLst` がある場合: 新しい `a:lvl2pPr` は `a:extLst` の前に入る。
  - `a:lvl1pPr` の末尾に `a:extLst` がある場合: 既存の `a:defRPr` を更新し、順序は変わらない。
  - `p:txStyles` が `mc:AlternateContent` の中にある場合: `UnsupportedContent` で拒否され、part は変わらない。
- 手書きの変異:
  - load 経路でも `blank_defaults` を呼ぶ → `loaded`、`loaded_theme_and_master_are_byte_identical` が落ちる。
  - lvl3 のサイズ 2400 → 2000 → `blank_matches_pptxgenjs_theme_and_body_sizes` が落ちる。
  - `set_default_size` の同値の早期 return を無効化 → 落ちない（n2 を参照）。
- 他の PR との干渉: #803/#804/#808/#809/#813 が ADR-0037 の末尾と `deck.rs`/`tests/plan.rs` に追記している。テキストの衝突が
  起きうるだけで、どの PR もテンプレートの配色値や body 28pt を前提にしたテストを足していない（`accent1` は scheme の参照だけ）。
  main とは今の時点で衝突なく merge できる。

## Findings
### m1（Minor）: ADR-0037 の note が「見た目に効く差だけ合わせた」と書きつつ、見た目に効く差を残している
- 根拠: `docs/adr/0037-pptxgenjs-compatible-api.md` の M1 unit 17 の note の最後の文（"per the owner decision of 2026-12-28 only
  rendering-visible differences are matched"）。残した差のうち、body lvl1 の箇条書き（PptxGenJS は `buChar "•"`、`marL 342900`、
  テンプレートは `buNone`）と title lvl1 の `algn`（PptxGenJS `ctr`、テンプレート `l`）、`lnSpc 90%` は描画に効く。
  タスク仕様 2 の 3 点目が今回は合わせないと決めているので、実装には問題がない。問題は文書の書き方だけ。
- 修正案: 最後の文を「サイズ以外の差はタスクの範囲外として残し、known differences に載せる」と言い換え、箇条書きと title の揃えを列挙する。

### n1（nit）: `tests/plan.rs` の `created_time()` が日付計算を手で書いている
- 根拠: `crates/ooxml-pptx-wasm/tests/plan.rs` の先頭にある 17 行のヘルパー。`CREATED` の値は固定なので、`UNIX_EPOCH + Duration::from_secs(<定数>)`
  の 1 行で足りる（`master_text.rs` のテストはこの書き方をしている）。

### n2（nit）: `set_default_size` の同値の早期 return が観測できない
- 根拠: これを無効にしても `same_value_plans_nothing` は通る（`set_font_size` が同じ値を書いてもバイト列は変わらない）。
  消すか、単引用符などで綴りが変わる入力を使って同値のときに綴りが残ることを確かめるテストを足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）

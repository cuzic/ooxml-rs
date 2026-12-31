# PR #941 レビュー（Opus, round 1）

対象: loop-du8 @ fa6b0331ee1cc5e501c9adc1cb0dda1037a47ec1

## 結論（先に）
ImageRun の本体（4 形式、data の 4 形、px→EMU、回転・反転、media の重複排除、拒否コード）は upstream 9.21.0 と合っており、
読み込んだ base の上でも rel・docPr id は正しい。ただしブランチが dg14（#918）より前の main に乗っているため、
owner 決定 2026-12-31 の `altText.name`/`title` が `UnsupportedInUnit` で拒否されたままで、main とは 9 ファイルで衝突する。
main の取り込みで doc.rs の組み立て（du10 の項目ごとの経路、du12 の TOC 挿入位置）と画像の挿入を作り直す必要がある。
converged: no。

## 前ラウンドの解消状況
Claude の前ラウンドはない。loop の Codex レビュー（最新: job d42b6c38、その前: 32eed5df）の指摘:
- Codex P1（altText.name/title を拒否）: **未解消**。→ M1
- Codex P1（64 MiB + 1 の 1 件が ValueOutOfRange）: 解消（fa6b0331。`len` の上限を u32::MAX にし、`split_media` で PlanTooLarge。テストも PlanTooLarge）。
- Codex P2（拒否テストが base None だけ）: **未解消**。→ m2
- Codex P2（flipV が true のケースが無い）: **未解消**。→ m1（変異で確認）
- Codex P2（rotation の真偽判定で NaN/false/"" を通す）: 指摘にしない。image-run.ts:80 の `rotation ? … : undefined` と同じ挙動で、真の値は有限数を検査している。

## 確認したこと
- 手元: `cargo test -p ooxml-docx-wasm --all-features`（27 件 ok）、`packages/docx/build.sh`（heavy.sh 経由）、
  `node --test packages/docx/test/docxjs-*.test.mjs`（35/35 ok）、`gen-contracts.mjs --check` ok。PR の CI は main と衝突しているため走っていない。
- upstream 照合: data（Uint8Array/ArrayBuffer/Buffer/base64・data URI、image-data.ts:33-49）、型の推定（image-data.ts:64-80）、
  `Math.round(px*9525)` と `Math.round(deg*60000)`（image-run.ts:68-82）、flipH/flipV、docPr の name/descr/title（doc-properties.ts）。一致。
  floating・svg・outline 等は `UNSUPPORTED_OPTION`、`altText.id` も拒否（仕様どおり）。
- プローブ（コミットしない）: 画像入りの出力を base にして同じ PNG を再び入れる → `word/media/` は 1 つ、image rel 1 本、
  docPr id は重複なし。同じ base で `type: "gif"` → `MediaKindMismatch`。pStyle と jc のある段落でも画像は段落末に入る。
- `Err` の出力: `build_media` は `Err` で何も返さず、base は `&[u8]` なので変わらない。
- 手書き変異（Rust、doc.rs）: `MediaKindMismatch` の検査を外す・descr を捨てる・steps を逆順・rotation を 0・flipH を false → いずれもテストが落ちる。
  flipV を false → **生き残る**（m1）。1 件ごとの 64 MiB 検査を外す → 生き残るが、合計の検査と同値（各 len ≥ 1）なので問題なし（n1）。
- 手書き変異（JS、normalize.mjs）: 9525→9524・重複排除を外す・スナップショットをやめる・data URI の位置ずれ・型推定を壊す・svg の先行拒否を外す → 落ちる。
  flipV の対応を flipH に → **生き残る**（m1）。`toMedia` の 64 MiB 打ち切りを倍にする → **生き残る**（m3）。回転の round→trunc → 生き残る（nit n2）。

## Findings

### M1（Major）: `altText.name` と `altText.title` が拒否される（owner 決定 2026-12-31 と du8.md 違反）
- 根拠: `crates/ooxml-docx-wasm/src/doc.rs` の `Step::Image` 分岐（`shortcut: ImageOptions has no name/title until dg14`）が
  `UnsupportedInUnit …/alt/name` を返す。契約表と `docxjs.d.ts` は name/title を受け付けると宣言しているので、
  `new ImageRun({…, altText: { name: "x" } })` は構築に成功して `Packer` で失敗する。JS は `name: ""`（upstream の既定値）も送るので、それも拒否される。
  `tests/plan.rs` の `image_refusals` はこの拒否をテストとして固定している。dg14 の `ImageOptions::{name, title}` は main にある（images.rs:58-61）。
- 修正案: main を取り込み、`ImageOptions { name: alt.name.as_deref(), title: alt.title.as_deref(), … }` を渡して shortcut と拒否テストを外す。
  Rust と JS の両方で `wp:docPr` の name/title を読み戻すテストを足し、ADR note の「Open (dg14)」を消す。
  あわせて、altText なしのときに upstream と同じ空の name にする（`name: Some("")`）か、`Picture {id}` を既知の差として残すかを決めて note に書く（m4）。

### M2（Major）: main との衝突が機械的に解けない（du6・du10・du12 と画像の挿入経路が噛み合わない）
- 根拠: `git merge-tree` で 9 ファイルが衝突する。main の `doc.rs` は du10 で、ハイパーリンク・フィールド・ブックマークを含む段落を
  項目ごとの経路（`Item`）で組み立て、そのとき計画全体が 1 段落ずつの経路を通る。du12 は本文の段落を入れたあとで TOC を位置（offset）指定で差し込む（main の doc.rs:369-382）。
  この PR は「全段落を入れたあと、`indexes[k]` の段落末に画像と runs を順に入れる」方式で、段落の位置は TOC の差し込み前に計算している。
  取り込みで TOC の後に画像を入れると、段落の位置がずれて画像が別の段落に入る。ハイパーリンクと画像が同じ段落にあると、inline の順序が保てないおそれがある。
  du6（`NewParagraph.list`）の段落は runs が空でも番号を持つので、画像だけの番号付き段落も確認が要る。
- 修正案: 画像を main の `Item` の流れ（項目ごとに順に入れる経路）に載せるか、TOC の差し込みより前に画像を入れる。
  次のテストを足す（batch と 1 段落ずつの両方で同じ出力になることも確かめる）: TOC の後の段落に画像、
  同じ段落に hyperlink と画像（順序）、番号付き段落に画像、読み込んだ base の上での画像。
  衝突の解き方はマージコミットのメッセージに書く。

### m1（Minor）: flipV が true になるケースがどこにも無い
- 根拠: JS のテストは `vertical: false` だけで、Rust の `image_is_written_in_order_…` は flipH だけ。
  Rust の `flip_vertical: false` 固定と、JS の `['vertical','flipV']`→`['vertical','flipH']` の変異がどちらも生き残る。
- 修正案: vertical だけを true にしたケースを JS（readback の xfrm が `{flipV: '1'}`）と Rust に足す。

### m2（Minor）: 拒否テストが base なしだけで、base が変わらないことを確かめていない（du-common）
- 根拠: `tests/plan.rs` の `refused_media` は `build_media(None, …)` だけを呼ぶ。du-common は拒否ごとに「バイトが返らない」と
  「base が変わらない」の両方を求める。プローブでは読み込んだ base でも正しく拒否したが、テストは無い。
- 修正案: `refused` と同じく、digest の合う空でない base でも各拒否を繰り返し、base のバイトが変わらないことを assert する。

### m3（Minor）: JS 側の 64 MiB 超の経路（`toMedia` が空を返し Rust が PlanTooLarge）にテストが無い
- 根拠: `MAX_MEDIA_TOTAL` の比較を倍にしても JS のテストは落ちない。
- 修正案: 合計が 64 MiB を超える 2 つの ImageRun で `Packer.toBuffer` が `PlanTooLarge`（`/media`）で拒否されることを JS で確かめる。

### m4（Minor）: altText なしの docPr の name が upstream と違う
- 根拠: upstream は `name = ""`（doc-properties.ts の既定値）、この PR は `Picture {id}`。ADR note では既知の差として書いてある。
  dg14 が入れば `name: Some("")` で upstream に合わせられる。
- 修正案: M1 と一緒にどちらにするか決め、note に書く。

### n1（nit）: `split_media` の 1 件ごとの上限検査は合計の検査と同値
- 根拠: 各 `len` は 1 以上なので、1 件が上限を超えれば合計も超える（変異が生き残る）。消してよい。

### n2（nit）: 回転の丸め（`Math.round`）を確かめるテストが無い
- 根拠: テストの 45.5° は 60000 倍で整数になる。round を trunc に変えても落ちない。端数の出る角度（例: 0.00001°）を 1 つ足すとよい。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 4 / nit 2）

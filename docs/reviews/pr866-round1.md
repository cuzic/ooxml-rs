# PR #866 レビュー（Opus, round 1）

対象: loop-m1u10 @ fde27bc18b9a6a73a73d819a30099a47ef39829c

## 結論（先に）
画像の扱いは堅い。寸法はヘッダを読むだけで全体はデコードしない。壊れた・切り詰めた・巨大な寸法の PNG/JPEG/GIF は、どれも panic せずに `UnsupportedImage` か `ValueOutOfRange` になる。
load したデッキと同じ画像を足しても SHA-256 の重複排除で media part は 1 つのままで、既存の slide・media のバイトも変わらない。
一方で、picture の `link`（と `body`）を Rust が検査せずに `Ok` で黙って捨てる。さらに、spec にある `hyperlink` を「m1u9 で扱う」として拒否しているが、m1u9 は「m1u10 の後に picture」と先送りしたまま、すでにマージ済みだ。このため picture の hyperlink はどの unit にも割り当てられていない。
converged: no（Major 2）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（問題なし）
- `cargo test -p ooxml-pptx-wasm -p ooxml-pptx --all-features` は全緑。JS の `pptxgenjs-model.test.mjs` は、esbuild を要する 1 件を除いてすべて通過（esbuild はスタブ。npm install はしていない）。
- 敵対的な画像（プローブ、コミットしない）:
  - PNG の IHDR が `0xFFFFFFFF`²: rect を指定すれば Ok（ヘッダだけ読む）。自動サイズは `ValueOutOfRange`。背景は Ok。
  - JPEG `FFD8FF` だけ、`FFE0 FFFF`、`FF` の連続、SOF の切り詰め: すべて `UnsupportedImage`（背景は `/slides/0/background/image/media`）。
  - GIF の切り詰め: `UnsupportedImage`。PNG の chunk 長が `0xFFFFFFFF`: `checked_add` で止まる。
- 重複排除:
  - 同じ media を 2 枚の picture と背景で共有すると、slide の image rel は 1 本、media part も 1 つ。
  - 参照されない media 項目は書かれない。
  - load したデッキに同じ PNG があるときは `ppt/media/image1.png` を再利用する。変わるのは registry 系の part（`[Content_Types].xml`、`presentation.xml(.rels)`、`docProps/app.xml`）だけで、既存の slide と media はバイト不変。
- Err ⇒ 出力なし・base 不変: `media_refusals` の `refuse()` で確認されている。JS では `loadMedia` の失敗が build より前に起き、model は変わらない。
- main の取り込み（`git show --remerge-diff fde27bc1`）: deck.rs の link 適用、e2e の `zipParts`、ADR の main 側の note はすべて残っている。弱めた assert は見当たらない。
- 同じファイルに触る open PR はない。

## Findings

### M1（Major）: picture の `link` と `body` を Rust が検査せず、`Ok` で黙って捨てる
- 根拠: `crates/ooxml-pptx-wasm/src/deck.rs:168` の `validate_picture` は、`absent` に `link` と `body` を含まない。`apply_picture`（:345）は `link` を書かない。一方で `resolve_targets`（:786）は picture でも link を解決して検査する。
  プローブで `picture()` に `"link":{"url":"https://example.com/"}` を足すと `build_with_media` は `Ok` を返し、slide XML に `hlinkClick` は無い。`"body":{"anchor":"ctr"}` も `Ok` で無視される。
  ADR-0037 の unit 10 note は「a picture carries no shape-only field」と書いており、§2 の「Rust が plan を検証する」にも反する。
- 修正案: M2 で picture の link を実装しない場合は、`validate_picture` の `absent` に `link` と `body`（`Body::default()` との比較）を足し、`InvalidPlan` で拒否するテストを付ける。実装する場合は `apply_picture` で `set_action` を呼ぶ。

### M2（Major）: spec の `hyperlink` が未実装のまま、どの unit にも割り当てられていない
- 根拠:
  - docs/tasks/m1u10.md の目的にある addImage のオプションには `hyperlink` が含まれる。ADR-0037 § Milestones の M1 でも addImage の「links」は範囲内。
  - PR は `hyperlink` を `UNSUPPORTED_OPTION` で拒否し、note に「(m1u9 for pictures)」と書く。しかし docs/tasks/m1u9.md:4 は「m1u10 の後なら picture」と先送りしており、m1u9（#808）はすでにマージ済みだ。m1u12 の task にも含まれていない。
  - 取り込んだ main には `Link`、`resolve_targets`、`ShapeMut::set_action`（`crates/ooxml-pptx/src/write/links.rs:466`、cNvPr を辿るので `p:pic` でも使える見込み）が揃っており、実装は小さい。
- 修正案: picture に `link` を通す（JS は addShape と同じ hyperlink 規則で記録し、Rust は `apply_picture` で `set_action(LinkEvent::Click, …)` を呼ぶ。e2e で `hlinkClick` を読み戻す）。見送る場合は、ADR の note を「(m1u9 for pictures)」から実在する担当 unit に直し、PR の Open questions に書く。

### m1（Minor）: wasm32 で media の長さの合計があふれると `split_at` で panic する
- 根拠: `deck.rs:655` の `sum()` は `usize` の和だ。wasm32 では、16 MiB の項目が 256 個で 2^32 になって 0 に回り込み（release ではラップ、debug では overflow panic）、空のバッファで :662 の `split_at(16 MiB)` が panic する。
  公開の JS API からは作れない（実バイトが 4 GiB 要る）。ただし wasm の `build` に直接 plan を渡せば起こせる。
- 修正案: `try_fold` と `checked_add` で和を取り、あふれたら `InvalidPlan` at `/media` にする。または各項目で `rest.split_at_checked` を使う。

### m2（Minor）: 拡張子と中身が違う `path`（PNG の中身を持つ `.jpg` など）は write が拒否されるが、上流との差として記録されておらず、エラーからどの画像か分からない
- 根拠:
  - kind は拡張子から決める。Rust は magic number と照合して `MediaKindMismatch` at `/media/0/kind` を返す（e2e の `fake.png`）。上流はそのまま書く。
  - ADR note の Known differences に記載が無い。
  - エラーの path は `/media/N` だけで、利用者がどの `addImage` かを辿れない。
- 修正案: Known differences に追記し、JS の `buildError` で `/media/N` を元の `path` またはデータ（`value`）に戻して付ける。

### m3（Minor）: 上流が受ける入力のうち、いくつかを note の記述より厳しく拒否している
- 根拠: JS プローブで次を確かめた。
  - `data:image/PNG;base64,…`: MIME を小文字化していないため `INVALID_VALUE`（`normalize.mjs:254`）。
  - MIME の無い `base64,…`: 上流は `preencoded.png` の拡張子から png として扱う。ours は `INVALID_VALUE`。
  - `h: null` / `false` / `NaN`: 上流は `|| 1` で 1 インチ。ours は `INVALID_VALUE`（:282）。note の「w/h 1 inch when falsy」と食い違う。
- 修正案: MIME は小文字化する。falsy の扱いは note に合わせるか、note を「undefined, 0, ''」に直す。MIME 無しの拒否は Known differences に書く。

### m4（Minor）: load したデッキに画像を足す経路にテストが無い
- 根拠: `tests/media.rs` も e2e も、base が `None` のケースだけを扱う。上のプローブ（load したデッキに同じ PNG を足すと media を再利用し、既存の part はバイト不変）は現状では通るが、回帰を防ぐテストが無い。
- 修正案: `media.rs` に「同じ画像を持つ base に picture と背景を足す」ケースを足し、media part が 1 つのままであることと、base の slide・media part がバイト不変であることを確かめる。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 4 / nit 0）

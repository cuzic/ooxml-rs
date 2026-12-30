# PR #866 レビュー（Opus, round 2）

対象: loop-m1u10 @ 476ed358cc76b0b9c102704a256ed4a7cb004586

## 結論（先に）
M1 と M2 は挙動で直っている。picture の hyperlink は shape と同じ `Link::check` / `spec` / `set_action` を通り、rel の重複・ぶら下がりは無い。load したデッキの既存 rel とも衝突しない。
m2 の「中身で種類を決める」は、plan の kind、part 名の拡張子、`Default` の content type を一致させている。m3 の falsy の扱いは上流の `||` と同じ。新しい Blocker/Major は無い。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`validate_picture` が空でない `body` を `InvalidPlan` にする（`/slides/0/objects/0/body`、Err ⇒ 出力なしは `refuse()` で確認）。`link` は検査したうえで書く。
- M2: 解消。JS は addShape と同じ `link()` で記録する。Rust は `apply_picture` で `set_action(Click)` を呼ぶ。URL・slide・tooltip、`UnsafeLinkScheme`、`LinkSlideNotFound` は media.rs と e2e で確認されている（e2e は python-pptx 側の読み戻しも見る）。
- m1: 解消（`try_fold(checked_add)`、単体テストあり）。
- m2: 解消。`sniffKind` で PNG/JPEG/GIF を判定し、それ以外は宣言した kind のまま Rust が `MediaKindMismatch` にする。エラーに `source` が付く。
- m3: 解消。`!value` は上流 gen-objects.ts:395-398,450-451 の `opt.w || 0` → `|| 1` と同じ。MIME 無しは png（上流 :470/:494 の `preencoded.png` 系）。`IMAGE/png` は上流の正規表現と同じく一致せず png に落ちる。
- m4: 解消（`media_added_to_a_loaded_deck`）。

## 確認したこと（プローブ。コミットしない）
- 1 枚の slide に、同じ PNG を使う picture を 5 枚置いた（url+tooltip、別の url、1 枚目と同じ url、slide 1、リンク無し）。image rel は rId2 の 1 本で 5 枚が共有する。hyperlink rel は rId3–rId5（同じ URL でも picture ごとに 1 本。上流も object ごとに rId を振る）、slide rel は rId6。どの `r:id` も rels にあり、余った rel は無い。`[Content_Types].xml` は `Default png` が 1 つ。
- 上のデッキを base として load し、新しい slide に slide リンクと url リンクを持つ picture を足した。新しい slide の rels は rId1–rId4 で、既存の media part を再利用する。slide1 の rels はバイト不変。
- `a.JPG` という path に PNG の中身を入れると、plan の kind は `png` になる（model テスト）。Rust は kind から part 名（`imageN.png`）と `Default Extension="png"` を作るので、拡張子・content type・rel の Target が一致する。
- `cargo test -p ooxml-pptx-wasm --all-features`（プローブを含む）は緑。`pptxgenjs-model.test.mjs` は esbuild をスタブにして 100 件通過。落ちたのは esbuild の bundle テスト 1 件だけで、変更とは関係ない。

## Findings
### n1（nit）: ADR note の「the kind is the MIME type or, for `path`, the extension」が、新しい「Kind from the bytes」と一見食い違う
- 根拠: `docs/adr/0037-pptxgenjs-compatible-api.md` の unit 10 note。宣言した kind は、中身が既知の種類でないときにしか使わない。
- 修正案: 「the declared kind is … ; the written kind comes from the bytes (below)」とする。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）

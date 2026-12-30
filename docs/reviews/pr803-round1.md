# PR #803 レビュー（Opus, round 1）

対象: loop-m1u5 @ a09ab2f19b82e4d84e7f9624b0b3a107aa0438a8

## 結論（先に）
挙動は正しい。JS の呼び出し順をランダムに 150 通り作り、上流 4.0.1（`src/pptxgen.ts:640-710`）の
セクションモデルに #680 の `Default Section` を足したものと、出力 zip のセクションごとの所属を比べたが、
差は 0 件だった（111 件の拒否を含む）。load したデッキの既存セクションとスライドの所属も壊れない。
ただし、この unit の主な出力である「どのスライドがどのセクションに入るか」を確かめるテストが無い。
適用時の境界計算を壊す変異は、Rust と JS のテストをすべて通ってしまう（M1）。converged: no。

## 前ラウンドの解消状況
（round 1 なので無し）

## 確かめたこと
- `cargo test -p ooxml-pptx-wasm --all-features`: 緑。`node --test packages/pptx/test/pptxgenjs-model.test.mjs`: 40/40。
  wasm を release でビルドし、python-pptx の入った venv を PATH に置いて回した `pptxgenjs-e2e.test.mjs`: 3/3。
- 呼び出し順のファズ（スクラッチのプローブ。コミットしていない）: `addSection`（`order` は 未指定/0/1/2/3/9、タイトルの重複と
  `Default-1`・`x&<"` を含む）と `addSlide`（`sectionTitle` あり/なし）を混ぜた 150 デッキを書き出した。
  セクション名・所属・`p:sldIdLst` との連結のどれも、上流モデルに先頭の `Default Section` を足したものと一致した。
- load: 空のデッキで `Default Section[0], A[1], "B & <c>\""[2,3], ""[], A[4]` を作り、それを base にして
  `section: null` のスライドを 1 枚足した。既存の 5 セクションの所属は変わらず、新しいスライドは最後のセクションに入る。
  base がある plan でセクションを含むものは `SectionsOnLoad` で拒否される。
- Err ⇒ 無変更: Rust の拒否はすべて適用前の検証で起きる。適用中の `add_section` の `Err`（`InvalidXmlChar`）も
  build 全体が `Err` になり、何も出力しない。JS の `addSection` と `addSlide` は、検査がすべて通ってから
  `sections` と `slides` を変える（Default-N の push も、受け付ける経路でしか起きない）。
- 変異（手書き）: `n < floor` の無効化、`None if joined` の無効化、`>=` を `>` に、floor を 0 に固定、の 4 つは
  `tests/sections.rs` で落ちた。JS の shift 条件 `>=` を `>` にする変異と、最後のセクションの判定を緩める変異は、
  model テストで落ちた。

## Findings

### M1（Major）: セクションごとの所属をどのテストも確かめておらず、境界計算を壊す変異が全テストを通る
- 根拠: `deck.rs` の適用ループで `boundary += plan.slides.iter()…count()` を `boundary += 0 * …` に変えても、
  `cargo test -p ooxml-pptx-wasm --test sections` は 3/3 で通る。このとき、最後のセクション以外はすべて空になり、
  スライドはすべて最後のセクションに入る。`tests/sections.rs` の `sectioned()` が返すのはセクション名だけで、
  連結の確認（`order == 0..n`）は所属がずれても成り立つ。e2e の `sections concatenate to the slide order` も、
  名前と連結しか見ていない。期待は `Default Section[0] Text[1] Default-1[2,3] Shapes[4]` だが、
  この変異では `Default Section[0] Text[] Default-1[] Shapes[1..4]` になり、それでも通るはず
  （コードを読んでの推論。wasm の再ビルドはしていない）。
  Codex の事前レビューが出した P2（"Assert per-section membership after serialization"）と同じ穴で、まだ塞がっていない。
- 修正案: `sectioned()` でセクションごとの `(name, slides)` を返して比べる。e2e でも
  `sections.map(s => s.slides.map(id => order.indexOf(id)))` を `[[0],[1],[2,3],[4]]` と比べる。
  所属で変異が落ちることを PR 本文に書く。

### m1（Minor）: `order < sections.length` の判定はいらない。最後の 1 つ前に入れるケースのテストも無い
- 根拠: 条件を `order < sections.length - 1` に変えても model テストは 40/40 で通る。この変異は、最後のセクションの
  直前に挿入したとき、最後のセクションのスライドを挿入したセクションに付け替えてしまう。
  一方、`order >= sections.length` なら `section.new >= order` に当てはまるスライドはもともと無いので、
  この判定を消しても挙動は変わらない。
- 修正案: 判定を消してループだけにする。`[A, B(slide)]` に `order: 1` で挿入し、スライドが `new: 2` になるテストを足す。

### m2（Minor、m1u13 への申し送り）: セクションのある base に `section: null` のスライドを足すと、黙って最後の既存セクションに入る
- 根拠: 上の load のプローブ。不変条件は保たれる。ただ §4b は、この場合「この session で作った Default-N が最後なら
  そこへ、そうでなければ新しい Default-N へ」入れると決めている。この PR では、`null` は空のデッキでは
  「どのセクションにも入らない」意味だが、load では別の意味になる。今は JS が base を作らないので、到達できない。
- 修正案: この PR で直す必要はない。m1u13 のタスク仕様に、base にセクションがあるときの `section: null` の扱い
  （拒否するか、Default-N を plan に明示させるか）を入れる。

### n1（nit）: PR のコミットが `wip(m1u5): keep the earlier attempts' changes…` の 1 つだけ
- 内容を表すメッセージがあると、マージ後の履歴が読みやすい（merge で追従する規則なので、書き換えはしない）。

## main との衝突の解き方で気をつけること
- `build` は main で `build(base, text, compressed: Option<bool>)` になった。`tests/sections.rs` の `build(None, …)` と
  `build(Some(..), …)` には、すべて第 3 引数 `None` を足す。`slide_size` の `.as_ref()` 化は、main の行に合わせて入れ直す。
- `plan.rs` の `check_json` の配列名は、main の `"tabStops"` とこの PR の `"sections"` の両方を残す。
  `Plan` と `Slide` のフィールドも、main で増えたものと合わせる。
- `index.mjs`: main の `const plan = { version: 1, base: null, created, presentation, slides }` に
  `sections: sections.map(({ title }) => ({ title }))` を足す。`addSlide` は、main で増えた引数の扱いと
  `section: sectionOf(...)` を両方入れる。`sectionOf` の呼び出しは、ほかの検査がすべて通った後にする
  （Default-N の push より後に throw が起きないように）。
- contracts: main の `'pres.write': ['outputType', 'compression']` を残し、`'pres.addSection'` と
  `'pres.addSlide': ['sectionTitle']` を入れる。
- model テスト: main の `['pres', ['addSection', 'defineSlideMaster']]` からは `addSection` を外す。
  `['masterName', 'sectionTitle']` のループは、この PR の書き方（`sectionTitle` は `NOT_FOUND`）にする。
  schema オブジェクトと `expected()` は、両方のフィールドを合わせる。
- `pptxgenjs-readback.py`: main は `args = sys.argv[1:]`（`--deps-dir` を取り除いた後の引数）と、
  `target/pptx-oracle` への re-exec を使っている。`--sections` の判定は `sys.argv[2]` ではなく `args` で行い、
  `from pptx import …` より前に置く（python-pptx が無くても動くようにする）。
- ADR-0037 の post-acceptance note: main の unit 7 と unit 4 の後ろに unit 5 を足す（どちらも消さない）。
- 同じファイルに触る open PR（#804 m1u6、#808 m1u8、#809 m1u9、#811 m1u17、#813 m1u16）がある。
  マージは 1 本ずつにし、毎回 main を取り込み直す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）

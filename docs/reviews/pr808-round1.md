# PR #808 レビュー（Opus, round 1）

対象: loop-m1u9 @ 7626b955522bf4a8e0f6141dfc11969c13d4066c

## 結論（先に）
Blocker と Major は見つからなかった。converged: yes。run と shape のリンクは rels・`a:hlinkClick`・`ppaction://hlinksldjump` を正しく書き、
範囲外のスライド（0・負・最終枚数超・読み込んだデッキ込みの数え方）は `LinkSlideNotFound` で拒否される。URL と tooltip のエスケープと
危険なスキームの拒否は ooxml-pptx の既存の検査に乗っている。Minor 3 件は follow-up でよい。
この PR は main と衝突している。衝突を解くときの注意を末尾にまとめた（とくに `tests/plan.rs` は自動マージが通るがコンパイルが通らない）。

## 前ラウンドの解消状況
round 1 なので無し。

## 確かめたこと（プローブ。コミットしていない）
- エスケープ: shape の tooltip `a&b"<c>` は `tooltip="a&amp;b&quot;&lt;c>"`、URL `https://e.com/?a=1&b=2` は rels で
  `Target="https://e.com/?a=1&amp;b=2" TargetMode="External"`。rId は `rId2`/`rId3` と重複しない。
- 拒否: `javascript:`・`JAVASCRIPT:`・前置空白つき `javascript:`・`vbscript:`・`data:` は `UnsafeLinkScheme`。`"` 入り、タブ入り、
  `%6A…`、UNC、空文字は `InvalidLinkUrl`。NUL と tooltip の `\u{1}`/`\u{fffe}` は `InvalidXmlChar`（パスは `…/link/url`、`…/link/tooltip`）。
  `file:`・`mailto:`・`ms-settings:` は通る（ooxml-pptx の既存方針どおり。この PR の範囲外）。
- 読み込んだデッキ: リンクは新しいスライドにしか書かず、既存スライドの rels は触らない。`slide` は既存枚数込みの 1 始まり位置で、
  前方参照（後で作るスライドへのリンク）も解決する。`build` は全体で 1 つの `Result` なので Err のとき出力は無く、base は不変。
- 空テキストのリンク付き run は `<a:r>…<a:hlinkClick/>…<a:t/></a:r>` になり、範囲外ならちゃんと拒否される。
- run リンクの `ahyp:hlinkClr val="tx"` を常に書く件: upstream は配列テキストの各要素に `cleanOpts` で色を必ず入れる
  （`src/gen-objects.ts:1013,1108`、既定 `000000`）ので、プレースホルダ以外では upstream も常に書く。JS 側にプレースホルダ経路が
  まだ無いので現状は一致している（下の n1）。
- 手書きの変異: `total` から既存枚数を外す → `link_slide_on_loaded_deck` が落ちる。run リンクの `text_color` を false に → `links` が落ちる。
- 実行: `cargo test -p ooxml-pptx-wasm` 29 件緑、clippy 緑、`node --test pptxgenjs-model.test.mjs` 39 件緑。
  e2e は wasm を手元でビルドして実行し、hyperlink のテストが通ることを確認（python-pptx が無いので既存の 1 件は skip）。
  この PR は衝突で CI が走っていない。

## Findings

### m1（Minor）: e2e が GitHub Actions 以外では wasm が無いと 3 件とも黙って skip する
- 根拠: `packages/pptx/test/pptxgenjs-e2e.test.mjs:17-49`。`GITHUB_ACTIONS` が無く wasm が未ビルドだと既存のテストも含めて skip で成功終了する
  （手元で `node --test` すると `skipped 3`）。CI では skip しないので CI の判定は変わらない。さらに main は同じファイルに
  python-pptx を scratch に入れる独自の仕組み（`pythonArgs()`）を入れており、この skip ブロックと二重になる。
- 修正案: main の取り込みで main の仕組みに寄せ、この PR 独自の skip ブロックは消す（wasm の有無で skip するなら明示の opt-in 環境変数にする）。

### m2（Minor）: ADR note の「Rust checks every link before applying anything」が実装より強い
- 根拠: `docs/adr/0037-pptxgenjs-compatible-api.md` の M1 unit 9。事前検査は url/slide の排他と slide の範囲だけで、URL と tooltip の
  検査はスライドを作った後の `set_link`/`set_action` で行う。`build` は全体で失敗するので挙動の問題は無い。
- 修正案: 「slide の範囲と url/slide の排他は適用前、URL と tooltip は書き込み時（どちらも出力は無し）」と書き直す。

### m3（Minor）: readback の `--links` がスライドの part 名を文字列順に並べる
- 根拠: `packages/pptx/test/pptxgenjs-readback.py` の `sorted(n for n in archive.namelist() …)`。`slide10.xml` が `slide2.xml` より前に来る。
  今のテストは 2 枚なので影響なし。
- 修正案: 数字でソートするか、`ppt/presentation.xml` の `p:sldIdLst` の順に読む。

### n1（nit）: Rust の run リンクは plan の run に色が無くても `hlinkClr val="tx"` を書く
- 根拠: `crates/ooxml-pptx-wasm/src/deck.rs` の `link.spec(targets, &p, true)`。upstream は色が無い run（プレースホルダ内）では書かない
  （`src/gen-xml.ts:1014-1020,1292`）。JS は今は全 run に色を入れるので差は出ない。
- 修正案: プレースホルダのテキストを JS で扱う unit で `text_color: run.color.is_some()` にするか、ADR の既知の差に書く。

## main との衝突を解くときの注意
- `crates/ooxml-pptx-wasm/tests/plan.rs` は **自動マージが通るがコンパイルが通らない**。main で `build` に第 3 引数
  `compressed: Option<bool>` が付いたので、この PR の新しいテスト（`links`・`link_slide_on_loaded_deck`・`link_on_placeholder`）の
  `build(…)` 呼び出しに `, None` を足す。
- `deck.rs`: `validate` は main の `let p = format!("{path}/paragraphs/{i}")` に合わせて run の `link.check` を入れる。`build` は
  この PR の 3 段（全スライド作成 → `resolve_targets` → notes と objects の適用、`index = info.slide_count + i`）を保ったまま、
  main の `ThemeOnLoad`・`rtl`・theme fonts・早期 return の条件 `plan.presentation.rtl.is_none()`・`compressed` による `to_bytes` 分岐を残す。
  `apply` の段落ループは main の段落書式（spacing・tabStops・bullet・marL・indent）の後に run の `set_link` を置く。
- `normalize.mjs`: main の `adoptParagraph` と配列テキストの bullet 処理を残し、`if (line || run.link !== undefined)` の条件だけを足す。
- `pptxgenjs-option-contracts.mjs`: main の `paragraph` を残したまま `frame` と `runOptions` に `'hyperlink'`、`hyperlink` の契約を足す。
  `#809`（loop-m1u8）も `slide.addShape` の契約と model テストの UNSUPPORTED 一覧を触るので、後に入る方で `hyperlink` が一覧に戻らないよう見る。
- `pptxgenjs-model.test.mjs`: main の schema（`run` と `shape` の許可キー）に `link` を足し忘れると `verify` が落ちる。
- `pptxgenjs-readback.py`: main 側の変更と `--links` の早期分岐を両方残す。
- ADR-0037: post-acceptance note は main の unit の後ろに unit 9 を置く（文言は m2 を反映）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）

# PR #571 レビュー（Opus, round 2）

対象: impl/pptx-template-t5 @ 78d015cfed85af1e4adb377744d5cc2a27eb8973

## 結論（先に）
round 1 以降の差分（1a09a91d..78d015cf、マージ無し）を見た。M1・m1・n1 と PR コメントの pp1 はすべて直っている。
fixture の変更は `core.xml` の 2 つの値と、追加した 2 run の `a:rPr` だけで、PowerPoint が分けた run はそのまま残っている。
新しい Blocker と Major は無い。
converged: yes。

## 前ラウンドの解消状況
- M1: 直った。`docProps/core.xml` の `dc:creator` と `cp:lastModifiedBy` は `ooxml-rs`。round 1 の fixture と比べると、`core.xml` で違うのはこの 2 つの値だけ。元の名前を、fixture の全 part（サムネイルを含む。UTF-8 と UTF-16LE）、HEAD のリポジトリ全体（大文字と小文字を区別しない `git grep`）、この範囲のコミットメッセージ、PR のタイトル・本文・コメントで探し、どこにも見つからなかった。個人名は残っていない。差分に絶対パスも無い。新しいテスト `powerpoint_probe_uses_generic_creator_metadata` は、2 つのプロパティがそれぞれ 1 つだけあり、値が `ooxml-rs` であることを確かめる。
- m1: 直った。CHECKLIST の見出しに「templates (ADR-0028 T5)」と「Google Slides」が入り、案内文に Google スライドへのインポートが加わった。
- n1: 直った。スライド 2 の行に「鈴木の後に全角空白」と書かれた。
- pp1: 直った。slide2 で追加した `{{.}}` と `{{/bullets}}` の run は、どちらも `lang="en-US" altLang="ja-JP"`。README と ADR の §4 と「PowerPoint check」の節も更新された。

## 確認したこと
- **fixture の最小性**: round 1 の blob（6508c98）と HEAD の blob を part ごとに比べた。part の並び順は同じ。違うのは `ppt/slides/slide2.xml` と `docProps/core.xml` だけ。slide2 の違いは、追加した 2 つの `<a:rPr lang="en-US"/>` が `<a:rPr lang="en-US" altLang="ja-JP"/>` に変わったことだけ。`{{#`/`bull`/`ets`/`}}` などの、PowerPoint が分けた run はバイト単位で同じ。ノート、サムネイル、`app.xml` は変わっていない（`Company` は空、`TitlesOfParts` にはタグ文字列だけ）。
- **テスト**: 既存のアサーションは削られていない。追加されたのは、テンプレートの 2 run の proofing 属性（`en-US`/`ja-JP`、`dirty` 無し）、記入した `調査`/`検証` の段落が `lang="en-US" altLang="ja-JP"` の 1 run になること、`core.xml` のメタデータの 3 つ。`cargo test -p ooxml-pptx --all-features --test template` は 60 件が通った。変異として round 1 の fixture に戻すと、`powerpoint_probe_renders_proofing_split_tags` と `powerpoint_probe_uses_generic_creator_metadata` の 2 件が落ちた。
- **ADR の記述**: §4 では、値はタグが始まる run の `lang`/`altLang` を受け取り、それが PowerPoint の東アジア文字のフォント選択に効くことがある、と書いている。「PowerPoint check」の節では、`lang="en-US"` で `altLang` の無い run から入った日本語の値は、隣の固定テキストと違う東アジアフォントで表示され、`altLang="ja-JP"` を付けると揃う、と書いている。PowerPoint で観察した結果と合っている。v1 の既知の制限と回避策（日本語環境でテンプレートを作る、またはタグが始まる run に `altLang="ja-JP"` を付ける）も書かれている。
- **作者情報**: この範囲の 2 コミットの作者は GitHub の noreply アドレス。トレーラーは `Co-Authored-By: Codex`。

## Findings
新しい Blocker・Major・Minor は無い。

### i1（参考）: 元の blob はブランチの履歴に残る
- 根拠: 実名の入った fixture の blob は、このブランチの過去のコミット（6508c98 など）に残っている。merge commit でマージすると main の履歴にも入る。
- 修正案: 無し。マージの方法（squash にするかどうか）は owner が決める。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

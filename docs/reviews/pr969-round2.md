# PR #969 レビュー（Opus, round 2）

対象: fix/docxjs-m1-harness @ 011f08390b5e441e3dc95cd2489e4b27ad3077a3

## 結論（先に）
M1 は直った。`replace_run_with_page_field` は、`w:rPr` と `w:t` 以外の子を持つアンカー run を `RunNotTextOnly` で拒否する。
試した拒否はすべて出力がバイト単位で同じで、受け付ける形で内容が黙って消えるものは見つからなかった。
m1〜m3 も直り、`SEQ_FIELD_SHAPE` の正規化は SEQ の命令だけに効く（変異で確認）。新しい指摘は安全側の過剰拒否 1 件と nit だけ。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。`insert_field.rs` の ReplaceAnchor の分岐が、アンカーの子要素を調べてから消す。7 件の拒否テストがあり、どれもバイト単位で同じことを確かめている。
  変異（`w:tab` を許す）はテストで落ちる。
- m1: 解消。ADR-0015 に post-acceptance note が入った。API、§7「Cached result」の例外（結果 run もキャッシュも書かない）、
  再計算しない読み手では空になること（python-docx の例つき）、`w:dirty` を付けないこと、拒否の一覧が書いてある。
  拒否の書き方が 1 か所不正確（n1）。
- m2: 解消。du2 の Known differences は、残る差（後ろに文字列が無い break だけが run の `rPr` を持たない）だけを書く。
- m3: 解消。`style` を持つ空の run が差として残るテストが入った。
- n1（round 1、幅 `nil` のサイズ）: 残っている。この PR より前からの差なので follow-up でよい。

## Findings

### m1（Minor）: `w:lastRenderedPageBreak` を持つアンカーも拒否する（安全側の過剰拒否）
- 根拠: プローブ `<w:r><w:t>a</w:t><w:lastRenderedPageBreak/></w:r>` は `Err(RunNotTextOnly { child: "w:lastRenderedPageBreak" })` を返し、出力はバイト単位で同じ。
  これは Word が保存時に付けるレイアウトのキャッシュで、消しても表示は変わらない。Word で保存した文書の run にはよく付いている。
  wasm の `write_pages` は自分で作ったアンカーだけを渡すので、影響を受けるのは公開 API を直接使う呼び出し側だけ。
- 修正案: 必要になったら `w:lastRenderedPageBreak` を許す子に加える（follow-up でよい）。

### n1（nit）: ADR-0015 の note の「a paragraph inside a field: `InsideField`」
- 実際の条件は、挿入位置（アンカーの直後）がフィールドの中にあること。プローブでは、同じ段落の PAGE フィールドの結果の run（`3`）をアンカーにすると `InsideField` になる。
  「the anchor run is inside a field (its instruction or result)」のように直すとよい。

### n2（nit）: 受け付けたアンカー run の、要素でない子（XML コメント、処理命令）は黙って消える
- `run.raw().elements()` は要素だけを見るので、`<w:r><!-- c --><w:t>a</w:t></w:r>` や `<?pi?>` を含む run は `Ok` になり、コメントも一緒に消える。
  どちらも文書の内容ではなく、アンカーの文字列を捨てるのと同じ扱いなので実害は無い。rustdoc か note に一言あればよい。

### n3（nit）: `SEQ_FIELD_SHAPE` は ours の dump が変わったときだけ `applied` に載る
- `compare` は `joinSeqFields` を両方の dump に掛けるが、`applied` に足すのは `seqOurs.changed` のときだけ。
  upstream の dump だけが結合された場合（upstream が run を分けて書き、ours が 1 run の場合）は、正規化が効いても記録されない。
  同じフィールドなので判定は正しく、表示だけの問題。`seqUp.changed || seqOurs.changed` にすればよい。

## 確認したこと（問題なし）
- **M1 を壊しにいったプローブ**（クレート内の使い捨てテスト、コミットしない）。拒否はすべてバイト単位で同じ:
  - `mc:AlternateContent` を含む run → `RunNotTextOnly`。`w:lastRenderedPageBreak` → `RunNotTextOnly`（m1）。
  - `w:hyperlink`・`w:sdt`・`w:smartTag`・`w:fldSimple` の中の run → `UnsupportedContext`。`w:ins`・`w:del` の中の run → `InsideRevision`。
  - `rPr` に `w:rPrChange` がある run → `InsideRevision`（`rPr` を 4 run に写して `w:id` が重複することは起きない）。
  - 既存の PAGE フィールドの結果の run → `InsideField`。REF フィールドがある文書 → `StaleFieldRisk`。
  - 受け付ける形: `w:proofErr` に挟まれた run（`proofErr` は段落の子なので残る）、`xml:space` 付きの `w:t`、空の `<w:r/>`、
    `w:t` が複数、`rStyle` と `b` を持つ `rPr`（4 run すべてに写る）。どれも消えるのはアンカーの文字列だけ。フィールドの `end` の後ろの run をアンカーにしても正しい。
- **`SEQ_FIELD_SHAPE`**: 結合するのは、`begin` だけの run、`SEQ ` で始まる命令だけの run、`separate` だけの run、`end` だけの run が
  同じ `eff`・`props`・`style` で並ぶときに限る。引用符を外すのも `SEQ "X"` の形だけ。PAGE・REF などのフィールドの run の分け方と引用符、run の書式は比べたまま残る。
  変異 4 件（どの命令でも結合する、書式の一致を見ない、どのフィールドでも引用符を外す、`applied` に載せない）はどれも harness テストで落ちる。
  ours の識別子は ADR-0015 D3e で空白を含まないので、引用符を外しても別の命令と同じになることは無い。
- **スコア**: `docs/compat/docxjs-scoreboard.md` は M1 41/43（fail 0、refused 2）、全体 44/182 で、PR 本文・ADR-0038 の note と一致する。
  `fields__sequential-captions` は「known difference applied: SEQ_FIELD_SHAPE」で pass。CI の harness ジョブ（`ci.sh` が `scoreboard.mjs --check` を実行）は pass。
- **PR 本文**: 「M1 is not complete」と書いてあり、「M1 complete」とは書いていない。
- **テスト**: `cargo test -p ooxml-docx --all-features -- --test-threads=2`（systemd-run 6G）は失敗 0。
  `bash packages/docx/build.sh` の後、`harness.test.mjs` は 15/15 が通った。`node --test packages/docx/test/*.test.mjs` は手元では python-docx が無いため
  read-back の 27 件が `ModuleNotFoundError` で落ち、残り 100 件は通った。CI の「DOCX package tests」は pass。
- **CI**: `gh pr checks 969` は Rust 1.99 の test/clippy/codegen、docx の read-back、harness、package tests、Python binding（ubuntu）が pass。
  libreoffice と Python binding（windows）はレビュー時点で pending。
- **main と他の PR**: `git merge-tree origin/main HEAD` は衝突しない。#978（du13）とは、round 1 と同じく ADR-0038 の末尾の note だけが衝突する（両方とも追記）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 3）

# PR #936 レビュー（Opus, round 2）

対象: core/docx-batch-numbering @ 608e31f8c74d6b41a69f0c6b5552faedfd7e2beb

## 結論（先に）
M1・M2・m1 は挙動で直っている。M1 のフラグは 1 段落ずつの経路（`append_paragraph` + `apply_list`）と
Ok/Err が一致し、バッチだけが拒否して 1 段落ずつなら通る入力は、試した範囲では無かった。list の無い item は拒否されない（回帰なし）。
新しい Blocker/Major は無い。converged: yes。ただし PR は main と衝突しており（`docs/adr/0011-docx-phase2-structure.md` のみ）、
CI が 1 本も走っていない。マージ前に main の取り込みと CI 全緑が要る。

## 前ラウンドの解消状況
- M1: 解消。末尾で開いた `customXmlInsRange` / `moveToRange` / `moveFromRange`（段落内・表のセル内で開いたものも含む）で、
  バッチは `InsideRevision { Direct }` を `BatchStep::List` と item index で返し、出力は無変更。1 段落ずつの経路も同じ `Err`。
- M2: 解消。`insert_paragraph_with`・`add_footnote_blocks`・`add_endnote_blocks` が `InvalidValue { what: "list" }` を返す。
  テストは `refused()` を通すので、拒否時の byte-identical も確かめている。
- m1: 解消。numbering part 名はバッチで 1 回だけ求める（`num_part`）。
- m2: マージ後の follow-up のまま（#931・#913・#911 に `list: None` を足す）。

## M1 のフラグについて
- プローブ（コミットしない）: 10 種の本文で、バッチ・1 段落ずつ・list 無しのバッチを比べた。
  - 閉じた range、`bookmarkStart` や `commentRangeStart` が開いたまま: 3 経路とも `Ok`。バッチと 1 段落ずつの出力はバイト単位で一致した。
  - range が開いたまま（id の合わない `RangeEnd` が後ろにある場合や、末尾の `w:sectPr` の前で開いた場合も含む）:
    list 付きはどちらの経路も `InsideRevision`。list 無しのバッチは `Ok`（回帰なし）。
  - 「apply_list より少し広い」という説明に当たる入力は、到達できるものの中に見つからなかった。フラグは `walk` が新しい段落を数えるときと
    同じ `revision_ranges` 集合の終端値なので、末尾に置く段落の `in_revision_range` と一致する。
    違いが出るのは `w:sectPr` の後ろにマーカーがある本文（スキーマ違反）だけで、そこでもどちらも `Err`（下の n1）。テストの追加は不要。
- 古い値: `in_revision_range_at_end` は `walk` が毎回計算し、`stories[i].index` は `body::index` / `index_root` で丸ごと
  置き換わる（`document.rs` の 4 か所）。部分更新の経路は無い。list 無しのバッチの後に list 付きのバッチを呼んでも正しく拒否した。

## Findings

### n1（nit）: `<w:p/><w:sectPr/><w:customXmlInsRangeStart/>`（スキーマ違反）で、拒否の種類が経路により違う
- 根拠: バッチは `InsideRevision`（`List`）、1 段落ずつと list 無しのバッチは `UnresolvedSibling`（書き込み段階）。どちらも `Err` で無変更。
- 修正案: 不要。ADR note の「apply_list の position check」という説明のままでよい。

## 確認したこと
- `cargo test -p ooxml-docx -p ooxml-docx-wasm --all-features` と clippy（`-D warnings`）が手元で通った。
- `git merge-tree` で main と取り込むと、衝突は ADR-0011 の note の文章だけ。main 側の wasm `plan.rs` / `doc.rs` の変更に
  `NewParagraph` リテラルは無い。
- `gh pr checks 936`: no checks reported（mergeable: CONFLICTING のため CI が走らない）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 1）。マージは main の取り込みと CI 全緑の後。

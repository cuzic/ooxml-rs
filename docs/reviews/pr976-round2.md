# PR #976 レビュー（Opus, round 2）

対象: test/pptxgenjs-harness-gaps @ 61f4356c

## 結論（先に）
round 1 の M1、m1、n1 は、挙動で直ったことを確かめた。n2 は Issue #977 に回された。
結合の属性は `a:tc` から dump される。demo_table の実際の出力（rowSpan 15 件、vMerge 23 件を含む）から属性を 1 種類ずつ消すと、どれも差として出る。
`when` は、それを持つ規則にしか効かない。新しい Blocker と Major は無い。
converged: yes。

## 前ラウンドの解消状況
- M1: 解消した。
  - `cell_of` は `gridSpan`/`rowSpan`/`hMerge`/`vMerge` を `tc` から読む。
  - `dropEmptyTextBody` は、両側が隠れセルのセルだけに効く。
  - プローブとして、ours の demo_table から属性を 1 種類ずつ消した。main と比べて増えた差は次のとおり。
    - `gridSpan` を消すと gridSpan の差が 11 件。
    - `rowSpan` を消すと rowSpan の差が 15 件。
    - `hMerge` を消すと hMerge、bodyPr、paragraphs の差が 18 件ずつ。
    - `vMerge` を消すと vMerge、bodyPr、paragraphs の差が 23 件ずつ。
  - 上流と ours の間に、結合の欄の差は無い。上流が rowspan と colspan の隠れセルに付ける `gridSpan` も、ours と一致している。
  - 追加の dump 試験は `ci.sh` で `PYTHON` 付きで回るので、CI でスキップされない。
- m1: 解消した。ADR-0012 の note に、結合範囲では origin にだけ書くことと、`set_cell_edge` との違いが足された。
- n1: 解消した。`style` が dump され、`shape-line-solid-dash` に `when: {style: false, placeholder: null}` が付いた。p:style がある場合、placeholder の場合、`style` の欄が無い場合（sp 以外）は fail になる。単体テストと、dump を通す試験の両方で確かめられている。
- n2: 対応せず、Issue #977（OPEN）に回された。範囲外なので、これでよい。
- n3: 対応は要らない（マージの順番の注意）。

## 確かめたこと
- `when`:
  - `holds` は `when` の無い規則には常に真なので、既存の規則は弱まらない。
  - `when` のある規則は、条件が偽のときに `continue` するだけで、差を消すことはない。
  - shape の文脈は `slides.*.shapes.*` ごとに付け直される。文脈が無い場合（shape の外）は規則が効かず、fail 側に倒れる。
- 手元で回したもの: wasm の再ビルド、`harness.test.mjs` 7/7（`PYTHON` 付き）、`scoreboard.mjs --check`（M1 10/10、all 10/81）。
- Rust は round 1 から変わっていない（`crates/` の差分は無い）。

## Findings
無し。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

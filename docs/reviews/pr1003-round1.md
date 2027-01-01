# PR #1003 review round 1（Claude Opus）

対象: ci/pptx-browser

## 結論（先に）
ci.yml への変更は、`pptx-browser` ジョブの追加だけで、既存のジョブには触れていない。
発火条件（push か pptx-package の変更）は既存の pptx のジョブと同じ。
Node 24 と ubuntu-24.04 を使うのも、xlsx-browser と同じ理由（Playwright のインストーラ）による。
native ESM が `./template` の JS を読まないことの検査は、要求の文言どおりで、作者は検査を外す変異で落ちることを確かめている。
CI のこのジョブは 2m13s で通った。

converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）。

## メモ
- `dcterms:created` をブラウザでは確かめていない。基準 11 の created の一致は、Node のテストが確かめているので十分。
- ci.yml は docx のラインも触る。マージ前に main との衝突を merge-tree で確かめる。

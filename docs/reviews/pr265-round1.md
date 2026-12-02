# PR #265 レビュー（Opus, round 1）

対象: fix/xlsx-ej-style-self-strip @ 8acd9f8b

## 結論（先に）
converged: yes。差分は回帰テストだけ（fixed.rs、fixtures.rs、poi.txt の seed 1 行。計 99 行の追加）で、製品のコードは変わっていない。
J2h-1 として報告された食い違いは、J1g（#257、98b8df0e）が直した「style の seed が自分自身のセルを strip する」バグだった。#263 の seed は J1g より前の main から作ったブランチで見つかったもので、今の main では再現しない。

## 確認したこと
- 差分の範囲: `git diff --stat origin/main...HEAD` は tests と proptest-regressions だけ。
- 作者の報告: J1g の修正を手で戻すと、fixed_51 と fixed_52 の 2 件がどちらも落ちる。`OOXML_J0_CASES=2000` の oracle1 と poi は、どちらも通っている。
- ADR との整合: ADR-0024 §7.1 R3、C3a の契約の修正、J1g の note はいずれも、style の seed は依存先を strip するが自分のセルは strip しない、としている。誤っていたのは Journal の側で、J1g で直っている。
- `write_cells` の重複は無関係だった。`DuplicateCellWrite` で両側とも拒否する。

## Findings
なし。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 0）

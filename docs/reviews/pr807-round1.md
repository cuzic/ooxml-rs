# PR #807 レビュー（Opus, round 1）

対象: impl/opx-c1b @ b9604f6fb017ad53616a9c0a1e36f79b6ab7b876

## 結論（先に）
引継書の C1b 8 項目（data_only の数式書き込み拒否、#766 r2 m5/m6/m7/n2、c16 エントリ削除、hidden の active 書き戻しの省略、c21 Font の配線）はすべて入っている。
新しい拒否はどれも書き込みの前に判定し、無変更のテストがある。converged: yes。Minor 2 件は follow-up でよい。

## 前ラウンドの解消状況
- #766 r2 m5: c39 が `InvalidInputError` を固定（known-differences の expect も更新）。解消。
- #766 r2 m6: c40（`poi/57523.xlsx`、2 シートのうち 1 枚だけ編集）で locality が 1 part を比べる。`sheet_parts` の変異で c40 が落ちる（作者報告）。解消。
- #766 r2 m7: `expect` の無いエントリは読み込み時に `sys.exit`。`fnmatch` 経路は削除。解消。
- #766 r2 n2: 全件実行時に未使用の expect path を警告。解消。
- #781 r1 m1: `_write_active` が `InvalidSetting` だけを飲み込む。native の `set_active_sheet`（sheet_ops/mod.rs:1520）が `InvalidSetting` を返すのは非表示シートの場合だけ（AC は `UnresolvedSibling`、共有ブックは `SharedWorkbook`）なので、ほかの拒否は隠れない。ADR note と §10 の行も直っている。解消。

## Findings
### m1（Minor）: dump.py の `scheme is None` の絞り込みが、c40 で見つかった列スタイルの差を隠す
- 根拠: 作者の報告では、絞り込みがないと c40 で「compat は新しいセルに列のフォントを付け、upstream は既定のフォントを付ける」差が出る。いまはスキーム付きのフォントを dump しないので、この差は harness に現れず、§10 にも known-differences にも記録されていない。挙動は安全側（データは失われない）だが、表が実態を表さない。
- 修正案: 差の原因を確かめ、§10 の行と known-differences のエントリにするか、dump の絞り込みを「スクリプトが書いたセル」に限る形にする（C2 スタイルの PR で扱ってよい）。

### m2（Minor）: `Font(bold=False)` などの明示的な False を拒否する
- 根拠: upstream は `<b val="0"/>` を書き、native は要素を書かないので拒否は安全側。ただし表示上はどちらも太字でなく、スクリプトでよく使う書き方なので、互換の範囲を不必要に狭める。
- 修正案: owner の判断事項にはせず、C2 で「False は要素なしと同等」として受け、差を §10 に 1 行足すかを決める（現状維持でもよい）。

### n1（nit）: `Font(sz="11")` のような文字列のサイズは、upstream では float に変換されるが、ここでは native の型エラーになる。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

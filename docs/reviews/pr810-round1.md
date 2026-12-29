# PR #810 レビュー（Opus, round 1）

対象: impl/opx-c2 @ bc3ab17b1d3633eadd31fc4106551e1d8968d8d4

## 結論（先に）
`PatternFill`/`Border`/`Side`/`Alignment` は値を検証してから native の `set_fill`/`set_border`/`set_alignment` を呼び、表せないフィールドは書き込み前に拒否する（`_native_fields` を native 呼び出しより先に評価、byte-identical のテストあり）。
#807 r1 の m1（dump の絞り込みで隠れていた列スタイルの差）は、絞り込みを外して known-differences に記録する形で解消した。converged: yes。

## 前ラウンド（#807 r1）の解消状況
- m1: dump.py の `scheme is None` を外し、全 style group を dump。c40 の差（列の style を新しいセルに付ける）は known-differences に記録。解消（ただし下の m1）。
- m2: `Font(bold=False)` は拒否のまま、Open question に記載。owner 判断ではなく線の判断として現状維持でよい。
- n1: `Font(sz="11")` は `float()` で変換。解消。

## Findings
### m1（Minor）: 新しい known difference 4 件に ADR-0039 §10 の行がない
- 根拠: c40（列 style の継承）、c41/c44（solid fill の `bgColor indexed=64`）、c42/c44（色なしの Side に `color auto=1`、`Border()` で style 0 のまま）は toml にだけあり、§10 の表にない。§10 は利用者向けの差の一覧なので、表とハーネスがずれる。
- 修正案: §10 に 3 行（列 style、fill/border の既定色の書き方、空の Border）を足す。

### n1（nit）: `Alignment(indent=1.5)` / `textRotation=45.5` は `int()` で黙って切り捨てる
- upstream は float として書く。整数でない値は `ValueError` か拒否にする方が §6 に沿う。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

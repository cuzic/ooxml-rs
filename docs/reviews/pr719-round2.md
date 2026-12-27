# PR #719 review round 2

対象: loop-g1b @ 5d11a89e

- M1: `foreignObject` と `script` を局所名で拒否し、`src` は `href` と同じ `data:` 判定にした。拒否テストは svg_tests.rs にあり、byte-identical を確かめている。解消。
- M2: `find_media` は、要求した content type と（ASCII の大文字小文字を無視して）一致する part だけを再利用する。SVG を `image/png` として持つデッキのテストもある。解消。ADR-0012 の記述も合わせて直っている。

新しい Blocker/Major は無い。

## 判定

converged: yes

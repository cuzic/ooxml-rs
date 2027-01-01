# PR #924 review round 1

対象 head: 9d3dbd2f

## 結論

Blocker 0、Major 0。収束とする。

## 確認したこと

- 差分はテストと `tools/mutation-parity-run.py` だけ。`crates/ooxml-xlsx/src` の変更は `names.rs` の `#[cfg(test)]` 内のテストデータ 1 行に限られる。
- 拒否のテスト 3 本（M1、M5/M11、M7）は、どれも `to_bytes() == input` でバイト単位の同一性を確かめている。
- M11 は、`location` の文字列を完全一致で比べることで、`describe` を `String::new()` に置き換える変異を殺している。
- ランナーの修正は `tools/mutation-parity-src.sh` と同じ形にした。`MP_PROPTEST_SEED` の既定値 1 で種を固定し、cwd をクレートのディレクトリにする。`heavy.sh` とテストバイナリは絶対パスにしてある。
- M4 と M10 を等価とした理由は妥当。M4 は添字を数え直すので、消える要素は同じ。M10 は、kind が変わる part を先行の `closed_world_scan` がすでに拒否している。

## Minor / nit（対応不要）

- m1: M10 の chartsheet の場合は推論だけで、実行は試していない。
  `closed_world_scan` の拒否が先に効くので、等価という判断は変わらない。
- Open question（UTF-16LE の整形式 part を UTF-8 として走査する件）は、新しい拒否にあたるので owner の判断に回す。このPR では扱わない。

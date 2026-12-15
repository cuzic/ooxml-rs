# PR #322 レビュー（Opus, round 5）

対象: fix/xlsx-journal-resolved-style-seeds @ 49969f2abc54772b94d13662abb07fa53ff1fabe

## 結論（先に）

converged: yes。round 4 の M1 は owner 決定 8・9 として ADR に記録され、§4.4 と §7.1 R3 は resolved XF の比較を述べている。
05bbca82 以降の product 変更は state.rs のテスト内の空行削除だけ。新しいテストは raw index の変異で落ちる。
残りは文書 1 件とテストの選び方 1 件（どちらも Minor）。

## 範囲

- `05bbca82..49969f2a`: `9c097ffa`（main の取り込み、`git show --remerge-diff` は空）と `49969f2a`（ADR、テスト、空行）。
- product コードの変更: 無し（`state.rs` は `mod tests` 内の空行 1 行）。

## 前ラウンドの解消状況

- M1: 解消。§4.4 に「R3 compares the resolved cell XF」の項が入り、raw `s` の等価は R1・R2 のものと明記。
  §7.1 R3 の Seeds に決定 8 が入った。ADR 全体を `style-only` / `style seed` / `resolved` で検索し、
  seed を raw `s` で決める記述は残っていない（glossary の Changed set は集合の定義で、seed とは矛盾しない）。
  note は決定 8・9 を owner 決定として記録し、自分の権限で広げる文は消えた。
- m1: follow-up #442 に回した（了承）。
- m2: 解消。`an_equivalent_xf_left_in_place_is_allowed_a_non_equivalent_one_is_not` を追加。
- n1: 解消。

## Findings

### m1（Minor）: PR #278 の決定の段落が「exactly the case above」のまま
- 根拠: ADR L1088-1090 の Owner decisions (1) は「the comparison accepts exactly the case above」（written and reverted）と書き、
  決定 9 による拡張への参照が無い。post-acceptance note とは並んで読めば矛盾しないが、その段落だけ読むと許容範囲が狭く見える。
  同じ段落のテスト一覧にも新しいテストが無い。
- 修正案: その段落に「extended by owner decision 9 to an equivalent XF left in place (post-acceptance note #319)」と新テスト名を足す。

### m2（Minor）: 否定側の XF が `CELL("color")` の結果を実際には変えない
- 根拠: 否定側は XF 2（gray125 の fill）で、読む式は `CELL("color",A1)`。fill は "color" の結果に関係しない
  （負数を色で示す numFmt だけが関係する）。seed の規則は「resolved XF が違えば seed」なので判定としては正しく、
  stale-cache 変異も検出されるが、「style に敏感な結果が実際に変わる」入力ではない。
- 修正案: `CELL("format",A1)` と XF 3（numFmtId 14、"D1" になる）に替えると、否定側が実際に結果を変える入力になる。

## 変異の確認

- raw index（`StyleComparison::equivalent` の先頭に `if a != b { return false; }`）: 新テストが落ちた（XF 4 の側）。元に戻した。
- stale-chart（`SheetMutant::ChartReadsStaleCache`）: テストの中で XF 2 の側に掛け、`unwrap_err` と「differs from the plain chart」を確認している。
  コードを読んで確認し、raw index 変異の実行と同じビルドで、元のテストが通ることも全体の実行で確かめた。
- テスト側の許容（`chart_output_allowance`）は等価 XF に型で限られてはいない。限るのは product の seed（非等価は seed なので Journal も strip する）と、
  `save(prefix)` の上の plain chart との厳密比較。決定 9 の文言（厳密比較で判定）と合う。

## テスト結果と CI

- `cargo test --offline --release -p ooxml-xlsx --lib journal`: 499 passed / 1 failed / 21 ignored。
  落ちたのは `mutant_replay_canonical_range_is_killed` で、round 4 で main でも落ちると確かめたもの（この PR の退行ではない）。
- CI（49969f2a）: `test, clippy, codegen --check (Rust 1.99)` は pending。ほかの 8 ジョブは pass。マージ前に緑を確認すること。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

# PR #611 レビュー（Opus, round 2）

対象: perf/xlsx-save-serialize-once @ 87ac7a9cbc61b87d9a48a9538fed84d804fd78d2

## 結論（先に）
round 1 の M1・m1・m2 は、どれも挙動で解消を確かめた。3 つの新しいテストは、フックではなくソースを手で書き換えた変異で、それぞれ未変異側の assert で落ちる。
m1 の修正には副作用が 1 つある。編集で `max_part_bytes` を超えたシートを `Rebase` で保存すると、main では `Ok`、この PR では `Err` になる（下の m1）。安全側の拒否で、main の `Reopen` と同じ結果。ただし記録が無い。
converged: yes（Blocker 0 / Major 0 / Minor 1）。

## 前ラウンドの解消状況
- **M1**: 解消。`the_deferred_refresh_reads_an_edited_sheets_ids_from_the_output` を追加。
  - 変異 A を手で入れた（`output_memo` の `let ids = ...` を `e.ids` に置き換えた。フックは使っていない）。
  - テストは未変異側の `assert!(dxf_edit_is_rescanned())`（style_scan.rs:480）で落ちる。
- **m1**: 解消。`scan_parts` が clean な木の `source()` を読むとき、長さを `max_part_bytes` と比べる。
  - 超えたら `PartTooLarge { part, limit }` を返す。part 名と limit は core の `read_original_with_limit` と同じ。
  - 上限の比較を手で外す（`if false && ...`）と、`the_scan_of_a_rebased_tree_keeps_the_part_size_limit` が :539 で落ちる。
  - 次の activation の Err は main と同じ（種類、part、limit）。
  - 保存そのものの挙動は main と変わった。下の m1 を参照。
- **m2**: 解消。`the_output_memo_takes_no_style_delta_for_a_detached_sheet` は `output_memo` を直接呼ぶ。
  - `!original_lost` を手で `true` にすると、:504 で落ちる。

## 確かめたこと（指摘なし）
- **「clean な木の source は保存バイトと同じ」という前提**: core を読んで、成り立つと判断した。
  - `checked_source`（`xml/parse.rs`）は、入力バイトを `from_utf8` した `&str` を、そのまま source にする。
    - BOM は source に残る（パーサに `bom` オフセットを渡すだけ）。
    - CRLF の正規化も、encoding 宣言による変換もしない。宣言が UTF-8 以外でも、バイトが UTF-8 として正しければそのまま通る。
  - UTF-16 は `UnsupportedEncoding` になるので木にならない。
  - dirty な木と detached な木は、従来どおり `read_part` に回る。
  - rebase 後の木の source は出力テキストで、archive も出力なので一致する（`DeferredRefresh` の verify assert が出力側を確かめる）。
  - テスト時の `read_part == source` の assert は `VERIFY_SCAN_MEMO` の既定（on）で全 activation を通る。構造上の前提の回帰検出として十分。
- **上限の値**: core の `read_part` と同じく `pkg.parse_options().max_part_bytes` を使う。
  - main の経路では、zip が申告するサイズでも拒否していた。ただし rebase 後の archive は自前の出力なので、申告と実体は一致する。差は無い。
- **Err ⇒ byte-identical**: 下の m1 のプローブで、`Err` の保存の後も Base はバイト単位で同じ（`base_unchanged=true`）。
- **mutant_hooks**: ライブラリの非テストビルドに影響しない。
  - `mod mutant_hooks` は `#[cfg(test)]`（lib.rs:83）。
  - 新しい 3 つのフックの参照は、どれも `#[cfg(test)]` の下にある。
  - 非テストビルドでは `(keeps_ids, ignores_detached) = (false, false)` の定数になる。
- **時刻 API**: diff に `Instant::now` / `SystemTime::now` は無い（`wasm_guard` のテストも通過）。
- 手元（`CARGO_TARGET_DIR` は専用）:
  - `cargo test -p ooxml-xlsx --all-features`: lib 1209 passed（下記のプローブ 1 本を含む）、統合テストもすべて ok
  - `cargo clippy -p ooxml-xlsx --all-targets --all-features -- -D warnings`（プローブを戻した状態）: 警告なし
  - 長時間のオラクルは回していない

## Findings

### m1（Minor）: 編集で `max_part_bytes` を超えたシートの `Rebase` 保存が、main の `Ok` から `Err` に変わった。その記録が無い
- 根拠:
  - 使い捨てのプローブで確かめた（コミットしていない）。
    - `open_shadow` の上限をテスト用に 4096 にした。
    - memo を作る保存の後、Sheet1 に 200 セルを書いて保存した。
  - 結果:

    | 経路 | 結果 |
    | --- | --- |
    | `SERIALIZE_ONCE` on（この PR） | `Err(JournalInternal { source: Core(PartTooLarge { part: "xl/worksheets/sheet1.xml", limit: 4096 }) })`。理由は `StyleCounts`、Base は不変 |
    | `SERIALIZE_ONCE` off（main と同じ順序）、`Rebase` | `Ok` |
    | `SERIALIZE_ONCE` off、`Reopen` | この PR の `Rebase` と同じ `Err` |

  - 原因:
    - main の refresh は、dirty な木を `read_part` で serialize する。この経路は上限を見ない。
    - この PR では、遅らせた refresh が rebase 後の clean な木を `source()` から読み、上限で拒否する。そのあと reopen に落ち、reopen も拒否する。
  - 影響: 既定の上限は 1 GiB。安全側の拒否で、main の `Ok` は、同じ上限では開き直せないファイルを書いていた。
  - ADR note (d) の「the same `Err` as main」は、次の activation については正しい。しかし保存そのものについては正しくない。AGENTS.md は新しい拒否の記録を求めている。
- 修正案:
  - ADR note (d) と PR 本文に 1 行足す。「`Rebase` の保存で、出力のシートが `max_part_bytes` を超えると、その保存が `Err` になる（main の `Reopen` と同じ。main の `Rebase` は `Ok`）」。
  - 任意で、上のプローブをテストにする。その際は `Err ⇒ byte-identical` も確かめる。

## 他の open PR との干渉
open な PR は #611 のほかに #497（docx）と #196（ADR-0025 の文書）だけ。`registry/styles.rs`、`journal/`、ADR-0024 に触れる PR は無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

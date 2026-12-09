# PR #535 レビュー（Opus, round 2）

対象: impl/xlsx-ej-c6d @ 59641c4b8fc2d8fb397312e1a3d9d2d679fc9ced
（範囲: round 1 のレビューコミット 0029713c からの差分。8c7ebb97 と 59641c4b）

## 結論（先に）
M2（round 1 の m2 を格上げしたもの）の修正は正しい。fast truncate の後でログが空のまま保存したときだけ shadow を replay し、
その後の shadow は Base を新しく開いた状態と一致する。次のセッションの出力も Reopen と一致する。
journal_public の修正は緩和ではない。両側が同じバイト列から始まり、assert は変わっていない。
同じ時計のずれを抱えるテストはほかに見つからなかった。指摘は nit 2 件だけ。converged: yes。

## 前ラウンドの解消状況
- m1（note (f) のフォールバック内訳）: 解消。note (f) に part ごとの内訳を書き、follow-up 1 の順序を metadata.xml とハイパーリンクの rels から始める順に直した。
- m2 → M2（ログが空の保存が、fast truncate で戻した shadow をそのまま残す）: 解消。下で詳しく確かめた。
- n1（古くなったコメント）: 解消（commit.rs の `parked_strings` のコメントと mod.rs の `OOXML_SAVE_POLICY`）。

## 59641c4b の確認

### 製品コードの変更（commit.rs:514-525、truncate.rs:184、replay.rs:241）
- **適用範囲**: `shadow_restored` を立てるのは fast truncate が `Ok` で終わったとき（truncate.rs:184）だけ。
  下ろすのは replay（replay.rs:241。replay で戻す truncate も、保存の失敗後の recover もここを通る）と、
  ログが空でない保存が `Ok` で終わったとき（commit.rs:543）。ログが空の保存が replay するのはフラグが立っているときだけで、
  ほかのログが空の保存は前と同じく Base を返すだけ（プローブで、フラグなしの空保存は 22-32 µs）。
- **正しさ**: 新しいテスト `an_empty_log_save_after_a_truncate_to_the_mark_is_a_clean_base` は、次の組み合わせをすべて回す。
  ポリシー 2 種、前の保存の有無、fast truncate と replay truncate、文字列ケースと構造ケース。
  各組み合わせで、出力が Base と一致すること、`check_shadow` で dirty なノードがないこと、
  `compare` で新しく開いた状態と一致すること、次のセッションの保存が新しく開いた側と一致することを確かめている。
  ミュータント `EmptyLogKeepsRestoredShadow` はこのテストで落ちる。どちらも journal スイートで通った。
  replay は `self.base` から開き、`mark_maps` の id 表を戻す。ログが空なので、これは Base を新しく開いた状態そのもの。
  `generation` は replay の前に上がっているので、古い view は無効になる。
- **Err ⇒ byte-identical**: replay が `Err` になるのは `open_shadow(base)` が失敗したときだけ（ログは空）。
  そのとき `save` は `Err` を返し、Base もログも変わらない。Journal は `broken` になり、ほかの replay の失敗と同じ扱いになる。
  そもそも開けた Base か、自分で出力したバイト列なので、実際には起きない。
- **コスト（プローブ。コミットしていない。release）**: Base は 2,000 行 × 20 列で、3 つに 1 つが文字列（186 KB）。
  | | 空の保存（フラグなし） | fast truncate 後の空の保存 | `open_shadow` 単独 | 1 操作の保存 |
  |---|---|---|---|---|
  | Reopen | 32 µs | 209 ms | 146 ms | 461 ms |
  | Rebase | 22 µs | 172 ms | 167 ms | 181 ms |

  ログが空の replay は、Base を 1 回開くのとほぼ同じコストになる。安くはないが、replay truncate 1 回分と同じで、
  1 操作の保存より重くはない。fast path で浮いた分を保存のときに払い直す形になる（n1）。

### テストの変更（tests/journal_public.rs）
- `refusals_change_nothing_and_have_their_kind` と `transaction_round_trip_restores_the_entry_state` は、
  `base()` を 1 回だけ呼び、そのバイト列を両方の Journal に渡すようになった。assert は変わっていない。
  前は 2 回の `Workbook::new` が秒の境目をまたぐと `docProps/core.xml` の時刻が違い、比較が無関係な理由で落ちていた。
  同じ入力から始めるのは、比較の対象を正しくしただけで、緩めたわけではない。
- **同じ問題を持つ可能性のあるテストを探した**。`Workbook::new` / `Journal::new` か、それを包むヘルパー
  （`base()`、`template()`）を 1 つのテストで 2 回以上呼ぶものを洗い出した。
  - tests/journal_public.rs の `matches_the_sequential_workbook`: `base()` を 2 回呼ぶが、比べるのは読み出した値で、バイト列ではない。
  - phase2_part2.rs の `dxf_refusals_change_nothing` / `dxfs_table_is_inserted_when_absent` / `slicer_style_references_use_the_extension_dxfs` / `format_read_back_reports_what_is_not_expressible`、
    phase2_review1.rs の 6 本、phase2_perf.rs の `formatted_writes_do_not_scale_with_cell_xfs`、allowed_diff.rs の `cases` / `part2_cases`:
    2 回目の呼び出しは、別の Base から取った part の文字列を埋め込むか、別々のケースを作るためのもの。
    バイト列を比べるのは、どれも同じ入力から作ったもの同士。
  - images.rs と journal/public.rs の `Journal::new` のテスト: 1 回だけ作った baseline と比べている。

  **同じ時計のずれを抱えるテストは、ほかに見つからなかった。**

### ADR の note（M2 の項目、follow-up 6）
挙動と一致している。フラグを立てる条件（fast truncate）、下ろす条件（replay truncate と、出力し直す保存）、
replay した後に Base のバイト列を返すこと、`Reopen` でも起きていたこと、テスト名とミュータント名、
journal_public の時計のずれ（約 2.5%）。どれも実装と合っている。

## Findings

### n1（nit）: note にコストを書くとよい
- 根拠: 上の表。fast truncate で戻した直後にログが空のまま保存すると（トランザクションを巻き戻してすぐ保存する場合など）、
  保存のコストは µs から、Base を 1 回開くコスト（40k セルで約 170-210 ms）に増える。
  正しさの問題ではなく、replay truncate 1 回分を超えない。
- 修正案: note の follow-up 6 に一文足す（「fast path の節約はこの保存で払い直す。必要なら replay を次の操作まで遅らせる」）。

### n2（nit）: PR 本文の Open questions 2 が古い
- 根拠: 「m2 … is a follow-up in the note」とあるが、59641c4b で M2 として直っている。
- 修正案: PR 本文を「M2: C6d で修正」に直す。

## 検証
- `cargo test --offline -p ooxml-xlsx --lib journal`（既定 feature、debug）: 612 passed / 0 failed / 25 ignored。
- `cargo test --offline -p ooxml-xlsx --test journal_public`: 9 passed。
- PR の CI（run 47944546677）: 全ジョブ緑。`test, clippy, codegen --check` も通っている（46m）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）

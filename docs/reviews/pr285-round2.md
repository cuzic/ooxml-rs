# PR #285 レビュー（Opus, round 2）

対象: impl/xlsx-ej-j3a @ 4bfadfe242297ae5927883e08c7b8a50f66dd8bb

## 結論（先に）
round 1 の M1 は解消した。oracle 7 の 2 回目の save は生成ケースの 8 割強で `compact_records` に届き、
引き継ぎの枝を壊す手書き変異は、`api` を除いてすべて落ちる。`api` は読む側がまだ無く、挙動は正しいので Minor。
J3b（#284）とは衝突なくマージでき、`truncate(mark)` で record の echo が戻る。converged: **yes**。

範囲は 9c03babd からの差分。main のマージ f201cc78 は `git show --remerge-diff` が空（手書きの衝突解消なし）。
実質の変更は 4bfadfe2 の 3 ファイル（commit.rs、view.rs、tests/compaction.rs）。

## 前ラウンドの解消状況
- M1: 解消。下の計測と変異を参照。
- m1: 解消。session 2 は同じキーへの書き込み、別の group、行の削除と挿入、無関係な書き込みを引く。
  session 2 の ops がある状態の replay も比べる。index は `tracked`・`carried`・echo key の全 cell key で比べる。
- m2: 解消。PR 本文に seed を消したことが記録された（復元は不能）。
- n1: 解消。commit.rs と view.rs のコメントは今の挙動と合う。

## 計測（既定の 256 件を 1 回、両方 ok。計測の出力を足したビルドで直列 88 秒）
2 回目の compacting save の直前で数えたケース数。

| | keyed | structural |
| --- | --- | --- |
| log が空でない（`compact_records` に届く） | 215（84%） | 212（83%） |
| session 1 の生きた record を引き継ぐ | 202（79%） | 125（49%） |
| うち行・列の record を含む | 87 | 29 |
| うち `Write`（`write_cells`・splice）の record を含む | 65 | 12 |
| うち数式の record を含む | 126 | 41 |
| session 2 で終わった record がある | 127 | 98 |
| うちセルが生きていて後続の書き込みも無い数式 record（構造操作による書き換え） | 18 | 6 |

## 変異（引き継ぎの枝だけを壊す。コミットしていない）
`cargo test -p ooxml-xlsx --all-features --lib journal::tests::compaction` の 13 件で確認。

| 変異 | 落ちたテスト |
| --- | --- |
| `None` に置き換え | 固定ケース `a_session_one_record_survives…`、oracle 7 の両方、`an_ended_record…`（mutant 側の覆い隠し） |
| 値を古く（数値を +1） | 固定ケース、oracle 7 の両方 |
| `seq` を commit mark に | oracle 7 の両方 |
| `seq` を 1 小さく | 固定ケース、oracle 7 の両方 |
| `api` を別の値に | **なし**（m1） |
| 行・列の record だけ落とす | oracle 7 の両方 |
| `Write` の record だけ落とす | oracle 7 の両方 |

PR の mutant `DropRecordsAtCompaction`（同じ枝を `None` にする）は固定ケースと
`generated_cases_kill_fold_and_replay_mutants` の両方で殺される。

## Findings

### m1（Minor）: record の `api` を確かめるテストが無い
- 根拠: 引き継ぎで `api` を `Native` から `Python` に変えても 13 件すべて通る。§10.1 の record は
  `(key → seq, api)`。`echo_view` は `seq` と値と index だけを比べ、テストの ops はすべて `Api::Native` で入る。
  `echo_state` は `api` を含むが、save をまたいで比べていない。
  `EchoRecord.api` を読むコードはまだ無く、値は今も正しく写されている。
  `log_api(seq).unwrap_or(Api::Native)` の既定値も、間違っていても見えない。
- 修正案: follow-up でよい。固定ケース 1 つで `Api::Python` と `Api::ExcelJs` の op を混ぜ、1 回目と
  2 回目の compacting save の後に `records()[key].api` を確かめる。

## J3b（PR #284）との干渉
`origin/impl/xlsx-ej-j3b` @ 43023f63 を使い捨てのローカルブランチにマージした（push していない）。
- テキストの衝突: なし。`git show --remerge-diff` も空。
- 固定プローブ: A2 = 7 と E1 = `B5*2` を書いて save → A2 = 8、行の挿入（E1 の record が終わる）→ `truncate(mark)`。
  A2 と E1 の echo は元の `seq` の record に戻り、keys・ends・records は save 直後と一致し、save はバイト単位で同じ。
  `truncate(mark - 1)` は拒否され、状態は変わらない。次の op は同じ `seq` を取り直し、次の save で正しく record になる。
- 生成プローブ: oracle 7 の session 2 の後に `truncate(mark)`（全体の約半分、log が空でない 176 ケース）。
  echo・index・出力バイトがすべて 1 回目の save 直後と一致。
- マージした状態で `cargo test -p ooxml-xlsx --all-features --lib journal::`: 445 ok、0 failed、13 ignored。
- 固定ケース（save 後に `set(k, y)`、`truncate(mark)` で k の echo が record に戻る）は、#284 と #285 のうち
  **後からマージする方が足す**。このレビューではコミットしていない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

レビュー時点の CI は「test, clippy, codegen --check」だけが pending で、ほかは緑。マージ前に緑を確認すること。

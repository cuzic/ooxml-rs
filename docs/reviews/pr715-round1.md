# PR #715 レビュー（Opus, round 1）

対象: test/xlsx-rename-oracle-rowcol @ 977868fd27a57376ae536c46c288a877db93d3f4

## 結論（先に）
rename 順のオラクル（`renames_moved_to_the_front_give_the_same_bytes`）は、行のタグだけ、列のタグだけを外す変異でも、毎回落ちた。
Base から来たタグ（`Some`）だけを外す変異も、行は毎回、列は 3 回中 2 回落ちた。新しい行・列の操作は 1 回も拒否されていない。
実行時間の増加は 4% だった。Blocker と Major は無い。converged: yes。

## 前ラウンドの解消状況
初回ラウンドなので無し。

## 検証（変異はコミットしていない）

変異はすべて `journal/tables.rs` の #672 のループ（`rename_row_tags` / `rename_col_tags` への記録）に入れた。
proptest の既定は 48 ケース。各実行の前に `proptest-regressions` を消したので、前の実行で落ちたケースを最初に再生することはない（各実行は独立）。

| 変異 | rename 順のオラクル | oracle 13 |
| --- | --- | --- |
| 列のタグをすべて外す（`a.cols` を空にする） | 5/5 で落ちた | 0/5 |
| 行のタグをすべて外す（`a.rows` を空にする） | 5/5 で落ちた | 0/5 |
| 列の Base タグ（`Some`）だけを外す | 2/3 で落ちた | 0/3 |
| 行の Base タグ（`Some`）だけを外す | 3/3 で落ちた | 0/3 |

oracle 13 がこの種類の変異を構造上検出できないことは、PR 本文の説明どおり。

典型的な差:
- 列: `<col min="8" max="8" width="12" customWidth="1" hidden="1"/>`（rename が後）と `... hidden="1" customWidth="1"/>`（rename が先）
- 行: `<row r="5" customHeight="1" ht="18" hidden="1">` と `<row r="5" ht="18" hidden="1" customHeight="1">`

列の変異が落ちるのは、属性の集合が Base と違う列が schema 順で書かれるときだけで、Base 順に戻る経路では落ちない（Base の `col` が初めから schema 順なので、Base 順と schema 順の出力が同じになる）。そのため列の Base タグだけを外す変異は 3 回中 1 回生き残った。m1 を見よ。

拒否の割合: rename 順のオラクルで `append` を計装して 3 回（両方の保存、各 48 ケース）数えた。

| 操作 | 受理 | 拒否 |
| --- | --- | --- |
| 行の高さ・非表示（`Row`） | 146 | 0 |
| 列の幅・非表示（`Cols`） | 132 | 0 |
| 列の挿入・削除 | 82 | 0 |
| 行の挿入・削除 | 76 | 0 |
| セル | 1078 | 76（`NoSuchSheet`） |
| その他（rename、copy） | 680 | 78（`DuplicateSheetName`） |

拒否は、2 回目の `Cp` へのコピーと、コピーの前に走るコピー先のセル操作だけで、どちらも以前からある。新しい操作は一度も拒否されていない。

実行時間: `rename_bytes` の 2 テスト、48 ケース、debug。負荷平均は 6.4〜7.0。
- main の版: 11.17 / 11.36 / 11.14 s
- PR の版: 11.61 / 11.59 / 11.80 s（およそ 4% 増）

他の open PR: `rename_bytes.rs`、`journal/tables.rs`、`canonical.rs` に触れる PR は無い。

## Findings

### m1（Minor）: Base の `col` が schema 順なので、列の Base 順を復元する経路を検出しにくい
- 根拠: `base()` の `<col min="8" max="8" width="12" customWidth="1"/>` は `COL_ATTR_ORDER` の順と同じ。そのため、列の Base タグを失っても、`AttrRule::Base` と `AttrRule::Schema` の出力は同じになる。列の Base タグだけを外す変異は、`hidden` を足した場合（schema 順と後置の順の差）でしか見つからず、3 回中 1 回生き残った。行のほうは、Base の `row r="5"` が schema 順でないので 3/3 で落ちた。
- 修正案: Base の `col` を schema 順でなくする（例: `<col min="8" max="8" customWidth="1" width="12"/>`）。そうすれば、幅を戻して Base 順に戻る経路でも差が出る。

### n1（nit）: モジュール doc の 7 行目が 148 文字で、他の行のように折り返されていない
- 根拠: `rename_bytes.rs:7`（「the col ops right of column `G`, the copy is of ...」）。
- 修正案: 前後の行と同じ幅で折り返す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 1）

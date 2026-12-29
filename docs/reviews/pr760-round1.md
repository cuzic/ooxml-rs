# PR #760 レビュー（Opus, round 1）

対象: test/mutation-parity @ bd5db988d381ee0b03e16c79bf120f3644f7f805

## 結論（先に）
env スイッチは `cfg(test)` の内側にあり、本番ビルドと公開 API は変わらない。
「殺した」と数えるのはテストの失敗行だけで、`own()` の skip はその数から除かれる。
この 2 つは正しい。ただし、この道具の PR モードは何もしない（`OOXML_PR_MODE` を読むコードが無い）。
既にある `OOXML_*_CASES` も設定しない。このため、道具を #739 手順 7 の合格判定にそのまま使うと、パリティは必ず 100% と出る（M1）。
converged: no。

## 前ラウンドの解消状況
なし（round 1）

## Findings

### M1（Major）: PR モードが何もしないので、手順 7 の合格判定に使うとパリティが必ず 100% と出る
- 根拠: `tools/mutation-parity-run.py` は PR モードで `OOXML_PR_MODE=1` を立てるだけで、
  crate のどこもこれを読まない（`grep -rn OOXML_PR_MODE crates/` は 0 件）。
  一方、#753 の「道具」節は「手順 7 より先にこの道具を作る場合は、道具の中で同じ環境変数を設定する」と求めている。
  手順 7 の件数の切り替えの多くは、すでに env として main にある
  （`OOXML_J0_CASES` `OOXML_J1_CASES` `OOXML_J2B_CASES` `OOXML_J2A_CASES` `OOXML_J2D_CASES` `OOXML_J3_CASES` など。`oracle1.rs:1240-1249`、`truncate.rs:443`、`oracle1/twenty_k.rs` ほか）。
  PR 列は FULL と同じ実行の写しになっている。報告の表は `PR で殺す` 列を 184 行すべて埋め、
  `one_mutant` は PR で殺せたら FULL を回さない。だから手順 7 の PR が `full_run()`/`OOXML_FULL_ORACLES` を足しても、
  この道具を変えなければ「取りこぼし 0」と出る。
  また、FULL 側でも `OOXML_FULL_ORACLES` 相当を立てる仕組みが無い。手順 7 の後に既定値が PR 側になると、FULL 列も縮んだ集合で測ることになる。
- 修正案: PR モードでは、手順 7 が CI で設定する値を道具の中で設定する。今ある `OOXML_*_CASES` を 1/4 にし、まだ無い切り替えは TODO で名指しする。FULL モードは全件の値を明示する。
  それができるまでは、PR 列を「未定義」と出力し、`killed` と書かない（報告の PR 列も同様に直す）。

### m1（Minor）: 実行結果の判定が終了コードを見ない
- 根拠: `mutation-parity-run.py` は `test … FAILED` 行だけを見る。次の場合は `0`（生き残り）と出る。
  - テストバイナリが abort した（スタック溢れ、二重 panic、`process::abort`）。
  - `heavy.sh` やバイナリの起動に失敗した。
  - ループ先頭の `p.poll()` が終了を先に見て、読み残した出力に FAILED 行があった。

  殺傷を数えすぎる側ではないが、FULL の生き残りに偽物が混ざる。
- 修正案: ループの後で残りの出力を読み切る。`returncode != 0` で FAILED 行も skip 行も無い場合は `killed=1`（または `error`）として記録する。

### m2（Minor）: catch_unwind の中の `own()` が skip ログを書き、同じテストの本物の失敗を隠しうる
- 根拠: `journal/tests/copy.rs:65` `holds_with` は、`catch_unwind` の中で `own()` を呼ぶ。
  panic は捕まり、`holds_with` は false を返すので、`assert!(!holds_with(..))` は通る。
  ところがテスト名はもう skip ログに入っている。そのため、同じテストの後の段（`check(..)` など）が env 変異で本当に落ちても、その失敗は skip として扱われる。
  これも生き残り側の誤りだけである。
- 修正案: `own()` は `catch_unwind` の外（テスト本体の先頭）で呼ぶ。

### m3（Minor）: 列挙の検査は enum の中の変異体だけで、変異 enum そのものの登録漏れは落ちない
- 根拠: `all_variants_are_listed` は `named_mutant!` を書いた enum についてだけ生成される。
  新しい `FooMutant` enum や、`sheet_ops/scan.rs` の `prefilter_mode::Mode`（`MissesQuoted` など 4 個の変異）は一覧に載らず、どのテストも落ちない。
  今の 8 enum と `Hook` は全部登録されている（確認済み）。
- 修正案: `src/` を走査して `enum \w*Mutant\b` の個数と `named_mutant!` の個数を突き合わせるテストを 1 つ足す。`prefilter_mode::Mode` を入れるかどうかを PR 本文に書く。

### m4（Minor）: 報告の見出しが生き残り 4 件の中身と合わない
- 根拠: 見出しは「死んだ hook か等価変異」だが、`Hook::RowVmCellsKept` と `NarrowMutant::CensusKeepsSpill` はどちらでもない。
  専用テストが自分で変異を立てるため、この道具では測れない（盲点）。
  個々の説明文は正しい（下の「確かめたこと」を参照）。
- 修正案: 見出しを「生き残り（死んだ変異、等価変異、この道具では測れないもの）」にする。後者 2 件は「PR でも専用テストを残す」と明記する。

### m5（Minor）: `results.tsv` を黙って再利用する
- 根拠: `MP_WORK` の既定値は `${TMPDIR:-/tmp}/mutation-parity` で固定されている。
  前回の別コミットの結果があると、それを「再開」として読み、今のコードの結果と混ぜて報告を書く。
- 修正案: tsv の 1 行目に HEAD の SHA を書き、一致しないときは止める。

### n1（nit）: `tests/mod.rs:735` の chart 前置き検査が env 変異の下で外れる
- 根拠: `sheet_mutant()` に替えたことで、env が `SheetMutant::*` のときは、全 `Pair` テストで chart の前置き比較が無効になる。
  Sheet 系は全部殺せているので、実害は今のところ無い。
- 修正案: 意図した挙動なら、コメントに 1 行で書く。

## 確かめたこと
- **本番ビルドと公開 API**:
  - `mutant_env` と `Journal::*_mutant()` は `#[cfg(test)]` で、`NARROW_MUTANT` は `cfg(test)` の thread_local にある。
  - インラインの `or_else(crate::mutant_env::default)` 4 か所は、どれも `#[cfg(test)]` の文の中にある。
  - `cargo check -p ooxml-xlsx` と `--no-default-features` は通る。
  - 足したものはすべて `pub(crate)` で、公開 API は変わらない。
- **誤った殺傷**:
  - env の名前が解釈できないときは `None`（変異なし）になる。`Hook::Nope` で commit モジュールは全部緑。
  - `own()` の panic は `OOXML_MUTANT_SKIP` とスレッド名で skip ログに入り、殺傷に数えられない。
  - ビルド失敗のときは `[ -x "$bin" ]` で止まる。
  - フィルタは使っていないので、何にも一致しない実行は起きない。
  - ベースラインが赤のときは止まる。
  - テストがスレッドを起こすのは `poi.rs` だけで、そこでは変異を立てない。
- **変数経由で立てる変異（観点 6）**:
  - `j.mutant = None` と書いても、env の値に戻る（`or_else`）。ソースを書き換えた変異と同じ振る舞いで、参照側の実行が env 変異で落ちるのは本物の検出になる。
  - `Some(m)` で同じ enum の変異を立てると、そのテストの中では env 変異が隠れる。これは生き残り側の誤りで、偽の殺傷にはならない。
  - 別の enum の変異を立てると両方が効くが、ソースを書き換えた変異と同じ状況になる。
  - 偽の殺傷になる経路は見つからなかった。
- **生き残り 4 件の説明**:
  - `RestoreKeepsDirty` は、enum の定義と一覧のほかに参照が無い（死んでいる）。
  - `R1SkipGroup` は、`ledger.rs:334` が `generated_kills(..) == 0` を検査している（等価）。
  - `RowVmCellsKept` は、`row_move.rs:297` の `killed()` で `Guard::set` を通るので skip される。
  - `CensusKeepsSpill` は、`narrow.rs:471` の `with_mutant` で `own()` を通るので skip される。
  - 4 件とも報告の説明どおり。
- **列挙**: 9 つの `named_mutant!` を合わせて 184 個（Hook 52、Save 60、Sheet 26、Trunc 14、Barrier 8、Structural 8、Narrow 6、Norm 6、Splice 4）。報告と一致する。
- **スクリプト**:
  - `set -euo pipefail` が効く。`read < <(run …)` は EOF のとき失敗して止まる。
  - `"$@"` の扱いと引用符は正しい。
  - Python は 2 か所とも `-I` で実行している。
  - 作業ファイルはリポジトリの外（`TMPDIR`）に置く。
  - `heavy.sh` を入れ子で呼んでも、`OOXML_HEAVY` で再入するので詰まらない。
  - ロックは `MP_BATCH` 個ごとに取り直す。
- **スポット確認**（`heavy.sh` 経由、opt-level 1 の lib テストバイナリ）: 結果は下記。

  - `SaveMutant::NoR2`（殺す、`journal::tests::commit`）: 5 本が落ちる。例は `commit.rs:203` `:354` `:561` の本物の assert（dimension や出力の比較）。
    `ledger` で落ちた `mutant_restore_keeps_dirty_flags_is_killed` は「KeepDirty: the scenario fails unmutated」で、参照側の実行が env 変異を検出している。
    `mutant_r1_skip_group_is_equivalent_in_j1` は oracle の「strip subset」で落ちた。どちらも本物の検出。
    `Guard::set` を通る 3 本は skip ログに入り、殺傷に数えられない。
  - `Hook::FormulaOnly`（殺す、`edit::`）: `edit.rs:5031` の assert で 1 本だけ落ちる。
  - `SaveMutant::RestoreKeepsDirty`（生き残り、`journal::tests::commit`）: 19 本とも緑で、ベースラインと同じ。
  - 同じフィルタのベースライン（`OOXML_MUTANT` なし）は 19/19 と 85/85 で緑。`Hook::Nope` も 19/19 で緑。
  - 全件の実行（`tools/mutation-parity.sh`）は回していない。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 5 / nit 1）

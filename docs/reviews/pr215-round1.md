# PR #215 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1f @ a54203c7101d36897a92b38ab71197e5552e2b43

## 結論（先に）
正規化読み取りの規則そのもの（pending strip の per-cell `would_strip`、R2 で戻した式のキャッシュ、配列結果セルの content）は、
保存→再読込と一致した。Reload law の proptest を 2000 ケースで回して緑、書き込みと読み取りを交互にした独自プローブと
style-sensitive の固定列も一致した。ただし `read_normalized` が stale・poisoned・broken の shadow をそのまま読む。
panic した append の直後の読み取りが `Err(Poisoned)` を返し、再読込の値と食い違う（ADR §10.3「next read or append で replay」に違反）。
converged: no（Major 1）。

## 前ラウンドの解消状況
初回ラウンドのため無し。

## Findings

### M1（Major）: `read_normalized` が stale・poisoned の shadow を settle せずに読み、broken も拒否しない
- 根拠: `journal/normalized.rs` の `read_normalized` は `self.shadow` を直接読み、`settle()` も `broken` の確認もしない
  （`append` と `save` は両方とも最初に `settle()` を呼ぶ）。ADR §10.3 は stale な shadow を「次の read か append で replay して作り直す」と定め、
  oracle 2 の replay clause と oracle 3（拒否・panic の前後で View の読み取りが等しい）もこれを前提にしている。
  プローブ（コミットしていない）: `oracle_workbook("A1:C5")` で `num(A3, 30)` を append する。次に
  `inject_apply_panic(LaterTarget)` を仕込んで `write_cells([A1=100, A2=200])` を `catch_unwind` で実行し、そのまま `read_grid` する。
  A1 は `Err(Poisoned("an edit was interrupted while being applied"))` になる。panic 前と保存→再読込では
  `Ok(Number(1.0))` なので、Reload law も replay clause も破れる。
  poison しない panic（stale mark だけが残る場合）では、shadow に途中まで適用された値を `Ok` で返しうる。
  proptest でこれが見つからないのは、`drive()` が panic の直後に `p.j.settle()` を呼ぶからで、読み取りが panic 済みの状態に当たらない。
  save の panic（`SaveStep` 注入）は今の経路でもたまたま一致している（strip・compact・canonical の後の shadow も正規化済みの読み取りを返す）が、
  これも settle されていない状態の読み取りに依存している。
- 修正案: `read_normalized` の冒頭で `broken` なら `Broken` を返し、`settle()` を呼ぶ（そのために戻り値を `JournalError` にするか、変換を挟む）。
  さらに「panic した append の直後（settle 前）に grid を読むと、panic 前と等しい」テストを足す。
  proptest でも、fault が発火したケースの一部で `settle()` を省いてから読む。

### m1（Minor）: calc-inputs キャッシュのキー `(log.len(), commit_mark)` が replay・truncate で無効化されない
- 根拠: J1 では健全。log が縮むのは失敗した呼び出し自身の `recover` だけで、その長さの読み取りはまだ起きていない。
  しかし J3 の `truncate(t)` の後に別の op を append すると、log の長さが元に戻り、キャッシュが古い inputs を返す。
  `cache_is_fresh` が見るのはテスト終端の 1 点だけ。
- 修正案: `recover`・`replay` と（後の）`truncate` で `calc_cache = None` にする。または最後の op の `seq` をキーに加える。

### m2（Minor）: Reload law の proptest が、書き込みと交互の読み取りと style-sensitive な fixture を含まない
- 根拠: proptest はケース全体を流した後で一度だけ読む。fixture は Oracle、Group、OutOfOrder で、`CELL`/`INFO` を持たない。
  プローブで補った（いずれもコミットしていない）:
  (a) oracle 1 の generator 64 ケースについて、各 op の後に grid を読んだ値が、その prefix を保存して再読込した値と等しいことを確かめた。
  読み取りを挟んだ場合と挟まない場合で save のバイトが等しいことも確かめ、読み取りに副作用が無いことを見た。
  さらに 2 セッション目（保存出力を開き直し、交互読み取りの後に保存）も比べた。
  (b) `CELL("format",A1)`、`E1&"x"`、`INFO("recalc")&C3` を持つブックで、style・内容・復元を混ぜた 8 列を、各 op 後の prefix の再読込と比べた。
  (a)(b) とも全件一致した。挙動は正しいが、テストとして残っていない。
- 修正案: 上の (a) と (b) を proptest または固定ケースとして足す。

## 確認したこと
- 2 件の proptest regression:
  - (1) `Group` + `SharedBait`: 値セルを書き替えると `G2:G3` の配列結果 `G3` が strip されるが、content に旧キャッシュ `Number(4)` が残っていた。
    `!content.is_formula()` なら `PContent::Empty` にする修正で直っている。修正を戻して `OOXML_J1_CASES=1` で走らせると、
    この seed が `(0, G3)` の差で落ちることを確認した（修正は本物）。
  - (2) `OutOfOrder` + `Content(Hot(0), Revert)`: 行順が崩れた Sheet2 の読み取りが `Err` になることで起きた、ハーネス側の失敗。
    `Err` を文字列で比べるように直してある。製品コードの変更ではない。
- `OOXML_J1_CASES=2000` の `reload_law_and_replay_clause`: ok（normalized モジュール全体は 587 秒、`--test-threads 4`）。
- 3 つの NormMutant は各テストで落ちる（PR 本文のとおり）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）

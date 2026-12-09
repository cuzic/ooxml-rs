# PR #518 レビュー（Opus, round 1）

対象: impl/0023-u8a-public-journal @ f675912d1f620a87fd6c1830dc156c5f83da96b5

## 結論（先に）
公開 `Journal` の形（ラッパー、`lift` の 1 か所の変換、`Send` の静的確認、`pub(crate)` 型が公開シグネチャに漏れないこと）は妥当で、
拒否の無変更・トランザクションの往復・pending strip を含む読みの一致はプローブでも成り立った。
ただし owner が条件付きで認めた `save(path)` が条件（書いたバイト = `to_bytes()`）を満たさず、
Python binding の CI が新しい kind で落ちており、owner が「直す」とした Open question 4・5 が残っている。
converged: no（Major 4）。

## 前ラウンドの解消状況
（round 1 のため無し）

## 検証したこと（問題なし）
- 公開シグネチャ: `Journal` のフィールドは非公開、公開メソッドの引数・戻り値はすべて既存の公開型か新しい公開型（`TruncateRefusal`）。shadow への `&mut` も `append` を経ない書き込みも外から届かない。
- `const _` の `assert_send::<Journal>` はパス式で `T: Send` を検査するので意味がある（`cfg(test)` ではなく常にコンパイルされる）。
- `lift` は `JournalError` の全 variant を網羅（`match` が網羅的）。新 kind は `kind()`/`cell()`/`__error_samples` に入っている。
- Err ⇒ 無変更（プローブ、`current_seq` と `to_bytes` のバイトを未拒否の Journal と比較）: `delete_sheet` 最後の可視シート、`add_sheet` の重複名・不正名・範囲外位置、`move_sheet` の範囲外 2 種、不正な `rename_sheet`、`insert_rows` の ShiftOffSheet、`insert_cols`/`delete_rows` の範囲外、`write_changed_cells` の FWR（`JournalUnsupported`）・INF・範囲外シート、`clear_range` の無いシート、`truncate(past end)`、`write_cells` の重複セル — 16 件すべて無変更。
- トランザクション: `e = current_seq()` → `move_sheet`・`delete_sheet`・同名 `add_sheet`・`write_changed_cells`・`delete_rows` → `truncate(e)` で `to_bytes` が入口のバイトと一致。commit 後の `truncate(e)` は `TruncateRefused` で `current_seq`・バイトとも無変更。各呼び出しは op 1 つ（`call_end(seq) = seq`）なので §11.2 の境界は呼び出しの境界に一致する。
- 読みの一致（pending strip あり）: 他シートを参照する数式とそのシートを指す定義名を持つ Base で `delete_sheet` した後、`read_range`（`FormulaRead::Text`）、`used_range`/`first_free_row`（Values/Stored）、`defined_names`、`edit_refusal` が sequential の `Workbook` と一致。後続の書き込み後も一致。
- `save` の原子性: `Package::save` は一時ファイル + `sync_all` + rename、失敗時は一時ファイルを消す（`ooxml-core/src/package.rs`）。Broken/poisoned の Journal では `to_bytes`（内部 `save`）が先に拒否する。

## Findings

### M1（Major）: `save(path)` が書くバイトが `to_bytes()` と一致しない（owner の条件 3 を満たさない）
- 根拠: `save` は commit のバイトを `Package::from_bytes(bytes)?.save(path)` で**再シリアライズ**して書く。commit の時点で op が無いとき `to_bytes()` は Base のバイトそのもの（GetPut）だが、`Package::write_to` は zip のヘッダ・ディレクトリを書き直す。プローブ: `reference/fixtures/xlsx/{poi,poi-phase2,synthetic,calamine}` の 58 件を `Journal::open` → `save(out)` → `read(out) == to_bytes()` で比べると、**30 件で不一致**（poi の全件、calamine 2 件、poi-phase2 3 件。synthetic は一致）。1 セル書いた後の `save` は 58 件とも一致（commit の出力が既に同じ writer の出力のため）。つまり「開いて何もせず保存」でファイルのバイトが変わり、`to_bytes()` とも食い違う。PR のテストは自前の `Workbook` で作った Base を編集後に保存するだけなので、この経路に届かない。
- 修正案: commit のバイトをそのまま一時ファイル + rename で書く（ooxml-core に `create_temp` を使う公開ヘルパ、たとえばバイト列を原子的に書く関数を足すか同等の処理を置く）。第三者 fixture 数件で「無編集の `save` = `to_bytes()` = 入力ファイル」「編集後の `save` = `to_bytes()`」を確かめるテストを足す。

### M2（Major）: Python binding の CI が落ちている（新しい kind がバインディングの表に無い）
- 根拠: CI `Python binding (ubuntu-latest)` が `tests/test_errors.py::test_table_covers_every_kind_exactly` で失敗。`__kinds()` に `('xlsx', 'JournalUnsupported' | 'JournalInternal' | 'StaleHandle' | 'JournalBroken' | 'TruncateRefused')` が増えたが、`bindings/python/src/errors.rs` の表に無い。AGENTS.md の完了の定義（依存クレートに触れた PR は `python` ジョブも緑）に反する。
- 修正案: `bindings/python/src/errors.rs` の表に 5 つの kind とカテゴリを足す（U8b で使う例外クラスの割り当てをここで決める。触ってよいファイルに追加が要るなら PR 本文に記録）。

### M3（Major）: Open question 4 が未修正 — `set_api_python` 後も `write_changed_cells`/`clear_range` が `Api::Native` で記録される
- 根拠: `crates/ooxml-xlsx/src/journal/range_writes.rs` の 2 つの `self.append(Api::Native, …)` が固定のまま。`public.rs` の `set_api_python` の doc もそれを認めている。owner 回答で「直す」。
- 修正案: 内部の `write_changed_cells`/`clear_range` に `api: Api` を渡し、公開側から `self.api` を渡す。`api_python_marks_later_ops` に 2 つの範囲書き込みを足す。

### M4（Major）: Open question 5 が未修正 — `sheet_names(&self)` が settle せず古い名前を返しうる。`edit_refusal(&self)` も同じ
- 根拠: `public.rs` の `sheet_names` は `self.inner.shadow()` をそのまま読む（doc に「panic 後は古い」と明記）。owner 回答で「`&mut self` にして先に settle する」。同じ形の `edit_refusal(&self)` も settle しないので、panic で残った stale mark や poisoned な shadow を、次の呼び出しで replay により取り消される状態のまま報告する（poisoned の shadow なら `Poisoned` 系の拒否を返すが、Journal は次の呼び出しで回復する）。
- 修正案: 両方を `&mut self` にし、先に `enter()` 相当で settle する（`sheet_names` は `Result<Vec<String>>` にするか、settle の失敗を Broken として扱うかを決めて doc に書く）。`edit_refusal` は settle に失敗したらその Broken を返す。

### m1（Minor）: `JournalInternal` の doc「Journal は使える（replay の失敗は `JournalBroken`）」が実装と食い違う
- 根拠: `replay.rs` の `recover` は replay に失敗すると `broken = true` にしたうえで `JournalError::Internal` を返し、`lift` はそれを `JournalInternal` にする。`truncate` の replay 失敗も `Internal`（`rebuild`）で、公開 `truncate` の doc は「その時は broken」と書いている。`error.rs` の variant doc と ADR-0023 の U8a note の表は「usable」と言い切っている。挙動は安全側（次の呼び出しが `JournalBroken`）だが、U8b の例外の割り当てがこの doc を根拠にする。
- 修正案: `lift` を呼ぶ側で `Internal` の後に `inner.broken` なら `JournalBroken` として返す（または doc と ADR note を「通常は取り消し済みで使える。replay も失敗したときは broken で、以後 `JournalBroken`」に直す）。

### m2（Minor）: 型の doc の「Err なら何も変わらない」の例外に `save(path)` の書き込み失敗が入っていない
- 根拠: 存在しないディレクトリへの `save` は `Io` を返すが commit は済んでおり、その前の seq への `truncate` は `TruncateRefused` になる（プローブで確認）。`save` 自身の doc には書いてあるが、`Journal` の型 doc の例外一覧（`JournalInternal`・`JournalBroken`）に無い。
- 修正案: 型 doc の例外に `save` の書き込み失敗（commit 済み）を足す。

### m3（Minor）: Broken な Journal で公開メソッドが拒否することのテストが無い
- 根拠: `enter`・`edit_refusal` の broken 分岐、`to_bytes`/`save` の拒否は公開テストから届かず、`lift` の単体テストも variant の対応しか見ない。
- 修正案: crate 内テストで（fault-injection などで）Journal を broken にし、読み・書き・`to_bytes`・`save` が `JournalBroken` を返し、`truncate(commit_mark)` だけが通ることを確かめる。

## 判定
converged: no（Blocker 0 / Major 4 / Minor 3 / nit 0）

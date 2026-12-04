# PR #450 レビュー（Opus, round 1）

対象: impl/0023-u5-classifier @ 02493af844b956efc6d6196612cd8e9f84c925f0

## 結論（先に）
Blocker と Major は見つからなかった。converged: yes。
Wasm の各呼び出しで渡す `allow_error`、merge anchor、日付、通常数式の許可の組み合わせは旧実装と一致する。エラー文言（`cell X: <sheet>: cell does not have …`）、シート名の完全一致、generation によるキャッシュの無効化も旧実装のとおり。
`RangeRead::scalar` の fail-closed（元の variant と Display を返す）、Typed で元の serial を返すこと、`is_date_format` の使用はプローブで確かめた。
残りは、公開を隠した API が記録されていないこと、`read_range` 自体が Err になると `scalar` に届かないこと、oracle の穴で、いずれも Minor 以下。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（挙動で判定）
- **Wasm の呼び出しの対応**: main の `classify_cell`、`read_ranges_at`、`check_excel_edit`、`classified_value` の各呼び出しと、新しい
  `scalar_options(dates_unsupported, allow_error, allow_merge_anchor)` と `check_scalar_edit(.., allow_ordinary_formula)` を 1 つずつ照合した。
  対象は table write、`write_scalar_batch`、`write_excel_scalar_batch`、`write_scalar`、`write_excel_error`、数式の書き込み、
  array follower、`read_scalar`、`probe_excel_scalar`、`read_excel_error`、`read_excel_formula`、`read_excel_complex`、ISO 日付の読み取り。
  すべて同じ組み合わせだった。`check_excel_edit` の第 4 引数（`dates_unsupported`）も正しく写されている。
  `NonScalarCell` はどの経路でも `scalar_error` で `cell X: <name>: <reason>` に組み立て直される。`worksheet()` は完全一致なので、`name` と `sheet.name()` は同じ。
  `NonScalarCell` を作るのは `Error::non_scalar` だけで、`js_error` にそのまま流れる経路は無い。
- **キャッシュ**: 書き込みには必ず `xml_part_mut`（`touch()`）を通るので、generation が上がる。
  プローブでは、`merge` → `insert_rows` で guard が A2:B2 に移り、`move_sheet(0,1)` の後の index 0 は B シートの空の guard になった。
  旧実装で書き込み経路が毎回 `classify_sheet` していた部分がキャッシュに替わったが、同じ generation では状態も同じなので結果は変わらない。
  `fork` と `from_bytes` ではキャッシュが空から始まる。
- **fail-closed**: 次の 3 つで、`scalar_guards`、`read_scalar`、`RangeRead::scalar` の `(kind, Display)` は旧 `classify_sheet` と完全に一致した。
  - array 数式の `ref` が無い（Malformed）
  - `mergeCells` が `mc:AlternateContent` の中にある（UnresolvedSibling）
  - `mergeCells` が 2 つある（Malformed）
  census の停止（`cm`）は PR のテストで確かめられている。census と merge のエラーが両方あるときに census が勝つ順序も、旧 `non_scalar_ranges` と同じ。
- **日付**: date 形式（id 14）で範囲外の serial（3000000、-5）を Typed と Serial の両方で読んだ。`scalar` と `read_scalar` は一致し、Typed は `Number(元の値)` を返す。
  id 46 では `date_kind` が Elapsed になるが、`is_date_format` は false。その違いが保たれていることは PR のテストで確かめられている。
- **変異**: `RangeRead::scalar` の `cell.rich_text` の条件を外すと、`scalar_classifier_fixture_parity` が 25 件の差で落ちた（このプローブは手元で戻した）。
- **merge anchor の除外**: `ScalarGuards::contains` は、最初に見つかった「anchor が一致する範囲」を値の一致で 1 件だけ除外する。
  同じ範囲の結合が重複していても、2 件目は guard として残る。旧実装の index による除外と同じ結果になる。
- `RangeCell` の `size_of` は 120 バイトで、PR 本文と一致する。

## Findings

### m1（Minor）: `#[doc(hidden)]` の公開 API が ADR の記録に無く、guard snapshot を検証しない
- 根拠: `ScalarGuards`（`contains` を含む）、`Worksheet::{scalar_guard_snapshot, read_guarded_scalar, check_scalar_edit}`、`Error::non_scalar` は `pub` だが、§9 の公開 API に含まれない。
  U5 note は「batch validation can keep a guard snapshot」と書くだけで、これらの名前も、semver の約束の外にあることも書いていない。
  `read_guarded_scalar` と `check_scalar_edit` は、呼び出し側が渡した `ScalarGuards` を信じる。そのため、別のシートや古い generation の snapshot を渡されても気づかない。
  census の停止を見ない（§5.6 の fail-closed を迂回できる）。Wasm の table write はループ中の `write_cells` の後も古い snapshot を使う。ただしこれは旧実装と同じ。
  `Error::non_scalar` は無くても困らない。`NonScalarCell` の各フィールドは公開されているので、Wasm でそのまま組み立てられる。
- 修正案: U5 note に、これらは adapter 専用で互換性を約束しない、と名前を挙げて書く。できれば `ScalarGuards` に sheet と generation を持たせ、不一致なら `InvalidArgument` を返す。

### m2（Minor）: 範囲内に読めない cached 値があると `read_range` が Err になり、`RangeRead::scalar` に届かない（`read_scalar` は `Ok(None)`）
- 根拠（プローブ）:
  - `<c r='B1' t='d'><v>garbage</v></c>` では、`read_scalar(B1)` は `Ok(None)`、`read_scalar(A1)` は `Ok(Some(5))` を返す。
    一方 `read_range(A1:B1)` は Typed でも Serial でも `Err(InvalidValue "invalid ISO date or time")` になり、A1 も分類できない。
  - `<c r='B1'><f>1</f><v>abc</v></c>`（数式セルの cached 値が壊れている）でも同じことが起きる。
  安全側（値は返らない）で、`read_range` の挙動は U5 のスコープの外にある。ただ、Issue #347 は「差は検査範囲の差だけを許す」としているので、これは別の種類の差にあたる。PR 本文にも doc comment にも書かれていない。
- 修正案: `RangeRead::scalar` の doc comment と U5 note に、「値を射影できないセルが範囲内にあると `read_range` 自体が失敗する」と書く。

### m3（Minor）: パリティ oracle はセルのある座標を 1×1 の矩形でしか比べていない
- 根拠: `scalar_classifier_fixture_parity` は、`cells()` で得られる座標と、空シートの A1 だけを調べている。
  そのため、セルの無い merge member や array の結果範囲、複数セルの矩形（`merge_overlap`、矩形の境界をまたぐ merge）では、旧分類と照合していない。
  合成テストは重複した結合 1 件しか無い。旧分類のテスト内への写しは正しかった（index による除外、`has_complex_value`、非有限数、`is_date`）。
- 修正案: fixture ごとに、各 guard 範囲の全座標（上限付き）を、`used_range` 全体を 1 回 `read_range` した結果と比べる。

### n1（nit）: `RangeCell` の `PartialEq` と `Debug` に private フィールドが入った
- 根拠: 次の 2 つのセルは、公開フィールドがすべて同じでも `!=` になる。
  - Serial で読んだ `t="d"` のセル（`value: Number(serial)`）と、同じ serial と style を持つ数値セル（`iso_date` が違う）
  - Typed で同じ `DateTime` に丸められる 2 つの serial（`scalar_serial` が違う）
  journal の比較テストでは、この厳しさが役に立っている。
- 修正案: `RangeCell` の doc に「等価性は分類用の内部情報を含む」と一文書く。

### n2（nit）: `Formats::new` は空の最初の `cellXfs` や `numFmts` を飛ばして 2 つ目を使うが、`is_date` は最初の 1 つを使う
- 根拠: `result.ids.is_empty()` と `result.codes.is_empty()` を条件にしている。
  不正なファイル（同じ表が 2 回ある）でだけ、`scalar_date_format` と `is_date` の結果が分かれうる。
- 修正案: 「最初の要素を見たか」を別のフラグで持つ。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）

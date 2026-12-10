# PR #569 レビュー（Opus, round 1）

対象: perf/pptx-duplicate-slide @ e899faed97d1ed3548664a1f7e2f9d801ca88737

## 結論（先に）
キャッシュ（関係パートごとの内部ターゲット `name_targets`、`part_indices`、Content Type の `first_override`）は、
どれも自分のパートの内容か `parts` / overrides の並びだけに依存し、変更経路（`apply`、`set_part`、`xml_part_mut`、
`reset_part`、`rebase_after_save`、`remove_override`）で破棄・再構築されている。名前の採番と衝突検査は main と同じ
意味のまま。33 個の pptx fixture で複製・削除・追加・移動・ノート作成・拒否を混ぜた 60 手の列を main と PR で走らせ、
全ステップの拒否と最終出力のバイト列が一致した。converged: yes。残るのはテストの穴と、超線形の残り（どちらも Minor）。

## 前ラウンドの解消状況
（初回）

## 確認したこと
- 差分プローブ（コミットしない example）: `reference/fixtures/pptx` の 33 ファイルそれぞれで、固定シードの 60 手
  （`duplicate_slide` を位置指定・末尾で、`delete_slide`、`add_slide`、`move_slide`、`notes_mut_or_create` と本文の
  `set_text`、範囲外の `duplicate_slide`）を実行。main（4340e407）と PR head で出力ログ（各拒否の種類と最終出力の
  ハッシュ）が完全に一致した。拒否 27 件（`UnsupportedSlidePart`）と範囲外の拒否はすべて `Err ⇒ byte-identical`。
  最終出力に、大文字小文字を無視した重複パート名や、関係パート内で重複する Id は無く、すべて開き直せる
  （`poi/with_japanese.pptx` のぶら下がり（入力に 4 件）の増加は、入力のぶら下がり参照をスライドごと複製したもので、main でも同じバイト列）。
- `name_in_use` の書き換え: 計画が編集した関係パートは従来どおり `view_rels_of`（計画の状態）、未編集のパートは
  キャッシュ、計画で新設した関係パートは `new_parts` から読む。`gone` と帰属できない関係パートの扱いも
  旧 `view_rels(pkg, false, "")` と同じ。削除予定の関係は必ず `edit_for` を通るので、キャッシュ側に漏れない。
- 番号付き採番は旧 `relationship_targets()`（新しい計画から見たパッケージの状態）と同じ集合を、正規化済みの名前で数える。
- `same_part_name` の高速経路: `%` を含まなければ `normalize_part_name` は先頭の `/` を落として ASCII 小文字化する
  だけなので、`eq_ignore_ascii_case` と同値。`content_type_of` の索引も、最初に一致する Override を返す旧挙動と同じ。
- `part_indices`: 開くときの位置はアーカイブの添字と一致し、`apply` の削除後に再構築、追加時に末尾位置で登録。
  `Part` の名前を書き換える経路は無い。`fork` は索引とキャッシュを内容と一緒に複製する。
- ooxml-core の変更は xlsx/docx も通る経路。CI（workspace 全体のテスト、python-pptx オラクル、python）は緑。
  同じファイルに触る open PR は無い。

## Findings
### m1（Minor）: `set_part` など `apply` 以外のキャッシュ破棄にテストが無い
- 根拠: `Package::set_part` の `name_targets.take()` を消す変異を入れても、`ooxml-core` の既存テストは全部通る。
  手書きのテスト（関係パートを `set_part` で `worksheets/sheet20.xml` へ向け直した後、`free_part_name(Numbered)` が
  `sheet21` を返し、`part_name_in_use("…/sheet20.xml")` が使用中を返す）はその変異で落ちる。破棄を忘れると、
  既存の関係が指している名前を新しいパートに割り当て、古い関係が黙って新しいパートに結び付く。
  `xml_part_mut`・`reset_part`・`rebase_after_save` の破棄も同じ状況と見られる（形式クレートは `.rels` をこれらの
  経路で直接編集していないので、いまの影響は ooxml-core の公開 API を直接使う呼び出し元に限られる）。
- 修正案: `set_part` と `xml_part_mut`（関係パートの Target 書き換え）の後に採番・衝突検査がキャッシュを見ないことを
  確かめるテストを `tests/registry.rs` に足す。

### m2（Minor）: 1 回あたりのコストはまだパッケージの大きさに比例する
- 根拠: `name_in_use` は呼ぶたびに全パートを走査し、`allocate` の番号付き採番は全関係パートのキャッシュ済みターゲットを
  走査する。加えて pptx 側は複製ごとにスライド一覧の再読込と `creationId` の走査をする。定数は小さくなり、PR の計測でも
  400 回で 0.77 秒 / 1.06 秒に収まっているが、n に対してはまだ 2 乗。
- 修正案: Issue #567 の目標（400 回で 1 秒前後）はおおむね満たしているので follow-up でよい。続けるなら、
  正規化名の集合を `Package` に持たせて `name_in_use` の全走査を、番号付き採番の最大値の再計算を、それぞれ索引に置き換える。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

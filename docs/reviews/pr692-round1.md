# PR #692 レビュー（Opus, round 1）

対象: impl/pptx-slide-settings @ 551598cf0b8488f02e0bf1485a9a7563decdc516

## 結論（先に）
背景・非表示・セクションの挙動は ADR-0012 §5–§7 と Issue #680 のとおりで、プローブで壊せなかった
（セクションの不変条件、`p:bg` の位置、`p:bgRef` の置き換え、共有 image 関係の保持、Err ⇒ byte-identical）。
ただし新しいエラー `SectionIndexOutOfRange` が `bindings/python/src/errors.rs` の表に無く、
CI の python ジョブ（エラー種別の網羅テスト）が落ちる。完了の定義を満たさないので Major 1 件。
converged: no。

## 前ラウンドの解消状況
（round 1 のため無し）

## 手元で確かめたこと
- `tools/heavy.sh cargo check --workspace --all-targets --all-features`: 通る。公開名の変更
  （`dml::BlipFill` → `dml::XdrBlipFill`、新 `dml::ABlipFill`）の影響は無い。`grep -rn BlipFill` でも
  旧名 `dml::BlipFill` の利用者は無い（docx は `wml::BlipFill`、pptx は `pml::BlipFill`）。
  packages/・bindings/ にも出現しない。
- `tools/heavy.sh cargo test -p ooxml-pptx --all-features`: 全部通る。
- プローブ（コミットしない）:
  - `p:bgRef` を持ち `p:cSld@name` のあるスライドに単色背景 → `p:bg` は 1 つだけで、cSld の最初の子。
    fixture と `Presentation::new()` のスライドでも最初の子。`a`/`r` の名前空間宣言は重複しない。
  - セクション: 境界での `add_section`（旧セクションが空で残る。ADR note のとおり）、`at_slide == 0`、
    最後のセクションの分割、末尾の空セクションを 2 つ（同名でも id は別）、空セクションへの
    `move_slide_to_section`、`p14:sldIdLst` を持たないセクションへの移動（リストを作る）、
    最後のセクションから先頭セクションへの移動。どれも連結 = `p:sldIdLst` が成り立つ。
  - `Presentation::new()` で `add_section("Only", 0)` → `p:extLst/p:ext[@uri]` と空の `p14:sldIdLst` が作られる。
  - セクション名の `& < "` はエスケープされ、読み直してから続けて編集できる。
  - セクションの無いデッキで、不正な XML 文字の `add_section`、`rename_section(0)`、
    `move_slide_to_section(0, 0)` がすべて `Err` で、保存結果は無編集と同一。
  - `set_hidden(true)` を 2 枚、1 枚を `false` に戻す → `HiddenSlides` は 0 → 1、戻したスライドに `show` が無い。
- 既存テストで確認済みの範囲: 背景と `add_picture` で同じ rId を使うときに背景を消しても関係と part が残る、
  2 枚のスライドで共有した media は最後の参照が消えたときだけ消える、置き換えで古い part が消える。

## Findings

### M1（Major）: `SectionIndexOutOfRange` が python バインディングのエラー表に無く、CI の python ジョブが落ちる
- 根拠: `crates/ooxml-pptx/src/error.rs` の `__error_samples` に `SectionIndexOutOfRange` が加わり、
  `ooxml_pptx::__surface_kinds()` に出る。`bindings/python/tests/test_errors.py:14` は
  `set(__table_keys()) == exported` を要求するが、`bindings/python/src/errors.rs` の `TABLE` に
  `("pptx", "SectionIndexOutOfRange")` が無い。この head の CI で `Python binding (ubuntu-latest)` が fail。
  PR 本文の「入っていないかもしれない」はそのとおりだった。
- 修正案: `TABLE` の pptx 節に `(("pptx", "SectionIndexOutOfRange"), Category::InvalidInput)` を足す
  （`SlideIndexOutOfRange`・`MasterIndexOutOfRange` と同じ分類）。`bindings/python/` は Issue の
  「触ってよいファイル」に無いが、この 1 行は完了の定義に要るので許可する。

### m1（Minor）: 画像背景の part の扱いを PR 本文に書いていない
- 根拠: Issue #680 のスコープ 1 は「孤立した part を残すか消すかを既存の削除処理に合わせ、PR 本文に書く」。
  実装（孤立したら消す、§6 と同じ）と ADR-0012 の note には書いてあるが、PR 本文には無い。
- 修正案: PR 本文の「追加した API」か「注意」に 1 行足す。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 1 / nit 0）

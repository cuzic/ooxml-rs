# PR #687 レビュー（Opus, round 1）

対象: impl/pptx-slide-number @ 0edf5d301a26862eaefe120989e7378aee6f7630

## 結論（先に）
Blocker・Major なし。拒否 3 種（`SlideNumberExists`、`NoSlideNumberPlaceholder`、不正な rect）はどれも
ステージした複製に対して判定してから `apply` するので、プローブでも bytes 同一だった。idx のレイアウトからの継承、
`mc:AlternateContent` の中の既存 `sldNum` の検出、生成 XML の順序、resolve での rect の解決、局所性も確認した。
残りは idx が衝突する端の入力と、テストの穴だけ。**converged: yes**。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認したこと
- `tools/heavy.sh cargo test -p ooxml-pptx --all-features`: 全緑（新しい `tests/slide_number.rs` の 10 件を含む）。
- プローブ（コミットしていない）:
  - `mc:Choice` の中に `p:ph type="sldNum"` があるスライド → `SlideNumberExists`。bytes 同一。
  - spTree の末尾の AC の Choice に通常の `p:sp` がある → `Core(UnresolvedSibling)`。bytes 同一。
  - `Presentation::new()` の出力: `p:sp` は `nvSpPr`(`cNvPr`, `cNvSpPr/a:spLocks`, `nvPr/p:ph`) → `spPr` → `txBody`(`bodyPr`, `lstStyle`, `p/fld/t`) の順で、
    スキーマどおり。冗長な `xmlns:a` も出ない。
  - fld の GUID: 2 枚のスライドで別の値になり、同じ編集を繰り返すと同じ値になる。種はスライドの part 名と shape id なので、
    スライドが違えばほぼ必ず違う値になる。`duplicate_slide` で同じ GUID が複数のスライドに並ぶのは既存の挙動で、
    PowerPoint の複製と同じ。害はない。
  - idx=4294967295: パースは u32 に収まる。レイアウトの `sldNum` がこの値ならそのまま引き継ぎ、resolve も idx で一致する。
    レイアウトのほかの placeholder がこの値でも、12 からの空き探索には影響しない。
- 他の PR との干渉: main とは衝突しない。#685 とは `bindings/python/src/errors.rs`、`crates/ooxml-pptx/src/error.rs`、
  生成物 `pml.rs`、ADR-0012 の note が衝突する（PR 本文の予告どおり。後から入る方が main を取り込み、生成物は再生成する）。#686 とは衝突しない。

## Findings
### m1（Minor）: 空き idx の探索がスライド自身の placeholder の idx を見ない
- 根拠: libreoffice/slide-sections.pptx の slide1 に、レイアウトに無い `p:ph type="body" idx="12"`（孤立した placeholder）を足し、
  `add_slide_number(Some(rect))` すると、新しい `sldNum` も `idx="12"` になる。同じスライドで idx が重なる。
  `free_placeholder_idx` はレイアウトの idx だけを集めている。この場合は rect が明示されているので位置の解決には影響しない。
  タスク仕様も「レイアウトの idx と重ならない」としか書いていない。
- 修正案: スライドの `p:ph@idx` も使用済みの集合に入れる（テストを 1 件追加）。

### m2（Minor）: レイアウトの `sldNum` に `idx` が無いと、`idx="0"` を明示して書く
- 根拠: テンプレートのレイアウト 2 の `sldNum` から `idx="12"` を消して `add_slide_number(None)` すると、`<p:ph type="sldNum" sz="quarter" idx="0"/>` を書く。
  idx 0 は title と共有になり、resolve が rect を取れるのは `IdxTieType`（同じ idx の中で type が一致したもの）で決着するからにすぎない。
  また、idx の読み方が resolve とずれている。slide_number.rs は空白を trim し、パースできなければ 0 にする。
  resolve.rs の `ph_of` は trim せず、パースできなければ `None`（idx では照合しない）にする。
- 修正案: レイアウトの `idx` が無いときは `idx` を書かずに type で照合させるか、resolve と同じ規則で idx を読む。

### m3（Minor）: AC の後ろに置く場合の拒否（`UnresolvedSibling`）にテストが無い
- 根拠: slide_number.rs:71-82 は text_box.rs のチェックの写しで、`tests/slide_number.rs` には、この経路を通るケースも bytes 同一の確認も無い
  （プローブ P5 では正しく拒否し、bytes 同一だった）。チェックを消す変異を入れても、このファイルのテストは落ちない。
  `has_shape` と `direct_child` も text_box.rs と重複している。
- 修正案: 末尾に shape を含む AC を置いた fixture で `Err` と bytes 同一を確かめるテストを足す（共通化は任意）。

### n1（nit）: キャッシュする番号が `p:presentation@firstSlideNum` を見ない
- 根拠: `a:t` は `index + 1` 固定。PowerPoint は開くときに計算し直すが、キャッシュをそのまま描くビューアでは番号がずれる。同梱の fixture でこの属性を使うものは無い。
- 修正案: `firstSlideNum`（既定 1）を足すか、ADR の note に「位置 + 1」と制限を明記する（後者は既に書いてある）。

### n2（nit）: `type` を完全一致で比べている
- 根拠: `ST_PlaceholderType` は xsd:token なので、`type=" sldNum "` もスキーマ上は有効。それを見落とし、2 つ目を作れてしまう。resolve も同じ比べ方なので、一貫はしている。
- 修正案: 対応しないなら不要。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）

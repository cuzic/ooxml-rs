# PR #913 レビュー（Opus, round 1）

対象: loop-du6 @ 3d6f3e259fa941f09496b2f60c9f1e2f61bf0d04

## 結論（先に）
JS 側の対応付けは upstream 9.21.0 と一致している。対象は instance と restart の振り分け（`listKey`）、各 instance がすべての設定レベルを上書きすること（`start` の既定は 1）、bullet の 9 レベル、`ListParagraph` の優先順位、マーカーの highlight を落とすこと、マーカーの jc の対応付け。
ID の重複とぶら下がりも、JS と Rust の両方で拒否されている。手で入れた変異 14 件のうち 12 件はテストで落ちた。
ただし Major が 2 件ある。番号付き段落ごとに `apply_list` が story を索引し直すので、#859 で線形にしたビルドが二次に戻っている。また、読み込んだ base での番号付けの経路にテストが無く、2 つの変異が生き残る。
converged: no。

## 前ラウンドの解消状況
初回のため無し。

## Findings

### M1（Major）: 番号付き段落があるとビルドが二次になる（#859 の線形ビルドが元に戻る）
- 根拠: `doc.rs` の `build_with` は、一括追加の後に、番号付き段落ごとに `doc.apply_list` を呼ぶ。`apply_list`（`numbering.rs:464`）は毎回 `self.reindex(story)` を実行する。
  release 版の wasm を Node で計測した結果: 番号付き段落 3000 件で `Packer.toBuffer` が **9050 ms**、同じ数の通常の段落では **81 ms**（スクラッチのプローブ、`numbered 3000 9050 ms / plain 3000 81 ms`）。
  ADR-0038 の "Linear build (#859)" は、blank の base で二次になる経路を消したことを記録している。この PR は、最もよくあるリストの用途でその経路を戻している。
  du-common には「API が足りなければ ooxml-docx に実装せず、Open questions に書いて止まる」とあるが、PR 本文に Open questions は無い。ADR note の known difference に 1 行（"Applying lists reindexes the story once per numbered paragraph"）書いてあるだけ。
- 修正案: ooxml-docx に一括の API が要る。たとえば `NewParagraph` に numPr を持たせるか、索引の作り直しを 1 回で済ませる `apply_lists`。それを Open question として owner に上げる。
  owner が known difference として受け入れるなら、その判断と計測値（3000 件で 9 s）を ADR note に書く。

### M2（Major）: 読み込んだ base での番号付けの経路にテストが無い（変異 2 件が生き残る）
- 根拠: blank の `document.xml` には段落が 0 件あるので `first == 0` になり、JS の e2e は常に blank を使う。そのため次の 2 つの変異が、Rust のテスト（23 件）にも Node のテスト（36 件）にも引っかからない。
  - R10: `doc.paragraph(first + i)` を `doc.paragraph(i)` に変える。読み込んだ base では numPr が **base の既存の段落**に付き、エラーにならずに誤った出力が返る。
  - R9: `write_numbering` の `plan.base.is_none() &&` を外す。読み込んだ base の abstractNum 1 と num 1 が別のリストでも、bullet がそれを再利用し、エラーにならずに誤ったリストを指す。
  ADR note は "Loaded bases always get fresh ids" と約束しているが、それを確かめるテストが無い。
- 修正案: Rust のテストを 1 本足す。base には、段落を数件と、bullet ではない abstractNum 1 / num 1 を持たせる。plan は `default-bullet-numbering` と同じ 9 レベルの定義と、番号付き段落にする。
  確かめること: 新しい ID が使われる、numPr が追加した段落にだけ付く、base の段落とリスト定義が変わらない。R9 と R10 で落ちることも確認する。

### m1（Minor）: `numbering: { reference: 'default-bullet-numbering' }` が、別の段落の内容によって成功したり失敗したりする
- 根拠: プローブの結果。bullet の段落が無い文書では `UNKNOWN_NUMBERING`、`bullet: {}` の段落が 1 つあると Ok になる（`numbering.mjs:667` で定義を足す条件が `b.list?.bullet` だけ）。upstream は常にこの定義を持つ（`numbering.ts:235-356`）。codex のレビューの P2 と同じ指摘。
- 修正案: 定義を足す条件を `b.list?.bullet || b.list?.reference === bullet` にする。

### m2（Minor）: upstream にあって契約の外の形が `UNSUPPORTED_OPTION` にならない
- 根拠: `numbering.reference` に定義オブジェクトを渡す形（upstream の paragraph-level definition）も `numbering: false`（upstream は `numId 0` を書く）も `INVALID_VALUE` になる。
  一方、ADR note には "Inline definitions … give `UNSUPPORTED_OPTION`" とあり、du-common には「契約外の option は `UNSUPPORTED_OPTION`」とある。
- 修正案: `listRequest` で、オブジェクトの `reference` と `numbering === false` を `UNSUPPORTED_OPTION` にする。

### m3（Minor）: blank の bullet を再利用する判定の一部にテストが無い
- 根拠: 次の 2 つの変異が生き残る。
  - R7: `def.reference == "default-bullet-numbering"` の条件を外す。
  - R8: 再利用の条件から `overrides == [(0, 1)]` を外す。
  JS の出力では常に条件を満たすので、直接の plan からしか届かない。
- 修正案: Rust のテストを足す。別の参照名で同じ 9 レベルの定義と、上書きが異なる num の場合に、新しい ID が使われることを確かめる。

### m4（Minor）: レベル 9 の拒否が known difference に書かれていない
- 根拠: upstream は `level > 9` だけを throw する（`level.ts`）。つまりレベル 9 は書ける。PR は JS と Rust の両方で 0〜8 に限っている。
  これは安全側で、Word とも合っているが、ADR note に記載が無い。
- 修正案: du6 の note の known differences に 1 行足す。

### n1（nit）: J6（`list.bullet ? 0 :` を外す変異）が生き残る
- 根拠: 違いが出るのは、`numbering.reference` に bullet を明示して `restart` を付けた後に `bullet` の段落が来る場合だけ。実害はほぼ無い。

## upstream との照合（問題なし）
- `listKey` と `currentRestartedLists`（`properties.ts:592-617`）: instance を明示したときは restart を無視する。restart は段落オブジェクトに付くので、同じ段落を再利用すると同じリストになる。restart の後で instance を省いた段落は、restart で始まったリストに続く。モデルテストの 5 ケースで一致を確かめた。
- `createConcreteNumberingInstance`（`numbering.ts:404-447`）: すべての設定レベルに `startOverride` を付け、`start` の既定は 1。bullet の参照は `[[0, 1]]`。
- ID: blank の abstractNum 1 / num 1 が upstream の bullet に当たり、config から作るものは 2 以降になる。upstream の採番の順と同じ。
- Err なら出力しない: Rust は `to_bytes` の前に `Err` を返す。JS はコンストラクタで throw し、記録は残らない。

## 変異（手書き、コミットしない）
落ちた変異:
- JS: J1（restart を無視）、J2（instance があっても restart する）、J3（上書きをレベル 0 だけにする）、J4（レベルの検査を外す）、J5（bullet の定義を常に足す）、J7（custom でも `ListParagraph` を付ける）、J8（重複した参照名を許す）
- Rust: R1（上書きを空にする）、R2（ilvl を常に 0 にする）、R3（blank の再利用を外す。Node の e2e で 1 件落ちる）、R4（段落の ilvl の検査を外す）、R5（上書きのレベルの検査を外す）、R6（重複した参照名を許す）

生き残った変異: R7、R8（m3）、R9、R10（M2）、J6（n1）。

## 他の PR との干渉
- #911（du5）と #917（du12）は、`contract.mjs`、`normalize.mjs`、`plan.rs`、`doc.rs`、`plan.schema.json`、ADR-0038、テストでこの PR と重なる。
- **注意**: #911 は `CONTRACTS['styles.paragraph'] = CONTRACTS.Paragraph.filter(...)` で契約を派生させている。この PR とどちらもマージされると、段落スタイルの option として `numbering` と `bullet` が契約に入り、何も書かれずに捨てられる。
  後から入る方の PR で、この 2 つを filter から除くか、`UNSUPPORTED_OPTION` にすること。

## 手元で回したもの
- `cargo test -p ooxml-docx-wasm --all-features`: 緑（plan.rs 23 件）
- `packages/docx/build.sh` の後に `node --test packages/docx/test/docxjs-*.test.mjs`: 36 件すべて通過（python-docx は既存の venv のものを使用）
- `gen-contracts.mjs --check`: rc=0

## 判定
converged: no（Blocker 0 / Major 2 / Minor 4 / nit 1）

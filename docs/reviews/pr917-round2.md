# PR #917 レビュー（Opus, round 2）

対象: loop-du12 @ e2bfe4176b5b7f010c9c8abc8dfeb45922e0244e

## 結論（先に）
round 1 の M1 と m1–m4 は挙動で解消した。M1 は、手書きの変異 2 つ（`plan.rs` のスイッチの取り違えと leader の取り違え）を
新しい e2e が落とすことを確かめた。修正で増えた拒否（`beginDirty: false`、空白だけ・引用符・`\` を含むスイッチ値）は、
どれも round 1 時点で Packer が必ず落としていた入力を呼び出し時に前倒ししただけで、upstream の demo と spec が普段使う値
（`" - "`、`"Figure"`、`"part title"` など）は通る。ただ 1 点、`cachedEntries[].href` の名前検査が upstream spec の
`_Toc001` を拒否する（安全側、Minor）。converged: yes。

## 前ラウンドの解消状況
- M1: 解消。e2e `TOC instruction text is exact for all 16 switches and each tabLeader` が 16 スイッチを別々の値で pack し、
  `instrText` を完全一致で比べ、5 つの `tabLeader` の `w:leader` を排他的に確かめる。変異で確認:
  - `caption_label` ↔ `caption_label_including_numbers` の入れ替え → この e2e が落ちる（node 30 pass / 1 fail）
  - `Leader::Hyphen` → `TabLeader::Dot` → 同じ e2e が落ちる（30 / 1）
  - range の取り違え（round 1 の変異 2）は値 `1-2`/`2-3`/`1-4` が別々なので完全一致で落ちる（読みで確認）。
  - JS の空文字スイッチ削除は model テスト `dropped.switches` の `deepEqual({})` が押さえる。
- m1: ADR-0038 note の known differences に記録（`heading-entries.ts:540-546`、batch API が要ること）。合意どおり。
- m2: 解消。`cachedEntries: []` は `fromHeadings`（model テスト、ADR note も更新）。
- m3: 解消。`beginDirty: false` は呼び出し時に `UNSUPPORTED_OPTION`、quote できない値は `INVALID_VALUE`、
  `href` は `hyperlink` のときだけ読む（無いときは捨てる）。ADR note に列挙。
- m4: 解消。`ownCopy` が列挙不可の独自キーも写して `options` で拒否する（model テスト）。e2e の配置 assert は
  SDT の後ろの `<w:bookmarkStart` で比べるようになった。

## upstream 9.21.0 との突き合わせ（新しい拒否）
- `beginDirty: false`: upstream では spec（`table-of-contents.spec.ts:653`）が Formatter で使うだけで、demo は使わない
  （demo は `features.updateFields` で制御）。本 PR では round 1 から `StaleFieldRisk` で成功経路が無かったので、
  前倒しは挙動の後退ではない。
- 空白だけ・`"`・curly quote・`\`・制御文字: upstream の demo/spec の値（`"A"`〜`"S"`、`" - "`、`"Figure"`、`"Table"`、
  `"MySpectacularStyle"`、`"part title"`、`"Heading1"`）はすべて受理（プローブで `" - "` と `"Figure"` を確認）。
  round 1 では G10 の `quote` が Packer で落としていた値と同じ集合。

## Findings

### m1（Minor）: `cachedEntries[].href` の名前検査が `_Toc…` を拒否する
- 根拠: `new TableOfContents('T', { hyperlink: true, cachedEntries: [{ title: 'I', level: 1, page: 1, href: '_Toc001' }] })`
  → `INVALID_VALUE cachedEntries[0].href`（プローブ）。upstream spec（`table-of-contents.spec.ts:360-361, 610`）は
  `_Toc001`/`_Toc123` をそのまま `w:anchor` に書く。Word の TOC が張るリンク先は `_Toc` の隠しブックマークなので、
  既存の TOC から cache を写す普通の使い方で当たる。JS の正規表現（`normalize.mjs`）は G10 の検査
  （`crates/ooxml-docx/src/toc.rs:228-236`、ADR-0011 の add_bookmark の名前規則）を写したもので、round 1 から Packer で
  同じ入力が落ちていた（新しい後退ではない）。Err で出力が無いので安全側。G10 自身は見出しから `_Toc1` を anchor に書く。
- 修正案: href は既存ブックマークへの参照なので、先頭の `_` を許す（G10 と JS の両方）。今回直さないなら known differences に
  「`_Toc` で始まる href は拒否」と明記し、follow-up にする。

### 他の open PR との干渉
- #911（du5）、#913（du6）、#930（du4）、#931（du10）が `normalize.mjs` / `plan.rs` / ADR-0038 に触る。いずれも同じ M1 の
  別 unit で、マージ順に main を取り込めば足りる。

## 確認したこと
- 手元: `cargo test -p ooxml-docx-wasm --all-features`（24 + 2 pass）、`bash packages/docx/build.sh`（heavy.sh 経由）後の
  `node --test packages/docx/test/docxjs-*.test.mjs` 31/31 pass。変異は戻した。
- CI（`gh pr checks 917`）: test/clippy/codegen、DOCX package tests、libreoffice、changes すべて pass（他は skipping）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

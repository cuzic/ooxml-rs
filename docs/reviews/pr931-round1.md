# PR #931 レビュー（Opus, round 1）

対象: loop-du10 @ 9d1b42199dd130318c3c942ab868d7b7496986f3

## 結論（先に）
converged: no。ループの最後の Codex レビュー（P1: 前方リンクの CR LF でフィールドの位置がずれる）は直っておらず、
プローブで再現した（M1）。さらに、フィールドの位置補正・リンクの rPr・読み込んだ base の Hyperlink スタイル追加の
3 経路は、手書きの変異を入れても Rust テストと e2e がどちらも落ちない（M2）。
rId、bookmark の start/end と id、PAGEREF/SEQ の instrText、Err ⇒ 無出力は問題なかった。
main（d4744152）とは `git merge-tree` で衝突しない。

## 前ラウンドの解消状況
round 1 なので、ループ内の Codex レビュー（`herdr-cocla/jobs/447c5222…`、`c5dfcd57…`。後者が最後）を確認した。
- 447c P1 未知の anchor より位置の拒否が先に出る: 直った（`link_refusals` にテストあり）。
- 447c P1 Hyperlink の basedOn に Default Paragraph Font を入れる: 実装済み。ただしテストが無い（M2 の R3）。
- 447c P2 `AmbiguousStyle` が `STYLE_AMBIGUOUS` にならない: 未修正（m1）。
- 447c P2 入れ子 bookmark の id が閉じた順: ADR note に既知差 (6) として記録しただけ（m3）。
- 447c P3 / c5df P2 ADR note の「後続段落への参照は UnknownBookmark」が実装と食い違う: 未修正（m2）。
- c5df P1 CR LF で補正量が 1 ずれる: **未修正**（M1）。
- c5df P2 Default Paragraph Font の候補を `find` で先頭に決める: 未修正（m1）。

## Findings

### M1（Major）: 後続段落の bookmark へのリンクのテキストに `\r\n` があると、同じ段落のフィールドが黙って後ろへ移る
- 根拠: `apply_later`（`doc.rs` の `let shift … text.len()`）は、後から入れるリンクの分の補正に plan の文字列の
  バイト長を使う。ところが `insert_hyperlink` の `map_text` は `\r\n` を `<w:br/>` 1 個（`text()` では 1 文字）にするので、
  補正が 1 大きくなる。プローブ `[r("A"), hyperlink{anchor:"later", "B\r\n"}, r("C"), seq F, r("D")]` + 次の段落に
  `bookmark later` は `Ok` を返し、出力は `A [B<br/>] C D SEQ` になる（plan では SEQ は C と D の間）。
  同じ形で `"Bé"`（多バイト文字）は正しい位置に入ったので、ずれるのはテキストを写像する時に長さが変わる場合
  （`\r\n` など）。`Ok` で並びが黙って変わる。
- 修正案: 補正量は plan の文字列から計算せず、リンクを入れる前後の `text_len` の差を使う。テストに `\r\n` を含む前方リンクを足し、XML の並び順を確かめる。

### M2（Major）: 新しい 3 つの経路を壊しても、Rust テストと e2e がどちらも落ちない
- 根拠: `doc.rs` に変異を 1 つずつ入れて `cargo test -p ooxml-docx-wasm --lib doc::tests` を回した結果:
  - R1: `let offset = l.offset + 0 * shift;`（後から入れるリンクの分の補正を消す）→ 通る
  - R2: `place_link` の `format_run` を消す（リンクの run の rPr、例えば bold が消える）→ 通る
  - R3: `based_on: None`（§4 の Default Paragraph Font の解決を消す）→ 通る
  - R4: `ensure_hyperlink_style` を呼ばない（読み込んだ base に Hyperlink スタイルが無い場合）→ 通る
  - R5: 空の base でリンクのスタイルを外さない → `links_bookmarks_and_fields` が落ちる（これだけは捕まる）
  
  R1+R2+R4 を入れた wasm を `packages/docx/build.sh` で作っても、`node --test packages/docx/test/docxjs-*.test.mjs`
  は 34/34 通った（変異なしも 34/34）。原因は次の 3 つ。
  - e2e と Rust テストのフィールドは、段落の末尾にあるか、前に後から入れるリンクが無い。
  - リンクの run の書式は `contains` でしか見ていない。readback もリンクの run の書式を返さない。
  - 読み込んだ base にハイパーリンクを入れるテストが 1 つも無い。base は空の base を保存したもので、Hyperlink スタイルを最初から持っている。
- 修正案: 次の 3 つのテストを足し、R1〜R4 がそれぞれ落ちることを PR 本文に書く。
  - (a) 前方リンクの後にフィールドがあり、さらにその後にテキストがある段落。XML の並び順を確かめる。
  - (b) リンクの run が `<w:b/>` を持つこと。
  - (c) Hyperlink スタイルも Default Paragraph Font も持たない base に、ハイパーリンクを入れる。
    スタイルが追加され、basedOn が Default Paragraph Font の id になることを確かめる。名前が `Hyperlink` のスタイルが 2 つある base は `STYLE_AMBIGUOUS` になることも確かめる。

### m1（Minor）: Hyperlink スタイルの拒否コードと、Default Paragraph Font の解決が §4 と違う
- 根拠: `ensure_hyperlink_style` は `"AmbiguousStyle"` を返すが、`packer.mjs` の `buildError` は `UnknownBookmark` と `BookmarkExists` しか
  変換しないので、JS には `AmbiguousStyle` のまま届く（ADR-0038 §4 では `STYLE_AMBIGUOUS`）。また Default Paragraph Font は `find` で最初の
  1 つを取るので、同じ名前が 2 つある場合や型が違う場合でも拒否しない。
- 修正案: Default Paragraph Font の候補は Hyperlink と同じく全件を数えて判定し、`AmbiguousStyle → STYLE_AMBIGUOUS` の変換を足す。

### m2（Minor）: ADR note の既知差 (1) が実装と食い違う
- 根拠: note には「A reference to a bookmark in a *later paragraph* is `UnknownBookmark`」とある。
  しかし Rust の `link_refusals`（`forward`）でも、e2e の `two` でも、後続段落への参照は成功する。
  実際の制限はこの 3 つ。
  - 段落の最初のテキストより前に置くと `UnsupportedInUnit`。
  - bookmark の中に置くと `UnsupportedInUnit`。
  - bookmark の境界の直後で、後ろにまだテキストがあると `UnsupportedInUnit`。
- 修正案: note を実際の制限に書き換える。

### m3（Minor）: 入れ子の bookmark の id が閉じた順になり、範囲が同じだと XML の入れ子が plan と逆になる
- 根拠: プローブ `bookmark o [A, bookmark i [B], C]` は o=2, i=1。du-common の「Rust allocates ids in plan order」と違う
  （note には既知差 (6) と書いてある）。`bookmark o [bookmark i [B]]` では、出力が
  `start i, start o, B, end o, end i` になり、plan で外側の o が XML では内側になる。範囲が同じなので、読み手への実害は小さい。
- 修正案: Open の順に名前を集めて、全部を閉じてから開いた順に `add_bookmark` する。できなければ、du-common との差を owner の判断として記録する。

### m4（Minor）: `javascript:` と `file:` の URL も外部リレーションシップとして書かれる
- 根拠: プローブで、`javascript:alert(1)` と `file:///etc/passwd` が `TargetMode="External"` のまま `Ok` になった。
  ADR-0011 §4 は RFC 3986 の scheme ならどれでも受け付けるので、upstream（`hyperlink.ts`、検査なし）とも合っており退行ではない。
  ただし ADR-0038 の du10 note はこれに触れていない。
- 修正案: note に「scheme は制限しない（ADR-0011 §4、upstream と同じ）」と明記する。拒否リストを入れるかは owner が決める。

### m5（Minor）: ExternalHyperlink を囲む Bookmark を JS は受け付けるが、Rust が `UnsupportedContext` で拒否する。note の拒否一覧に無い
- 根拠: プローブ `bookmark b [r("pre"), hyperlink{url}]` → `UnsupportedContext /…/inlines/0/name`（「the run is inside w:hyperlink」）。
  出力は無い（Err ⇒ 無出力）。ただし、コードは変換されないままで、note の拒否一覧にも載っていない。
- 修正案: note の open questions に足すか、JS の `bookmark()` で先に `UNSUPPORTED_OPTION` にする。

### nit
- e2e が `UnsupportedInUnit` と `InvalidValue` を Rust の名前のまま期待している。JS に届くコードが、2 つだけ大文字（`UNKNOWN_BOOKMARK` など）で
  残りは Rust 名、と混ざっている。du 全体で揃えるなら別の Issue にする。

## 確認して問題なかったこと
- rId: リンクごとに新しい rId になる（rId8, rId9）。r:id はすべて rels にあり、重複も無い。読み込んだ base でも rId8 から続く。
- bookmark: start と end の id はすべて対になっている。読み込んだ base（id 1, 2）の後は 3 から振られる。名前の重複は大文字小文字を区別せずに拒否される（plan 内は `BookmarkExists`、base とは `DuplicateBookmarkName` を変換）。
- PAGEREF/SEQ（upstream `links/pageref-field-instruction.ts`、`run/sequential-identifier-instruction.ts`）:
  - upstream と同じく、フィールドは begin(dirty)、instr、separate、end で、キャッシュした結果を持たない。
  - 引数を引用符で囲むのは note の既知差 (2) にある。
  - 存在しない bookmark への PAGEREF は `UNKNOWN_BOOKMARK` になる。
  - `x" \p "` のような引数の注入は `InvalidValue` で拒否される。
- `features.updateFields`: true のときだけ settings が変わる。e2e と Rust の両方で確認した。
- Err ⇒ 無出力: `build` はバイト列を `Ok` でしか返さず、base は `&[u8]` なので変更されない。
- 手元で回したもの: `cargo test -p ooxml-docx-wasm --all-features`（22 passed）、`bash packages/docx/build.sh` の後の
  `node --test packages/docx/test/docxjs-*.test.mjs`（34/34）。clippy は CI に任せた。

## main・他の PR との関係
- `git merge-tree --write-tree HEAD origin/main`（d4744152）は衝突なし。main 側の docx 関連の変更は `ooxml-docx/src/images.rs` と ADR-0011 だけ。
- open の du PR（#930 du4、#917 du12、#913 du6、#911 du5）はすべて `doc.rs`/`plan.rs`/`normalize.mjs`/`contract.mjs`/e2e/ADR-0038 に触る。
  先にマージした PR の後に衝突するので、取り込みは Codex に渡す。du12（TOC）も `settings.updateFields` と `LATER_FIELDS` の `settings` に触る見込みなので、意味の上でも重なる。

## 判定
converged: no（Blocker 0 / Major 2 / Minor 5 / nit 1）

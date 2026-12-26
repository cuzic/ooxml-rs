# PR #699 レビュー（Opus, round 2）

対象: impl/pptx-layout-creation @ b84f196332be04c6015d7c3764b84a174fb960cd

## 結論（先に）
M1 は直った。`layout_mut` は `slide_mut` と同じ `refs.scan_timing(doc.root())` を呼び、アニメーション付きの既存レイアウトで
段落数・文字を変える編集は `AnimatedParagraphs`/`AnimatedCharacters` で拒否され、保存結果はバイト同一。
走査の追加で、timing の無いレイアウトや `add_layout` 直後のレイアウトの編集が誤って拒否されることはない。
main の取り込み（#697 slide size）は手解決なしで、統合後も `add_layout`・`layout_mut`・`set_slide_size` が組み合わせて動く。
converged: yes（Blocker 0 / Major 0）。

## 前ラウンドの解消状況
- M1: 解消。`presentation.rs` の `layout_mut` が `scan_timing` を呼ぶ（`slide_mut` と同じ関数・同じ範囲＝root 配下の全 `p:timing`。
  レイアウトにはコメント部品が無いので `comment_refs` は不要）。プローブ（下）と追加テスト `animated_layout_paragraphs_refuse_like_slides` で確認。
  変異（`scan_timing` 行の削除）でそのテストが落ちる。
- m1: 解消。`ctrTitle` も重複として数える。テスト `centered_title_counts_as_an_existing_title`（`ctrTitle` を外す変異で落ちる）。ADR への note は無い（m1 下）。
- m2: 解消。`add_layout_to_second_master`、`add_layout_creates_a_missing_list_at_its_schema_position`、`layout_field_and_table_cell_links_refuse`。
- m3: 未対応（oracle_cases にレイアウト作成のケースが無い）。round 1 で python-pptx 1.0.2 の手元確認は済み。follow-up でよい。
- nit: 解消（`format_into` + `NumBuffer`、`#[expect]`／引数 7 以下になった 2 関数は属性削除。clippy `-p ooxml-pptx` 緑）。

## 確かめたこと（問題なし）
プローブは手元のテストとして一時的に足し、コミットしていない。
- poi/sample.pptx の slideLayout1 に `p:spTgt spid="25"` + `p:txEl/p:pRg` → `set_text("a\nb\nc")` が `AnimatedParagraphs{25}`、
  `p:charRg` → `set_text("zz")` が `AnimatedCharacters{25}`。どちらも `to_bytes` がバイト同一。
- 過剰拒否なし: `bldP` の build 省略（whole）と `build="whole"` の shape は段落数を変えられる。`build="p"` の 25 があっても別 shape 16 は編集可。
  timing の無い既存レイアウトの shape 25 も編集可。
- `Presentation::new_with` の既定サイズと 9,144,000×6,858,000 の両方で、`add_layout` → `add_placeholder(Body)` と `add_text_box` の
  複数段落 `set_text` → `add_slide` → `set_slide_size(12,192,000×6,858,000)` が `Ok`、再読込して `layout_mut` も開ける。
  `add_layout` の新レイアウトは座標を持たない雛形なので、#697 の template 拡縮と干渉しない。
- 取り込み b84f1963: `git show --remerge-diff` は空。#692 は round 1 の base に既に入っていた。bindings の errors.rs に新しい variant の対応あり。
- `cargo test -p ooxml-pptx --all-features` と `cargo clippy -p ooxml-pptx --all-targets --all-features -- -D warnings` は手元で緑。
  CI は Rust 本体・libreoffice・Windows binding 等がレビュー時点で pending（python-pptx T3 read-back・Linux binding は pass）。
- 他の open PR で `ooxml-pptx/src` の同じファイルに触れるものは無い。

## Findings

### m1（Minor）: M1・m1 の挙動変更が ADR-0036 に記録されていない
- 根拠: ADR-0036 §3 は「layout transitions and timing」を範囲外と書くだけで、`layout_mut` が timing を走査して
  `AnimatedParagraphs`/`AnimatedCharacters` を返すこと、§4 の `DuplicatePlaceholder` が `ctrTitle` も数えることが無い（PR 本文にも無い）。
- 修正案: ADR-0036 の post-acceptance note に 2 点を追記する。

### m2（Minor）: round 1 m3 の持ち越し（python-pptx オラクルにレイアウト作成のケースが無い）
- 修正案: follow-up Issue で oracle_cases に `add_layout` + 全 kind の placeholder + `add_slide` を足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

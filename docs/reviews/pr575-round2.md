# PR #575 レビュー（Opus, round 2）

対象: perf/xlsx-rebuild-narrow @ 7ab372875416539843f6780614ceb4f8d86340eb（差分 fd7f3b4f..7ab37287）

## 結論（先に）
converged: yes。M1 の修正（`copy_sheet` の `spill_error &= has_cache`）は、round 1 のプローブと追加のプローブで、
新しく開き直したものと一致した。追加のプローブは、strip されずに残る `#SPILL!`、spill の anchor への値の上書き、
別の anchor の結果範囲に入った `#SPILL!` 数式の 3 つ。
残った指摘は Minor 2 件。1 つは、不正な重なりの入力で `has_cache` が古いまま copy に残る件。
census だけが食い違い、出力のバイト列は変わらない。もう 1 つは、wasm ガードの走査に穴がある件。
`Workbook::new` とスレッドコメントの `SystemTime::now` は、wasm クレートからは到達しない。

## 前ラウンドの解消状況
- M1: 解消。`a_stripped_spill_cache_does_not_survive_a_narrowed_rebuild` と `mutant_stale_spill_error_is_killed` が pass する。
  変異（1 行を戻すもの）がテストで落ちることも確かめた。手元のプローブ（コミットしていない。結果は下記）も一致した。
- m1: おおむね解消。ガードはクレート全体を走査し、呼び出しとパスの両方を拾う。ただし `#[cfg(test)]` の付いたフィールドの後で走査が止まる（下記 m2）。
- n1: 解消。ADR note (e) に calcChain、sst キャッシュ（`kept_sst` のとき）、5 つ目の変異、ガードが入った。

## Findings

### m1（Minor）: 別の anchor の結果範囲で strip された数式セルの `has_cache` が、狭めた copy に古いまま残る
- 根拠: `plan_strip` は、結果範囲（`deps.results` の rect）に入るセルのキャッシュを位置で消す。
  そのセルが数式セルで、自身は dependent でない（`plan.fids` に入らない）と、census の `has_cache` は true のまま残る。
  whole rebuild と rebase はシートを読み直すので、この値を false に直す。copy_sheet は直さない。
  M1 の修正は `spill_error &= has_cache` で、`has_cache` 自体が正しいことを前提にしている。
  プローブ（手元のみ）: `narrow_base` の Sheet1!G2 を次の 2 セルに差し替えた。
  - `<c r="G2"><f t="array" ref="G2:H2">Sheet2!A1+1</f><v>3</v></c>`
  - `<c r="H2"><f>1+1</f><v>2</v></c>`

  Sheet2!A1 に `set_number` を書いた後、`add` と `move` では `fresh_diff` が H2 の `has_cache: true != false` を返す。
  既定の `VERIFY_NARROW` を有効にすると、`verify_narrow` が panic する。`rename` は Sheet1 を stage するので一致する。
  後続の書き込み（round 1 の手順 5）のバイト列は、開き直した場合と一致した。
  `has_cache` を読むのは `plan_strip` だけで、tree にキャッシュが無ければ何も消さないからである。
  H2 が `#SPILL!` の場合は `Prec::Everything` なので dependent になり、fids から下がる。この場合は一致した。
  入力は Excel が書かない不正な重なり（数式セルが別の配列数式の範囲内にある）である。
- 修正案: strip を当てる 2 箇所（`finish_calc_with` と `apply_steps` (vii)）で、strip した位置にある census セル
  （`census.at(sheet, at)`）の `has_cache` を下げる。あるいは、fids 以外の数式セルを位置で strip したシートを disturbed にする。
  上の入力を `spill_session` 型の回帰テストにする。ADR note (c) の「session が保つ」前提にも 1 文足す。

### m2（Minor）: `wasm_guard::library_lines` は、`#[cfg(test)]` の付いたフィールドの後のライブラリ行を読み飛ばす
- 根拠: 読み飛ばしの終わりは、深さ 0 での `;` か、開いた `}` で深さ 0 に戻ったときだけである。
  `#[cfg(test)]\n    a: bool,`（構造体のフィールドや構造体リテラルのフィールド）では、`,` で止まらない。
  続く `}` で深さが負になり、次に深さ 0 で `;` が現れるまでライブラリの行を落とす。
  合成の入力 2 つ（`struct S { #[cfg(test)] a: bool, b: u8 }` の後の `fn f() { let t = Instant::now(); … }`、
  リテラル版も同じ）は、どちらも hits が 0 になった（期待は 1）。
  実ファイルでも、テストモジュールより前の行がこの穴で落ちる。
  - `journal/state.rs`: 87–104
  - `rebase.rs`: 130 行目以降で計 221 行
  - `workbook.rs`: 236 行目付近から（`#[cfg(test)]` の正当な item を含め、計 217 行）

  現 head に違反は無い。grep では、ライブラリ経路で時計を読むのは `KNOWN` の 2 件だけだった。
- 修正案: 深さ 0 の `,` と、深さが負になる `}` でも item の終わりとする。上の 2 つの形を `the_guard_sees_what_it_must` に加える。

## SystemTime（`KNOWN` の 2 件）の到達性
- `Workbook::new()` は、wasm から到達しない。`ooxml-xlsx-wasm` の `create` と `create_empty` は、
  JS から受け取った `epoch_seconds` で `Workbook::new_at` と `new_empty_at` を呼ぶ。
  ライブラリ内で `Workbook::new()` を呼ぶのはテストだけである。
- スレッドコメントの `timestamp.unwrap_or_else(SystemTime::now)` も到達しない。
  wasm クレートはスレッドコメントの API を一切 bind していない（`threaded` や `reply` の参照が無い）。
- したがって既存の wasm panic は無く、Node テストで覆う経路も無い。
  ただし、将来スレッドコメントを wasm に出すときは、timestamp を必須にする必要がある。これは note に残す価値がある。

## 確認したこと（問題なし）
- census の各欄の出所を `census.rs::finish_cell` で確かめた。
  - `kind`、`range`、`volatile`、`ambiguous_group`、`text` は `f` から、`dynamic` は `cm` から、`vm_cells` は `vm` 属性から来る。
  - `strip_cells` が消すのは `v`、`is`、`t` だけで、`f`、`cm`、`vm` は残す。
  - キャッシュから来るのは `has_cache` と `spill_error` だけである（`has_cache` の穴は m1）。
- プローブ（add、move、rename のそれぞれで、`fresh_diff` と後続の書き込みのバイト列を比べた）:
  - strip されずに残る `#SPILL!`（別シートへの書き込みだけ）: 一致した。
  - spill の anchor に `set_number` で値を上書き（census の remove で disturbed になる）: 一致した。
  - 配列の結果範囲に入った `#SPILL!` 数式: 一致した。
- `journal::tests::narrow` 全件と `wasm_guard` 2 件が pass した（`--all-features`）。
  `cargo clippy -p ooxml-xlsx --all-targets --all-features -- -D warnings` もクリーンだった。
- CI: XLSX Node job、TS、PPTX Node、Python（ubuntu と windows）、LibreOffice、各オラクルは緑。
  Rust の test/clippy/codegen ジョブはレビュー時点でキュー待ち（pending）だった。マージ前に緑を確認すること。
- 他の open PR: #276（copy-worksheet）は round 1 の記述のまま。新しい干渉は無い。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 0）

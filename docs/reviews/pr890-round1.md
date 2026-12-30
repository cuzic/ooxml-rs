# PR #890 レビュー（Opus, round 1）

対象: impl/opx-m3-conditional-formatting @ b667bfd1ed67e12c06a987268c647e471bc118ed

## 結論（先に）
Blocker と Major は見つからなかった。`Err ⇒ byte-identical`（拒否された呼び出しの `AddDxf` を含む）、shadow から取った
dxf 番号の再現、優先度の計算（openpyxl 3.1.5 `formatting/formatting.py` L61・L75-77 の `max_priority`）、x14 の扱い、
スナップショット読み、Python に dxf 番号が出ないことは、いずれも契約どおり。converged: yes。
ただし PR は main と衝突していて（`bindings/python/src/workbook.rs`、upstream `NOTICE`、ADR-0039、`docs/compat/openpyxl.md`）、
CI がまだ一度も走っていない。マージの前に main の取り込み（Codex）と CI 全緑が要る。取り込み後は scoreboard を `harness.py --write` で作り直すこと。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- **拒否は無変更**: `Journal::add_conditional_format` は dxf 番号を `planned_dxf_index`（`plan_dxf` を適用せずに呼ぶ）で決め、
  `AddDxf` と `AddConditionalFormat(CfMode::Add)` を `multi_op_call` の 1 呼び出しで記録する。後者が拒否されると
  `truncate(entry)` で `AddDxf` も消える。`condfmt_read::tests::a_refusal_leaves_the_bytes_identical`（優先度の衝突、他シートの式。
  どちらも dxf 付き）と Python の `test_refusals_leave_the_bytes_identical_and_the_session_usable` がバイト比較で押さえている。
  Python 側の拒否（`Rule._native`・`DifferentialStyle._native`・範囲の解析）はすべて native 呼び出しの前で、`rule.priority` の
  書き戻しは成功の後。
- **dxf 番号（ADR-0024 §7.1 R4）**: `dxfs` は追記だけで R4 の外にあり、§4.4 のとおり圧縮されない（ADR-0024 L494・L2257
  「`add_differential_format` が返す番号は shadow の番号で、出力の番号でもある」）。`plan_dxf` は状態だけで決まるので、
  再生しても同じ番号になる。`truncate` は後ろを切るだけなので、古い番号を持った op は残らない。同じ dxf の再利用は
  upstream の `DifferentialStyleList.append` の重複除去と同じ。
- **優先度**: upstream の `max_priority` は add の回数（読み込み時の `bind_formatting` → `__setitem__` → `add` の分を含む）で、
  rule が優先度を持たない（`not rule.priority`）ときだけ使われる。削除が無いので「シートの 2007 ルール数 + 1」と一致する。
  x14 ルールは upstream が読み込みで捨てるので数えない。使用中の番号（x14 を含む）を飛ばすのは § 10 の行どおり。c103 の [2, 3, 4] も手で追って一致した。
- **x14**: 独立した x14 ルールは読みで `UnsupportedFeatureError`、add と load は通る。x14 拡張付きの 2007 dataBar は
  基本のルールとして読む（upstream が extLst を捨てるのと同じ）。テストあり。
- **スナップショット / 番号**: 読みは毎回新しいオブジェクトを作る。`dxfId` は書き込みで拒否し、読みでも設定しない。
  読んだルールを別シートに `add` し直す upstream の定番の書き方もそのまま通る。
- **局所性 / 構造編集**: 書き込みは既存の native `add_conditional_format`（sqref は正規化される）を使う。c105 で行挿入に追従する。
- **変異テスト**: PR 本文の 2 つ（`with_dxf(i)`→`with_dxf(0)`、優先度を飛ばすループの削除）で十分。
- **harness**: c100/c102/u52 の expect は fill_type だけが違う（色は同じ）。c103/c104/c105 の理由文と § 10 の行は一致している。

## Findings

### m1（Minor）: どの dxf も指さない `dxfId` を黙って「書式なし」と読む
- 根拠: `condfmt_read.rs` `conditional_formats` は `differential_format_nodes` に無い番号を `dxf: None` にする。
  upstream は読み込み（`bind_formatting` の `_differential_styles[rule.dxfId]`）で `IndexError` になる。
  第三者ファイルでしか起きないが、§ 6 の「読み違いを黙って返さない」に照らすと、書式が付いたルールを書式なしとして返すことになる。
- 修正案: `CfRuleRead` にぶら下がりの印を持たせ、レイヤーで `UnsupportedFeatureError` にする（または Rust の読みで `Err`）。follow-up でよい。

### m2（Minor）: `add` のたびにシート全体の CF を dxf 込みで読む
- 根拠: `ConditionalFormattingList.add` は優先度を決めるために毎回 `native.conditional_formats` を呼ぶ。この読みは全ルールの dxf を
  解決して dict にするので、n 件の add で O(n²) になる。必要なのは `used_priorities` とルール数だけ。
- 修正案: 優先度の材料だけを返す軽い読み（または `conditional_formats` に dxf を解決しない引数）を使う。性能の follow-up でよい。

### n1（nit）: Rust の拒否テストの `dxf_count == 1` は、重複除去に隠れて何も確かめていない
- 根拠: `a_refusal_leaves_the_bytes_identical` で拒否された呼び出しの dxf は bold で、最後に成功する add も bold。
  拒否で bold が残っていても、最後の add が同じ dxf を再利用するので数は 1 のまま。直前のバイト比較が本当の検証になっている。
- 修正案: 最後の add を別の書式（italic など）にするか、`before` 直後の `dxf_count == 0` を確かめる。

## Open questions への判断
- **solid の dxf fill を `patternType` なしで書く件**: § 10 の既知の差分として受け入れてよい。修正も owner 判断も要らない。
  fg と bg が同じ（upstream の文書の書き方）場合と bg だけの場合は、Excel で見える色が同じになる。見える色が変わりうる
  場合（fg と bg が違う、fg だけ）は fail-closed で拒否している。違うのは読み戻した `fill_type` だけで（`None` と `'solid'`）、
  色は同じ。native に明示 solid の dxf 形を足すのは、文書化した native の挙動を変えるのに、見た目の得が無い。
  任意の follow-up: よく使われる `PatternFill(start_color=X, fill_type='solid')`（fg だけ）を upstream で書いたファイルを、
  Excel VM でどの色に塗るか確かめる。fg の色なら、拒否をやめて bg=fg の patternless で書ける。
- **`del ws.conditional_formatting[rng]` 未対応**: 既知の差分として受け入れてよい（fail-closed、§ 10 に記載）。
  M3 の範囲は「書き込みと読み」で、削除には ADR-0024 の新しい Journal op（2007 ルールの削除）が要る。必要になったら、
  ADR note と op を伴う follow-up Issue にする。今は owner 判断は要らない。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

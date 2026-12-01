# PR #248 レビュー（Opus, round 1）

対象: impl/xlsx-ej-j1d @ d92a7c8c63dedf9159db2e342c36275f7b2714ca

注記: このラウンドのレビュアーは、直前に同じ worktree で main の取り込み（d92a7c8c）と衝突解消も行った。
解消の中身（View 読み取りの settle/Broken 入口、barrier op による echo の終了）はマージコミットの
メッセージにある。自分の解消をレビューしているので、その部分は特にプローブで確かめた。

## 結論（先に）
echo のキー索引（スタイルグループ単位の終了、R1 で飛ばした op の echo、R2 の復元後も echo が続くこと）、
F12 の style 読み取り、`dimension` は ADR-0024 §4.3・§6.1・§6.3 と oracle 2 の View 則どおりに動く。
oracle 1 の生成器による 400 のランダムセッションで、`dimension()` は save が書く値と一致し、
読み取りを毎 op 後に挟んでも save の出力はバイト単位で同じだった。
converged: yes（Blocker/Major なし）。Minor 3 件は follow-up でよい。

## 前ラウンドの解消状況
初回ラウンドなので、なし。

## 確かめたこと（プローブ。コミットしていない）
- 同じセルへの書き込み → 元の値への書き戻し（R2 が復元する）: `echo_seq` は書き戻した op の seq を返す。
  §6.1 どおり、echo は後の書き込み・id の消滅・構造 op でだけ終わり、復元では終わらない。
- `write_cells` の要素: その要素が echo される（`Echo::Write(Number(1.0))`）。数式は入力の綴りのまま
  echo される（`"=sum(a1:a2)"`）。rich string も生の入力から返す。
- セッション xf が露出しない: `mutant_expose_session_xf` を倒すテストがあり、Base の xf と同じ内容に
  なったスタイルは `Base(i)` を返す（重複排除と整合）。
- ランダムセッション（`case_s()` と `drive()`、fault なし、400 ケース）: シートごとに `dimension(s)` と save 後の
  `<dimension ref>` が一致した。また `after_op` フックで毎 op 後に全 View 読み取り（echo、style_index、
  resolved_style、dimension）を挟んでも、save のバイト列は同じだった（読み取りに副作用なし）。
- 書き込みの途中で panic した直後の読み取り: settle を通る（マージで追加。`mutant_view_no_settle` を倒す
  テストあり）。settle しないと `dimension` は `Poisoned` を返していた。

## Findings
### m1（Minor）: 範囲外のシート番号で `dimension(sheet)` が panic する
- 根拠: `j.dimension(9)`（シートは 2 枚）が `canonical.rs:340` の `self.sheets[sheet]` で
  index out of bounds の panic になる。`style_index(9, ..)` は `Err(Op(NoSuchSheet))` を返す。
  crate 内の API で、save は有効なシートしか回さないので今は到達しない。
- 修正案: `grown_dimension` を呼ぶ前に `worksheet_by_index(sheet)?` で検査するか、`sheets.get(sheet)` を使う。

### m2（Minor）: J1d の挙動が ADR の post-acceptance note に記録されていない
- 根拠: save で echo 記録・キー索引・raw input を消すこと（§10.1 は「echo は save 後も残る」と言い、Delivery で
  J3 に回している）、マージで決めた barrier op の echo 規則（echo しない。ただし state を変えた対象セルの
  `Content` の echo は終わる）、View 読み取りが Broken を拒否して settle すること。PR 本文とマージコミットにしかない。
  AGENTS.md は「新しい挙動変更は ADR の note か PR 本文に」と言う。
- 修正案: ADR-0024 の post-acceptance notes に J1d の項を足す（3 点を書く）。

### m3（Minor）: `dimension` と save の一致を確かめるコミット済みテストが固定の 7 ケースだけ
- 根拠: `tests/view.rs::dimension_scenario`。上記の 400 ケースのランダムプローブは通ったが、コミットされていない。
  barrier op（`add_table` のヘッダ、`merge_clearing`）や行列の op が混ざる場合は固定ケースに無い。
- 修正案: oracle 1 の `drive()` を使った proptest（`dimension` と save の一致、読み取りの副作用なし）を
  `tests/view.rs` に足す。

### n1（nit）: `echo` の `write_cells` 分岐にある「最後の要素が勝つ」というコメント
- 根拠: `view.rs` の `rposition`。同じセルを 2 回含む `write_cells` は `DuplicateCellWrite` で拒否されるので、
  その場合は起きない。
- 修正案: コメントを「セルごとに要素は 1 つ（重複は拒否）」に直す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）

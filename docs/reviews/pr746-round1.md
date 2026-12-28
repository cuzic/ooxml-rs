# PR #746 レビュー（Opus, round 1）

対象: impl/opx-style-sheet-writes @ d5b1c2e7358d6d99987cfa2607305208eb954d00

## 結論（先に）
G-W2–G-W4 は既存の op への薄い写像で、拒否はすべて `Err ⇒ byte-identical`、座標も Rust 0-based / Python 1-based で正しい。
G-W1 のスタイル一括は「セルごとに 1 op ＋ 拒否で `truncate`」で、拒否時の無変更は（未コミットの op が先にある場合も）成り立つ。
ただし 1 回の公開呼び出しが複数の op になり、その途中への `truncate` が受け付けられる。これは ADR-0024 §10.3 の呼び出し境界の規則に反する（M1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
round 1 のため無し。

## 確認した点（指摘なし）
- **トランザクションとコミット**: `style_cells` の `entry` は呼び出しの入口の `current_seq()` で、入口から `truncate` までの間にコミット（`to_bytes`）は起きない。
  したがって `entry >= commit_mark` で、`TruncateBeforeCommit` には届かない。Python の `transaction()`（`TxnOps { seq: current_seq, rollback: truncate }`）の中でも、
  一括の `truncate(entry)` はトランザクションの入口より後で止まるので、外側のロールバックと干渉しない。
  `truncate` は Rust 側の `generation` を進めるが、binding に Python 側の世代カウンタはまだ無い（§ 2 の値の世代は互換層の仕事）。
- **既存の all-or-none 機構**: `write_cells` は単一の `OpKind::WriteCells` op で原子的にしている。スタイルには同等の複数セル op が無いので、
  新しい op を作らずに済ませるなら `truncate` 以外の手は無い（ADR-0039 § 7 も「既存の op の上」）。手段の選択自体は妥当。M1 は境界の扱いの問題。
- **Err ⇒ byte-identical**: プローブ（スクラッチの別 crate、PR head にリンク）で、`write_cells`・`set_font`・`insert_rows`・`merge` を未コミットのまま積んだ後、
  4 セル目で拒否される `set_font` を呼び、同じ前処理だけの双子と `to_bytes()` が一致した。`first > last` の列範囲、幅 NaN、
  範囲外の `freeze_panes`、単一セルの merge、不正な罫線スタイル（`"bogus"`）も `Err` でバイトが変わらない。
- **座標**: `cell_arg` / `row_arg` / `column_arg` は既存の 1-based → 0-based 変換を使っている。Python テストの「4 行目、B:C 列」で確認済み。
  `freeze_panes(rows, cols)` は個数なので変換は不要。
- **merge と Q1**: `clearing=True` が既定で `MergeClearing` に写る。被覆セルの値と数式を消し、スタイルは残す（`range.rs` L490–495）。Q1 (A) に一致する。
- **binding の論理（ADR-0023 §10）**: 引数の写像だけ（範囲の展開、色の 16 進、`pattern="none"` → `NoFill`、`Font` の `color/family/scheme` を `None` にして宣言した項目だけ書く）。
  検証はすべて Rust 側にある（幅 0–255、高さ 0–409、罫線スタイル、範囲外）。
- **Open question 2（逐次 API とのバイト差、中間 xf）**: Journal は ADR-0024 F12 により内容で xf を作るので、これは既知の性質。見た目のスタイルは同じ。止める理由にならない。

## Findings

### M1（Major）: スタイル一括の途中への `truncate` が受け付けられ、ADR-0024 §10.3 の呼び出し境界の規則に反する
- 根拠: ADR-0024 §10.3「`truncate(seq)` … accept only a `seq` at a call boundary … A `seq` inside a call is refused with `TruncateInsideCall`」。
  `call_end(seq)` は今も `Some(seq)` を返すだけ（`truncate.rs` L115–117。post-acceptance note では「flush ができるまで到達しない」）。
  この PR で初めて、1 つの公開呼び出しが複数の op になった。プローブ:
  `let e = j.current_seq(); j.set_num_format(s1, &[A1, A2, A3], "0.0")?; j.truncate(e + 1)` → `Ok(())`。
  A1 だけが書式付きの状態が残る。これは公開 doc の「all applied or none」にも、`current_seq` の doc の「transaction の入口に戻す」の前提にも合わない。
  ADR-0024 §7.1（R1）の「複数の op を持つ呼び出しは全体としてだけ飛ばす」も、この呼び出しには適用されていない。
- 修正案: 次のどちらか。
  (a) 呼び出しの終わりを記録し（`call_end` を本物にする）、途中の `seq` を `TruncateInsideCall` で拒否する。テストと変異も付ける。
  (b) セルごとに独立した呼び出しとして扱うと決め、ADR-0039 か ADR-0024 の post-acceptance note に書く（設計判断なので Open questions に上げる）。
  あわせて公開 doc の「all or none」を「拒否は何も残さない」に直す。
  新しい複数セルのスタイル op を作る (c) は、ADR-0039 § 7 の「既存の op の上」を越えるので、選ぶなら ADR の改訂が要る。

### m1（Minor）: Python の `cells_arg` が範囲を上限なく展開する
- 根拠: `cells_arg` は `"A1:XFD1048576"` を約 172 億個の `CellIndex` の `Vec` にしようとする（約 137 GB）。例外にならず、メモリ確保の失敗でプロセスが落ちる。
  シート全体を指すつもりの入力としてはありうる。
- 修正案: 展開の前にセル数の上限で `ValueError` にする。または Rust 側に範囲を受ける形を足す（ADR-0039 § 8 の S1 の結果次第）。

### m2（Minor）: 一括の途中拒否と `truncate` の経路のテストが薄い
- 根拠: Python の `set_font(..., [(1, 1), (2_000_000, 1)])` は `cell_arg` の変換で拒否され、Rust の一括に届かない。
  このため binding 経由で `truncate` の経路を通るテストが無い。Rust の `a_style_batch_is_all_or_none` は `to_bytes()`（コミット）の直後に呼ぶので、
  未コミットの op がログにある場合（fast path と replay の選択が効く場合）を見ていない。上のプローブでは通った。
- 修正案: 未コミットの `write_cells`・`insert_rows`・`merge` の後で、途中のセルで拒否される一括を呼び、同じ前処理だけの Journal と `to_bytes()` を比べるテストを足す。

### m3（Minor）: 行の高さを消す手段が無いことを ADR に記録する（Open question 1 の判定）
- 根拠: openpyxl 3.1.5 で確かめた（`bin/python -I`）。`column_dimensions["B"].width = None` は `TypeError: expected <class 'float'>` で、上流でも消せない。
  一方 `row_dimensions[3].height = None` は受け付けられ、保存結果は `<row r="3">`（`ht` が消える）。
  よって幅の `f64` は上流どおりで、問題は無い。高さを消す op が無いことは、この PR のスコープ（G-W3 は set だけ）を止める理由にはならない。
  ただし M1 の互換層は `height = None` を `UnsupportedFeatureError` にする必要があり、それがどこにも書かれていない。
- 修正案: ADR-0039 § 7 に高さを消す op（G-W3b など）を gap として足す。足すまでは互換層が fail closed にする、と PR 本文か note に書く。

### n1（nit）: `style_cells` の `call: impl Fn(CellIndex) -> CellCall` は、呼び出し元がすべて `|_|` でセルを使わない
- 修正案: `CellCall` を 1 つ受け取って `clone()` する形にする。

### n2（nit）: 一括の拒否後の `truncate` が失敗すると（replay の失敗、Journal が broken）、元の拒否の理由が `?` で捨てられる
- 修正案: doc に一行書くか、元のエラーを返す。

### n3（nit）: 6 桁の色は binding で `FF` の alpha になるが、openpyxl の `Color("FF0000").rgb` は `00FF0000`
- 修正案: binding はこのままでよい。互換層は 8 桁で渡すこと（バイト比較のため）を互換層の仕様に書いておく。

### n4（nit）: #743（G-R2–G-R4）が同じ `journal/public.rs`・`bindings/python/src/workbook.rs`・`_native.pyi` に触る
- 修正案: 先に入った方に合わせて、もう一方で main を取り込む（衝突は追加どうしの見込み）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 3 / nit 4）

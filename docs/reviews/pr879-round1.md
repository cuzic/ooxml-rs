# PR #879 レビュー（Opus, round 1）

対象: impl/opx-m3-comments @ aba48bdf14dfc24b46dab25e6c3e7c8e02d0f011

## 結論（先に）
仕様（ADR-0039 § "M3 scope" 行 2、共通規則）にほぼ沿っている。サイズの無い note の shape はバイト単位で今と同じになり、
`style` の `width:Npx;height:Npx` は upstream 3.1.5 の `comments/shape_writer.py` `_shape_factory` と同じ形になっている。
`set_comment` は 1 call で、途中失敗も含めて `Err ⇒ byte-identical` になる。ただし、新しい `x:Anchor` の終点計算は、
シートの端のセルに大きいサイズを付けると、グリッドの外の列番号や行番号を書く（M1）。converged: no（Major 1）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（問題なし）
- **サイズ無しの note がバイト同一**: `shape()` の終点は `end_col = left + (x_offset + 128) / 64`、`end_x = (x_offset + 128) % 64`。
  `x_offset` は 15 か 49 で 64 未満なので、`left + 2, x_offset` になり、旧コードと一致する。行の側は式が変わっていない。
  `extent` も旧来の `width:96pt;height:55.5pt` のまま（`vml.rs` L285–297）。
- **upstream との比較**: upstream は `width:{width}px;height:{height}px` を値のまま書き、`x:Anchor` は書かない。
  PR は px の整数で書き、Anchor も書く。どちらの違いも § 10 の行に記録されている（Anchor の行と、サイズの型の行）。
  既定の 144×79 なら、どの端の分岐（`MAX_COLS - 3` 以上の列、最後の 3 行）でも終点はグリッドの中に収まる。
- **Journal（ADR-0024）**: `AddNote` は barrier op で、再生は `ws.add_note(cell, n.clone())`（`journal/op.rs` L1091）。
  サイズは payload ごと再生される。oracle 1 の逐次参照も同じ `add_note` を呼ぶので、等式は変わらない。
  既存 op の payload に field を足すことは、新しい op kind ではない。ADR-0039 の post-acceptance note
  （AGENTS.md の「該当 ADR の note か PR 本文」）に書かれているので、ADR-0024 に別の note は要らないと判断する。
  oracle 1 の生成器はサイズ付きの note を作らないが、barrier の等式はサイズに依存しない。
- **1 call**: `set_comment` は `multi_op_call` の中で `RemoveNote` と `AddNote` を積む。`AddNote` が拒否されると
  `truncate(entry)` で戻る。既存の note がある状態でサイズが拒否される経路は、Python の
  `test_a_size_the_native_refuses_changes_nothing` がバイト同一を確かめている。merged の非 anchor セルは、op を積む前に拒否される。
- **threaded の規則**: `stored_note` は fallback の note を読む。note が無くスレッドだけがあるときは `ThreadedComment` を返す。
  書き込みと `= None` は `RemoveNote` で `ThreadedComment` になり、拒否後のバイト同一もテストされている（`64759.xlsx`）。
- **Open questions**: (1) 代入後の `is` が False になる点（u26）は、読み出しを snapshot にした結果である。行 2 の
  「bound の Comment の後の変更は届かない」と同じ根拠で、§ 10 の行と known-differences に入っているので許容する。
  (2) 読み込んだ note が宣言どおりのサイズを読む点（c84、u29）は、upstream より保存内容が忠実になる方向の違いで、
  § 10 に記録されているので許容する。(3) は m1 を参照。
- CI: このレビュー時点で Python binding（ubuntu）、xlsx table read-back、Node、browser、chunked readers は緑。Rust（test, clippy, codegen）、Python（windows）、libreoffice は pending だった。マージ前に全緑を確かめる。

## Findings

### M1（Major）: シートの端のセルに大きいサイズを付けると、`x:Anchor` の終点がグリッドの外に出る
- 根拠: `vml.rs` L287–291 は、終点を `left + (x_offset + width_px) / 64` と `top + (y_offset + height_px) / 20` で求め、
  上限で丸めていない。旧コードの端の分岐（`col >= MAX_COLS - 3` で `col - 3`、最後の 3 行で `row - 4`）は、
  固定の 128×74 px の箱を必ずグリッドの中に収めるためのものだった。サイズが可変になったので、この不変条件が崩れる。例:
  - `XFD1`（列の index 16383）に `set_comment(..., 300, 79)` を付けると、`left = 16380`、`end_col = 16380 + 349/64 = 16385` になる（最後の列は 16383）。
  - 最後から 4 行目のセル（`_` の分岐、`top = row - 1`）に高さ 100 を付けると、`end_row = row - 1 + 110/20 = row + 4` で、`MAX_ROWS - 1` を超える。
  - 幅は 100000 px まで受け付けるので、`end_col` は最大で約 1560 列先まで行く。

  Excel や LibreOffice がグリッド外の Anchor をどう扱うか（修復ダイアログが出るか）は確かめていない。
  ただし、crate 自身の `plan_note_grid`（`comments/grid.rs` L321–330）は、Anchor の終点にも `band.after` を適用する。
  そのため、この note があるシートで後から行・列を挿入すると、範囲外の index が渡る。
  端のセルのテストも無い（テストは B2 と A1 だけ）。
- 修正案: 終点がグリッドを超えるなら、始点を左（上）へずらすか、終点を最後の列・行で止める。
  どちらも足りないサイズは `InvalidSetting` で拒否する（`Err ⇒ byte-identical` のテスト付き）。
  `XFD1048576` に 300×100 を付けるテストを足す。

### m1（Minor）: merged の非 anchor セルへの `= None` と、そのセルの読み出しが、共通規則にも § 10 にも合っていない
- 根拠: `remove_comment` は merge を見ない（`public.rs` L826–832）。ファイルから読んだ note が非 anchor セルにあると、
  `= None` は拒否されずに note を消す。読み出しもその note を返す。upstream の `MergedCell` はどちらでも
  `AttributeError` か `None` になる。共通規則は「merged の非 anchor セルの comment は `RefusedError`」とし、
  何も無いときの `= None` は no-op としている。PR の open question 3 は、note が無い場合だけを書いている。
- 修正案: note がある非 anchor セルへの `remove_comment` を `MergedCell` で拒否し、拒否後のバイト同一のテストを付ける。
  あるいは今の挙動を残し、§ 10 の c85 の行に `= None` と読み出しを書き足す。

### m2（Minor）: threaded comment のあるセルへの `cell.comment = …` と `= None` の拒否が、§ 10 に無い
- 根拠: upstream 3.1.5 は legacy note を上書きし、スレッドは保存で落とす。PR はこれを `RefusedError` にしている
  （`test_a_threaded_comment_reads_its_fallback_note_and_refuses_writes`）。行 2 が決めているのは読み出しだけである。
  § 10 の最後の行に従えば、upstream が受け付けて Rust が拒否する入力は、決まるまで fail 扱いになる。
  コーパスに該当ケースが無いので、スコアボードには現れない。
- 修正案: § 10 に行を足す（理由: スレッドを黙って失わない、§ 6）。

### n1（nit）: `bindings/python/src/workbook.rs` の新しい 2 か所が `#[allow(clippy::…)]` を使っている
- AGENTS.md の表では `#[expect(…)]` を使う（`vml.rs` 側はそうなっている）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）

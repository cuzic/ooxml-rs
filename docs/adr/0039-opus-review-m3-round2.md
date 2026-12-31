# ADR-0039 § "M3 scope" レビュー（Opus, round 2）

対象: `docs/adr-0039-m3` @ `301d3644`（PR #875）

## 結論（先に）

round 1 の M1〜M5 はすべて解消した。DV は save まで書くのを待たず、登録の時点と変更のたびに書く「live」に変わった。
そのため、save の前後と、commit の後に書き込みだけが失敗するという問題そのものが無くなった。
H と CM は、同じ対象を消してから設定する 1 call で置き換える。RT、CM、IM、DN の Rust の不足も、言い切る形で挙げられた。
新しく見つけた指摘は Minor が 3 つ、nit が 2 つで、どれも実装者が 1 行で従える。**converged: yes**（Blocker 0 / Major 0）。

## 前ラウンドの解消状況

- M1: 解消。save に関わる経路が無くなった。DV は `replace_validation`（古い `sqref` を消して新しいものを足す、1 call）で常にファイルと一致する。
  構造編集の後は切り離す（detach）。読み取りは snapshot である。登録した DV は、書いた後はファイルにあるので、読み取りでも見える。
- M2: 解消。置き換えは 1 call で、対象が無いときの `None` は何もしない。複数セルのリンクは `UnsupportedFeatureError` になる。
- M3: 解消。native のノートのモデルにサイズを加える。ただし x:Anchor について新 m1 がある。
- M4: 解消。`DeclaredFont` の run を書く新しい Part A op を使い、読み取りは `declared_rich_text` を使う。
- M5: 解消。ピクセル数を読み、`add_image` の時点の `img.width`/`img.height` に 9525 を掛ける。BMP、EMF、WMF と、メモリ上で作った PIL の画像は拒否する。
- m1: 一部解消。upstream と同じ数え方で priority を出すようになった。ただし重複の場合について新 m2 がある。
- m2〜m6、n1、n2: 解消。

## Findings

### m1（Minor）: ノートのサイズを style だけに書くと、Excel で見える大きさが変わらない

- 根拠: native は、固定の大きさから計算した `<x:Anchor>` を必ず書く（`comments/vml.rs` L283–288。下端は `y_offset + 74`、右端は `left + 2`）。
  upstream は `x:Anchor` を書かない（`comments/shape_writer.py` L79–112。書くのは `Row`/`Column` と style の `width`/`height` だけ）。
  Excel は、`x:Anchor` があればそれで枠を描く。style の `width:{w}px` だけを変えると、ファイルを読み直したときのサイズは合うので harness は通る。
  しかし Excel では元の大きさのまま表示される。
- 修正案: CM の行に「the anchor's end is computed from the same size」と書く。既定のセルの大きさ（64 × 20 px）で、`74` と `+2` を
  height と width から計算する。own ケースとして、`width=300` のときの `x:Anchor` を確かめる。

### m2（Minor）: upstream の数え方で priority を出すと、既存のルールと重なったときに native が拒否する

- 根拠: priority が 2 と 3 のファイルでは、upstream の `max_priority` は 2 なので、新しいルールは 3 になる（`formatting/formatting.py` L75–77）。
  これは既存のルールと重なるが、upstream はそのまま書く。native は、明示した priority が重なると拒否する（`condfmt.rs` L572–576）。
  利用者が `Rule(priority=n)` で既存の値を指定した場合も同じである。§ 10 に書く予定なのは「ギャップがあると番号が違う」ことだけで、
  この拒否は scoreboard で fail になる。
- 修正案: 重なった場合の扱いを決める。案は 2 つある。(a) `RefusedError` にして § 10 に書く。
  (b) 重ならない次の番号を使って rule に書き戻し、§ 10 に書く。どちらかを選んで行に書き、own ケースにする。

### m3（Minor）: live DV の変更が拒否されたとき、Python 側のオブジェクトの状態が決まっていない

- 根拠: `dv.add("A1")` や `dv.formula1 = …` が native に拒否されることがある。重なりは `ValidationOverlap`（`validation.rs` L263–269）で、
  upstream は DV どうしの重なりを許す。このとき Python の `dv.sqref` だけが先に変わると、次の `replace_validation` の `old_sqref` が
  ファイルと合わなくなる。そうなると、その後の変更はすべて失敗するか、古い範囲が残る。
- 修正案: 「Python 側の状態は native の呼び出しが `Ok` を返してから更新する（拒否されたら属性は変わらない）」と書く。
  DV どうしの重なりの拒否を § 10 に書く。

### n1（nit）: `replace_validation` は、DV を `dataValidations` の末尾へ移す

upstream は、登録した順に書く。`dv.add` を呼ぶたびに、要素の順番が変わる。harness が順番を比べないことを 1 行書く。

### n2（nit）: RT で「session で書いた `CellRichText` はフラグにかかわらずそのまま読む」ための座標の記録

構造編集の後や、ほかの値を書いた後に、この記録をどうずらし、どう消すかを書く。§ 5 の touched coordinates と同じ扱いにすればよい。
`move_range`（unit 8）も、DV の切り離しの対象に入れる。

## Owner への質問

無い。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 2）

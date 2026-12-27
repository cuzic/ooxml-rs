# PR #718 レビュー（Opus, round 1）

対象: fix/xlsx-rename-base-spelling @ 6fa78470d864410c7436b6ee467fea68827ec8be

## 結論（先に）
rename の再パースの後で、rename 前に re-render された `col`/`row`/`c` の Base の開始タグを書き戻し、属性・順序・own-dirty・綴りの好みを戻す。
#672 round 1 の P1 に相当する乱数プローブでは、位置による差が 32 件から 2 件に減った。残った 2 件は既知の epoch の例外である。
接頭辞付き属性（`x14ac:dyDescent`）を持つ行は対象外なので、そのフィクスチャでは差が 47 件から 26 件に減るにとどまった。
これは PR が書いている制限どおりで、Excel が書くファイル（二重引用符・単一空白）では出力に現れない。Blocker と Major は無い。converged: yes。

## 前ラウンドの解消状況
初回（#674 は PR #672 round 1 の範囲外の指摘から起票）。

## 重点の確認

1. **Journal と逐次 API の関係**: オラクル 1 は射影（属性値）で比べ、オラクル 4 は Base との差分を行・パスで許す。
   この PR が変えるのは引用符・空白と、Base に戻した属性の並びだけで、Base との差は減る方向にしか動かない。
   逐次側のリファレンスは既定の policy で動き、復元を通らない。どちらのオラクルの前提も崩れていない。
   ただし、復元を通すかどうかは「shadow かどうか」ではなく `CalcPolicy::Deferred` で決まっている（m2）。
2. **残る位置依存**: 下のプローブを参照。`col`/`row`/`c` の綴りは、接頭辞付き属性が無ければ位置に依存しなくなった。
   `f` の綴りの差はプローブでは出なかった（`<f  aca='0'>` はどちらの順でも Base のまま残った）。
3. **フォールバック**: `restore_base_spelling` は失敗しない（ノード単位でスキップするか、part 全体で素の再パースに戻る）。
   どちらも入力だけで決まるので、replay と truncate でも同じ木になる。呼ばれるのは `change.docs` に入れる前（plan 側）なので、
   後で拒否されたときの `Err ⇒ byte-identical` は保たれる。書き換えるのは、もともと own-dirty（re-render 対象）だったノードの開始タグだけである。
   clean なノードには触れないので、局所性（T1/T1b/T2）も保たれる。P3（save して続ける場合と、開き直す場合）の差は 0 件だった。
4. **ooxml-core の getter**: `RawNode::preserves_attribute_spelling` は読むだけで、既存の `own_dirty()`・`span()` と同じ並びの公開 getter である。
   編集 API は増えない。ADR-0024 の note にも記録されている。問題なし。
5. **性能**: `collect` が空なら、2 回目のパースを経ずに `parsed` をそのまま返す（コードで確認）。
   編集が無いときに増えるのは、書き換えたワークシートを 1 回たどるコストだけである。
   +40% の測定は負荷平均 6.7〜6.9 の下で取られている。比較は同じバイナリで交互に行っているので、差の大きさは信用してよい。

## プローブ（コミットしない。release、各 1,000 ケース）

フィクスチャは `sales_base` に次を加えたもの。
- 二重空白と単一引用符で書いた `col`（H、I:J）、`row`（5、6）、`c`（`A4 s='0'`、`A5 t='n'`）
- `D5 <f  aca='0'>A5*2</f>`
- 任意で、行 5・6 に `x14ac:dyDescent='0.25'`

op は、行・列の挿入と削除、行の hidden/height、列の hidden/width、セル（A4/A5/D5/A8/B6）への bold・`s=0`・数値をランダムに 1〜6 個並べた。
rename は `rename_table` か `rename_table_column` のどちらかを 1 つ使う。比べたのは次の 3 つである。
- P1: rename を k 番目に置いた場合と先頭に置いた場合
- P2: rename 2 回を途中に置いた場合と先頭に置いた場合
- P3: rename の直後に save して続けた場合と、出力を開き直した場合

| フィクスチャ | この PR（P1 / P2 / P3） | 復元を無効にした変異 |
| --- | --- | --- |
| 綴りが標準 | 0 / 0 / 0 | 0 / 0 / 0 |
| 綴りが特殊 | **2** / 0 / 0 | 32 / 0 / 0 |
| 綴りが特殊 + `x14ac:dyDescent` | **26** / 0 / 0 | 47 / 0 / 0 |

差はすべて、引用符と空白を正規化すると一致した（値と順序の差は 0 件）。
- 「綴りが特殊」の 2 件は、どちらも `A5` に rename の前後で書いた場合である（bold → rename → `s=0`）。
  これは `rename_bytes.rs` が `SKIP` で除外している既知の epoch の例外（PR #668 round 1 P3）で、綴りに現れたにすぎない。この PR の欠陥ではない。
- 「`x14ac`」の 26 件は、すべて `row` の開始タグで起きている。例:
  `<row r="7" ht="18" customHeight="1" x14ac:dyDescent='0.25'>`（rename が先）と `... x14ac:dyDescent="0.25">`（rename が後）。→ m1

## Findings

### m1（Minor）: 接頭辞付き属性を持つ `row` は復元されず、位置依存が残る
- 根拠: `rename_spelling.rs` の `restore` にある `plain` 判定で、接頭辞付き属性を持つノードはスキップされる。
  Excel が書く行にはほぼ必ず `x14ac:dyDescent` が付くので、実ファイルの行の多くはこの修正の対象外になる。上のプローブでは 26/1,000 の差が残った。
  Excel 自身の綴りは標準形なので、実害が出るのは、標準でない綴りと接頭辞付き属性を併せ持つ入力に限られる。PR 本文と ADR の note には制限として書かれている。
- 修正案: `write_back` で、属性の QName を `E::ATTRS` から探すのをやめ、live の属性の名前（ns と local）をそのまま使う。
  そうすれば接頭辞付き属性も戻せる（`render_preserved_tag` は接頭辞付きの綴りも扱える）。follow-up でよい。

### m2（Minor）: 「逐次 API は変えない」は正確でない。条件は shadow ではなく `CalcPolicy::Deferred`
- 根拠: `table_rename.rs` の条件は `self.policy == CalcPolicy::Deferred` である。`Workbook::set_calc_policy` は公開 API なので、
  逐次 API の利用者が `Deferred` を選ぶと、復元とそのコスト（rename 1 回あたり +40%）が逐次側にもかかる。
  出力は Base の綴りに近づく方向に変わるだけで、害は無い。ただし ADR-0024 の note と PR 本文の記述が実態と違う。
- 修正案: note を「`CalcPolicy::Deferred` のとき（Journal の shadow と、Deferred を選んだ逐次利用者）」に直す。
  逐次側に効かせたくないなら、crate 内の shadow フラグで判定する。

### m3（Minor）: フォールバック経路にテストが無い
- 根拠: 固定テストには、接頭辞付き属性・未知属性・重複属性を持つノードも、write-back の失敗も出てこない。
  たとえば `plain` 判定を消すと、ノード単位のスキップが part 全体のフォールバック（`q()` が `None`）に変わる。
  このとき、ほかのノードの復元も失われるが、今のテストでは検出されない。
- 修正案: 接頭辞付き属性を持つ行と、復元できる `col` を同じシートに置く。rename の位置によらず、`col` の綴りが戻り、行は再パースのままであることを固定テストで確かめる。

### nit
- n1: `write_back` の own-dirty 化（`{v}_` を書いて戻す）は、`set_attr` が値の妥当性を検査しないことに頼っている。コメントでそう明記するとよい。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 3 / nit 1）

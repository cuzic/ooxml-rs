# PR #535 レビュー（Opus, round 1）

対象: impl/xlsx-ej-c6d @ c81c05b6d8b45f85fe2080cb91085d3a23dd9343

## 結論（先に）
既定を `Rebase` に変える変更は正しい。41513a45 で変わった 2 つの比較は、どちらも実際に等価なものを比べ直しただけで、
古い値を隠すための緩和ではない。`table_names` は表 part の遅延メモで、比較はまだ厳密に効いている。
`sst/@count` は R4 が保存のたびに計算し直すので、出力には届かない（3 種の Base × 8 系列のプローブで、Rebase と
Reopen の出力はバイト単位で一致した）。oracle 12 の seed は origin/main でも同じく失敗するので、この PR の
問題ではない（最小ケースは下に書いた）。Minor 2 件と nit 1 件。converged: yes。

## 前ラウンドの解消状況
（round 1。pr534 round 2 の m1 にあった `!sheet_replaced` のコメントは、rebase.rs:265-273 で正しい理由に直っている）

## 41513a45 の 2 つの比較の判定

### `state_diff` が `table_names` を両側でロードする: 等価（緩和ではない）
- `table_names` は `load_table_names`（tables.rs:460）が表 part の今の木から作る遅延メモ。表を追加すると
  insert され、削除すると remove され、改名すると `None` に戻される。rebase も `None` に戻す（rebase.rs:326）。
- 片側だけメモを持つ例は、ログが空の保存（commit.rs:511）で起きる。この保存は shadow をそのまま残すので、
  拒否された表操作がロードしたメモも残る（seed `cfe83aab…`）。Reopen でも同じ経路を通る。
- live がメモを持つ場合は、fresh 側が木からロードした値と live のメモを比べるので、古いメモは今も検出される。
  逆向き（fresh だけが持つ）の場合、live が木からロードした値と比べる。live の木はバイト比較で確かめられている。
  ロードの副作用（`table_high_water`）は両側で同じように起きる。

### structural の「replay rebuilds the shadow」が `sst/@count` を無視する: 出力では等価（緩和ではない）
- `@count` を出力に書くのは R4 だけ（registry/strings.rs:441-603）。値は `compact_sst_inner` の
  `base.count + (counted - base.refs)`。そうでなければ part を Base のノードに戻す（reset）。どちらでも、
  レジストリが木に先に書いた値（`apply` の `reg.refs`、strings.rs:282）は上書きされるか捨てられる。
  `base_sst` が Some なら R4 は保存のたびに走る（commit.rs:574-579）。次の Base の `count` は、
  Rebase では `sst_counts_after_compaction` が R4 の後の木から読み、Reopen では出力を開いて読む。
  どちらも同じ属性を読む。
- プローブ（コミットしない。`journal/tests/rebase.rs` に足した）。Base は 3 種: 正しい `count="3"`、
  誤った `count="9"`、`count` なし。各 Base で次の 8 系列を Reopen と Rebase の両方で走らせた。
  - 文字列を書いて保存し、数値で文字列を上書きして保存し、もう一度文字列を書いて保存する
  - 数値で上書きして保存し、文字列を書いて保存する
  - 2 回目のセッションで数値の上書き 2 つの後に truncate してコミット位置に戻し、空のログで保存し、文字列を書いて保存する
  - ClearValue
  - セッションの文字列を上書きして R4 で捨てさせる
  - 構造操作で 1 行目を削除する
  - 正味で元に戻る上書きの後に、保存を 2 回続ける
  - 1 回目のセッションで truncate する

  **全系列で、保存ごとの出力はバイト単位で一致した**。保存前の木では値が違う。たとえば Base が `count="9"` のとき、
  Reopen の木は 10、Rebase の木はレジストリの refs の 3 や 4 を持つ。しかし出力はどちらも 10/9/10 になる。
  したがって、テストがこの属性を除いて比べるのは、出力されない途中の値を除いているだけ。
  ただし下の m2 のとおり、空のログで保存した後に shadow が新しく開いた状態と違う場合は 1 つある。

## Findings

### m1（Minor）: ADR note (f) のフォールバック理由の推定が実測と違う
- 根拠: `can_rebase` が拒否した part を記録するプローブを入れ（コミットしない）、
  `oracle12_under_the_default_policy` を release で 300 ケース走らせた。拒否された保存の内訳はおおよそ次のとおり。
  - `xl/metadata.xml`（動的配列の数式を書いたとき。barrier ではなく内容の操作）: 約 35%
  - chart sheet 一式（`chartsheets/sheet1.xml`、`charts/chart1.xml`、drawing と rels。chart sheet を持つ fixture でのシート操作）: 約 25%
  - `worksheets/_rels/sheet1.xml.rels` だけ（ハイパーリンク）: 約 19%
  - 画像（drawing と media）: 約 8%
  - comments と vml: 約 6%
  - table: 約 5%

  note は「comments, tables, drawings などを再描画する barrier 操作が原因らしい」と書くが、最も多いのは
  barrier ではない `metadata.xml` だった。
- 修正案: note (f) にこの内訳を書く。follow-up 1 は、`metadata.xml` とシートの rels（ハイパーリンク）を
  先に広げる順にする。正しさの問題ではない（フォールバックは Reopen なので安全）。

### m2（Minor）: 2 回目のセッションで truncate してコミット位置に戻し、空のログで保存すると、`sst` に dirty が残る
- 根拠: 上のプローブの truncate を含む系列（Base は正しい count と `count="9"` の 2 つ）。Rebase では保存後の
  `check_shadow` が `part xl/sharedStrings.xml holds a dirty node` を返した。原因は 2 つ重なっている。
  レジストリが有効なまま次のセッションに入るので、fast truncate の cell restore が `@count` を refs で書き直す
  （`count="9"` の Base では、Base が 10 なのに木は 4 になる）。そして空のログの保存（commit.rs:511）は、
  shadow を rebase も reopen もせずにそのまま残す。
  出力は変わらない。次の保存では R4 が part を reset するか `count` を計算し直すので、続く出力は Reopen と一致した。
  同じ種類のずれは Reopen にも前からある。1 回目のセッションで文字列を書いてから truncate し、空のログで保存すると、
  文字列キャッシュにセッションの項目が残る（`shared-string cache: [.., "new"] != [..]`）。この PR では、
  2 回目のセッションの始めからレジストリが有効なので、同じことが起きやすくなる。
- 修正案: follow-up にする。空のログで保存した後は「新しく開いた状態と同じ」を保証しないことを ADR に書くか、
  ログが空でも shadow が dirty なら rebase する。oracle 13 の生成器に「truncate してコミット位置に戻し、
  そのまま保存する」の系列を足す。

### n1（nit）: 古くなったコメント
- commit.rs:508-509 は「while the shadow is reopened after a save (A') this has no effect」と書く。既定は Rebase になった。
- mod.rs:166-167 の `DEFAULT_POLICY` の doc は `OOXML_SAVE_POLICY=rebase` しか挙げていない（今は `reopen` も読む）。

## 指定された観点ごとの確認
- **既定の切り替え**（観点 2）: 本番には `SavePolicy` を切り替える手段が無い。`initial_policy` の環境変数は
  `#[cfg(test)]` の中で読み、`set_save_policy` は crate-private。したがって、公開の `Journal::to_bytes`/`save`、
  Python の U8 トランザクション（bindings/python/src/workbook.rs は公開の `Journal` を使う）、bench は
  すべて Rebase を通り、vouch できないときは Reopen に落ちる。保存後に shadow を読む呼び出しは、oracle 12/13 の
  white-box 比較（新しく開いた状態との一致）で守られている。例外は、上の m2 に書いた空のログの保存だけ。
  CI の python ジョブ（ubuntu と windows）は緑。
- **ADR note**（観点 4）: (c) の数値は PR 本文と一致する。+10 ms / +92 ms は C6b note（l.1038-1039）の値で、
  C6a の 5.46x/5.49x と 6.05x/6.10x は c6 の計画の記録と一致する。decisions 1-4 は designer の決定
  （2026-12-07）どおり。(f) の内訳は m1 を参照。
- **oracle 12 の seed**（観点 5）: origin/main（3dc01faa、既定は Reopen）で `cc a085a8e0…` を
  `sequential_equals_shadow` に入れると、同じ `dimension: sheet 0: no cell differs, yet Some("A1:B2") is not the Base's Some("A1:A2")` で
  失敗する。**この PR の問題ではない**。最小ケース（main で確かめた）:
  `Case { fx: Oracle("A1:A2"), ops: [Barrier(Link { r: 8, kind: 0, text: 1 })] }`。
  中身は、範囲 B1:B2 に URL のハイパーリンクを付け、表示文字列 "x" を指定する操作。
  B1 には Base の時点ですでに共有文字列 0 の "x" が入っていて、狭い Base の dimension（A1:A2）の外にある。
  保存すると dimension が A1:B2 に広がるが、述語は「値が変わったセルは無い」と見る。sequential と Journal の
  出力は一致する（(iii) は通る）。したがって、dimension の述語と、「値を変えない書き込みでも dimension を広げる」
  挙動のどちらが正しいかを決める問題になる。`text: 0`（表示文字列なし）か `Oracle("A1:C5")` では通る。
  Style の操作は無くても再現する。別の issue にする。

## 検証の記録
- journal スイート（PR head、debug、既定の feature）: `cargo test -p ooxml-xlsx --lib journal`: 610 passed、0 failed、25 ignored（PR 本文の数と一致する）
- CI: Python binding（ubuntu と windows）、XLSX package（Node と TypeScript）、docx/pptx/openpyxl の read-back、libreoffice は緑。`test, clippy, codegen --check` はこのレビューの時点でまだ pending（マージ前に確かめること）
- 他の open PR との干渉: #491（journal/commit.rs と mod.rs）は同じファイルに触るので、取り込みで衝突する可能性がある。#507 は dimension の証拠を扱う PR で、上の seed の issue と関係するかもしれない。#516 と #531 は置き換え済み（閉じるのはコーディネーターの仕事）

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

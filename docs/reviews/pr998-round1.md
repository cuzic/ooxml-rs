# PR #998 レビュー（Opus, round 1）

対象: impl/pptxgenjs-m2-zorder @ 86ccc2ef35db93edff562786d10df8319e49e6ce（stacked on #994）

## 結論（先に）

converged: yes。`ShapeMut::bring_to_front` は小さく、要素のバイト列をそのまま移し、拒否では何も変えない。
pptxgenjs@4.0.1 と placeholder・通常の図形を混ぜた 6 通りの呼び出し順で比べ、ours の spTree の順は
すべて上流と一致した。並べ替えは `layout.defined` のスライドだけで、読み込んだレイアウトのスライドは
テストで順が変わらないことを確かめている。残るのは、埋めていない非テキスト placeholder の順についての
note の言い過ぎと、Rust テストが `p:sp` の移動しか通していない点（どちらも Minor）。

## 前ラウンドの解消状況

なし（round 1）。

## 確かめたこと

- **上流との順（wasm を自分でビルドして比較）**: master に rect 1 つと placeholder 3 つ（title、body、footer）。
  各スライドの spTree の順（ph の種類と文字）は、上流と ours で次のとおり一致した。
  - placeholder が先: `PT | 図形 | T1 | 空 body | 空 foot`
  - 間: `図形 | PB | T1 | 空 title | 空 foot`
  - 後で、ほかと交互: `T1 | PF | 図形 | PT | 空 body`
  - placeholder を 3 つ続けて: `T1 | PF | PT | PB`
  - placeholder なし: `T1 | 空 title | 空 body | 空 foot`
  - slideNumber あり: `PB | T1 | 空 title | 空 foot | sldNum`（スライド番号は最後）
  - 同じ placeholder に 2 回: 上流は 2 つの図形を書く。ours は 2 回目を `INVALID_VALUE` at `placeholder` で拒否する
    （この PR より前からの挙動、`normalize.mjs:1140`）。
- **局所性と関係**: 移動は core の same-part move で、要素のバイト列は変わらない。id・名前は変わらず、
  `p:timing` などの参照は id で結ぶので影響しない。`TableSession` と `Guard` は shape id で持つので、
  path の変更で古くならない。プローブ（コミットしていない）で次を確かめた:
  - 末尾に `p:extLst` がある spTree: 移した図形は `extLst` の前に入り、`extLst` は最後のまま。
  - `p:grpSp` を移すと子ごと移る。保存して読み直した id の順も期待どおり。
  - 改行とインデントのある spTree では、元の位置の空白は残り、移した要素は前に空白なしで入る。
    描画と意味には影響しない。
- **Err ⇒ byte-identical**: グループ内（`UnsupportedContent`）と、図形を含む `mc:AlternateContent` が後ろに残る場合
  （`UnresolvedSibling`）はテストあり。どちらも `staged` の複製で試し、失敗時は元の文書に触れない。
  `mc:AlternateContent` の中の図形は、`shape_mut_by_id` の時点で `InsideAlternateContent` で拒否される
  （プローブ）。すでに最前面なら何もしない（テストあり）。
- **出力が変わる範囲**: `in_call_order` は `Layout::Defined` のスライドで、placeholder を埋める図形にだけ効く。
  レイアウト側の `apply` は `false`。scoreboard で変わったのは demo_table 9、9.1、9.2（fail → pass）だけで、
  M1 の 10 枚と生成ケース 343 / 354・489 / 489 は変わらない。読み込んだデッキのレイアウトで順が変わらないことは
  `defined_layout_placeholders_in_call_order` の後半が確かめている。
- **スコア**: 45 + 3 = 48、demo_table 32 + 3 = 35。`known-differences.json` は変わっていない。CI の harness と
  scoreboard、python-pptx の T3 read-back、Rust の test / clippy / codegen は 86ccc2ef で緑
  （Windows の Python binding と libreoffice はレビュー時点で実行中）。

## Findings

### m1（Minor）: 埋めていない非テキスト placeholder は、ours では先頭に残る。「空のスロットも上流どおり」という note は言い過ぎ
- 根拠: 上の master に `type: 'pic'` の placeholder を足して比べると、上流は空の pic を末尾の空スロットの列に
  書く（`… | 空 body | ph[obj] | 空 foot`）。ours は `add_slide` で複製した位置（spTree の先頭）に残る
  （`ph[pic] | PT | …`）。`withPlaceholders` が空スロットの plan オブジェクトを足すのは `title` と `body` だけで
  （`index.mjs:39`）、ほかの種類は動かない。空の placeholder はスライドショーでは描かれないので、差は編集画面の
  重なり順だけ。ADR-0037 の note「M2 z-order unit」の「Empty slots are plan objects at the end …, so they also
  follow upstream」は、テキストの種類（title、body）にしか当てはまらない。
- 修正案: note を「title と body の空スロット」に限定し、pic・chart・tbl・media の空 placeholder は複製の順のまま
  と書く（直すなら、埋めていない placeholder を末尾へ送る処理を follow-up に）。

### m2（Minor）: Rust のテストは `p:sp` の移動しか通していない
- 根拠: `move_as!` は `Shape`、`Picture`、`GraphicFrame`、`GroupShape`、`ConnectionShape`、`ContentPart` の 6 つに
  分かれるが、`tests/add_shape.rs` の 2 つのテストは `p:sp` だけを移す。たとえば `pml::Picture` を一覧から消す変異は
  どのテストでも落ちない（その図形は `UnsupportedContent` になる）。プローブでは `p:grpSp` も正しく移った。
- 修正案: `p:pic` か `p:graphicFrame`（表）と `p:grpSp` を 1 つずつ移すテストを足し、子と id が保たれることを見る。

### n1（nit）: 長さ 3 でない path の拒否の文言が「inside a group」だけ
- 根拠: `let [csld, tree, index] = self.path[..] else` の分岐は、グループ内以外（将来の入れ子）も同じ文言になる。
  今は `mc:AlternateContent` の中は `shape_mut` で先に拒否されるので、実際に出るのはグループだけ。
- 修正案: 任意。

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

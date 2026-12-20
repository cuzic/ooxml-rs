# PR #659 レビュー（Opus, round 1）

対象: test/xlsx-journal-copy-harness @ e3bf960b0bffc29bdd2a1b81b40477078147182a

## 結論（先に）
harness の 2 つの変更（oracle 1 で複製先に carried marks を写すこと、oracle 11 の生成器に `copy_sheet` を足すこと）は正しい。本物のバグを隠してもいない。例外は下の m1 の緩和で、これは PR 本文に正直に書かれている。
Open question の 2 つの差は、どちらも再現した。原因は 1 つで、**ライブラリが ADR-0031 §6.2 に従っていない**。§6.2 は「C7 canonicalizes those cells at the save as it does on the source」と書いているが、複製先のセルには C7 が実質的に効いていない。
したがって、§6.1 の「許される差」に加えるより、ライブラリを直すのが筋である。ADR がすでに決めているので、owner の判断事項ではない（owner への報告は要る）。
converged: yes（Blocker 0 / Major 0）。ただし、m1 の Issue を作って、`shortcut:` と ADR の note からその Issue を参照すること。

## 前ラウンドの解消状況
初回。発端の観察（`docs/reviews/pr652-round1.md`「範囲外の観察」: 複製先に `DimensionCarries` が写らない）は、この PR の `DimensionCarries::copy_sheet` と固定ケース `a_copy_takes_the_sources_carried_dimension` で解消している。

## 検証

### 1. harness の変更が本物のバグを隠していないか
- **carried marks を写す時点**（`Pair::step`。copy 自身の epoch を `observe` した後）: ライブラリの `copy_marks` は、元のシートの「tracked で differs のセル ∪ carried のセル」を複製先の `Carry` にする（`journal/copy.rs` L110–123）。
  harness は、copy が閉じる epoch の `observe` で current difference を `must` に移してから写す。だから、両者が写す集合は一致する。
  同じ epoch のうちに R2 で戻されたセルは、どちらの側でも写らない。`may` も写すが、`may` は許容の上限なので、検出力は失わない。
- **失敗した splice の後の copy を P だけで判定すること**: 拒否された splice も id を引く（ADR-0024 §5.1、再利用しない）。一方、モデルとプローブはその id を見ない。だから、id で引く述語は copy の id を取り違える。
  P と bytes の比較は残っているので、妥当な縮退である。固定ケース `a_copy_after_a_refused_splice_is_held_to_p` もある。
- **`Sheet1` のブロックが copy をまたがないこと**、**数式の write-back は copy より前に構造操作が無いときだけ**: どちらも、またいだ場合は copy がブロックの途中の状態を正しく引き継ぐので、noise の定義（ブロックの終わりで元の状態に戻る）の外になる。除外は正しい。
- **`copy_cells` の走査範囲**（行 0..16、列 0..8）: 範囲外のセルは `None => continue` で飛ばすだけである。誤りにはならず、件数が減るだけ。

### 2. Open question: 2 つの差を再現した（プローブ。コミットしていない）
`oracle_workbook("A1:C5")`、`copy = copy_sheet(0 → "Cp0", 2)`。Journal の save。

| 操作列 | `Sheet1` のセル | `Cp0` のセル |
| --- | --- | --- |
| (1L) `C1=7, C1 Font(bold), C1 StyleIndex(0), copy` | `<c r="C1"><v>7</v></c>` | `<c r="C1" s="0"><v>7</v></c>` |
| (1F) `C1=7, copy` | `<c r="C1"><v>7</v></c>` | `<c r="C1"><v>7</v></c>` |
| (1L を save してから copy して save) | — | `<c r="C1"><v>7</v></c>` |
| (2L) `A5 Fill, A5 StyleIndex(0), A4 Font(italic), copy` | `A4 s="4" t="b"` | `A4 s="4" t="b"` |
| (2F) `A4 Font(italic), copy` | `A4 s="4" t="b"` | **`A4 t="b" s="4"`** |

注目すべき点が 2 つある。
- 形 2 では、**noise の無い F の側**の複製先が正準でない順序になる（元のシートは C7 で `s t` の順に直る）。
- 形 1 では、「copy → save」と「save → copy → save」で複製先の bytes が違う。

どちらも、oracle 11 の noise に限らない履歴依存である。

**原因**（`canonical.rs` `plan`、`base_has_s`。`sheet_ops/copy_sheet.rs` L122–155）:
`copy_sheet` は、元のシートの現在のテキストを patch し、それを parse し直して複製先の part を作る。だから、複製先のセルはすべて clean な node で、span は複製先自身の初期テキストを指す。
Commit の C7 は、複製先の inherited cells を `c7_cells` で受け取る（`Carry` で changed set に入っている）。しかし、`plan` は `!cell.subtree_dirty()` の node を飛ばす。dirty でも、`base_has_s` は複製先の初期テキストを読むので、`s="0"` を「Base に `s` がある」と判定する。
形 2 の L で正準になったのは、R4 の番号の付け直し（5→4）が `s` を書いて node を dirty にしたからである。F では番号が変わらないので、clean のまま残る。
つまり、C7 が効くかどうかが R4 の偶然で決まっている。ADR-0031 §6.2 は `base_s = None`（「no Base」）としていて、これは C7 の「`s` が `xf` 0 なら外す」に当たる。

**600 ケースの調査**（PR のヘッドの `acase_s`、debug。プローブで `noise_copied` の除外を外して数えた）:
- `noise_copied` で、かつ strict で、かつまたぎ無しのケースは 51 件だった。
- そのうち 45 件は byte 一致した。
- 残りの 6 件は、すべて複製先の worksheet だけが違った。差は `s="0"` の残りで、`<c r="D3" s="0"/>` 対 `<c r="D3"></c>` のように C7 の自己閉じの規則の差も伴う。
- 属性順の差は、この 600 件には出なかった（形 2 は固定ケースでは出る）。

### 3. 推奨（Open question への回答）
- **Excel での意味**: 同じである。`s` が無いことと `s="0"` は、どちらも `xf` 0 を指す。属性の順序は XML の意味を持たない。P は等しく、利用者に見える差は無い。
- **ロスレス往復（ADR-0001）**: 複製先は新しい内容で、失われる Base の bytes は無い。だから ADR-0001 の違反ではない。
  問題になるのは、ADR-0024 oracle 11 の「同じ epoch の中では byte 一致」と、ADR-0031 §6.2 が明記する「C7 は複製先のセルを元のシートと同じように正準化する」の 2 つである。
  §6.1 に許される差を足すことは、ADR-0031 の決定を後から弱めることになる。さらに、「save の位置で bytes が変わる」という性質も認めることになる。
- **直す費用**: 小さい。Commit の C7 の手順で、`Carry { base_s: None }` だけで changed set に入っている複製先のセルを、canonicalize の別の入口に渡せばよい。その入口は (a) clean の判定を飛ばし、(b) 「Base node が無い」として `s` を決める（例: `canonicalize_cells` に「Base なし」のセル集合を渡す）。
  `set_s` と `order_cell_attrs` は、すでにその形のセルには何も書かないので、ほかのセルの bytes は変わらない。
  2 回目の save 以降は、複製先も Base を持ち、carries も消えるので、影響は最初の save だけである。#658（変更していない tree を再利用する）は、編集済みの元のシートについては今までどおり parse し直すので、この経路を変えない。
- **owner の判断が要るか**: 要らない。ADR-0031 §6.2 がすでに決めており、実装がそれに従っていないだけである。Issue（ライブラリの修正。C7 の手書き変異と、上の (1L)(2F)、save → copy の固定ケース付き）を立て、ADR-0024 の例外として Codex ではなく Claude のサブエージェントに渡す。owner には報告だけでよい。
- **この PR の緩め方は暫定として妥当か**: 妥当である。ただし、範囲が必要以上に広い（m2）。

## Findings

### m1（Minor）: ADR の note と `shortcut:` が、この差を「owner の判断待ち」と書いている。実際はライブラリの ADR-0031 §6.2 からの逸脱である
- 根拠: 上の「2」。`docs/adr/0031-xlsx-journal-more-ops.md` に足した note の末尾（「Open question in the PR」）と、`across.rs` の `shortcut:` コメント（「once the owner settles the PR's open question」）。
- 修正案: ライブラリ修正の Issue を立てる。note と `shortcut:` を「C1 の C7 は複製先の clean なセルを正準化しない（ADR-0031 §6.2 からの逸脱、#NNN）。直るまで P と述語で判定する」に書き換え、Issue の番号を入れる。

### m2（Minor）: `noise_copied` の除外が、壊れていない部分の byte 比較まで捨てている
- 根拠: 600 ケースの調査で、除外された 51 件のうち 45 件は byte 一致し、違った 6 件も複製先の worksheet part だけが違った。PR の 2,000 ケースでは 249 件が除外されている。
- 修正案（任意。ライブラリの修正が早く入るなら不要）: 除外するのは複製先の worksheet part の byte 比較だけにする。ほかの part は byte で比べ続ける。

### n1（nit）: 床テストの所要時間
`across_structural_ops_reaches_every_kind` は、main の CI でもすでに「running for over 60 seconds」と出ている（run 50612086986）。xlsx の lib テストは CI で約 49 分かかり、60 秒を超えるテストは数十件ある。テストは並列に走るので、約 70 秒になっても全体の時間はほとんど変わらない。新しい `the_generated_cases_catch_copy_no_inheritance`（300 ケース）も同じ程度である。対応は不要。

## 手書き変異（ライブラリ側。コミットしていない）
テストは `journal::tests::copy`、`tables::a_copy*`、`history::across`（PR の新テストを含む）で回した。
- A: `copy_marks` が style mark を落とす（`style_seq: None`）。
  → **殺された**。落ちたのは既存の `copy::a_style_only_change_gives_the_copy_a_style_mark_only` である。PR の oracle 11（床テストの 600 ケースと copy の変異テストの 300 ケース）と、新しい固定ケースは通った。
- B: `copy_marks` が `base_formula: true` を付ける。
  → **殺された**。落ちたのは既存の `copy::a_copy_after_writes_outside_the_dimension_grows_its_dimension` である。PR の新テストは通った。

oracle 11 は F と L に同じライブラリを使うので、どちらにも同じように効く変異は、構造上 bytes の比較では捕まらない。捕まえられるのは述語の側だけで、この 2 つは述語の範囲にも入らない。これは PR の欠陥ではない。copy の継承の細部は、既存の固定ケースが守っている。
PR 本文の `CopyNoInheritance`（300 件中 21 件で殺された）と `changed_by_sheet` の変異は、それぞれ新しい oracle 11 と oracle 1 が捕まえる。

## 並行する調査との関係
main の CI（90e427fa、run 50612086986）は、`oracle1_with_structural_chart_sheets` で落ちている。依頼にあった「`copy_sheet` 後の strip の記録の欠け」は、この PR の差分には関係しない。
この PR が触るのは `DimensionCarries` と oracle 11 だけで、oracle 1 の strip の記録の照合には触れない。また、oracle 11 の L の記録は Journal 自身から取る（`rec.structural_strips`）ので、「Journal の記録が欠ける」種類の不具合は oracle 11 では原理的に見えない。
したがって、この PR の CI も同じテストで赤になる見込みである。マージの前に、main 側の修正を待つか、失敗が同じものであることを確かめること。

## 他の open PR との干渉
#658（perf: `copy_sheet` が変更していない tree を再利用する）は、`docs/adr/0031-xlsx-journal-more-ops.md` に触れる。`git merge-tree` で衝突は無かった。
#658 は、編集済みの元のシートについては今までどおり parse し直すので、m1 の原因（複製先のセルが clean）は変わらない。

## CI（読んだだけ）
@ e3bf960b の時点で、`test, clippy, codegen --check` は実行中だった。それ以外はすべて成功していた。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

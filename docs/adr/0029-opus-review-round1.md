# ADR-0029 レビュー（Opus, round 1）

対象: `plan/xlsx-drop-reopen` @ `1315c2757cdfe2666749c8efe8989d53963fb815`
（`docs/adr/0029-xlsx-journal-drop-reopen.md`, revision 1。baseline `469794ad` = 現在の main）。
照合したもの: ADR-0024 の §7.2、§7.4 C6、§9.3、post-acceptance notes（J1a、C6b〜C6j、C6f follow-ups、
2026-12-16/17 の保存経路の notes）、main の `journal/commit.rs`（`save`、`save_inner`、`try_rebase`）、
`journal/replay.rs`（`open_shadow`、`recover`）、`rebase.rs`、`workbook.rs`（`load_package`、`rebuild_narrow`）、
`workbook/state_diff.rs`、core の `package/rebase.rs`（`to_bytes_rebasable`、`rebase_of`）と `Package::from_bytes_with`。
spike は回していない（数字の再計測は依頼の範囲外）。

## 結論（先に）

方向（path 2 = core rebase の後に open と同じ作り方で派生状態を作り直す）は妥当で、根拠も筋が通っている。
reopen と path 2 の差は「package を `from_bytes` で読むか、core rebase で作るか」（C6b の package oracle が同値を示す）と
「木を parse し直すか、rebase した木を残すか」（C6b の Layer 2 oracle）の 2 点に絞れ、ワークブック層は同じ `Loaded::load` を通る。
ただし R2 の「`Err` の source は reopen が返すもの」が、今の core の型と「公開型を変えない」の両方を守ったままでは実装できない（M1）。
**converged: no**（Major 1）。M1 を直せば、残りは follow-up でよい。

## 前ラウンドの解消状況

初回のため無し。

## Findings

### M1（Major）: decline 時のエラーの作り方が仕様として閉じていない。R2 の受け入れ条件が実装できない
- 根拠:
  - §4 と Q3 (A) は「source は reopen が返すエラー（`PackageTooLarge`、part サイズのエラー、`StrictNotSupported`、`Malformed`）」で、
    「公開型は変えない」と言う。しかし R2 では reopen を呼ばない。手元にあるのは `RebaseDeclined { part, reason }`
    （`crates/ooxml-core/src/package/rebase.rs:20`）だけで、`#[non_exhaustive]` ではない公開 struct である。
    - `Error::PackageTooLarge { size, limit }` の `size` は `rebase_of` が計算して捨てている（`:132-140`）。
    - `StrictNotSupported(rel_type)` の rel type も持っていない（`:155`）。
    - `RegistryUnreadable` の元の parse エラーは `map_err(|_| …)` で消えている（`:147`, `:151`）。
    - `SpanLimit` を「reopen が返す part サイズのエラー」にする対応は、どこにも書かれていない。
      そもそも reopen がその part を読むのは census シート、`sst`、`styles` などだけで、遅延で読む part なら reopen は `Ok` だった（m3）。
  - 正しいエラーを返すには、(a) core の `RebaseDeclined` にフィールドを足す（公開 struct の破壊的変更。§4 と矛盾する）か、
    (b) decline したときに出力の package メタデータだけを開く（`Package::from_bytes_with(output, shadow.pkg.parse_options())`。
    zip の目録、content types、package rels だけを読み、shadow は作らない）か、のどちらかを決める必要がある。
    ADR はどちらも書いていない。AGENTS.md の「仕様に無い判断が要るときは止める」に当たり、実装者は R2 で止まる。
  - R2 の受け入れ条件「the save is `Err` with the source a fresh `Journal::open` of the reference output reports」は成り立たない。
    `StrictPackage` のテストも `RebaseFails` も、reference output は正常なファイルなので、`Journal::open` は `Ok` になる。
    比べるべきなのは、失敗した（捨てた）出力を開いたときのエラーである。
    また `PackageTooLarge` のテストは shadow の上限を下げて起こすので、同じ上限で開かないと一致しない。
- 修正案: §4 に decline 理由ごとの対応表（理由 → 返す `Error` とその作り方）を足し、(a) か (b) を決める
  （推奨は (b)。公開型は変わらず、作るのは reopen のうち package メタデータの部分だけ。開けてしまったときは
  `Malformed(declined.to_string())`）。R2 のテストは「同じ `ParseOptions` で失敗した出力を開いたときのエラー」と比べる形に直す。

### m1（Minor）: path 2 を「`load_package` と同じ」にする方法が、フィールドを 1 つずつリセットする列挙になっている
- 根拠: 付録 A の `spike_full_rebuild` のリセット一覧には、`load_package`（`workbook.rs:427-474`）が初期化する次のフィールドが無い。
  - `style_registry_revision`。`rebuild_narrow` は registries を捨てるときにこれを進める（`workbook.rs:545`）。
  - `required_extension`、`from_template`、`template_sheet_taken`。
  - `policy`、`validate_strips`、`freeze_dimension`。この 3 つは `configure_shadow` で補われる。
  `workbook_diff` は `style_registry_revision` を比べない（`state_diff.rs:71`）。
  今は保存のたびに `style_comparison.reset()` が走るので害は無いが、「open と同じ」の根拠が手で保つ一覧に依存している。
  Workbook に将来フィールドが増えたとき、ここだけ漏れる。
- 修正案: R1 では次のどちらかにする。(i) core rebase 済みの `Package` を取り出して `Workbook::from_package` で shadow を作り直す
  （構造上、open と同じになる）。(ii) リセットを `workbook_diff` と同じく `..` を使わない分割代入で書き、
  新しいフィールドが増えたらコンパイルが通らないようにする。

### m2（Minor）: 「reopen と同じ結果」の範囲が言い過ぎ。reopen が副産物として保証していた「出力が開き直せる」は、path 2 では木の再 parse の分だけ失われる
- 根拠: rebase した木は parse し直さないので、次の検査は走らない。
  - `max_part_bytes`（census シートだけは `base_counts_and_memo` の読み込みで検査される。PR #611 m1）
  - `max_depth`
  - well-formedness
  - DTD・エンティティの拒否

  それに加えて、C6b (e) が挙げている reopen との違い（空・隣接テキスト項目、CDATA 中の `\r`）が、chart と VML の木にも広がる。
  今の既定経路（vouched rebase）にも同じ性質はあるので、新しい穴ではない。
  それでも §2 の「Every `Err` above is an `Err` today as well」と Consequences の「No ordinary save changes … its result」は、
  「reopen なら拒否していた出力」について成り立たない（今の `Err` が `Ok` になりうる）。
  R1 の「R1 changes no behaviour」も同じ理由で正確ではない。
  20,200 回の強制 run は generator が触る part（シート、workbook、styles、sst、metadata、表、コメント、drawing）しか通らない。
  path 2 だけが受け持つ part（ワークシートのグラフ、VML、背景）の証拠は、2 セッション × 3 保存だけである。
- 修正案: §2 か Consequences に「`Ok` ⇒ 再オープン可能」は C6b の同値性と Q4 の上限で担保するもので、再 parse はしない、と明記する。
  R1 の各固定ケースは 2 回以上保存し、2 回目のセッションで同じ unvouched part をもう一度編集する
  （2 回目の rename でグラフをまた書き換える、ヘッダーの画像を消す、など）。
  そのうえで、前の出力から開いた新しい Journal と比べる（§5 の形）。

### m3（Minor）: §2 の表の「Today」欄が 2 行でコードと合わない
- 根拠:
  - `SpanLimit`: reopen（`Workbook::from_bytes`）が開くときに読むのは、workbook、rels、census シート、`sst`、`styles` などである。
    それ以外の part（グラフなど）が 2 GiB を超えても、今の reopen は `Ok` を返す。
  - `OutputUnreadable`: `new_archive.len() != parts.len()`（`package/rebase.rs:128`）のような不一致は、
    reopen が受け入れることがある（重複名の正規化以外の不一致）。
  
  どちらも、到達するのは writer のバグか、事実上起こらない入力だけなので、判断は変わらない。
  しかし、§4 の「新しい `Err` は 2 つだけ」は 3〜4 つになる。
- 修正案: 2 行の「Today」を「reopen がその part を読むときだけ `Err`」に直し、§4 の新しい `Err` の一覧に加える。

### m4（Minor）: Q4 (A) は新しい `Err` と core の型の変更を伴うのに、§4 と R2 の受け入れ条件に入っていない
- 根拠: Q4 (A) は、今 `Ok` を返している既定経路の保存（census 以外の part が `max_part_bytes` を超える）を `Err` にする。
  そのためには `RebaseDeclineReason` に新しい値（例: `PartTooLarge`）が要る。この enum は `non_exhaustive` なので追加はできるが、
  §4 の「core の型は形を変えない」と矛盾する。R2 の `Err ⇒ byte-identical` テストの一覧にも、このケースが無い。
- 修正案: Q4 (A) を選んだときの差分（新しい reason、新しい `Err`、テスト「上限を下げた shadow で、census 以外の再レンダリング part が
  上限を超える → `Err`、Base はバイト単位で同一」）を R2 に書く。

### m5（Minor）: R2 の受け入れ条件「保存から `open_shadow` を呼ぶ経路が無い（grep）」は、R3 まで `SavePolicy::Reopen` が残ることと矛盾する
- 根拠: R2 の時点では、`SavePolicy::Reopen` がまだテストで選べる（R3 で消える）。Reopen 方式の保存は `open_shadow(output)` そのものである。
  §6 の R2 と R3 の境目を文字どおりに読むと、R2 は通らない。
- 修正案: R2 の条件を「`Rebase` 方式で、fallback として `open_shadow` を呼ぶ経路が無い」に直す。
  もう 1 つの方法として、Q5 で (B)（R2+R3 を 1 本にする）を推奨に変える。R2 は小さく、R3 の削除と同じファイルを触るので、
  分けると方式ごとの差分を一時的に 3 通り（Reopen、Rebase と full、Err）抱えることになる。私は (B) を推す。

### m6（Minor）: 失敗時の replay のコストが書かれていない。§1 の説明も `recover` の動きと少しずれる
- 根拠: §1 (3) は「step 2 で付けた stale mark が残るので、replay で作り直す」と書く。
  しかし `save` の `Err` の経路は `recover`（`replay.rs:198`）を呼び、stale を消して**その場で** replay する。
  失敗した呼び出しの中で、旧 Base の open（100k 行で約 2 s、ADR-0024 の open_cost の note）と、
  ログ全体の再適用（構造操作は 1 本 1.5 s 前後）を払う。
  到達できる `PackageTooLarge` では今も同じコスト（reopen が失敗した後に recover）なので、悪化はしない。
  正しさについては問題が無い。core rebase が壊した shadow は使わず、`self.base`、`base_counts`、`base_sst`、memo は swap までは替わらない。
- 修正案: §3 に「`recover` は同期で、旧 Base の open とログの replay を払う。stale mark が意味を持つのは panic のときだけ」と 1 文足す。

### m7（Minor）: R1 の手書き変異「full の経路が `Loaded::load` を飛ばして古い派生状態を残す」は、指定したケースで死なない可能性が高い
- 根拠: rename は op の時点で `rebuild_narrow` を通るので、保存の直前の shadow のシート一覧はすでに新しい名前になっている。
  「シート名が古いので chart rename のケースで死ぬ」という理由は成り立たない。
  グラフの part から読む派生状態も見当たらない（C6j (b) の一覧）。生き残ると、R1 の受け入れ条件を満たせない。
- 修正案: 変異は、full の経路でしか読まない状態に効くものにする。例として、`bx` か `block` の census を、
  vouched と同じ census の再利用（`CensusReuse`）で作る変異がある。殺すテストも、実際に落ちることを確かめてから指定する。

### m8（Minor）: CI 時間の節約（389 s）は、R1 が CI に足す強制 full の oracle 4 本で大部分が相殺される
- 根拠: 消す Reopen 専用の proptest は、oracle 12 × 2 と bisim × 2 の 4 本。
  R1 は「強制 full で oracles 12、12s、13、13s を CI で既定の件数」走らせるので、ほぼ同じ形の 4 本を足すことになる。
  full の保存は reopen の約 2/3（3.9× 対 6×）で、テスト時間のうち保存が占めるのはその一部である。
  正味の節約は 389 s よりずっと小さい。
- 修正案: Consequences と PR 本文の「CI saves about 389 s」を「Reopen 専用 4 本を強制 full 4 本に置き換える（差は R3 の CI で測る）」に直す。
  あるいは、強制 full を CI では件数を下げて回す、と決める。

### m9（Minor）: S3 の数字は負荷平均 7.1 → 18.1 の中で取ったもの。暫定の値と明記すべき
- 根拠: 32 スレッドの機械で負荷 18 なら飽和はしていないが、run の途中で 2.5 倍に上がっている。
  行ごとの計測順と、各行の負荷が書かれていない。`to_bytes` の倍率で比べることで負荷の影響は一部打ち消されるが、
  後に測った行ほど倍率が大きく出る。
  「reopen の行が 2 回の run で 3% 以内で一致した」は再現性の確認にはなるが、full の行の偏りを否定するものではない。
  AGENTS.md は「負荷が高いときは測り直す」と言う。判断（A 対 B）は ±20% の誤差でも変わらないので、Major ではない。
- 修正案: S3 の表に「暫定。R1 の受け入れ条件で測り直す」と書き、R1 では行ごとに `uptime` を記録するか、行の順を入れ替えて 2 回測る。

### nit
- n1: §2 の `DeferredNodes` の行は「`Err` に加えて `debug_assert!`」と書き、§4 は「新しい `Err` 2 つには、それぞれ `Err ⇒ byte-identical` のテストを付ける」と書く。
  debug ビルドのテストでは、`debug_assert!` が `Err` より先に panic するので、テストが書けない。
  R2 の一覧にも `DeferredNodes` のテストは無い。どちらかに揃える（unreachable なので、`debug_assert!` だけにしてテストを省くのが自然）。
- n2: open な PR #618 が、新しいテストで `SavePolicy`、`set_save_policy`、`outcomes().1`（fallback の数）を使っている。
  R1 の「fallback の数の意味」と R3 の grep 条件は、そのテストが先に入ったときにも成り立つように書く（「R3 の時点の `crates/` 全体」）。
- n3: Q5 の実装者の選択肢について。CLAUDE.md の ADR-0024 の例外（Sonnet サブエージェント）がこの ADR にも及ぶかどうかを、1 文で明記するとよい。
  ADR-0029 は ADR-0024 の save 経路を変える。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 9 / nit 3）

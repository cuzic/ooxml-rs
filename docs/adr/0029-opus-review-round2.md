# ADR-0029 レビュー（Opus, round 2）

対象: `plan/xlsx-drop-reopen` @ `78b618cf88a00bdeae79300bc991deee82e2d081`
（`docs/adr/0029-xlsx-journal-drop-reopen.md`, revision 2）。
照合したもの: round 1（`docs/adr/0029-opus-review-round1.md`）、revision 1 の Q4 の文面（`1315c275`）、
core の `package/rebase.rs`（`to_bytes_rebasable`、`rebase_of`）、`package.rs`（`from_bytes_with`、`read_original_with_limit`、`read_current`）、
`xml/node/rebase.rs`（`RebaseDeclineReason`、`serialize_for_rebase`）、
xlsx の `journal/commit.rs`（`save`、`save_inner`、`try_rebase`）、`journal/replay.rs`（`open_shadow`、`recover`）、
`workbook.rs`（`from_package`、`load_package`）、既存テスト
`an_output_over_max_package_bytes_is_declined_like_a_reopen_refuses_it`（core）と
`a_strict_package_relationship_declines_the_rebase_and_the_reopen_refuses`（xlsx）、open な PR #619。
spike は回していない（コード読みで決まる論点だけだったため）。

## 結論（先に）

round 1 の M1 は解消した。メタデータだけを開く方式（§4）は、reopen の前半そのものである。
同じ `ParseOptions` を使い、検査も同じ順に並ぶ（zip の目録 → `PackageTooLarge` → content types → package rels → Strict）。
S5 の根拠（既存の core テストとコード読み）で足りる。Strict の経路は未実行だが、R2 の cross-check で実行される。
一方で、owner 決定 4 を「Base からそのまま写す part にも効かせる」と広げたことで、新しい Major が 1 つ生じた（M1）。
Base を `Journal::open` で開けても、そこに 1 GiB を超える未読の part があると、空でないログの保存はすべて失敗する。
これは ADR 自身が §3 で引く ADR-0024 §4.5（受け入れた Journal は必ず保存できる）に反する。
**converged: no**（Major 1）。M1 を直せば、残りは R1/R2 の中で直せる。

## 前ラウンドの解消状況

- M1: **解消**。§4 の対応表と S5 がある。reopen（`Workbook::from_bytes` = `Package::from_bytes_with` + `load_package`）と
  メタデータの open は、検査の順序、`ParseOptions`（shadow のもの。test hook で開いた shadow も同じ options を持つ）、
  使う parser（`ContentTypes::parse`、`Relationships::parse`）が一致する。
  `rebase_of` は content types を出力の entry ではなく `self.read_part` から読むが、出力のバイトと同じ内容なので結果は変わらない。
  ただし、対応表が全域ではないこと（m2）と、cross-check の比べ方（m1）が残る。
- m1: 解消。`Workbook::from_package` を使う。
- m2: 解消。§1 に「`Ok` ⇒ 再オープン可能」の根拠を明記し、R1 で 2 回保存するよう求めている（ただし m5 を参照）。
- m3: 解消。§2 の表と、`Err` になる 5 行の一覧が直っている。
- m4: 対応した。ただし、範囲を広げたことで M1 が生じた。
- m5: 解消（R2+R3 を 1 本にした）。
- m6: 解消（§3 にコストを書いた）。
- m7: 解消（census reuse の変異にした。どのテストが殺すかは実行してから書く）。
- m8: 解消（Consequences で 0〜135 s と書いた）。
- m9: 解消（暫定と明記し、R1 で測り直す。ただし n2 を参照）。
- n1: 解消（`DeferredNodes` はテストを付けない）。
- n2: 半分だけ解消。grep の範囲は `crates/` 全体になった。しかし open な #619 が policy を使っている（n1）。
- n3: 解消（§0 で Opus のサブエージェントと書いた）。

## Findings

### M1（Major）: Base からそのまま写す part に `PartTooLarge` を効かせると、開ける Journal が保存できなくなる。ADR-0024 §4.5 に反し、owner 決定の範囲も超える
- 根拠:
  - §4 の最後の段落に「The check covers every part of the output: the written parts and the raw-copied ones」とある。
    R2 の受け入れ条件「`PartTooLarge`, raw-copied part」も同じことを言っている。
    「Base は `Journal::open` で開け、空のログの保存は Base を返し、セルを 1 つ編集した保存は失敗する」。
  - `Journal::open`（`open_shadow` → `Workbook::from_bytes` → `load_package`）は、census のシート、`sst`、`styles` などしか読まない。
    1 GiB を超える media、OLE の埋め込み、未読の chart を含む Base は、今は開けて、編集して、保存できる。
    R2 の後は、空でないログの保存がすべて `Err` になる。ログを捨てる（空にする）以外に逃げ道は無く、
    Journal の中で直せる操作も無い（part を消す op が無い場合）。
    この part は出力でも Base と同じバイトなので、出力に新しい危険は無い。
  - §2 の箇条書きは、拒否の理由を「出力が、次の `Journal::open` が読めない part を持つ」としている。
    しかし、写した part は次の `Journal::open` でも読まれない。Base が開けたのと同じ理由で、出力も開ける。
    つまり、根拠の文が写した part には当てはまらない。§2 の表の `PartTooLarge` 行にある
    「vouched rebase: `Ok`, with an output that `Journal::open` may refuse」も、写した part については誤りである。
  - §3 は ADR-0024 §4.5「an accepted Journal always saves; a Commit that fails anyway is a bug」を引いて、失敗はバグだと言う。
    写した part による失敗は、バグではない入力で必ず起こる失敗であり、この規則と矛盾する。
  - revision 1 の Q4 は「The rebase keeps a **re-rendered** part larger than `max_part_bytes` that a reopen of the output would refuse」と問うていた。
    owner が選んだ (A) は、書き直した part についての答えである。revision 2 の §0 の 4 は、それを出力のすべての part に広げている。
    写した part を含めることは、owner が答えた問いに入っていない。
  - Err ⇒ byte-identical は形式的には守られる（Base とログは変わらない）。しかし、再試行は必ず同じ失敗になる。
    `truncate` の後も、ログが空でなければ失敗する。
  - 既存利用者への影響: この経路を使うのは Journal を通す保存だけである（`to_bytes_rebasable` を呼ぶのは xlsx の `rebase.rs` だけ。
    `Workbook::to_bytes`、docx、pptx は影響を受けない）。Python や Wasm の binding が Journal を通すなら、そちらも影響を受ける。
- 修正案: core の検査を、**出力に書いた part**（`PartPlan::Tree` と `PartPlan::Bytes`）に限る。写した part（`Keep`）は検査しない。
  これは revision 1 の Q4 の文面と一致する。そのうえで §2 の `PartTooLarge` 行、§4 の最後の段落、R2 の「raw-copied part」のテストを直す。
  写した part のテストは「Base に上限を超える未読の part があっても、編集した保存は `Ok` で、出力のその part は Base と同じバイト」という形にする。
  どうしても写した part も拒否したい場合は、owner に戻す。その場合も、保存ではなく `Journal::open` で拒否する。
  そうすれば、受け入れた Journal は必ず保存できる。

### m1（Minor）: R2 の cross-check は、保存の前の `to_bytes_rebasable()` の出力と比べるので、`PackageTooLarge { size, .. }` が一致しない
- 根拠: 保存は、直列化の前に R3（`finish_calc`）、R4、`grow_dimension`、C7 と `canonicalize_rows_cols` で shadow を変える。
  そのため、保存の前に `shadow().to_bytes_rebasable()` で取った出力と、保存が捨てた出力は、シートの part が違う。
  `StrictNotSupported(rel_type)` は一致するが、`PackageTooLarge { size, limit }` の `size` は一致しない。order の場合も、返るのは `PackageTooLarge` なので同じことになる。
  S5 が「Strict は R2 の cross-check で確かめる」と後回しにしているので、ここは M1 の根拠の一部である。
- 修正案: 捨てた出力を test hook で取っておき（例: `save_fault_point(SaveStep::Serialize)` の場所で、thread-local に `Arc<[u8]>` を記録する）、
  それを `Package::from_bytes_with` で開いて比べる。または、`PackageTooLarge` の場合は variant と `limit`、`size > limit` だけを比べる、と書く。

### m2（Minor）: §4 の対応表が全域ではない。core 内の検査の順序の書き方が二通りに読める
- 根拠:
  - 表で、メタデータの open が `Ok` の場合の行があるのは `OutputUnreadable`、`PartTooLarge`/`SpanLimit`、`DeferredNodes` だけである。
    `PackageTooLarge`、`StrictPackage`、`RegistryUnreadable` で decline したのにメタデータの open が `Ok` になる場合（core と open の不一致。今のコードでは到達しない）の行が無い。
    実装は `match` を書くので、全域の規則が要る。
  - §4 の最後の段落は「`rebase_of` が declared size を合計する**同じループで** `PartTooLarge` として decline する」と書いた直後に、
    「**メタデータの検査（`PackageTooLarge`、registries、`StrictPackage`）の後に**走る」と書く。
    ループは `PackageTooLarge` の判定より前にあるので、文字どおりに実装すると順序が逆になる。
  - Journal の order テスト（上限を超える part を持つ Strict のパッケージ → `StrictNotSupported`）では、この順序を確かめられない。
    エラーはメタデータの open が決めるので、core が `PartTooLarge` と `StrictPackage` のどちらで decline しても、結果は同じになる。
    順序は、公開 API である `RebaseDeclined::reason` にしか現れない。
- 修正案: 表に「メタデータの open が `Ok` で、理由がほかの行に無い → `Malformed(declined.to_string())`」の行を足す。
  最後の段落は「ループでは最初の超過 part を覚えておくだけにし、decline するのは Strict の検査の後」と書く。
  R2 の core テストに「Strict で、かつ part が上限を超える → reason が `StrictPackage`」と
  「`max_package_bytes` と part の上限を同時に超える → `PackageTooLarge`」を足す。

### m3（Minor）: `sst` の件数が導けない保存の扱いが、§2、R1、R2 で食い違う
- 根拠: §2 は「the full rebuild reads the counts as `open` does」と書き、この保存を full の経路に回す。
  R1 は、full の経路に入るのは `can_rebase` が false の場合だけだと書いており、`sst_after` が `None` の場合に触れていない。
  そのため R1 の後も、この保存は reopen に落ちる。
  R2 は「a failed count read … fail the save」と書いており、`Err` と読める。
  さらに、`save_inner` の古い順序の refresh（`plan.is_none() || sst_after.is_none()`）を消すには、`sst_after` が `None` のときに
  直列化の前に full を選んでおく必要がある。R2 の「one refresh order」はそれを前提にしている。
- 修正案: R1 か R2 のどちらかに「`sst_after` が `None` のときは計画を `full` に格上げする」と書き、R2 の「failed count read」は
  full の経路の `base_counts_and_memo` の失敗のことだと明記する。

### m4（Minor）: R2 の `Err` テストの「fault を外した後の再試行」が、上限を下げる hook には定義されていない
- 根拠: `SHADOW_MAX_PART_BYTES`（と、新しく作る `max_package_bytes` の hook）は、`open_shadow` のときに読まれ、shadow の
  `ParseOptions` に焼き込まれる。失敗した保存の中の `recover` は、hook が有効なまま shadow を作り直す。
  そのため、hook を外しても、同じ Journal での再試行はまた失敗する。「reference bytes を保存する」は成り立たない。
  また、「`PartTooLarge`, written part」は、Base のその part が最初から上限を超えていると、保存ではなく、その part を parse する op
  （`parse_current` の上限）で失敗する。
- 修正案: 上限の場合は「hook を有効にしたままの再試行は同じ `source` で失敗し、Base はバイト単位で同一。
  hook を外して開いた新しい Journal は同じ op で reference bytes を保存する」と書く。
  written part の場合は「Base ではその part は上限以下で、セッションがそれを上限より大きくする」と明記する。

### m5（Minor）: R1 の end-to-end の条件が、存在を確かめていない op に依存している
- 根拠: `block` を含むシートについて、§2 は「R1 lists the ops that skip that check」と、op の存在を R1 に任せている。
  しかし `check_editable` は、セル、範囲、コメント、ハイパーリンク、入力規則、レイアウトなど多くの op で呼ばれる。
  保存まで届く op があるかどうかは確かめられていない。
  m2 の「2 回目のセッションで同じ unvouched part をもう一度編集する」（ヘッダーの画像を消す、背景をもう一度書き換える）も、
  公開 op があるかどうかを確かめていない。op が無いと、R1 は受け入れ条件を満たせずに止まる。
- 修正案: 「その part を書き換える公開 op が無い場合は、PR にそう書き、その場合は plan のテスト（`full` になること）と、
  同じシートへの別の op による 2 回目の保存で代える」と、代わりの道を書いておく。

### nit
- n1: open な PR #619（`test/xlsx-journal-read-counts`）が、`SavePolicy`、`set_save_policy(SavePolicy::Rebase)`、`outcomes().1` を使っている。
  R2 の grep の条件は一般的に書かれているので守れるが、§6 の「#618 … do not name the policy」の隣に #619 を名指しし、
  R2 の後の `outcomes()` の扱い（`.1` が常に 0 になる。消すのか残すのか）も書いておくとよい。
- n2: R1 の計測「負荷平均が 16 を超えたら、その行を測り直す」に上限が無い。round 1 の計測は負荷 18 の中で行った。
  「3 回まで測り直し、それでも超える場合は負荷と一緒に報告する」のような終わり方を書く。
- n3: R1 の「After R1 only core declines and the Reopen policy reopen」は、R1 の時点でまだ reopen に落ちる経路を書き落としている。
  `rebase_after_save` の失敗（`RebaseFails`）、refresh の失敗、`sst_after` が `None` の場合（m3）である。
- n4: R2 では、`DeferredNodes` の `debug_assert!` とメタデータの open のどちらを先に行うかが書かれていない。
  どちらを先にしても到達しないので、実装者に任せてよいと一言書けば足りる。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 5 / nit 4）

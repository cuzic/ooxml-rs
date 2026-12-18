# ADR-0030 レビュー（Opus, round 1）

対象: `plan/xlsx-chunked-deflate` @ `b03c07b18043220f431465d3bf7f9273fd7dcf32`
（`docs/adr/0030-deterministic-chunked-deflate.md`, revision 1）。
照合したもの: ADR-0001、ADR-0024 §7/§10、ADR-0029（PR #620 の head `822dc0b6`）、main の
`ooxml-core/src/package.rs`（`write_with_compression`）、`package/rebase.rs`（`to_bytes_rebasable`、`rebase_after_save`）、
`package/add.rs`（registry plan の `staged`・`gone`・`new_parts`）、`ooxml-xlsx/src/journal/commit.rs`（`save_inner`）、
`ooxml-xlsx-wasm` の zip 読み込み、registry にある zlib-rs 0.6.10 / flate2 1.1.11 / zip 9.9.0 のソース。
spike は 1 本だけ（flate2 1.1.11 + zlib-rs、256 行のチャンク 1 つを full flush で圧縮し、出力バッファの大きさを変える）。
数字の再計測はしていない。

## 結論（先に）

方向（行グループ単位の独立チャンク + full flush + `03 00`、バイト比較によるメモ化、native での並列化）は妥当で、
zlib-rs の決定性（ハッシュ関数はレベルで決まり CPU で変わらない、`compare256`/`slide_hash` の SIMD 版は同じ結果を返す）と、
zip 側の手当て（`raw_copy_file` は元のヘッダをバイトでは写さず、options から書き直す）も確かめた。
ただし §1 の中心の主張「圧縮バイトはテキストだけで決まる」は、**出力バッファの状態**にも依存することを spike で再現した（M1）。
また §4 の再利用は「`SpanPlan::old_source` と比べる」と書いているが、表が作られたときのテキストと同じものである保証が無く、
CRC も一致したまま**別の内容を黙って書く**経路がある（M2）。
**converged: no**（Major 2）。

## 前ラウンドの解消状況

初回のため無し。

## Findings

### M1（Major）: full flush の出力は出力バッファの空き容量に依存する。§1/§3 の「スレッド数で変わらない」に規則が足りない

- 根拠: zlib の manual にある通り、`Z_FULL_FLUSH` の呼び出しが `avail_out == 0` で戻ると、次の呼び出しがもう一つ
  flush marker（空の stored block、5 バイト）を書く。zlib-rs でも同じだった。spike（256 行、11,531 B → 2,128 B）で、
  出力を `step` バイトずつ渡して同じ入力を `FlushCompress::Full` で圧縮した結果:

  | 出力の空き `step` | 長さ | 1 MiB の空きでの結果と同じか |
  |---|---|---|
  | 1 MiB、4096、1000、64 | 2,128 | 同じ |
  | 2,128（ちょうど）、2,127 | 2,133 | **違う**（marker が 1 つ多い） |
  | 7 | 2,133 | **違う** |
  | ≤ 5 | — | 終わらない（毎回 marker で埋まる） |

  どれも inflate すれば元のテキストに戻る（壊れたファイルにはならない）が、バイトは違う。付録 A のループ
  （呼ぶ前に空きが 64 未満なら `reserve`、呼んだ後に空きが 64 以上なら終わる）は、容量が「チャンク長だけで決まる」限り決定的だが、
  それは実装の偶然で、ADR の規則になっていない。D2 で worker ごとにバッファを使い回す（前のチャンクの容量が残る、どのチャンクが
  どの worker に行くかはスケジューリング次第）、あるいはメモ化した経路と新しく圧縮する経路で確保の仕方が違うと、
  `to_bytes_rebasable == to_bytes`、Journal と reopen の一致、スレッド数で変わらない、が稀なチャンク長でだけ破れる。
  D1/D2 の受け入れ条件と変異はこれを捕まえない（固定の fixture では起きない可能性が高い）。
- 修正案: §1 に「1 チャンクは、`deflateBound` 相当の上限（例: `len + (len >> 12) + (len >> 14) + (len >> 25) + 13 + 5`）
  以上の空きを持つ新しい `Vec` に、`compress_vec(.., Full)` を **1 回**呼んで圧縮し、入力を使い切ったことと空きが 6 を超えて
  残ったことを確かめる（満たさなければ容量を増やして**最初から**やり直す）。バッファは使い回さない」と書く。
  D1 に「同じチャンクを初期容量 0 / ちょうど / 大きい、で圧縮して同じバイト」のテスト、D2 に「worker のバッファ使い回し」の変異を足す。

### M2（Major）: 再利用表が、比べるテキストと圧縮バイトの組に縛られていない。CRC が合ったまま別の内容を書きうる

- 根拠: §4 は「新しいチャンクを、表にある key の **old source**（`SpanPlan::old_source`）の古い範囲とバイト比較し、等しければ
  Base のエントリの古い圧縮範囲と保存した CRC を使う」と書く。正しさの条件は「比べたテキスト」と「写す圧縮バイト」が
  同じテキストから作られていることだが、`SpanPlan::old_source` はその**保存時点の木の source** であって、表を作った rebase の
  テキストとは限らない。rebase の後、次の保存までに木が別の文書に置き換わる経路が core にある:
  - `package/add.rs` の registry plan の `staged`: 既存の part の状態を `PartContent::Xml(d)` の別の文書で置き換える
    （`p.state = PartState::Parsed(d)`、`p.detached |= s.detach`）。`d` の source は Base のエントリのテキストではない。
  - `reset_part` → 再 parse（同じテキストだが別の `Arc`。これは安全側にだけ働く）、`set_part`（`Replaced`）、
    `gone` による `self.parts.remove(i)`（位置がずれる）。
  表を part 名や part の位置で引くと、置き換わった木の source のある範囲がたまたま新しいテキストと等しいとき、
  Base の（**別のテキストを圧縮した**）範囲を写す。CRC も表の値なので、zip の CRC 検査でも openpyxl の読み込みでも検出されない
  （黙ったデータの誤り）。D3 の変異「バイト比較を飛ばす」「decline 後も表を残す」はこの経路を通らない。
- 修正案: §4 に「表の各 part は、作ったときの source の `Arc<str>` と Base の `Arc<[u8]>`（またはエントリの index）を持ち、
  使うのは `Arc::ptr_eq(表の source, plan.old_source())` かつ part が detached でないときだけ。比較は表が持つ source の範囲と行う」
  と書く（`rebase_after_save` が既に `Arc::ptr_eq(p.old_source(), d.source_arc())` で同じ確認をしている）。
  D3 に「rebase 後に registry plan で sheet の木を、同じ行グループの文字列を持つ別の文書に置き換えて保存 → 新しく圧縮したものと
  バイト一致」のテストと、「`ptr_eq` を外す」変異を足す。`Arc` を持つことにすれば「コピーは無い」も保ったまま、
  rebase で `Keep` になった（raw-copy された）part の表を次の保存へ持ち越すこともできる（今の §4 は書き出した part の表しか
  作らないので、1 回触らずに保存すると次の編集で全部圧縮し直す。性能だけの問題）。

### m1（Minor）: 区切り規則 `N mod 256 = 1` は、行が疎なシートでほぼ区切らない

- 根拠: Excel は空行を書かない。`r = 257, 513, …` がちょうど空のシートでは区切りが落ち、隔行のレイアウト（`r` が偶数だけ等）
  では区切りが一つも無くなり、1 本のストリーム（並列化も再利用も無し）に戻る。S2/S3 は密な fixture でしか測っていない。
  正しさには影響しない。
- 修正案: 「直前の行と `N div 256` が変わる最初の `<row r="N"` の手前で切る」にする。テキストだけで決まり、key（`N div 256`）も
  そのまま使える。行番号が減る異常な入力でも決定的（比較はバイトなので再利用も正しい）。

### m2（Minor）: §2/§5 の書き出し条件の漏れと事実の誤り

- 元の圧縮方式が `Stored` の worksheet（今は `Stored` のまま書く、`package.rs` の `write_with_compression`）を除くと書いていない。
  「チャンクは今日 Deflated で書く fresh part にだけ」と明記する。
- 1 エントリの helper は、名前が ASCII でないとき language encoding flag（bit 11）を `start_file` と同じに立てる必要がある。
  D1 のヘッダ比較テストを非 ASCII 名でも行う。
- 「`max_part_bytes` already caps parts at 1 GiB」は読み込み側の上限で、**書き出し**を止めるのは ADR-0029 の R2（`PartTooLarge`）から。
  今の main では保存で 1 GiB を超える part を書ける（ADR-0029 §4 の表）。u32 の guard は必要な経路として書く。
- 「a per-part boundary callback on `Package` (crate-visible setter used by `ooxml-xlsx`)」は crate をまたぐので crate-visible にできない。
  また part ごとの登録だと、後から足したシート（`new_parts`）に付け忘れる。content type（worksheet）ごとに 1 回登録する形を推奨。

### m3（Minor）: D4 を入れると §1 が破れる（レベルが再利用の key に無い）

- 根拠: 表は key・範囲・CRC だけを持つ。`Journal::set_deflate_level(3)` の後の保存は、レベル 6 で作ったチャンクを写すので、
  同じテキストをレベル 3 で新しく圧縮したものと一致しない（D4 の「拒否されたレベルは次の保存とバイト一致」とは別の問題）。
- 修正案: 表にレベル（と R）を持たせ、違えば使わない、と §4 に書く。D4 の受け入れ条件に「レベルを変えた次の保存 == reopen + 同じ編集」を足す。

### m4（Minor）: 読み手の確認範囲と方法

- このプロジェクトは `packages/xlsx` に SheetJS / ExcelJS 互換層を持ち、その利用者は出力を **JS の inflate**（SheetJS の
  `cfb` 内蔵 inflate、ExcelJS の JSZip/pako）で読む。空の stored block の連続と固定 Huffman の空の最終ブロックは RFC 1951 上は正当だが、
  自前実装の inflate が最も怪しい。Excel と LibreOffice に加えて、npm の `xlsx`（SheetJS）と `exceljs` での読み込みを確認対象にする。
- LibreOffice はこのホストに無い（S5）。手作業に頼らず、CI で `soffice --headless --convert-to csv` と node の SheetJS/ExcelJS
  読み込みを 1 ジョブにすれば、D1 の受け入れ条件を機械で担保できる。
- S5 は R = 1024 で確認しているが、推奨は 256。確認は採った R で行う。

### m5（Minor）: 数字と受け入れ条件の測り方

- S3 の見出し「Second-session edit」と付録 B の「`Journal::from_bytes(out1)` からの second session」は、§4 が提供する
  「同じ Journal の 2 回目以降の保存」と別物に読める。reopen した Journal には表が無く、再利用は効かない（§4 の通り）。
  「再利用は 1 つの Journal の中で繰り返し保存するときだけ」と Consequences に明記する。
- D2/D3 の「deflate share ≤ 150 ms / ≤ 50 ms」は、今の計測点（`prof("serialize")` はシリアライズ全体）では取れない。
  何で測るか（`serialize` の区間、または fixture に対する `Package::to_bytes` 単体）を受け入れ条件に書く。
- 「1,561 ms のうち 670 ms」は ADR の動機（圧縮の床を外す）と整合している。結果として Journal の初回保存は約 1,561 → 約 970 ms、
  局所編集の 2 回目以降は rebase と派生状態（約 890 ms）が床になる。Consequences の記述と一致する。

### m6（Minor）: owner の判断事項の推奨

- Q2: 256 と 1,024 の差は、局所編集で 19.4 → 24.4 ms（約 5 ms）、散らばった編集ではどちらもほぼ 0（4/391）。
  一方サイズ差（+1.02% と +0.24%）は大きいシートを書くたびに残る。「finest reuse」を理由に 256 を推すなら、この 5 ms と 0.8% の
  交換であることを選択肢に書く（レビュアーの見立てでは 1,024 のほうが釣り合う）。
- Q3: 2 チャンクの小さいシートでも最大 8 スレッドを立てる設計になっている。圧縮する量が少ない（例: 1 MiB 未満）ときはインラインで
  走らせる閾値を §3 に入れる。並行に保存する埋め込み先（サーバ、Python の複数スレッド）では保存ごとに 8 スレッドが重なることも
  Q3 の判断材料として書く。
- Q5: D3 は ADR-0024 の rebase を変える。ADR-0029 の n3 は「ADR-0024 の保存経路を変える ADR には CLAUDE.md の例外
  （Claude サブエージェントが実装）が及ぶ」とした。D1/D2（core の writer）と D3 で実装者の扱いが分かれうることを選択肢に書く。
- Q1・Q4・Q6 の選択肢と推奨は妥当。

### n1（nit）: 「依存するのはテキスト・レベル・zlib-rs の版」の範囲

- flate2 の backend は最終バイナリの feature 統合で決まる（`any_c_zlib` があれば C の zlib が zlib-rs より優先）。リポジトリは
  `Cargo.lock` を持たないので、版も利用者の解決に依る。1 つのビルドの中では決定的、という言い方にする。
  D1 で ooxml-core に足す `flate2` は `default-features = false, features = ["zlib-rs"]` と書く。

### n2（nit）: ADR-0029 との関係

- ADR-0029 の outcome 2 は rebase した `Package` を `Workbook::from_package` に渡すので、表は `Package` に置けば自然に引き継がれる。
  outcome 3（`Err` → `recover` が古い Base から開き直す）では表が消え、次の保存は全部圧縮して同じバイトになる（§1）。
  この 2 行を §4 に足すと、ADR-0029 が入った後の読み手が迷わない。

## 判定

converged: no（Blocker 0 / Major 2 / Minor 6 / nit 2）

M1 は §1 に圧縮の呼び方の規則とテスト・変異を足せば閉じる。M2 は表を source の `Arc` に縛る規則とテスト・変異を足せば閉じる。
どちらも設計の向きは変えない。Minor は revision 2 で一緒に直すか、D1〜D3 のタスク仕様に移してよい。

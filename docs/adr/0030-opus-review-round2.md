# ADR-0030 レビュー（Opus, round 2）

対象: `plan/xlsx-chunked-deflate` @ `ddfb79ac087e99d186e15c4a4cd6da330dbb96b5`
（`docs/adr/0030-deterministic-chunked-deflate.md`, revision 2）。
照合したもの: round 1、ADR-0001、ADR-0024 §7/§10、ADR-0029（PR #620 の head、revision 3、Accepted）、
main（`22aff1a4`）の `ooxml-core/src/package/rebase.rs`（`to_bytes_rebasable`、`rebase_after_save` の `ptr_eq`）、
`xml/node/rebase.rs`（`serialize_for_rebase`、`apply_rebase`）、`package.rs`（`ensure_parsed`、`release_part`、`reset_part`）、
`ooxml-xlsx/src/workbook.rs`（`from_package` / `load_package` / `Loaded::load`）、zlib の `deflate`/`deflate_stored` の flush 処理。
spike は回していない。

## 結論（先に）

M1 と M2 は正しく閉じている。§1 の「十分な新しい `Vec` に 1 回、終わらなければ最初からやり直す」は、1 回の呼び出しで
空きを残して終わった結果が容量に依らないので決定的（レベル 0 の stored も、空きが入力より大きい限り block 長は入力だけで決まる）。
§4 は「表が持つ source とバイト比較する」ので、`ptr_eq` が成り立つのに中身が違う経路は無い（`Arc<str>` は不変で、表が強参照で持つので
アドレスの再利用も起きない）。ADR-0029 の outcome 2 は `ensure_parsed` が既存の木を使うので source の `Arc` が保たれ、表は効き続ける。
残りは受け入れ条件の検証可能性（殺せない変異が 2 つ、無限ループするテスト 1 つ）、区切り規則の事実誤り、閾値の基準の曖昧さで、
どれも挙動を壊さない。**converged: yes**（Blocker 0 / Major 0）。Minor は D1〜D3 のタスク仕様に移すこと（下の対応表）。

## 前ラウンドの解消状況

- M1: 解消。§1 の呼び方の規則、D1 (5)、D1 の「小刻みに伸ばすループ」変異。ただし m1・m2 を参照（テスト (5) の容量 0 と D2 の変異）。
- M2: 解消。表が source の `Arc` と Base を持ち、比較は表の source と行う。`PartPlan::Tree` の source は `apply_rebase` で
  `plan.new`（= 書いたテキストの `Arc`）になり、無変更の編集では `serialize_for_rebase` が旧 `Arc` をそのまま返すので、次の保存で `ptr_eq` が成り立つ。
  ただし m3 を参照（`ptr_eq` を外す変異は殺せない）。
- m1: 解消（`N div 1024`）。ただし m4（「spike と同じ区切り」は誤り）。
- m2: 解消（Stored 除外、bit 11、size guard、content type ごとの登録）。登録の網羅は m6。
- m3: 解消（レベルが条件に入った）。R については m3。
- m4・m5・m6・n1・n2: 解消。

## Findings

### m1（Minor）: D1 (5) の「初期容量 0」は §1 の「倍にしてやり直す」では終わらない

- 根拠: §1 は失敗時に「a larger new `Vec` (doubling)」とする。0 の倍は 0 で、容量 0 では入力を 1 バイトも消費せず、毎回失敗する。
  §1 は最初から bound 以上を取る規則なので、0 と「ちょうど」は初期容量を引数に取るテスト用の入口が要るが、それも書いていない。
- 修正案: 再試行の容量を `max(bound, 2 * 前回)` と書き、D1 (5) に「初期容量を引数に取る crate 内の関数を通す」と書く。
  あわせて: レベル 1（zlib-rs は deflate_quick、固定 Huffman で 0x90 以上のバイトが 9 bit）は bound を超えうるが、やり直しで正しく終わる（性能だけ）。

### m2（Minor）: D2 の変異「worker ごとに出力バッファを使い回す」は §1 の規則の下では出力が変わらない（殺せない）。「使い回さない」の理由付けも違う

- 根拠: 決定性を与えているのは「1 回の呼び出しで、終わりに 6 バイトを超える空きがあること、無ければ新しい圧縮器でやり直すこと」で、
  バッファが新しいことではない。`clear()` して使い回したバッファでも、空きが足りれば 1 回で同じバイトが出て、足りなければやり直す。
  したがって D2 の変異は equivalent mutant で、受け入れ条件「the bytes differ」を満たすテストは書けない。
  一方「使い回さない」規則は、99 チャンク分の bound（ほぼテキスト長、37 MiB）の `Vec` を組み立てまで持つことを強いる。
  native では触らないページは確保されないが、wasm の線形メモリは確保した分だけ伸びて戻らない。
- 修正案: §1 の規則を「結果は出力バッファに依らない（1 回の呼び出し + 空きの確認 + 失敗時は新しい圧縮器で最初から）」と書き直し、
  worker ごとの作業用バッファから正確な長さでコピーして返すことを許す（または `shrink_to_fit`）。
  D2 の変異は「出力が足りないとき、同じ圧縮器で `compress_vec` をもう一度呼ぶ（やり直さない）」にする（D1 (5) を worker 経由で回せば落ちる）。

### m3（Minor）: D3 の変異「`Arc::ptr_eq` を外す」も殺せない。R は core が知らない

- 根拠: §4 は比較先を「the table's source」とする。表の source の範囲と新しいチャンクが等しければ、写す圧縮バイトはそのテキストの圧縮
  なので、`ptr_eq` が無くても正しい。D3 の registry plan のテストは、`ptr_eq` を外しても通る。正しさの根拠は比較先であり、
  `ptr_eq` は「置き換わった木で 37 MiB を比べない」ための前段の絞り込みにすぎない（§4 の「It rejects every path …」は正しさの規則に読める）。
  また §4 の条件「level and R of the save equal the table's」の R は xlsx の区切り関数の中にあり、core には見えない
  （関数ポインタの等価比較は Rust で保証されない）。比較がバイトなので R は正しさに不要。
- 修正案: §4 に「正しさは表の source との比較が与え、`ptr_eq` と detached の確認は絞り込み」と書き、R を条件から外す（またはレベルと同様に登録時の定数として明示する）。
  D3 の変異を「`ptr_eq` を外し、**今の木の source**（または新しいテキストの同じ位置）と比較する」にする。これなら registry plan のテストで落ちる。

### m4（Minor）: 「spike と決定した規則は同じ区切り」は誤り。ヘッダが最初のチャンクに入るので、追記の数字が楽観的

- 根拠: spike の `N mod 1024 = 1` は行 1, 1025, 2049, … の手前で切る。行 1 の手前でも切るので、シートのヘッダ（`<dimension>` など）が
  単独のチャンクになる（チャンク数 99 = 98 行グループ + ヘッダ。R = 256 の 392 = 391 + 1 も同じ）。決定した規則は 1024, 2048, … の手前で切り、
  ヘッダは行 1〜1023 と同じチャンクに入る。区切りは 1 行ずれ、チャンク数も違う（About R の段落と PR 本文の「同じ区切り」は誤り）。
  影響: 末尾に行を足すと `<dimension ref>` が変わるので、決定した規則ではヘッダと 1,023 行のチャンクを圧縮し直す（約 7 ms、S3 の 22.6 ms は過小）。
- 修正案: 最初に見つかった行の手前でも切る（ヘッダを単独のチャンクにする。key は「ヘッダ」用の特別な値）か、`(N - 1) div 1024` にしたうえで
  About R の段落を直す。前者は spike の数字とも一致し、追記で 1 チャンク分得をする。D1 (8) は区切り位置を正確に assert する
  （そうしないと `mod` に戻す変異が密なシートで生き残る）。

### m5（Minor）: 「at least two chunks」は小さいシートも分割する。「no fixture-sized test sees new bytes」は誤り

- 根拠: 条件は行グループの数だけで、テキストの大きさを見ない。行 1 と行 1048576 だけのシート（`crates/ooxml-xlsx/tests/phase7_rows_cols.rs:245` に実例）
  は 2 チャンクになり、新しいバイトで書かれる。§0 の「大きいシートの書き込み」や Alternatives の「the bytes change once event stays limited to large sheets」とも合わない。
- 修正案: テキストの下限（例: 1 MiB 以上）を条件に足す（テキストだけで決まるので §1 は保たれる）。足さないなら §2 と Consequences の記述を直す。

### m6（Minor）: 区切り関数の登録が、xlsx が `Package` を作るすべての経路で行われることを確かめる受け入れ条件が無い

- 根拠: 「Journal の保存 == reopen + 同じ編集 == `Workbook::to_bytes`」は、全経路の `Package` に同じ関数が登録されていることに依る。
  `Workbook::from_bytes`、`from_bytes_allow_empty`、`from_package`（ADR-0029 outcome 2）、テンプレートからの生成、Journal の shadow と `recover` の
  どれかで漏れると、既存の twin-save テストの多くは小さい fixture なので気付かない。
- 修正案: 登録を `load_package` など 1 か所に置き、D1 に「各構築経路の `Package` で 2 グループのシートが分割される」テストを足す。
  登録する値は `Clone`/`Debug` を壊さない `fn` ポインタにする。

### m7（Minor）: 4 MiB の閾値の決め方が D2 で判定できない

- 根拠: §3 は根拠を「その下では得は高々数十 ms、埋め込み先で毎回 8 スレッドを立てない」とし、D2 には「交差点を測り、明らかに違えば動かす」とする。
  スレッド起動が 1 ms 未満なら、並列のほうが速くなる交差点は 2 チャンク（約 0.75 MiB、約 13 ms）あたりで、4 MiB よりずっと下になる。
  そのとき D2 が閾値を下げるべきか（交差点）、据え置くか（方針）が書かれていない。4 MiB では 8 worker で約 60 ms 縮む（4 MiB シートの保存全体の 3 割程度）。
- 修正案: 基準を 1 つ書く。例: 「8 worker で X ms 以上縮む最小のテキスト量」または「交差点の N 倍」。どちらでも、D2 が数字を出せば決まる形にする。

### n1（nit）: 区切りの走査の細部

- `N` の桁があふれる（`u32` を超える）・先頭 0 の扱いを決める（例: あふれたら行として数えない）。テキストだけで決まれば何でもよい。
- 行番号が戻ると同じ key のチャンクが複数できる。表の引き方（最初の 1 つ、など）を決める。比較はバイトなので正しさには影響しない。
- 「`r` not first has no boundaries」は、すべての行がそうであるときだけ。`r` の無い行は直前のチャンクに付く。

### n2（nit）: 表を作るのは `PartPlan::Tree` だけ、と書く

- `PartPlan::Bytes`（`Replaced`）は rebase で `Raw` になり、次に触ると `ensure_parsed` で新しい `Arc` ができるので、表を持っても使われない。
  `release_part`・`reset_part` の後も同じ（安全側）。§2 が `Replaced` を分割の対象に含めるので、再利用の対象外であることを §4 に 1 行書く。

### n3（nit）: 冒頭の「ADR-0029 (PR #620, Proposed)」

- ADR-0029 は revision 3 で Accepted。§4 の outcome 2・3 の記述は revision 3 と一致している（outcome 2 は「Nothing is unzipped or parsed again」なので表が引き継がれる）。

## §0 の確認

PR 本文と一致し、ADR-0029 n3（実装者は Opus のサブエージェント）とも整合する。owner の発言そのものは照合できない
（会話の記録は PR に無い）。round 1 の対応表の行先も正しい。

## D1〜D3 のタスク仕様に移すもの

| 指摘 | 移す先 |
|---|---|
| m1 | D1: 再試行の容量 `max(bound, 2 * 前回)`、初期容量を取るテスト用入口 |
| m2 | §1 の文言（D1 で post-acceptance note 可）、D2 の変異の差し替え、チャンク出力のメモリ |
| m3 | D3: `ptr_eq` を絞り込みと明記、R を条件から外す、変異の差し替え |
| m4 | D1: ヘッダを単独チャンクにするか `(N-1) div 1024` かを決め、About R を訂正、(8) で位置を assert |
| m5 | D1: テキストの下限、または記述の訂正 |
| m6 | D1: 登録の場所と全経路テスト |
| m7 | D2: 閾値の基準 |

## 判定

converged: yes（Blocker 0 / Major 0 / Minor 7 / nit 3）

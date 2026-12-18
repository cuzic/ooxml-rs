# PR #630 レビュー（Opus, round 1）

対象: impl/chunked-deflate-d2 @ 10d5395aff6b174e648740d00b20bd9e02caa334

## 結論（先に）
決定性は守られている。出力はチャンク番号の位置に置かれ、ワーカー数・完了順・閾値・feature の有無・初期容量でバイトが変わらないことを、PR のテストと手元のプローブで確かめた。
Major が 1 件ある。スレッドを作れない環境（RLIMIT_NPROC、コンテナの pids 制限など）では、4 MiB 以上のシートを含む
`Package::to_bytes` が panic する（`std::thread::Scope::spawn` は作成に失敗すると panic する）。D1 までは同じ保存が成功していた。
converged: no。

## 前ラウンドの解消状況
round 1 なので無い。ADR round 2 の m2（retry 変異でバイトが変わること）と m7（閾値の規則）は D2 で満たされている。詳しくは下。

## Findings

### M1（Major）: スレッドを作れないと保存が panic する（1 スレッドに落ちない）
- 根拠: `deflate_on_workers`（`crates/ooxml-core/src/package/chunked.rs`）が `s.spawn(...)` を使っていて、
  OS がスレッドを作れないと `failed to spawn thread` で panic する。プローブ（コミットしていない）:
  `text(80_000)`（4.53 MB）を登録済みの package に入れて `to_bytes()` を呼び、テストバイナリを
  `prlimit --nproc=1 <bin> probe --ignored --test-threads=1` で動かした。
  `thread 'main' panicked at library/std/src/thread/scoped.rs:206:46: failed to spawn thread: Os { code: 11, kind: WouldBlock }` が出て、
  catch_unwind で panic を確認した。制限なしでは `Ok(1095020 bytes)` を返す。
  D1 では同じ保存が成功していたので、これは後退にあたる。panic=abort の埋め込み先ではプロセスが落ち、
  Python binding では `PanicException` になる。スレッド数を制限したサーバーやコンテナは §3 が想定する埋め込み先そのもの。
  （libtest も同じ `WouldBlock` を受けたらテストを同期実行に切り替えている。）
- 修正案: `std::thread::Builder::new().spawn_scoped(s, …)` を使い、`Err` になったら以降の spawn をやめる。
  呼び出し元のスレッドも同じループ（`next.fetch_add` で番号を取る）を回せば、1 本も作れなくても最後まで終わる。
  出力は番号の位置に置くので、バイトは変わらない。テストには、テスト専用のフックで spawn を失敗させ
  （例: `Parallel` に「最大 k 本まで作れる」を持たせる、または mutant スイッチを使う）、`Ok` で参照とバイトが一致すること、を足す。
  `Err ⇒ byte-identical` には当たらない（そもそも `Err` を返さない）。ADR の D2 note に「spawn 失敗は呼び出し元スレッドで続ける」と 1 行書く。

### m1（Minor）: §3 の方針（ワーカー数と閾値）を固定するテストが無い
- 根拠: 手書きの変異が 2 つ残った（下の表の HM2・HM3）。default build のワーカー数を 1 に固定しても、
  閾値の比較を逆にしても（4 MiB 未満で並列、以上で inline）、`cargo test -p ooxml-core --all-features --lib chunked` は全件通る。
  バイトが変わらないのは設計どおりなので、変わるのは性能だけで、そこを見るテストが無い。
- 修正案: `workers(text_len, chunks, Parallel) -> usize` を関数に切り出し、
  「4 MiB − 1 なら 1」「4 MiB で native + feature on なら `min(8, cpus, chunks)`」「chunks = 1 なら 1」を単体テストで固定する。

### m2（Minor）: 閾値を part ごとに判定することを ADR の本文に反映する（Open question 1）
- 根拠: §3 は「the text of the chunks to deflate in one save」と書いているが、実装と D2 note は part ごとに判定する。
  note には書いてあるが、§3 の文言と食い違ったまま残る。
- 修正案: 下の判断のとおり part ごとのままにする。D2 note の Threshold 項に
  「§3 の "in one save" は part ごとと読む（スレッドは part ごとに立ち、合計で判定すると 3 MiB × 2 枚の保存で
  16 本のスレッドが同時に立ちうる）」と明記する。

### n1（nit）: m7 の規則の当てはめ方の説明
- 4.04 MiB をそのまま切り上げると 5 MiB になる。4 MiB が正しいのは、50 ms 点が 3.02 MiB（45.4 ms）と 4.04 MiB（57.9 ms）の間、
  線形補間で約 3.4 MiB にあり、それを切り上げると 4 MiB になるから。note にはこの補間を書く。
  note の表からは 6.04 MiB の行が抜けている（PR 本文には載っている）。

### n2（nit）: 閾値より下でも毎回 `available_parallelism()` を呼んでいる
- `Parallel::of_this_build()` は、区切った part を書くたびに `available_parallelism()` を呼ぶ（Linux では cgroup のファイルを読む）。
  閾値の判定を先にして、それを超えたときだけ呼べばよい。

### n3（nit）: 100k の `to_bytes` で、入口だけの計測（89.9 ms）との差の約 52 ms が何かを書く
- 受け入れ条件「deflate share ≤ 150 ms」は `to_bytes` − 残り = 141.9 ms で満たしているが、余裕は 8 ms しかない。
  入口だけの計測に無い分（境界の regex 走査、zip の組み立て、コピー）が何かを 1 行書いておくと、D3 と D4 で比べやすい。

## 観点ごとの確認（問題なし）

- **完了順・ワーカー数・やり直し**: `(i, out)` を受けて `outputs[i]` に置く。`the_bytes_do_not_depend_on_workers_or_threshold`
  は 1/2/8 ワーカー × 閾値 on/off で参照とバイトが一致する。`ChunkCompletionOrder` は `taskset -c 0`（1 CPU）でも
  5 回中 5 回とも落ちた。
- **chunk 数 < ワーカー数、空**: `workers.min(ranges.len())` で、0 か 1 チャンクなら inline の経路になる。
  空の range も D1 と同じ `deflate_chunk` を通る。
- **worker の panic**: 受け手の `rx` は残りの出力を受け切り、そのあと `scope` が panic を伝える。
  途中まで組んだ stream は返らないので、黙って壊れたものを書くことは無い。spawn の途中失敗も、unwind で `rx` が落ち、
  worker は `send` の失敗で抜けるので、止まったままにはならない（M1 は panic することそのものの指摘）。
- **`available_parallelism` の失敗**: `map_or(1, …)` で 1 にし、inline になる。
- **wasm**: `target_family = "wasm"` を `cfg_select!` で 1 スレッドの分岐に入れていて、wasm32-wasip1-threads もここに入る。
  `deflate_on_workers` は全 target でコンパイルされるが、wasm では `workers > 1` にならないので呼ばれない。
- **async ランタイム内**: scope は呼び出し元を 90 ms ほど止める。D1 では inline で 640 ms 止めていたので悪化ではない。
  並行して保存したときのスレッド数は §3 に書いてある（feature で切れる）。
- **feature**: workspace の `ooxml-core` 依存を `default-features = false` にした影響を見た。
  xlsx は既定の feature で転送する。bench と robustness は xlsx を既定のまま使うので on。
  python binding（別 workspace、core と xlsx を既定で依存）は on。fuzz と wasm crate は core を既定で依存。
  docx、pptx、schema は off になるが、区切らないので影響は無い。crates.io に公開しても、xlsx 利用者には既定で on になる。
  CI に `--no-default-features --lib chunked` が足されている。
- **retry 変異（ADR round 2 m2）**: プローブで、変異を有効にしたまま比較した。panic を拾う形ではない。
  初期容量 0 では **参照と同じバイト**（変異が見えない）。4096 では、同じ長さ（407,949 B）、inflate 可、CRC 同じで、
  **バイトだけが違う**。つまり `a_short_output_restarts_on_workers` が落ちるのは 4096 の場合だけで、
  落ちる理由はバイトの違い。ADR の要求（the bytes differ）は満たしている。テストのコメントに「0 では変異が見えず、4096 で落ちる」と書いておくと、後で 4096 を消されにくい。
- **計測**: `tools/heavy.sh` で再計測した（release、負荷平均 5.33 → 5.38）。表はどの行も PR と 1〜4 ms 以内で一致した
  （3.02 MiB は 43.5 ms、4.04 MiB は 57.3 ms 縮む。100k は inline 629.2 ms / 8 worker 88.5 ms、チャンク出力 4,099,888 B）。
  負荷平均の記録、入口だけの計測と `to_bytes` 全体の両方を出していること、150 ms 以下であることは、どれも ADR §6 の求めを満たす。

## 手書きの変異（PR とは別。コミットしていない）

`cargo test -p ooxml-core --all-features --lib chunked` で確かめた。

| ID | 変異 | 結果 |
|---|---|---|
| HM1 | worker が `ranges.get(i + 1)` を取る（番号を 1 つずらす） | 落ちた（`the_bytes_do_not_depend_on_workers_or_threshold`、`a_short_output_restarts_on_workers`） |
| HM2 | `of_this_build` のワーカー数を `cpus.min(1)` にする（並列を黙って無効にする） | 生き残った（m1） |
| HM3 | 閾値の比較を逆にする（`text.len() >= inline_below` なら 1 スレッド） | 生き残った（m1） |

HM2 と HM3 は、バイトについては equivalent mutant（バイトが変わらないのは §1 のとおり）。性能の方針を固定するテストが無いので残った。

## Open questions への判断

1. **閾値を part ごとにする**: 賛成。スレッドは part ごとに立つので、part ごとに判定すれば「1 回の deflate で 8 本まで」が守られる。
   保存全体で合計すると、3 MiB のシートを多く含む保存で part ごとにスレッドが立ち、§3 が避けたかった
   「小さな保存でもスレッドを立てる」に近づく。§3 の文言は D2 note で part ごとと明記する（m2）。
   D3 では「その part で再利用しないチャンクのテキスト」で判定する（note のとおり）。
2. **xlsx への feature の転送**: 妥当。docx と pptx は区切らないので要らない。python binding は既定で on になることを確認した。

## 他の open PR との干渉
#627（ADR-0031 N）は該当ファイルに触れていない。#629（ADR-0029 R2）は `xml/mutant.rs` の `Mutant` enum に
`PartLimitOnKeep` を足すが、D1 の変異より前の位置で、この PR の追加（enum の末尾と関数）とは別の hunk になる。
それ以外の `package/chunked.rs` と `Cargo.toml` には触れていない。

## CI
レビュー時点で `test, clippy, codegen --check` は pending。そのほかのジョブ（python、readers、libreoffice、oracle 類）は緑。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 3）

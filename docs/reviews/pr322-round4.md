# PR #322 レビュー（Opus, round 4・独立レビュー）

対象: fix/xlsx-journal-resolved-style-seeds @ 028270007f1a075dd223963c54dbda0f62a66370

## 結論（先に）

converged: no。コードの欠陥（古いキャッシュが残る入力）は見つからなかった。
ただし ADR の R3 本文と、owner が「正確にこの場合だけ」と決めた PR #278 のチャート許容差を、この PR の note が広げている。
これはレビュアーや作者ではなく **owner が決めること**（M1）。owner が承認すれば、コードの修正は不要で、文書の修正だけで済む。

## 前ラウンドの解消状況

round 1〜3 の判定には依存せず、独立に見た。product の挙動についての指摘（m1〜m3）に再発は見つからなかった。

## ADR は既にこれを求めているか

- **求めている側**: J1g (c) は、Oracle 1 の Journal 側が strip を期待するのは「final resolved style differs from the Base's」のセルだけ、と書く。
  P も style を index ではなく内容で比べる。`predicates.rs` の `style_seed` は main で既に resolved 比較である。
- **求めていない側**: §7.1 R3 の seed は「style-only changed cells」で、changed set は §4.4 の生の `s` の比較で決まる。
  §4.4 が P の比較に変えているのは content だけ。J1g (c) は J1 の受け入れ note で、等価 XF についての owner 決定の記録は見つからなかった。
- したがって main では規則の本文と oracle が食い違っており、PR は oracle 側に合わせている。

## Findings

### M1（Major、owner の決定が必要）: owner 決定の範囲を note で広げている
- 根拠 1: PR #278 M1 の owner 決定（2026-12-03）は、入力を「written and reverted」した場合の許容で、
  「the comparison accepts exactly the case above」と書く。この PR の note は「The #278 chart allowance applies when the
  equivalent XF leaves a valid Base point」とし、**戻していない**書き込み（別の index が残る）に広げた。
- 根拠 2: プローブ（`A1` を s=4 から等価な 1 へ、続けて `C1` の AddChart）で、sequential の点は `[]`、Journal は `[(0, "1")]`。差は実際に出る。
- 根拠 3: §4.4 / §7.1 R3 の本文は直っておらず、note と矛盾する。
- 評価: 値は Base のキャッシュで、入力の内容も書式も Base と同じなので、古い値ではない。問題は許容範囲を誰が決めるか。
- 修正案: owner に (a) R3 の style seed を resolved 比較にすること、(b) チャート許容差を等価 XF に広げることを聞く。
  承認なら決定を ADR に記録し、§4.4 / §7.1 に反映する。(b) だけ不可なら AddChart の扱いを別に設計する。

### m1（Minor）: `calc_inputs` が重くなる（append は変わらない）
- 解決するのは保存時、normalized read の入力更新時、AddChart 時。append では解決しない。
- 10,000 個の style op（release、各 1 回、共有マシン）。main は `674d9181`。

  | ケース | calc_inputs main → PR | 書き込み + read の交互 1 回 main → PR | append main → PR |
  | --- | --- | --- | --- |
  | 等価 XF | 3.8 → 9.5 ms | 3.7 → 7.4 ms | 131 → 136 ms |
  | 異なる XF 1 種 | 3.6 → 8.9 ms | 3.8 → 9.7 ms | 107 → 103 ms |
  | 異なるフォント 500 種 | 3.1 → 24.1 ms | 3.7 → 25.0 ms | 476 → 494 ms |

- save 全体は 175 → 195 ms（等価）、166 → 192 ms（異なる 1 種）。
- `StyleComparison` は呼び出しごとに捨てられるので、書き込みと read を交互に行うと毎回払う。
- 修正案: follow-up。組の比較結果を Journal に持つか、解決済み XF を index ごとにキャッシュする。

### m2（Minor）: 等価 XF のチャートを sequential と比べるテストが無い
- `equivalent_xfs_preserve_normalized_and_chart_caches` のチャート部分は Journal だけを見る。
- 修正案: owner の承認後、`chart_equals_plain_chart_over_saved_prefix` に等価 XF のケースを足す。

### n1（nit）: 既出の空行（round 2 の n3）が残る

## 確認したこと

- **「resolved」の中身**: `xf` の全属性（`apply*`、`quotePrefix`、`pivotButton`、名前空間付き属性）と全子要素（alignment、protection、extLst）、
  numFmt のコード、font / fill / border の木、`cellStyleXfs` の xf、cellStyle の名前。
  色は生の属性で比べるので、theme と indexed は等しくならない。1 点だけ違う 23 個の XF は、プローブで全組が不等だった。
- **等しいのに `CELL` / `GET.CELL` の結果が変わる組**は見つからなかった。
  比較から外れるのは XF の index、`builtinId`、コメントと PI、要素間の空白。`SUBTOTAL` は行の非表示を見るもので、セルの XF は見ない。
- **安全側の過剰 strip**: `apply*` の省略と明示、組み込み numFmt と同じコードの custom、theme と同じ色の indexed / rgb、
  解決できない参照、`mc:AlternateContent`、Strict 名前空間。
- **時点と R4**: `calc_inputs` は R4 より前に走り、保存で carried mark は消える。比較は常に同じ番号体系の中で行われる。
- **プローブ（すべて通過）**: 書き込みと等価 XF への変更、シート挿入なし・行挿入をまたぐ epoch、保存後の続行、truncate 後の seed。
  main では等価 XF の seed が残るので、同じ epoch のプローブは落ちた（期待どおり）。
- **不在セル**: `base_s: None` で、作成は常に seed。行の既定 style と同じ index や 0 でも、epoch をまたいで残る。
  行・列の既定 style を変える op は、この PR の前後とも style seed ではない。
- **部分集合**: 通常の経路では seed が減る方向。増えるのは carried の作成セルで、sequential もその呼び出しで strip している。
  `predicates.rs` に変更は無く、述語は緩んでいない。チャートの差だけが M1 の範囲。

## PR #302 との干渉

- `origin/impl/xlsx-ej-j3d` @ `9948bda9` を捨て branch に取り込み、**テキスト衝突は無し**（`journal/mod.rs`、`structural.rs`、ADR は自動マージ）。
- マージ後の `journal::` テスト（release、プローブ込み）: 520 passed / 1 failed / 21 ignored。
- 比較処理は style registry を起動も追加もしないので、growth mark には影響しない。truncate のプローブも通った。

## テスト結果と限界

- PR head（プローブ込み、release）: 493 passed / 1 failed / 16 ignored。
- 落ちた 1 件は `mutant_replay_canonical_range_is_killed`。main でも同じく落ちるので、この PR の退行ではない。debug では回していない。
- 最初の実行は 3 つの tree が target を共有してバイナリが混ざったため破棄し、tree ごとの target で取り直した。上の数値はすべて取り直した後のもの。
- 変異テストと 20,000 ケースの oracle は回していない。CI の `test, clippy, codegen --check` はレビュー時点で pending。
- 手順違反: 作業中に `pkill -f` を 1 回使った（自分の `run.sh` のパスを指定）。以後は自分が起動した PID だけを止めた。

## 判定

converged: no（Blocker 0 / Major 1 / Minor 2 / nit 1）。M1 は owner の決定待ち。

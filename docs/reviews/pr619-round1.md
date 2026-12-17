# PR #619 レビュー（Opus, round 1）

対象: test/xlsx-journal-read-counts @ 0a0ae79e0a176d9aa9645c1bdb581b2b09adf4bd

## 結論（先に）
converged: yes。テスト以外のビルドは変わらない。呼び出しは 11 か所とも `#[cfg(test)]` の文で、`read_counts` モジュールも `#[cfg(test)] mod` になっている。`cfg(test)` は検査対象のクレートにしか効かないので、依存する wasm/python バインディングや他クレートのビルドにも入らない。`strings.rs` の 2 つの `None =>` 腕は、ブロックの最後の式が元の式と同じなので意味は変わらない。カウンタとスイッチはすべて thread_local で、libtest はテストごとにスレッドを作り、ooxml-xlsx のライブラリ側はスレッドを起こさない（`thread::spawn`/`scope`/rayon 無し）。このため並列実行で値が混ざることも、`measuring()` が他のテストに漏れることもない。回数は個数の和なので、HashMap の順序には左右されない。Blocker と Major は無い。Minor 2 件と nit 2 件は follow-up でよい。

## 前ラウンドの解消状況
初回。

## 変異（手書き。レビューの clone で試し、コミットしていない）

| 変異 | 結果 |
| --- | --- |
| #615: `set_sheet_state` の `change.narrow = Some(..)` を消す | killed（hide/show: whole_load 1, census 3, context 2, index 2。上限は 0〜1） |
| `carry_sheet_state` が何も持ち越さない（narrow の context/index を捨てる） | killed（delete/rename: context 1, index 1。hide/show: 2。上限は 0〜1） |
| #610: `edited_max_s` を strict にする（`StyleDeltaAddedAboveMax` を常に on） | killed（insert 後の save で sheet_scan 1。上限は 0） |
| #612: seed の重複除去を、印ではなく `d.formulas.contains` の線形探索に戻す | **survived**（m1 を参照） |

ベースライン: `cargo test -p ooxml-xlsx --all-features --lib read_counts` → 2 passed, 1 ignored。

## Findings

### m1（Minor）: #612 の効果は回数では捉えられないのに、本文と ADR の note は「#605 と #609–#617」を対象として挙げている
- 根拠: #612 は CPU 時間の改善（seed の追加を O(n²) から印ベースに変えた）で、読み取りは 1 つも減らしていない。線形探索に戻す変異は生き残る（上の表）。ADR-0024 の新しい note の冒頭は "The speed-ups of PRs #605 and #609-#617 ... no output test sees one undone" と書いており、このテストが #612 も守っているように読める。#611（一度だけシリアライズする）も、捉えているのは `output_memo` を経由した style_part/sheet_scan だけで、シリアライズの回数そのものは数えていない。
- 修正案: note と本文に「#612 は CPU のみで対象外。正しさは `VERIFY_SEED_DEDUP` が守るが、速度は計測でしか守れない」と 1 文足す（#618 も同じ扱いになる）。

### m2（Minor）: 「回数が減ったので上限を下げて」という依頼が、通常の実行では誰にも見えない
- 根拠: `read_counts.rs:134` の `eprintln!` はテストが通ると libtest に捕捉されて捨てられる。読み取りを減らした PR は緑のまま通り、上限は古い値に残る。その後で後退しても、古い上限に戻るまでは検知されない。つまり「速度の改善を固定する」という目的が、次の改善ごとに少しずつ弱くなる。
- 修正案: 等号で固定し、減ったときは失敗させて「PINNED を `print_counts` の出力に更新」と示す。または under が空であることを assert し、同じ案内を出す。

### n1（nit）: `measuring()` が `OOXML_NARROW_OFF` を環境変数から読む
- 計測のためにこの変数を export したシェルで `cargo test` を回すと、このゲートは「a speed-up undone?」という誤った案内つきで落ちる。テスト側で `NARROW_OFF` を `false` に固定するか、失敗メッセージで変数に触れるとよい。

### n2（nit）: open 中の #618 との衝突
- #618 も `journal/tests/mod.rs`、`measure.rs`、ADR-0024 の末尾に触れている。どちらかが先に入ったら、もう一方は main の取り込みで、mod の行と note の順序の衝突を解く必要がある（テキストの衝突だけで、意味の衝突ではない）。

## CI
レビュー時点で、Rust（test/clippy/codegen）、python、libreoffice、ブラウザのジョブは pending。その他は pass。マージ前に全緑を確認すること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）

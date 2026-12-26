# PR #704 レビュー（Opus, round 1）

対象: impl/pptx-save-compression @ 88e2973ccd1eb59f8e3c3dfb65ff6102b3a4af2e

## 結論（先に）
既存の書き出し経路（`to_bytes` / `write_to` / `save` / `to_bytes_with_compression` / `to_bytes_with_deflate_level` / `to_bytes_unchunked`、xlsx の書き出し）は、
`write_with_compression` に `fresh_only: false` を渡しているだけで、分岐は `rewrite_raw` の `!fresh_only &&` しか変わっていない。そのため 1 バイトも変わらない。
新モードでの「書き直す part」の判定（dirty `Parsed`、clean でも detached な `Parsed`、`Replaced`）は Issue #701 の仕様どおりで、`Raw` は detached にならない（`add.rs:1509` は常に `Parsed`）。
Blocker/Major は無い。converged: yes。

## 前ラウンドの解消状況
（round 1 のため無し）

## 確認したこと
- 差分: 既存の 5 経路は `fresh_only = false` で、`rewrite_raw` も `fresh` の match も main と同じ式になる。`requested.is_none()` の chunked 経路（ADR-0030）は新モードでは通らない（新モードは `requested` が常に `Some`）。
- 新モード: `rewrite_raw` が常に false なので、`Raw` と clean `Parsed`（`part.deflated` の有無に関係なく）は `raw_copy_file` になる。dirty `Parsed` は `part.deflated` があってもチャンクを再利用せず、1 本の entry として指定の方式で書く。出力は正しい（性能面は nit1）。
- プローブ（コミットしない）: data descriptor 付き（`ZipWriter::new_stream`）の、Stored と Deflated が混ざった入力で sheet を 1 つ編集し、`to_bytes_with_fresh_compression(false/true)` を呼んだ。
  触っていない entry のレコード（ローカルヘッダ + データ + 後続）は `to_bytes()` の出力とバイト単位で同一。全 entry を最後まで読み、CRC 検証も通った。
  書き直した sheet は Stored（size = csize = 817）と Deflated（817 → 457）。何も変えていないパッケージでは `to_bytes()` とバイト単位で同一。
  ただし data descriptor は raw copy で消える（m1。`to_bytes` と同じで、既存の挙動）。
- Stored で書くとき: Seek できる writer なので、CRC とサイズはローカルヘッダに書き戻され、data descriptor は付かない。再読込と CRC 検証は上のプローブで通った。
- `from_template`: `Presentation` は `Clone` を実装していない。`from_package` は常に `false` で、`new`/`new_with` の 2 つの return だけが `true` にする。
  保存して開き直したデッキは「読み込んだデッキ」になり、ADR-0037 §6 の規則どおり。
  ADR-0028 のテンプレート fill（`template/render.rs:39`、`template/mod.rs:218`）は `from_bytes` で開いて `to_bytes()` で書くので、この API を通らず、影響しない。
- `save_with_compression`: バイト列を作り終えてから `write_atomic`（一時ファイル → sync → rename、失敗したら一時ファイルを消す）に渡すので、`save` と同じく原子的。
- 手元: `tools/heavy.sh cargo test -p ooxml-core -p ooxml-pptx --all-features` は全部通った（FAILED 0）。同じ 2 クレートの clippy `-D warnings` も通った。
  CI はレビュー時点で Rust の test/clippy/codegen ジョブが pending、それ以外は緑。
- 他の open PR: package.rs、presentation.rs、new_deck.rs、ADR-0001、ADR-0012 に触る PR は無い。

## Findings
### m1（Minor）: 「触っていない part のローカルヘッダが入力と同一」は、data descriptor が無い入力でしか成り立たない
- 根拠: zip の `raw_copy_file` は、bit 3（data descriptor）の付いた entry を、サイズと CRC をローカルヘッダに書き、descriptor の無い形に直す。プローブで、入力のレコードと比べると `[Content_Types].xml` が一致しなかった（flags `08 00` → `00 00`）。`to_bytes()` の出力と比べると一致した。
  既存の `to_bytes` と同じ挙動で、この PR が持ち込んだものではない。ただ、doc の「keep their original method and bytes」と core テストの前提（入力は zip crate が Seek で書いたもので descriptor が無い）は、この点に触れていない。
- 修正案: core テストに data descriptor 付きの入力を 1 つ足し、触っていない entry が `to_bytes()` と同一であることを固定する。doc には「圧縮データのバイト」が保たれると書く（follow-up で可）。

### m2（Minor）: 新モードで書き直す part は ZIP64 に対応しない（`to_bytes` は対応する）
- 根拠: `requested` が `Some` なので `chunked::write_fresh`（`ZIP32_LIMIT` を見て書く）を通らず、`start_file` で書く。detached な part の options は `SimpleFileOptions::default()`（`large_file` が false）。元の entry の `options()` も、元のサイズが 4 GiB 未満なら `large_file` が false。
  そのため、追加した part や 4 GiB を超えるまで大きくなった part は、zip crate の検査で `Err` になると読める（4 GiB の実データでは確かめていない）。
  壊れたファイルは書かない。既存の `to_bytes_with_compression` と同じ制限。
- 修正案: follow-up で、新モードの fresh 書きでもサイズを見て `large_file(true)` を立てる。少なくとも doc に制限を書く。

### nit1: 新モードは `set_deflate_level` と ADR-0030 のチャンク再利用を使わない
- 根拠: 新モードの fresh 書きは `compression_level(None)`（zip の既定、= `chunked::LEVEL` の 6）で、`part.deflated` を参照しない。pptx は chunk boundary を登録していないので、実害は無い。
- 修正案: core の doc comment に一言書く。

### nit2: 「Directory entries stay `Stored`」は書き直したディレクトリ項目にしか当てはまらない
- 根拠: 新モードでは、入力のディレクトリ項目（`Raw`）を元の方式のまま raw copy する。`Presentation::to_bytes_with_compression` と ADR-0012 の note の文言は、すべてのディレクトリ項目が Stored になるように読める。
- 修正案: 「書き直すディレクトリ項目は Stored」と書く。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 2）

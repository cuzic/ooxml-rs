# PR #601 レビュー（Opus, round 1）

対象: impl/xlsx-remove-vba @ c7a038196ddbf96f01d96aee73ca6ddf4b570871

## 結論（先に）
`remove_vba_project` は ADR-0009 §10 と #392 の owner 決定（1〜4）どおりに実装されている。
拒否はどれも `Err ⇒ byte-identical` で、取り外し後に part・関係・Override のぶら下がりは見つからなかった。
同じセッションでの他の編集（未保存のセル書き込み、シート追加・改名・削除）とも矛盾しない。
Blocker と Major は無い。converged: yes（Minor 2 / nit 1 は follow-up でよい）。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと（プローブ。コミットしていない）
- Err ⇒ byte-identical: PR のテストに加えて、次の 3 件も確かめた。いずれも拒否で、`to_bytes` は入力と同一。
  シートの `.rels` から別の型でプロジェクトを参照（core `RelationshipTypeNotAllowed`）。
  `_rels/.rels` から `vbaProject` 型で 2 本目を参照（`Malformed("unexpected relationships …")`）。
  未保存のセル書き込みの後の `.xlam` 拒否（直前の `to_bytes` と同一で、続けて `add_sheet` できる）。
- 孤立とぶら下がり: 署名が自分の `.rels` を持つ場合と、未知の関係型がある場合は拒否する（テスト済み）。
  削除される part の Override は消え、プリンター設定の `bin` Default（printerSettings 型）は残る。
  ADR が求める closed set は `remove_parts` の `kept_targets` と `relationships.len()==1` の検査で閉じている。
- 他の編集との組み合わせ: セル書き込み → `add_sheet` → 取り外し → セル書き込み → `rename_sheet` → `add_sheet` の後、
  2 つの書き込みが出力に残り、VBA の part は無い。読み直すと `Ok(false)` を返し、シートを削除して `.xlsm` パスへ保存できる（新しいセッションなので検査されない）。
- `save(path)`: 取り外し前に作った fork は `.xlsm` へ保存できる。`a.xlsx.tmp` は `ExtensionMismatch` になり、
  `b.XlSx` は通る。`b.xlsm` は `ExtensionMismatch` で、ファイルは作られない。
- 実 fixture: `62629_target.xlsm` は `Ok(true)`。`xlmmacro.xlsm`（XLM マクロだけで VBA なし）は `Ok(false)` で、
  出力は無編集で保存した場合と同一（無編集の保存で入力とバイト一致しないのはこの PR より前からの性質）。
- Python: `AddinNeedsVba` → `RefusedError`、`ExtensionMismatch` → `InvalidInputError` は、errors.rs 冒頭の規則
  （正しいファイルで操作できない → Refused、呼び出し側の指定が誤り → InvalidInput）に合う。`remove_vba_project` は
  まだ Python に公開されていないので、両方とも今は届かない。表の網羅テストは CI の python ジョブで緑。
- 他の open PR: #599 と #600 も `sheet_ops/mod.rs` と ADR-0009 末尾の post-acceptance note に追記している。
  後から入る側で末尾の追記が衝突する見込み（機械的に解ける）。

## Findings
### m1（Minor）: `bin` の Default が VBA 型のままの .xlsx が残る
- 根拠: `[Content_Types].xml` が `<Default Extension="bin" ContentType="application/vnd.ms-office.vbaProject"/>` で、
  プロジェクトに Override が無く、プリンター設定は Override で型付けされている入力（Excel が書く形の一つ）を作った。
  取り外しは `Ok(true)` を返すが、出力の .xlsx に VBA 型の `bin` Default が残る。core の `remove_parts` が
  「Default は消さない」仕様なので、この PR では消えない。OPC では使われない Default は合法で、part もぶら下がりも無いので Minor とした。
  ただし Excel がこの .xlsx を問題なく開くかは確かめていない。テストもプリンター設定型の Default しか扱っていない。
- 修正案: `bin` Default が vbaProject 型で、取り外し後にそれを使う part が無ければ Default を外す（core に小さな補助が要る）。
  少なくともこの形の入力をテストに加え、Excel で開けるかを手動確認のチェックリストに載せる。

### m2（Minor）: 正しい形の未知の関係も `Malformed` で拒否する
- 根拠: `sheet_ops/vba.rs` は、未知の署名関係型（将来の Office の署名など）や `vbaProject.bin.rels` の未知の関係を
  `Error::Malformed` で返す。Python では `MalformedFileError` になる。errors.rs の規則では、正しいファイルで操作できない
  場合は Refused にあたる。重複・解決不能は Malformed でよいが、「未知」は区別したほうがよい。拒否自体は無変更で、安全側に倒れている。
- 修正案: 未知の型には `Unsupported…` 系か専用の kind を使う。すぐ直さないなら ADR note に「Malformed として返す」と書く。

### n1（nit）: ADR note が customUI のコールバックに触れていない
- 根拠: ぶら下がりうるマクロ参照として VML と図形の `macro` だけが書かれている。リボン（`customUI` の `onAction`）も同じく残り、リンク切れになる。
- 修正案: note の保持対象に customUI を 1 語足す。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

CI の「test, clippy, codegen --check」はレビュー時点で pending だった。マージ前に緑を確かめること。

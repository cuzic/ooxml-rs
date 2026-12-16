# PR #599 レビュー（Opus, round 1）

対象: perf/xlsx-delete-sheet-scan @ 59b795bb35e00ae6ee00401f3d9f836e8b574e8b

## 結論（先に）
`check_tables_and_pivots` の拒否条件を全部たどったが、目印を持たない part で成り立つ条件は見つからなかった。
スキップしても拒否が消える入力は無い。`select_tab` は同じ木を借用で読むだけで、挙動は変わらない。
手書きの変異 4 つのうち、効く 2 つはテストで落ち、残り 2 つは予想どおり等価だった。
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）。

## 前ラウンドの解消状況
なし（round 1）。

## 検証したこと
- **拒否条件の網羅**（`sheet_ops/mod.rs` の `check_tables_and_pivots`、`part_lacks_markers` を通った後の全経路）:
  - walk 中の `TableInUse`（テキストか属性値に `fold(t)[` がある）: `fold` は `[` を生まない。
    値の中の `[` が生バイトの `[` でないのは次の場合だけで、どれも hazard（`&#` か `<!`）で捕まる。
    - テキスト: 文字参照（`GeneralRef` は定義済み 5 つか `&#` だけを解決し、他の実体名はパースエラー）、CDATA
    - 属性値: quick-xml の `normalized_value`（定義済み実体名と `&#` だけ。空白の正規化は `[` を生まない）
    - `RawNode::text()` は直下のテキストの連結で、`_xHHHH_` は解かない
    - 子要素での分断は 1 文字を隠せない（#581 M1 の型の穴はここでは無い）
  - `tableSlicerCache` / `worksheetSource` / `rangeSet` / `dataRef`: どれも `n.name().local()` の大小文字を区別した一致で、
    局所名は開始タグに字面で出る（接頭辞付きでも `:` の後に連続して出る）。DTD は parse が拒否する（`<!` は hazard）。
    `worksheetSource@sheet` の `escape::decode` は、要素名が字面で出た後の話なので関係ない。
  - 解析できない part のフォールバック: lossy UTF-8 の生テキストに `fold(t)[` を探す。不正な UTF-8 はスキップしない。
    UTF-16 の BOM 無し（NUL で parse は失敗する）でも、フォールバックに要る連続した `t1[` は生バイトに無いので、
    main と同じく拒否しない。
  - フォールバックで「シート名で拒否」するのは pivot cache definition だけ（同じ `ct.ends_with` 条件で例外にしている）。
    他の part の種別に、目印なしで拒否する経路は無い。
  - 目印 `[` / `tableSlicerCache` を table があるときだけにする条件: どちらの拒否も `tables` に一致が要るので正しい。
- **`.rels`・定義名**: workbook part の `<definedName>SUM(T1[Col])</definedName>` をプローブした
  （コミットはしていない）。on/off とも `TableInUse` で一致した。
- **`select_tab`**: `self.sheets.clone()` を取り除いたが、ループ本体は `self.sheets` を変えないので添字の意味は同じ。
  staged doc を先に、無ければ `pkg.xml_part` を読む順序と読む木は main と同じ。
- **Err ⇒ byte-identical**: コーパスの全拒否で `outcome` が確かめている。
  スイッチの off 経路は `part_lacks_markers` が `false` を返すだけで、残りは main のコードそのまま。
- **時計**: ライブラリ経路に新しい `Instant::now` / `SystemTime::now` は無い（`tick`/`prof` は cfg(test)。既存の `wasm_guard` が通る）。
- **テスト**: `cargo test -p ooxml-xlsx --all-features --lib` は 1168 passed / 0 failed（heavy.sh、59b795bb）。
- **手書き変異**（それぞれ当てて `sheet_ops::delete_prefilter` を回し、元に戻した）:

| 変異 | 結果 |
|---|---|
| `[`・`tableSlicerCache` を table が**無い**ときだけ足す | killed（`delete_prefilter_agrees…`） |
| `worksheetSource`/`rangeSet`/`dataRef` も table があるときだけ足す | killed（同） |
| hazard から `_xHHHH_` を外す | survived: 等価。この検査の値の読み方は `_x` を解かない |
| hazard から「先頭以外の PI」を外す | survived: 等価。PI は値に入らない |

## Findings

### m1（Minor）: コーパスが置き場所を custom・pivot・host sheet に限っている
- 根拠: `delete_prefilter_tests.rs` の `PLACES` には、workbook part（定義名）、`.rels`、不正な UTF-8 の part が無い。
  不正な UTF-8 は `the_delete_prefilter_is_not_vacuous` で戻り値を見ているだけで、
  「拒否が残る」（フォールバックで `TableInUse`）ことを on/off 比較で確かめていない。
  挙動は正しい（上の議論と、定義名のプローブで一致）。
- 修正案: follow-up で、定義名 `SUM(T1[Col])` と、`\xff` を含む壊れた custom part の `T1[Col]` を on/off 比較に足す。

### n1（nit）: UTF-16 BOM の判定は到達しない
- 根拠: `scan::part_lacks_markers` の `[0xff, 0xfe, ..] | [0xfe, 0xff, ..]`。0xFE と 0xFF は UTF-8 に現れないので、
  直後の `from_utf8` が必ず失敗する。害はない。
- 修正案: 消すか、「from_utf8 が拒否するが明示する」とコメントする。

### n2（nit）: hazard の説明がやや過大
- 根拠: `part_lacks_markers` の doc と ADR note は「PI・`_xHHHH_` が値を供給しうる」と読めるが、この検査では供給しない
  （変異 H/I が等価）。#581 の hazard を流用しているので保守的なだけ。
- 修正案: 「rename と共有の hazard をそのまま使う（ここでは保守的）」と書く。

## 他の open PR との干渉
#276（impl/xlsx-copy-worksheet）が `sheet_ops/mod.rs` と `scan.rs` に触っている。後から入る方が main を取り込むときに
`prefilter_mode` と `scan.rs` の追加分を確認する。

## Open question への意見（任意）
`select_tab` の `tabSelected` の生バイト検査を follow-up に回す方針でよい。同じ議論（属性名 `tabSelected` は字面で出る。
`want == false` のときだけスキップできる）がそのまま使え、`part_lacks_markers(&bytes, &["tabSelected"])` で書ける。
ただし、staged doc があるシートは生バイトでなく doc を読むこと。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 2）

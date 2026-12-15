# PR #581 レビュー（Opus, round 3）

対象: perf/xlsx-rename-sheet-scan @ 6c9e2c4514493e07ffe629b59f58a19ce1e4b59f

## 結論（先に）
round 2 の M1・M2・m1・n1 はすべて解消した。`char_data` を消し、「区切りでない文字の直後に開始タグ」を hazard にした判定は、
名前を分断しうる経路（子要素・PI・コメント・CDATA・参照）を漏れなく「必ず解析」に回している。140 通りのプローブで On == Off。
普通のファイルでは hazard は立たない（手元の xlsx 1,066 part で 0 件）。残るのはテストの穴 1 つ（Minor）。
converged: yes（Blocker 0 / Major 0 / Minor 1）。

## 前ラウンドの解消状況
- M1: 解消。`Q<x>zz</x>ux!A1`・`Q<x a="1">zz</x>ux!A1` は 10 か所すべてで On == Off（コーパスと下のプローブ）。
- M2: 解消。`char_data` が無くなり、PI の中を読むものが残っていない。`<?foo '?>` 前置のチャートも On == Off（`ChartAfterPi`）。
- m1: 解消（引用符の追跡ごと削除）。
- n1: 解消。`<x>{a}</x>{b}` は分断でない例として注釈を直し、`{a}<x>zz</x>{b}` を足した。

## 分断の経路の検証
`RawNode::text()`（`crates/ooxml-core/src/xml/node.rs:427`）は直下の `RawItem::Text` だけを連結する。スキャン本体（`scan.rs` の `scan`）は
Start / Empty / End で `buf` を flush し、Comment・PI・CDATA では flush しない（つまり連結する）。名前の run が 2 つのテキストに
またがるのは、間に次のどれかが挟まるときだけで、どれも捕まる:

| 挟まるもの | 捕まえる判定 |
| --- | --- |
| 子要素（空・テキスト持ち・属性付き・`<a:b xmlns:a=…>`・改行入りの開始タグ） | `has_text_before_a_child`（前半の最後の文字は run の文字で、区切りではない） |
| PI `Q<?pi?>ux` | `has_markup_hazard` の「offset 0 以外の `<?`」 |
| コメント・CDATA `Q<!--c-->ux`・`Q<![CDATA[u]]>x` | `<!` |
| 文字参照 `Q&#x75;x` | `&#` |
| 名前付き参照 | 区切り文字（`'` `"` `&` `<` `>`）しか作らない。前半が `&amp;` で終わると `;` が非区切りなので保守側で hazard |
| 終了タグ `<x>Q</x>ux` | 分断ではない（`f.text()` は `ux!A1`）。On == Off |

前半の最後の生文字が区切りなら、その文字は run に入らないので分断は起きない（`Q\n<x/>ux!A1` も On == Off）。
区切り文字は ASCII と U+FFFD だけで、大文字小文字の畳み込みで変わらないので、生の文字で判定してよい。

offset 0（BOM 後）の `<?` の免除: root より前なので要素テキストにも `buf` にも入らない（前に何も無い）。先頭が空白・コメント・
2 つ目の PI のときは、それぞれ offset ≠ 0 の `<?` か `<!` で hazard になる（保守側）。プローブで `""` `"\u{feff}"` `" "`
`"<?a?><?b '?>"` `"<!--x-->"` `"\n<?xml …?>"` を前置した `<f>Q<x/>ux!A1</f>` はすべて「解析する」側。

`DELIMITERS` は旧 `split([...])` の配列と同じ 10 文字（順序も同じ）で、needle の定義は変わっていない。

## Findings

### m1（Minor）: 分断のコーパスは ASCII の文字の直後でしか切っていない
- 根拠: 手書き変異（コミットしない）として、`has_text_before_a_child` の `!DELIMITERS.contains(&c)` を `c.is_ascii_alphanumeric()` にした。
  `cargo test -p ooxml-xlsx --all-features --lib sheet_ops` はコミット済みのテストが全部通る（45 passed、落ちたのは下の一時プローブだけ）。
  コーパスの `split` は先頭 1 文字の後ろで切るので、9 つの名前すべてで `<` の直前は ASCII 英字（`D<x/>ätä`）になる。
  一時プローブ `Dä<x/>tä!A1`（シート `Dätä`）は、この変異の下で On ≠ Off になり、変異を戻すと 10 か所すべて On == Off。
  挙動は正しく、守るテストが無いだけ。
- 修正案: コーパスの分断に「最後の文字の前で切る」綴り（`Dätä` なら `Dät<x/>ä`、`It's` なら `It'<x/>s` は区切りなので対象外）を足すか、
  `a_start_tag_after_text_is_a_hazard_and_markup_alone_is_not` に `"<f>Dä<x/>tä!A1</f>"` を足す。

## 確認したこと（問題なし）
- プローブ（一時、コミットしない）: シート `Host`/`Qux`/`Zed` で `rename_sheet("Qux", "Renamed")` を `Mode::Off`（main の経路）と `Mode::On` で比較。
  綴り 14 種（`Q<x/>ux!A1`、`Q<a:b xmlns:a="u"/>ux!A1`、`Q<a:b xmlns:a="u">zz</a:b>ux!A1`、`Q<x\n a="&gt;">zz</x>ux!A1`、`Q<?pi?>ux!A1`、
  `Q<!--c-->ux!A1`、`Q<![CDATA[u]]>x!A1`、`<x>Q</x>ux!A1`、`Q&#x75;x!A1`、`Q&amp;<x/>ux!A1`、`Q\n<x/>ux!A1`、`'Q<x/>ux'!A1`、`QU<x/>X!A1`、
  `SUM(Zed:Q<x/>ux!A1)`）× 10 か所 = 140 件、すべて On == Off（refusal は `outcome` が byte-identical を確かめる）。
- 速度（誤検知）: 普通の XML（`<si><r><rPr><b/><sz val="11"/></rPr><t>abc</t></r><r><t xml:space="preserve"> d </t></r></si>`、
  `<c><f>SUM(B1:B2)</f><v>3</v></c>`、inlineStr `<is><t>x</t></is>`、`\r\n` 入りの宣言）は quiet のまま（プローブで `cannot_mention` が true）。
  SpreadsheetML の要素はテキストのみか子要素のみで、`<` の直前は `>` か空白になる。`reference/fixtures` と手元の xlsx 97 本の
  1,066 part（`.xml` `.rels` `.vml`）を同じ規則（python、`-I`）で走査して hazard は 0 件。全 part 解析に落ちる普通のファイルは見つからない。
- Err ⇒ byte-identical: `outcome` が拒否ごとに確かめる。
- 時計: main との差分のライブラリ経路に `Instant::now` / `SystemTime::now` の追加は無い（タイマーは cfg(test) の `tick`/`prof`）。
- 干渉: `sheet_ops` に触る open PR は #276（停止中）のみ。
- CI: レビュー時点で `test, clippy, codegen --check` は pending、他は pass。マージ前に緑を確かめること。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 1 / nit 0）

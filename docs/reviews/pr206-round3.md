# PR #206 レビュー（Opus, round 3）

対象: impl/xlsx-ej-j1b @ 61520a34d9c4f5f36e5af3f484e98141bb6c307a

## 結論（先に）
round 2 の M1（生の `s != 0`）は挙動で解消を確かめた。oracle は style seed を C3b (d) どおり
「その呼び出しの時点で style-sensitive だった style 呼び出しが targets にし、Base と差分が残るセル」で判定し、
sensitivity は呼び出しごとに決まる。依頼された変種（値を書いて消す、styled 行の存在しないセルへの `StyleIndex(0)`、
途中で sensitive になる・ならなくなる、style を戻す）は両側とも oracle を通った。
ただし、Journal が R1 で skip した（何も変えない）style 呼び出しも oracle は seed に数えるので、
ADR どおりの Journal 出力を拒否する入力が残る（M1）。**converged: no**。

## 前ラウンドの解消状況
- M1（作られたセルの style 変更を生の `s != 0` で判定）: 解消。`content_differs` の存在差の腕は `!empty(x)` だけになり、
  style 側は `Doc::style_seed`（`rec.style_targets` と Base との差分）に移った。round 2 の b1 は `fixed_61`、b2 は `fixed_60`、
  b3 は `fixed_62` になり、3 つとも通る。b3（行の既定と同じ `StyleIndex(1)`）で両側が strip して flag を立てる点は、
  設計者が受け入れた作者の判断で、製品の挙動（style 呼び出しがセルを作れば存在の差分になる）と合っている。ADR の J1b note に規則と open question が書かれた。

## 循環していないこと
Journal 側の `style_targets` は `Pair` の sequential 側の記録（op リストと、各呼び出しの前に sequential の
`Workbook::style_sensitive()` を読んだ結果）をコピーしたもので、Journal の `style_seqs` や `calc_inputs` は読まない。
その意味で循環はしていない。ただし、そのために M1 が起きている。

## プローブ（コミットしない。`saved.rs` に一時的に足した）
Base は `custom_styles(false)`、Sheet1 だけ。
- **途中で sensitive になる**: `B1 = A2*1`、`E1 = A3*1`（どちらも `<v>`）、行 2 は `s="1" customFormat="1"`。
  `StyleIndex(2)` を A2 に → `formula(D5, CELL("color",A9))` → `StyleIndex(2)` を A3 に。
  両側とも B1 を残し（最初の style 呼び出しは sensitive でない）、E1 を strip する。oracle は通る。
- **途中で sensitive でなくなる**: `B1 = CELL("color",A9)` を持つ Base で `remove_formula(B1)` → `StyleIndex(2)` を A3 に。
  両側とも E1（`= A3*1`）を残す。通る。
- **style を戻す**: `B1 = CELL("color",A1)`、`C1 = B1+1`。A1 に `StyleIndex(2)` → `StyleIndex(0)`。
  sequential は B1 を strip、Journal は残して flag は false（正味で差分が無い）。通る。
- `fixed_61`（値を書いて `ClearValue`、style 呼び出しなし）: Journal は B1 を残す。通る。

## Findings

### M1（Major）: R1 で skip された style 呼び出しも style seed に数えるため、ADR どおりの Journal 出力を拒否する
- 根拠: `tests/mod.rs` の `apply_seq_recorded` は、sequential が受け付けた style 呼び出しの targets をすべて
  `seq_rec.style_targets` に入れ、`finish` がそれを Journal 側の `rec.style_targets` にそのままコピーする。
  製品の Journal は、セルの状態を何も変えない呼び出しを R1 で skip する（`accept_decided`。R2 も `style_seqs` の push も無い）。
  これは §7.1 の R1 どおりで、skip された op は見えない。再現手順（`styled_row_workbook()`、つまり `B1 = CELL("color",A2)`、`C1 = B1+1`、行 2 は `s="1" customFormat="1"`）:
  `num(A2, 5)` → `StyleIndex(1)`（A2 はすでに `s="1"` なので R1 skip）→ `ClearValue(A2)`。
  出力の A2 は空で `s="1"` のまま残る。Base には無いので存在の差分になる。
  Journal の tracked は `differs true, content_seq None, style_seqs []` で、`calc_inputs` の seed はどちらも空。
  Journal は B1 の `<v>` を残して flag も立てない。B1 が読む A2 の解決後の style は Base と同じ 1 なので、この cache は古くない。
  ところが `Pair::finish` は `Journal side: [cache/deps] cache: Sheet1!B1 keeps a <v> but Sheet1!A2 changed in content` で panic する。
  round 2 の M1 と同じ種類の誤りで、oracle に合わせると、Journal が R1 skip に seed を足す「修正」を招く。
  あわせて、`SideRecord::style_targets` の doc comment（「the Journal's applied ops」）とコードが食い違っている。ADR の J1b note の
  「a style call that found the workbook style-sensitive targeted it」も skip を区別していない。
  generator はまだ styled 行の style-sensitive ブックを作らないので、テストと 1000 ケースは通る。
- 修正案: style seed に数えるのは、そのセルを実際に変えた style 呼び出しだけにする。sequential 側で、呼び出しの前後でそのセルの状態
  （存在、`s`、内容）が変わった target だけを `style_targets` に入れる。Journal の skip 判定を読まないので循環しない。
  上の手順を fixed case にし（両側が通り、Journal は B1 を残す）、ADR note の規則に「セルを変えた（R1 で skip されない）」を足す。

## 実行
- journal の lib テスト: 191 ok / 6 ignored。
- `OOXML_J0_CASES=1000` の oracle1: generator 2 つが ok（197 s）。`git status` は空（regression 行は増えていない）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）

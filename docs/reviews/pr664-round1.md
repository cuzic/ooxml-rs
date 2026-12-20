# PR #664 レビュー（Opus, round 1）

対象: fix/xlsx-copy-c7 @ 53f4b57a2d34d609270f9097f64aba3e5cfd73d9

## 結論（先に）
直し方（`base_s: None` の carried セルを「Base なし」として C7 に渡す）は ADR-0024 C7 と ADR-0031 §6.2 に合っている。Base にあったセルのバイトを変える経路は、生成ケース 1,500 件の差分プローブでは見つからなかった。
ただし、`canonicalize_cells` の `no_base.contains(&at)` が線形探索で、C7 が changed set の大きさについて二乗になる。10 万セルの save が 25〜55% 遅くなる（M1）。
また、「session が作った Base の無いセルは結果が変わらない」という PR 本文と ADR note の主張は誤りである。テーブル名の変更の後では変わる（変わり方は C7 に合っている。m1）。
converged: no（Major 1）。

## 前ラウンドの解消状況
初回。#659 round 1 の推奨（「Base なし」の入口を作る）は、この PR で実装された。(1L) と (2F) の固定ケースも入っている。

## 検証

### 1. 「Base なし」の範囲（重点 1）
- `base_s: None` の carried セルができる経路は 2 つある。`copy_marks`（`journal/copy.rs` L110–123）と、`close_epoch`（`journal/structural.rs` L206）で epoch の snapshot に `c` が無かったセル（session が作ったセル）である。後者は、前の carry があればその `base_s` を引き継ぐ。だから、Base にあったセルが後で `base_s: None` になることはない。commit（L995）と replay（L287）は carried を消す。
- **差分プローブ**（コミットしていない）: `structural_case_s` の 1,500 件（`TestRunner::deterministic`）を `drive` し、`c7_no_base()` を空にした save と比べた。2 回の save で揺れる part（threaded comments の person など）は除いた。
  - copy を含むケースは 466 件、出力が違ったケースは 313 件だった。違った part は、1 件を除いてすべて session 中に作られた part（複製先）だった。
  - Base にある part が違ったのは 1 件だけで、copy を含まない。縮約すると、Position fixture で次の 4 op になる。`AddTable(J1:K3 "Tq0")`、`G1 = Tq0[[#Headers],[Column2]]&"x"`、`D2 StyleIndex(0)`（D2 は Base に無い）、`rename_table(Tq0 → Ts)`。main は `<c r="D2" s="0"/>` を書き、この PR は `<c r="D2"/>` を書く（m1）。
  - テーブル名の変更は、シートの数式を書き換えるときに、テキストを patch して parse し直す。そのため、session が作った node も clean になり、span は途中のテキストを指す。main の C7 は、この clean な node を飛ばしていた。
- **元のシートのセル**（コピーより前から存在したセル）: 元のシートの carried セルは、自分の `base_s` を持っている。`no_base` に入るのは複製先の sheet index のセルだけである（`c7_no_base` は sheet ごと）。上のプローブでも、Base の part の差は上の 1 件だけだった。
- **save → 再オープンの後のコピー**: commit で carried が消える。そのため、複製先のセルに印は付かず、bytes は元のシートの bytes のままになる（PR の「save, copy, save」の固定ケースもこれ）。
- **コピーのコピー、コピーの後の行の削除・挿入**: 複製先の carried は `base_s: None` で、`close_epoch` がそのまま引き継ぐ。死んだ id は落ちる。生成器は copy の後の構造操作を引くが、プローブでは Base の part への漏れは出なかった。
- **ロスレス往復（ADR-0001）**: Base にあったセルを `no_base` に入れる経路は無い。破る経路は見つからなかった。

### 2. Journal と逐次 API の差（重点 2）
例 1 で、逐次側は `s="0"` を書き、Journal は消す。これは既存の「許される差」である。
- ADR-0024 oracle 1 の P は解決スタイルで比べ、「a missing `s` equals `s="0"`」とする（§4.4）。
- 同じ形の差が、oracle 1 の固定ケースに明記されている（「the sequential side writes `<c r="B5" s="0"/>`, the Journal `<c r="B5"/>` by C7」）。§7.1 と C7 の規則（「there is no Base node」なら `s` は absent）にも合う。

### 3. 検出力（重点 3）
- oracle 1 は P で比べるので、`s="0"` と属性の順序を見ない。oracle 11 は F と L の両方に同じライブラリを使うので、この種の誤りは両側で同じに出て、bytes の比較では見えない（#659 round 1 と同じ）。この PR の挙動を守っているのは、新しい固定ケースだけである。
- 手書き変異（コミットしていない。`canonical::`、`journal::tests::{copy,commit,ledger*,r2,fixed,rebase}` の 252 件で回した）:
  - A: `plan` で、clean な `no_base` の node も飛ばす（`&& !no_base` を外す）。→ **殺された**。落ちたのは `a_copys_inherited_cells_are_canonicalized_as_the_sources` である。
  - B: `c7_no_base` が、`base_s` に関係なく carried セルをすべて入れる。→ **生き残った**（m2）。

### 4. 性能（重点 4）
- `c7_no_base()` の収集は、carried の 1 回の走査である。`c7_cells` と同じ程度の費用で、問題ない。
- 問題は `canonicalize_cells` の `no_base.contains(&at)` で、セルごとに `&[CellIndex]` を線形に探す。そのため、`|cells| × |no_base|` の二乗になる（M1）。

## Findings

### M1（Major）: C7 が `|changed set| × |no_base|` の二乗になる。10 万セルの save が 1〜3 秒遅くなる
- 根拠: `canonical.rs` の `paths.push(([si, ri, ci], no_base.contains(&at)))`。`no_base` は `Vec<CellIndex>` のスライスである。
  プローブ（release、`oracle_workbook("A1:C5")`、E11 から 10 万セルの `write_cells`、`insert_rows(0,1)` で carried にして save。`no_base` を空にした場合と交互に 2 回ずつ。計測中の負荷平均は 5〜6）の結果は次のとおり。

  | 場合 | `no_base` 空 | この PR |
  | --- | --- | --- |
  | copy なし（session が作ったセル 10 万） | 5.09 s / 4.92 s | 6.15 s / 7.04 s |
  | copy あり（複製先に carried 10 万） | 5.60 s / 5.92 s | 8.57 s / 8.74 s |

  1 万セルでは、差は 10〜40 ms だった。差は二乗で増えるので、100 万セルでは約 100 倍になる。
  ADR-0031 §6.2 は「The cost is the size of the changed set, not of the sheet」と書き、ADR-0024 §7.3 も save の費用を changed set に比例させている。copy が無くても、session が作ったセルが carried になる（構造操作の後）だけで、同じことが起きる。
- 修正案: `no_base` を sort して `binary_search` を使うか、`HashSet`/`BTreeSet` にする。あるいは `c7_cells` が `(CellIndex, bool)` を返すようにする。10 万セルで差が誤差に収まることを PR 本文に書く。

### m1（Minor）: 「session が作った Base の無いセルは結果が変わらない」は誤りである。テーブル名の変更の後では変わる
- 根拠: 上の検証 1 の縮約ケース（Position、`AddTable` → 表を参照する数式 → Base に無い `D2` に `StyleIndex(0)` → `rename_table`）。main は `<c r="D2" s="0"/>`、この PR は `<c r="D2"/>` を書く。
  変わり方は C7 に合っている（Base node が無ければ `s` は absent）。main のほうが C7 から外れていた。しかし、PR 本文と ADR-0031 の C1 note は「such a cell that the session created is unchanged by this (it never had a source span)」と書いている。この経路にはテストも無い。
- 修正案: note と PR 本文を「テキストを parse し直す op（テーブル名の変更など）の後の、session が作ったセルも C7 に入るようになった」に直す。この 4 op を固定ケースとして足す。

### m2（Minor）: 「`base_s` が `Some` の carried セルは Base なしとして扱わない」ことを守るテストが無い
- 根拠: 変異 B（`c7_no_base` が carried をすべて入れる）が、canonical と journal の固定テスト 252 件をすべて通った。
  この変異は、Base で `s="0"` を持つセルを、編集の後に `s` 無しで書く。また、後の epoch で R2 が Base に戻した clean な node を schema 順に並べ直す。後者は局所性に反しうる。
- 修正案: 固定ケースを 1 つ足す。Base が `<c r="X" s="0" …>` か、`t` が `s` より前にある `c` を持つセルに、構造操作をまたいで値を書き、`s="0"` と Base の属性順が残ることを確かめる。

## 範囲外の観察（この PR では直さない。Issue を推奨）
- **テーブル名の変更の後、Base にあったセルにも #660 と同じ逸脱が残る**。プローブで、Position の `A1`（Base は `<c r="A1"><v>1</v></c>`）に対して次の順に op を当てた。`AddTable` → 表を参照する数式 `G1` → `A1=5` → `A1 Font(bold)` → `A1 StyleIndex(0)`。
  - 最後に `rename_table` を足すと、Journal の save は `<c r="A1" s="0">` になる。足さなければ `<c r="A1">` になる。
  - 原因は #660 と同じである。parse し直した node が clean になるので C7 が飛ばし、`base_has_s` と `attr_rule` が途中のテキストを Base として読む。この PR の `base_s: None` だけでは直らない。
  - P は等しい。ADR-0024 C7 の「save の位置や履歴によらず 1 つの形」に反する。テキストを parse し直す他の op（名前の変更が数式を書き換える場合など）も、同じ可能性がある。

## 他の open PR との干渉
#659（test/xlsx-journal-copy-harness）は `journal/tests/{history/across,mod,predicates,tables}.rs` と ADR-0031 に触れる。`git merge-tree` で衝突は無かった。PR 本文のとおり、#659 のマージ後に `shortcut:` を戻す必要がある。

## CI（読んだだけ）
@ 53f4b57a の時点で、`test, clippy, codegen --check (Rust 1.99)` は実行中だった。それ以外はすべて成功していた。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）

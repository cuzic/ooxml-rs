# ADR-0033 レビュー（Opus, round 4）

対象: PR #638 `plan/xlsx-deferred-row-moves` @ `f9f785de`（ADR 本文 revision 4。spike は変更なし）。コードの確認は
merge-base `6c35b6ae` の `crates/ooxml-xlsx`。今の main `c680fe60` までの差（D4 の chunked deflate、journal の
`public.rs`・`commit.rs`）は、この ADR が依る箇所に触れない。

## 結論（先に）

rev 4 は round 3 の M1・M2 と Minor 4 件をすべて反映した。範囲を R1 だけにしたことも、E1 を外した理由も正しい。
ただし、R1 の規則の中心である「apply が書いたセルは scan の per-cell reader で読み直す」に、新しい穴が 2 つある。
- per-cell reader は、シート単位で決まる `ambiguous_group` を必ず `false` にする。そのため release では `Ok` のまま、
  whole rebuild と食い違う（M1）。
- 行ごとの相対参照の式（`K{r} = A{r}*2`、§7.3 の fixture そのもの）は、帯の後ろにあれば**毎回** text が書き換わり、
  読み直しの対象になる。そのため §8 の「2 回目以降の op は満額の利得」と、§9 の「rebuild 0.05 s 未満」は、ADR 自身の
  計測 fixture で成り立たない見込みが高い（M2）。

**converged: no**。

## 前ラウンドの解消状況

- round 3 M1（規則が apply より狭い）: **ほぼ解消**。
  - strip だけを受けたシートは `touched` に入る。読み直す範囲には strip の位置も入る。動かす entry の
    `results_stripped` と `spill_error` は scan の値に揃える。fid は詰め直し、`disturbed` は空にする。
    `disturbed` なシートは並べ直すか、フォールバックにする。§7 のテストと 4 つの変異も入った。
  - ただし「per-cell reader で読み直す」という手段に、新しい穴がある（M1）。
- round 3 M2（S6 が E1 を測っていない）: **解消**。E1 は Alternatives に移り、見直す条件も書かれた。§0 にも記録がある。
- m1（`validate` は行の順序を検査しない）: **解消**。§3 の前提の文が直り、フォールバックとテスト（`Ok`、バイトは main と同じ）が入った。
- m2（`VERIFY_RENUMBER` の循環）: E1 と一緒に該当しなくなった。
- m3（連続削除の空白）: **解消**。§3 で「消した item の範囲」で下げる。§7 に字下げのテストと変異 `WhitespaceNotCounted` がある。
- m4（context の中身、`ensure_index`、`side_touched`、`block`/`bx_any`）: **解消**。ただし `load_context` の変種は不要である（n1）。
- n1（単位名）: 解消（R1）。n2（step 8）: 解消。

## Findings

### M1（Major）: per-cell reader による読み直しは `ambiguous_group` を落とす。同じ `si` の master が 2 つあるグループが strip されると、release では `Ok` のまま whole rebuild と食い違う

- 根拠:
  - `ambiguous_group` は per-cell の値ではない。`SheetScan::finish` が、シート全体の slice について `si` ごとに
    master を数えて立てる（`census.rs:606-618`）。per-cell の `finish_cell` は、常に `ambiguous_group: false` で
    entry を作る（`census.rs:707`）。
  - ambiguous なグループの式は `Prec::Everything` になる（`graph.rs:166`）。そのため、行 op の `Band::seed_all(sheet)`
    の dependents に必ず入る。cache があれば、既定の `StripDependentCaches` で strip され（`edit.rs:1850`）、§3 の
    規則では読み直しの対象になる。
  - 一方、グループが帯にかからず、帯以降も読まなければ、`plan_formulas` はそのグループを飛ばす（`grid.rs:849-855`）。
    つまり op は `Ok` で通る。グループのセルが動くか消えるときは `grid.rs:859` で拒否されるので、`Ok` の op では
    master の数は変わらない。whole rebuild は `true` のまま読む。
  - 再現: `tests/phase1_review_r3.rs` の `p1_two_masters_with_one_si` の fixture（A1:A2 と A5:A6 が si 0 の master を
    それぞれ持ち、cache 付き）に、`insert_rows(10, 1)` をかける。
    - main: 4 セルとも `ambiguous_group: true` のままである。
    - §3 の R1: 4 セルとも strip 位置なので per-cell で読み直され、`false` になる。
  - その後の挙動が main と変わる。
    - `dependents` が狭くなる（`master_of` が最初の master を返し、A6 を A1 の `B1` から訳す）。
    - `cell_mut(0,0).set_number(1.0)` は main では `Err(SharedFormulaMaster)`（`edit.rs:969`）だが、R1 では handoff が通る。
    - member の式の読み出し（`worksheet.rs:1841`）も、main の拒否に対して訳した式を返す。
  - `VERIFY_ROW_SHIFT` はこれを捕まえられる。ただし、§7 には ambiguous なグループのテストも変異もない。
- 修正案: §3 の読み直しに一文を足す。「`ambiguous_group` はシート単位の値なので、読み直した entry には、元の entry の値を
  引き継ぐか、slice 全体で `si` ごとの master 数から求め直す」。前者を取る場合は、`Ok` の op が master の数を変えない
  根拠として `grid.rs:859` を書く。
  §7 に、上の p1 fixture と帯の後ろへの `insert_rows` のテストを足し、変異 `AmbiguityLost`（読み直した entry が
  `false` になる）を足す。

### M2（Major）: 行ごとの相対参照の式は、帯の後ろにあれば毎回 text が書き換わり、R1 はそれを全部読み直す。§8 の「2 回目以降は満額」と §9 の「0.05 s 未満」は、ADR 自身の fixture で成り立たない

- 根拠:
  - §3 は「`patches` で text を書き換えたセルは読み直す」と定める。§7 の変異 `CensusTextKept` の例どおり、
    `insert_rows(5, 1)` で `K10 = A10*2` は `K11 = A11*2` に書き換わる。
  - S1 の fixture（`journal/tests/fixtures.rs:285`、`<c r="K{r}"><f>A{r}*2</f><v>…</v></c>`、100,000 行）では、
    帯（5 行目）の後ろのほぼ全部、約 99,995 式が**毎回の op で**書き換わる。
  - 既定の policy では、最初の op で cache の strip も加わる。しかし strip がなくても、読み直しの量はほとんど同じである。
  - Journal の shadow は `Deferred`（`journal/replay.rs:61`）なので strip はない。それでも text の書き換えで、同じ量を読み直す。
  - したがって、§8 の「Later ops strip nothing new … and gain the full amount」は、strip だけを読み直しの原因と見ている点で誤りである。
  - 実際に消えるのは、ほぼ `SheetIndex::build`（S1 の `load_context(first_visible)` 0.21–0.22 s）だけである。
    census の 0.22–0.25 s は、約 10 万セルの位置引きと読み直しに置き換わる。この費用は spike も測っていない
    （「What the spike does not show」）。
  - §9 の受け入れ条件「the rebuild phase of the second op … under 0.05 s」は、§9 自身が指定する fixture と op では、まず満たせない。
  - 最初の op には、「main より遅くならない」という条件もない。1 セルずつの読み直しが、1 回の `scan_parsed_sheet` より
    遅くなる可能性も残っている。
- 意見（重点 3）: 費用モデルを直せば、R1 は A3 として十分な価値がある。直さなければ、価値は索引の移動（約 0.21 s、
  op の 16% 前後）にとどまる。
  - 読み直しは要らない。apply が書いた値は、計画にすでにある。
    - text・`ref`・detach・`inputs` は `FormulaEdit` にある。
    - strip による `has_cache = false` と `spill_error` の扱いは、セル書き込みの経路が census を tree なしで更新するのと
      同じである（`edit.rs:1975-1981` の `has_cache = false` と `lower_stripped_caches`）。
  - この形なら、entry の更新は O(書いたセル) で済み、tree を読まない。正しさは `VERIFY_ROW_SHIFT` が whole load と比べて確かめる。
  - shared の member の XML は、anchor の text が変わっても変わらない（member の text は空）。だから「members も全部読み直す」も要らない。
- 修正案: 次のどちらかにする。
  - (a) §3 の「読み直す」を、「計画の値（`FormulaEdit`、`planned.fids`/strip の位置）で entry を更新する」に変える。
    scan の per-cell reader を使わない（M1 もこれで消える。`ambiguous_group` は元の entry から引き継ぐ）。
    §8 の利得を「strip の有無によらず約 0.44 s から O(書いたセル) を引いたもの」に直す。
  - (b) 読み直しを残すなら、spike で読み直しの費用（約 10 万セル）を測り、§8 と §9 の数字をそれに合わせる。
    §9 に「最初の op も、2 回目の op も、`structural_ops_cost` で main より遅くならない」を足す。読み直しの集合が
    大きいときは、編集中のシートだけ `scan_parsed_sheet` に落とし、索引は移動したまま使う、という閾値も書く。

## Minor

- **m1**: 索引の移動の規則に `SheetIndex::wrapped_grid` がない。
  - `contains_wrapped_grid` は root から全要素を再帰で調べる（`index.rs:129-140`）。たとえば
    `<row r="7"><x:wrap><c r="A7"/></x:wrap></row>` のように、ラップされた `c` を含む行がありうる。
  - `validate` は直下の `c` しか見ない（`grid.rs:482`）。`check_edit` を呼ぶのは `strip_positions` だけである
    （`edit.rs:2085`）。そのため、式のないシートや `KeepStaleCaches` では、その行を消す op が `Ok` で通る。
  - fresh build は `wrapped_grid: false` になるが、移した索引は `true` のまま残る。その後のセル書き込みは、
    `UnresolvedSibling` で拒否され続ける（安全側の過剰な拒否）。
  - 求め直すには全体の走査が要る。§3 のフォールバックに「元の索引の `wrapped_grid` が true」を足す。`dump()` には
    `wrapped_grid` が入るので、テストは `VERIFY_ROW_SHIFT` で書ける。
- **m2**: 読み直す集合と、落とす集合の書き方が粗い。
  - (i) 「every strip position (`planned.fids` / `strip.sheets`)」は、`planned.fids` だけでは足りない。
    - `plan_strip` は、配列や動的配列の結果範囲（`deps.results` の rect）の中のセルも strip する（`edit.rs:1859-1863`、
      `2097-2121`）。
    - その中に別の式セルがあると（壊れた `ref` だが `Ok`）、その式の cache も消える。しかし、そのセルは `fids` にない。
    - 集合は位置（`planned.cells`、つまり `(sheet, at)`）で決める、と書く。
  - (ii) 「Entries of deleted cells are dropped」のほかに、消えた行の `vm_cells` も落とす。式でない `vm` セルも含む
    （`Census::vm_cells` は全 `vm` セルを持つ）。
  - (iii) `patches` の edit は text・`ref` だけではない。`detach_shared`（`t`/`si` を外すので kind が変わる）と、
    data table の `inputs` もある（`grid.rs:971-999`）。「`patches` のすべての edit」と書く。
- **m3**: いくつかの変異は、名指しのテストで殺せない。
  - `ShiftSkipsOne`（「any row op with a formula after the band」）: 帯の後ろの式が自分の行を読むと（`K10 = A10*2`）、
    text が書き換わって読み直しになる。そのため「動かす」経路を通らず、変異が生き残りうる。
  - `StrippedFlagKept`: `results_stripped` を持つ anchor が編集中のシートを読み、cache を持つと、strip で読み直される。
    この場合も変異が生き残る。
  - fixture を名指しする。
    - `ShiftSkipsOne`: text の変わらない式（`=$A$1`、`=1+1`）を帯の後ろに置く。
    - `StrippedFlagKept`: 編集中のシートを読まない anchor（`{=Sheet2!A1:A2}`）を使うか、`KeepStaleCaches` で走らせる。

## nit

- n1: §3 の「R1 needs a variant [of `load_context`] that does not call `ensure_index`」は要らない。`ensure_index` は、
  索引があれば何もしない（`workbook.rs:697`）。移した索引を先に `indexes` に入れれば、今の `load_context` で足りる。
  編集中のシートの context を先に読む必要もない。今の whole rebuild は `first_visible` の context しか読まない。
  ほかのシートは、次のアクセスで遅延して読まれる。

## 重点ごとの所見

1. **whole rebuild との一致**:
   - strip の対象は、編集中のシートもほかのシートも塞がった。strip だけのシートは `touched` に入り、読み直される。
     `results_stripped` と `spill_error` は scan の値に揃う。fid は詰め直す。`disturbed` は並べ直すか、フォールバックにする。
     削除の空白（m3）も塞がった。
   - context: `side_touched` で全シートの context を落とす規則は今のまま。`block`/`bx_any` のフィルタの下に
     `Narrow::Rows` を置く。どちらも正しい。
   - 新しく見つけた穴は次のとおり。
     - `ambiguous_group`（M1）。release で `Ok` のまま食い違う。
     - `wrapped_grid`（m1）。安全側の過剰な拒否。
     - 結果範囲の中の式と `vm_cells`（m2）。
   - 確かめたこと:
     - 削除で master が消える ambiguous なグループは、拒否される（`grid.rs:859`）。
     - セッションのセル書き込みが作る entry の `volatile`/`spill_error: false` は scan と一致する。`#SPILL!` は
       `CELL_ERRORS` にないので、cache として書けない（`setters.rs:103`）。
     - `SharedStrings::apply` は `count` と `uniqueCount` しか変えない。そのため、`touched` から sst が漏れても、
       item の cache は誤らない。
2. **`VERIFY_ROW_SHIFT` と変異**:
   - 比較は `verify_narrow` の中で、生きた package から別の値を作って行う。本物の比較であり、census・`by_pos`・
     `disturbed`・索引の `dump()`（`wrapped_grid` を含む）・`stored_columns` を覆う。
   - `StripCacheKept`、`StripOnlySheetCarried`、`DisturbedOrderKept`、`WhitespaceNotCounted`、`ColumnsKept` は、
     名指しのテストで殺せる。
   - `ShiftSkipsOne` と `StrippedFlagKept` は fixture 次第である（m3）。`AmbiguityLost` が足りない（M1）。
   - G3 の M6 検査は、テストでだけ動く census シートの検査である。`StripOnlySheetCarried` を捕まえるのには十分である。
3. **R1 だけで A3 として十分か**: 費用モデル（M2）を直せば十分である。
   - 1 回の行 op の 1/3 にあたる rebuild（0.44 s）は、op の判断を何も持たない「位置の帳簿付け」である。それを
     O(書いたセル) にできる。Journal の op・replay・recover にも同じ利得がある。
   - ただし、それは entry を計画の値で更新する場合である（M2 (a)）。tree から読み直すなら、ふつうのシートで行ごとの
     式が毎回書き換わるので、索引の分（約 0.21 s）しか残らない。
   - 残りの大きな費用（renumber 0.30 s と、save での再描画 0.21 s）は、core の primitive か遅延なしには減らない。
     §9 の後の計測で決める、という順序は正しい。
4. **Journal との関係と順序**:
   - shadow は同じ `edit_grid` を通り、`Deferred` なので strip はない。そのため、Journal では M2 の text の書き換え
     だけが読み直しの原因になる。
   - replay・`truncate`・`recover` は同じ op を再実行するので、追加の論点はない。
   - rebase は whole load と同じ census を受け取るので、変わらない。
   - G3 の後、#639（`workbook.rs`・`sheet_ops/mod.rs`）の後、という順序は正しい。
   - なお、R1 の `touched` は、今の行 op にはない（`rebuild_keeping` は narrow なしで呼ばれる、`grid.rs:1300`）。
     新しく作る集合になるので、`patches`・strip のシート・`change.docs`・calcChain・`.rels`・workbook を漏れなく
     入れること、と §3 に書くとよい。これは G3 の検査がテストで捕まえる。

## 判定

converged: no（Blocker 0 / Major 2 / Minor 3 / nit 1）

- M1 は、§3 に一文と §7 にテスト 1 つ・変異 1 つを足せば解ける。
- M2 は、読み直しをやめて計画の値で entry を更新する（a）のが最も簡単である。そうすれば M1 も同時に消え、§8 の利得も
  ADR の主張どおりになる。

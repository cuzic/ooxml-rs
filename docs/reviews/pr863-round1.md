# PR #863 レビュー（Opus, round 1）

対象: perf/docx-wasm-linear-build @ b432d18bacf803e3a4485221c21b0faa8f083674

## 結論（先に）
二乗時間の解消（正常系）と、`insert_runs` / `ParagraphPlan::write` の出力の同一性は確認できた。
しかし `append_paragraphs` は本文に `mc:AlternateContent` がある base で 1 段落書いた後に `Err` を返し
（Err ⇒ byte-identical 違反）、wasm の `build` はその汚れた文書のまま 1 段落ずつやり直すので、
**最初の段落が 2 回入った文書を `Ok` で返す**。また、後半で失敗する plan はやり直しで二乗時間に戻り、
16 MiB 以下の plan で数時間 CPU を使わせられる。converged: no。

## 前ラウンドの解消状況
round 1 のため無し。

## Findings

### B1（Blocker）: 本文に AlternateContent がある base で、`build` が段落を重複させた文書を `Ok` で返す
- 根拠: `append_paragraphs` は最初の段落を `body.insert::<P>()`（Append。AC があっても通る）で書き、
  2 個目以降を `insert_at(index)` で書く。`plan_insert_at` は親に AC があると `place_skipping(At)` で全体を走査し、
  p の slot を含む AC があれば `UnresolvedSibling` を返す（`crates/ooxml-core/src/lens.rs` の
  `if !matches!(position, InsertPosition::Append) && positional_interval…`）。このときすでに 1 段落目が書かれている。
  - docx プローブ: 本文 `<w:p/><mc:AlternateContent><mc:Choice Requires="w"><w:p/></mc:Choice><mc:Fallback><w:p/></mc:Fallback></mc:AlternateContent><w:sectPr/>`
    に 4 段落の `append_paragraphs` → `Err(Core(UnresolvedSibling(w:body)))` で、本文に `<w:p/>` が 1 つ増えている。
    同じ内容の 1 段落ずつ（`append_paragraph` + …）は `Ok`。
  - wasm プローブ: blank.docx の本文先頭に上の AC を入れた base と 2 段落（t1, t2）の plan で `build` → `Ok`、
    本文は `…</mc:AlternateContent><w:p>…t1…</w:p><w:p>…t1…</w:p><w:p>…t2…</w:p><w:sectPr>`（t1 が 2 回）。
    `build_with(.., false)` は t1, t2 の 2 段落。`doc.rs` のやり直しが、batch が書きかけた `doc` をそのまま使うため。
  - 本文直下の AC は Word の出力では稀だが、読み込める入力であり、黙ったデータ破壊。
- 修正案: (1) `append_paragraphs` は書く前にすべての挿入を確定させる（AC のある本文では 2 個目以降も
  `insert()`（Append）を使うか、`may_have_alternate_content` の親では最初に拒否する。書き込み途中の `?` が
  1 つも残らないことをテストで固定する）。(2) wasm のやり直しは base から `Document` を作り直してから行う
  （batch の約束が破れても出力が壊れない）。AC のある base の比較テストと Err ⇒ byte-identical テストを足す。

### M1（Major）: 後半で失敗する plan は、やり直しで二乗時間に戻る（CPU を使わせる攻撃に使える）
- 根拠: 1 段落 1 run の段落 n 個の最後に `"style":"NoSuchStyle"` の段落を置いた plan、release、`build(None, ..)`、
  負荷平均 69〜90 の機械で 1 回ずつ:

  | n | plan の大きさ | 後半で失敗 | 同じ n の成功 |
  | --- | --- | --- | --- |
  | 1000 | 85 KB | 0.55 s | 0.045 s |
  | 2000 | 171 KB | 1.88 s | 0.088 s |
  | 4000 | 343 KB | 10.3 s | 0.195 s |
  | 8000 | 687 KB | 87.9 s | 0.484 s |

  倍で 4〜8 倍（二乗以上）。16 MiB の上限（`PlanTooLarge`）では空段落なら約 48 万個入るので、外挿で数時間〜それ以上。
  エラーは `UnknownStyle` `/sections/0/blocks/8000/style` で正しいが、そこに着くまでが二乗。
  PR 本文と ADR-0038 の note は「unchanged from before」としているが、#859 の目的（build を線形にする）に対し、
  失敗する入力という最も安く作れる入力で穴が残る。base 側の条件でも同じ: 本文に `w:sectPr` が無く最後の段落が
  `w:pPr/w:sectPr` を持つ base は batch が必ず `SectionBreakAtEnd` で拒否し、正しい plan でも毎回二乗のやり直しになる。
- 修正案: やり直しをやめ、batch の検査がエラー位置を返すようにする。例: crate 内の
  `append_paragraphs_at(&[NewParagraph]) -> Result<usize, (usize, Step, Error)>`（`Step` = append / style / pPr / inlines）
  を作り、wasm は `{path}` / `{path}/style` / `{path}/pPr` / `{path}/inlines` に写す。
  旧経路と同じコードになることは既存の `batch_matches_one_by_one` の拒否ケースで確かめる。
  `SectionBreakAtEnd` は batch の中で最初の 1 段落だけ `append_moving_section` で書き、残りを batch で足せば線形のまま扱える。
  やり直しを残すなら、少なくとも回数に上限を付けて超えたら `PlanTooLarge` 相当で拒否する。

### m1（Minor）: batch 固有の拒否のうち 2 つがテストで固定されていない
- 根拠: 手書き変異。`append_paragraphs` から `check_new_content(..)?` を消しても、`SectionBreakAtEnd` の
  `return Err` を消しても、`cargo test -p ooxml-docx --test structure append_paragraphs` は通る（style 検査を消す変異は落ちる）。
  前者が無いと TooDeep / NamespaceNotInScope が書き込み途中の `?` で出て Err ⇒ byte-identical が破れ、
  後者が無いと A2（新しい段落が既定設定の新しいセクションに入る）が `Ok` で起きる。
- 修正案: 浅い `max_depth` の文書と、`w:pPr/w:sectPr` で終わる本文で `refused(..)` テストを足す。

### m2（Minor）: `append_paragraphs` は使わない gate まで要求する
- 根拠: 4 つの gate（Append, Format, Text, Structure）を items の中身にかかわらずすべて検査する。
  1 段落ずつの経路は Append と Format（`format_paragraph` は空でも gate を見る）は常に要るが、
  `insert_runs` は改ページ・段区切りがあれば Structure、無ければ Text の片方だけで、run が無ければどちらも要らない。
  wasm ではやり直しに落ちるだけだが、docx の公開 API としては過剰拒否（ADR-0011 note の「the gates of those four」とは合っている）。
- 修正案: 実際に使う操作の gate だけを見る（または note に「items によらず 4 つすべて」と明記する）。

### m3（Minor）: `build_time_is_not_quadratic` の余裕が小さい
- 根拠: 1500 と 3000 の最小値の比 < 3。線形でも比は約 2 で、負荷の高い CI（同居ジョブ、debug ビルド、
  テストの並列実行）では 3 回すべてで大きい方だけ遅れると 3 を超えうる。変異（1 段落ずつ）で比 7.5 なので、
  区別には十分な距離がある。
- 修正案: 比を 4 倍のサイズ差（例 1000 と 4000、線形 4・二乗 16）で取り、閾値を 8 にする。

### nit
- `append_paragraphs` の `if 1 + 4 > limit` は `set_paragraph_style` の写しだが、本文の深さ（path 長 1）を
  定数で書いている。`[b].len() + 4` のように元の式に合わせるとずれない。

## 確かめたこと（問題なし）
- `insert_runs` の 2 個目以降を `insert_at(i + 1)` にした変更: pPr・bookmarkStart・proofErr・ins・del・bookmarkEnd・
  commentRangeEnd・空白テキストとコメントの混ざった段落で、`EndOf` と各 `After(run)` に `&` `<` `"`、前後空白
  （`xml:space="preserve"`）の 3 run を入れ、旧 `structure.rs`（530c3c7c）と出力がバイト単位で同じ（9 ケースの Ok と 2 ケースの拒否も同じ）。
- `append_paragraphs` と 1 段落ずつの比較: 既存本文、表 + 本文末尾 `w:sectPr`、改行とインデントのある本文、空の本文、
  `w:sdt`、末尾 AC（両方とも拒否で無変更）でバイト単位で同じ。`_x0041_` もそのまま。
- 他の open PR で `structure.rs` / `doc.rs` / ADR-0011 / ADR-0038 に触れるものは無い。

## 判定
converged: no（Blocker 1 / Major 1 / Minor 3 / nit 1）

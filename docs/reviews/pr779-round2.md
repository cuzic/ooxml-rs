# PR #779 レビュー（Opus, round 2）

対象: impl/opx-gw5 @ 9c8cc744

## 結論（先に）
round 1 の M1 と n1 は直った。oracle 1 は `StyleK::DeclaredFont` を生成し、それで見つかった `XfContent.font` の欠陥
（宣言だけのフォントを持つセッションの `xf` を `StyleIndex` で再現できない）も正しく直っている。
ただし、この生成が ADR-0024 oracle 2 の Reload law を CI で落としている（M1）。
`test, clippy, codegen --check` ジョブが赤い。converged: no。

## 前ラウンドの解消状況
- M1（oracle 1 が `CellCall::DeclaredFont` を生成しない）: 解消。`StyleK::DeclaredFont(bool)` と、
  skip 集計の `skip_style` への振り分けが入った。変異で確認した（下記）。
- n1（宣言していない name/size は無視される旨の doc）: 解消（`setters.rs`、`read.rs` の doc）。

## XfContent の変更の確認
- 出力のバイトは変わらない: これまで読めたセッションのフォント（name と sz があり、outline と shadow が無い）では、
  `declared_font_fields` が NAME|SIZE を立てる。`condense`/`extend` のビットは要素があるときに立ち、書くのは値が
  true のときだけ。なので `build_font_with(p, &f.font, f.fields)` は `build_font(p, f)` と同じ XML を書く。
  読める範囲は広がった（name・sz の無いフォント、空の name）。outline と shadow は、従来どおり読めないものとして扱う。
  セッションのフォントを outline や shadow 付きで書く経路は無いので、この filter は防御のためのもの。
- `XfContent` の等値は、`Journal` が内容を控えて再生するときにだけ使う。フォント表の再利用はバイト列で決まるので、
  dedup の結果は変わらない。
- `Err ⇒ byte-identical`: `content()` は、`ensure_reserved`/`entry` の前に `probe(probe_font(f))` で拒否する。
  順序は従来と同じ。
- 変異: `content()` の `build_font_with(p, &f.font, f.fields)` を `u8::MAX` にすると、oracle 1 の 8 テストが落ちる
  （`sequential_equals_shadow`、`oracle12_*`、`oracle1_with_structural_ops` など）。
- `the_structural_generator_draws_table_renames` の下限を 10 から 5 にしたこと: 決定的な draw で 6 なので余裕は小さいが、
  「generator が列名の変更を引かない」退行はまだ検出できる。許容する（n1）。

## Findings

### M1（Major）: セッションの `xf` が NotExpressible のとき、normalized read がセッションの index を返し、Reload law が落ちる
- 根拠: PR の CI（run 52312987172、`test, clippy, codegen --check`）で
  `journal::tests::normalized::reload_law_on_a_style_sensitive_workbook` と `reload_law_and_replay_clause` が落ちる。
  最小ケース（fx: Sensitive）: `Style(Hot(0), DeclaredFont(false))`, `Content(Hot(0), Revert)` ×2,
  `Style(Earlier(0), Fill(false))`。失敗の内容:
  `after save, same Journal: (0, A1): style: NotExpressible { style_index: 5, reasons: ["font"] } != NotExpressible { style_index: 4, … }`。
  宣言だけのフォント（name が無い）は `Format` で表せないので、そのセルの書式は `FormatRead::NotExpressible { style_index }`
  になる。この index はセッションで作った `xf` のもので、Commit/R4 が使われていない `xf` を落とすと、保存の前後で値が変わる。
  `NormalizedCell::style` の doc（`journal/normalized.rs` L34「never a session index」）と ADR-0024 §6.1
  （セッションの style index を外に出さない）に反する。
  セッションの NotExpressible な `xf` を作れるのは、実際には `set_declared_font` だけ。この PR で公開 API から届くようになり、
  oracle 1 の生成で表に出た。
- 修正案: `read_normalized` で、セッションの範囲にある（Base の `xf` 数以上の）`NotExpressible` の index を、
  保存で変わらないキーに置き換える。たとえば `xf_content` の内容、またはフォント・塗り・罫線の要素のバイト列。
  Base の index はそのまま使う。置き換えた後、上の最小ケースを normalized の固定テストに加える。
  Base の index 以外を表すのに `FormatRead` の形を変える必要があるなら、PR の Open questions に書いて止める。

### n1（nit）: `the_structural_generator_draws_table_renames` の下限 5 に対し、実測は 6
- 根拠: `oracle1.rs` L2069。generator にもう 1 つ variant を足すと、また落ちうる。
- 修正案: 必要になったときに反復回数（320）を増やすか、列名の変更を引く確率を上げる。今は対応不要。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 1）

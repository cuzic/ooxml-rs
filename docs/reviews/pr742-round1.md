# PR #742 レビュー（Opus, round 1）

対象: test/docx-t7-table @ 30f73d008c9d56c84f14cf05f85bfab0c4b7cb96

## 結論（先に）
DT-12 の 48 行は期待 kind をリテラルで持ち、production（`Document::find`）と `reference::classify` の両方に突き合わせている。
期待値はコードから計算していない。各行は 1 件ちょうどの一致を要求するので、行が黙って抜けることもない。
`classify` に 12 個の手書き変異を入れ、11 個が表で落ちた。優先順位の隣どうしの組（run の拒否/CROSS、CROSS/MARK、MARK/MIXED、MIXED/WS）は、それぞれ入れ替えると落ちる。
Blocker/Major は無い。残りは、主軸の網羅を謳うコメントと実際の行が食い違う点と、IgnoreInvisible の hint 分岐に行が無い点（どちらも Minor）。converged: yes。

## 前ラウンドの解消状況
round 1 のため無し。

## 検証
`cargo test -p ooxml-docx --all-features --test t7 dt12` は通った（0.10 秒、debug）。変異は `src/replace.rs` に一時的に入れ、コミットしていない。

| 変異 | 結果（落ちた行） |
| --- | --- |
| CROSS と MARK の判定順を入れ替える | 落ちた（hyperlink-over-anchor-rpr-ws） |
| `inside` の始端を `<=` にする | 落ちた（anchor-edge-start） |
| `inside` の終端を `<=` にする | 落ちた（anchor-edge-end、beside-field-ok、hyperlink-whole-inside-ok） |
| UnpreservedWhitespace を返さない | 落ちた（3 行） |
| 末尾の空白の条件を外す | 落ちた（ws-trailing-unpreserved） |
| `xml:space="preserve"` の skip を外す | 落ちた（2 行） |
| FirstRun を Identical と同じ比較にする | 落ちた（2 行） |
| Identical で不可視の差を無視する | 落ちた（cross-invisible-identical） |
| MIXED と WS の判定順を入れ替える | 落ちた（cross-ws-and-diff-rpr） |
| rPrChange を Ok にする | 落ちた（inside-rprchange） |
| 空の失敗 run の Boundary event を出さない | 落ちた（textless-drawing-run-between） |
| IgnoreInvisible の第 1 比較を Identical と同じにする | **生き残った**（m2） |

## Findings
### m1（Minor）: 「anchors × rPr（交差する形）は全組み合わせ」というコメントが行と合っていない
- 根拠: t7.rs の DT-12 冒頭コメントでは、主 2 軸を全組み合わせにしたとある。アンカー {none, edge, inside} × rPr {same, diff, invisible} の 9 組のうち、inside×invisible と edge×invisible の行が無い。
  また anchor-edge-start と anchor-edge-end は、match が 1 run に収まる形なので、交差する形の edge×same にはなっていない。
  優先順位の判定は他の行が押さえているので、挙動の穴ではない。
- 修正案: 足りない 2〜3 行を足す（例: `run!("<w:noProof/>","ab")` + bookmarkStart + `run!("cd")` を Identical で MARK にする行と、3 run で edge にアンカーを置いて交差させる行）。足さない場合は、コメントを実際の行に合わせる。

### m2（Minor）: IgnoreInvisible の hint 分岐（`w:rFonts w:hint` と hint_neutral な文字）に行が無い
- 根拠: `same_formatting` の IgnoreInvisible には 2 つの分岐がある。noProof の行だけでは、2 つめの分岐（`rpr_children(_, true, true)`）がもう一方の分岐の代わりに通ってしまう。
  そのため、上の表の最後の変異が生き残った。hint が違う run どうしの行（hint_neutral な文字なら Ok、そうでない文字なら MixedFormatting）が 1 つも無い。
  Issue #739 の rPr 軸「不可視の差のみ」には、この分岐も含まれる。
- 修正案: hint だけが違う 2 run の行を 2 つ足す（hint_neutral な文字の needle と、そうでない文字の needle）。

### n1（nit）: Ok 行の適用は、既定の find で Ok が無いと黙って skip される
- 根拠: `if let Some(m) = … .find(|m| m.status.is_ok())`。いまの表で skip されるのは cross-diff-firstrun だけで、IgnoreInvisible の行は直前の比較で Ok だと確かめている。
  そのため実害は無い。ただ、適用した行の数を数えていないので、将来の行の追加で skip が増えても気づけない。
- 修正案: 適用した行を数え、期待する数を assert する。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 2 / nit 1）

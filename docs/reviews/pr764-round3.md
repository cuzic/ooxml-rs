# PR #764 レビュー（Opus, round 3）

対象: docs/adr-0039-s1-note @ aed601db

## 結論（先に）
round 2 の m1 は解消した。M1 は主要部分が解消した。層は upstream の `_active_sheet_index` を持ち、シート操作の後に G-W7 で書き戻す。
ただし、新しく足した範囲外の規則は upstream の挙動を取り違えている。upstream の getter は失敗せず、`None` を返す。保存時も `activeTab` を落とす。このため「no known difference」は、範囲外と非表示シートの場合に誤りである。
converged: no（Blocker 0 / Major 1）。

## 前ラウンドの解消状況
- M1: 一部解消。upstream 3.1.5 の `create_sheet`/`_add_sheet`（`workbook/workbook.py` L184–217）、`move_sheet`（L220–229）、`remove`（L232–235）、`copy_worksheet`（L397–415。`create_sheet` で末尾に足すだけ）は、いずれも `_active_sheet_index` を変えない。この点の記述は正しい。読み込みでは、upstream は最初の `activeTab` が非 None の bookView の値を使う（`packaging/workbook.py` L181–186、`reader/workbook.py` L51）。`BookView` の既定値は 0 なので、G-R6 と一致する。残る点は下の M1。
- m1: 解消。C1 の受け入れ条件に `"==x"` のテストを入れ、docstring も直すと書いた。

## Findings

### M1（Major）: 範囲外の添字について「upstream の getter は失敗する」は誤り。保存時の `activeTab` も upstream と食い違う
- 根拠: upstream 3.1.5 の `Workbook.active` の getter（`workbook/workbook.py` L153–161）は `IndexError` を `pass` する。このため例外を投げず、`None` を返す。保存は `get_active_sheet`（`workbook/_writer.py` L28–46）を通る。`wb.active` が `None` で、`visible_sheets[idx:]` が空なら `None` を返し、`views[0].activeTab = None` になる（`activeTab` は `Integer(allow_none=True)`）。つまり属性を書かず、Excel は先頭のシートを開く。
  - 例: 3 シートのブックで `wb.active = 2; wb.remove(wb.worksheets[2]); wb.save(…)`。upstream では getter が `None` を返し、ファイルの active は 0 になる。note の規則では getter が拒否する。また、範囲外の添字は G-W7 で書けない。そのため native の `remap_views` の結果が残る。これは `min(len-1)` に丸めた値なので（`sheet_ops/mod.rs` L965）、active は最後のシート（添字 1）になる。保存は `Ok` のまま、upstream と違う `activeTab` を書く。
  - 非表示シートでも同じことが起きる。upstream の getter は非表示のシートもそのまま返し、保存時に `visible_sheets[idx]`（idx 番目の可視シートで、idx 以降の最初の可視シートではない）へ移す。note は、添字が非表示シートを指すときに G-W7 をどう呼ぶかを決めていない。
- 修正案: 範囲外では getter が `None` を返す（upstream どおり）か、拒否する。拒否するなら、§ 10 に違いとして書く。保存前に、upstream の `get_active_sheet` と同じ規則で書く添字を決める（範囲外なら属性なし、つまり 0 / 非表示なら `visible_sheets[idx]`）。そのうえで G-W7 に渡すと書く。または、これらの場合を § 10 の既知の違いに入れる。どちらにしても「refused as upstream's getter would fail」と「without a known difference」の文言は直す。

## 確認したこと（問題なし）
- 書き戻しを `_state_lock` の中で行うことは、§ 7 の proxy の規則と矛盾しない。
- 負の添字（`wb.active = -1` で、upstream は最後のシートを返す）は setter（G-W7）の実装タスクで決めればよい。この note の範囲外である。
- CI: docs だけなので、関係するジョブは skip している。Rust job は確認の時点で pending だった。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 0 / nit 0）

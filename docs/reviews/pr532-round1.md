# PR #532 レビュー（Opus, round 1）

対象: impl/core-c6b-rebase @ cfad2f3ded810d914bfcd69c2981dbba7be03cf3（積み上げ #533 @ 1e7c10a2 と合わせて検証）

## 結論（先に）
span walk 本体は正しい。既存の直列化経路（`serialize`/`write_node`/`to_bytes`/`write_to`）は可視性の変更だけで、
docx/pptx の出力は構造上変わらず、ワークスペースのテストも緑。歩行器は `write_node` と分岐単位で一致し、
敵対的な文書（BOM、CRLF、`xml:space`、文字参照・サロゲート、入れ子の名前空間再束縛、`mc:AlternateContent`、
CDATA 分割、空要素の閉じタグ）でも出力 == `serialize()`、木 == 再パース、旧ソース解放が成り立った。
ただし、**dirty でない木に付いた属性表記の保存フラグが rebase 後も残り**、次の保存が reopen と異なる（M1）。
converged: no。

## 前ラウンドの解消状況
（round 1）

## Findings

### M1（Major）: dirty でない木では attribute-spelling フラグが rebase を越えて残り、次の編集の出力が reopen と違う
- 根拠: `serialize_for_rebase` は `!self.is_dirty()` で記録 0 件を返し、`apply_rebase` は `plan.recs.is_empty()` で
  即 return する。package 側も clean な Parsed part は `PartPlan::Keep` で木に触れない。一方フラグは公開 API
  `LensMut::preserve_attribute_spelling`（lens.rs、doc に「dirty 状態に影響しない」）で clean なノードに立てられる
  （xlsx `sheet_ops/grid.rs` の renumber や formula 編集はフラグを立ててから編集するが、編集が無変更なら木は clean のまま）。
  spike REPORT の caveat (i)「delta-0 で飛ばしたノードのフラグが残る」が clean な木の経路で未解決。
  プローブ（Layer 2、コミットしていない）:
  ```
  src = "<a><b  x = '1'/><c/></a>"; node_at_mut(&[0]).preserve_attribute_spelling(); // dirty にならない
  serialize_for_rebase + apply_rebase; twin = parse(out)
  両方に push_attr(y="2") + mark_own_dirty
  rebased: <a><b  x = '1' y="2"/><c/></a>
  reopen:  <a><b x="1" y="2"/><c/></a>
  ```
  「rebase 後の木は出力を開き直した木と同じ」（ADR-0024 C6、oracle 13、PR 本文の "every ... attribute-spelling
  preference cleared"）に反する。dirty な木では `shift_copied`/`Rec::Node` が全ノードを訪れてフラグを落とすので、
  clean な木（と package の Keep 経路）だけの穴。既存のテストはフラグを必ず編集と一緒に立てる（testkit `edit` case 4）ので捕まらない。
- 修正案: フラグが立ったことを `XmlDocument` 単位で覚え（例: lens 経由で立てたら bool を立てる）、rebase で clean な木
  （package の Keep 含む）でもその bool が立っていればフラグを落とす走査をする。あるいはフラグを編集時の一時状態に
  限定する（保存で落とす）。clean な木にフラグだけを立てるテストを Layer 2 と package の両方に足し、変異（走査しない）が落ちることを確かめる。

### m1（Minor）: Open question 1 — 登録 part が読めないとき `to_bytes_rebasable` は `Err` でなく decline にすべき
- 根拠: `to_bytes_rebasable` は `[Content_Types].xml`/package `.rels` の parse 失敗で `Err` を返すが、doc は
  「# Errors: the errors of `to_bytes`」で、`to_bytes` は成功する（#533 `an_unreadable_registry_part_errs_and_changes_nothing`）。
  呼び手は bytes を失い、もう一度 `to_bytes` で直列化し直す必要がある。どちらにせよ reopen（`from_bytes`）も同じ part を
  parse して失敗するので、フォールバック先は (A′) と同じエラーを報告するだけ。
- 修正案: decline にする（`RebaseDeclineReason` は `non_exhaustive` なので `RegistryUnreadable` などを足せる）。
  「返す bytes は常に `to_bytes()` と同じで、`Err` は `to_bytes` の `Err` だけ」という契約が無条件に成り立ち、二重の直列化も要らない。
  `Err` のままにするなら doc の `# Errors` を直す。

### m2（Minor）: rebase は open 時の検査を通らない（`max_package_bytes`）
- 根拠: `from_bytes_with` は展開後サイズの合計が `parse_options.max_package_bytes` を超えると `PackageTooLarge` で拒むが、
  `rebase_after_save` は新しい archive をそのまま original にする。小さい上限で開いた package を編集で上限超えにすると、
  reopen は拒否、rebase は受理になり、両者が一致しない（資源上限の迂回）。
- 修正案: `to_bytes_rebasable` で `new_archive` の宣言サイズを合計し、上限超えなら decline（m1 と同じ形）。

## 検証したこと（指摘なし）
- バイト同一性: `write.rs` の差分は 3 関数の `pub(super)` 化だけ。`XmlDocument` に `has_deferred` が増えただけで
  `serialize`/`write_node`/`to_bytes`/`write_to` は不変。歩行器は `write_node`/`write_child` と分岐ごとに一致
  （`render_preserved_tag` の部分書き込み後の `None` も両者同じ挙動）。`cargo test --workspace --all-features`（#533 の tip）: 2,845 passed, 0 failed。
- 交換の正しさ: 上の敵対的文書 5 種 x 1,500 seed x 4 ラウンド（28,831 rebase）で、出力 == `serialize()`、
  `same_tree`（全 span word とフラグ）、census、旧ソース非参照・`Arc::strong_count == 1`、次の編集のバイト一致がすべて成立、
  再パース失敗 0。`SStr::relocate` の範囲判定（copy 部分は delta 移動、それ以外は所有コピー、空値は新ソースへ）も正しい。
- 失敗の安全性: `to_bytes_rebasable` は `&self`。`rebase_after_save` は id・generation・各木のソースを先に確かめる。
  `&mut XmlDocument` を返すのは `xml_part_mut`（`touch` する）と registry plan の apply（`touch` する）だけなので、
  generation が同じなら木は記録時のまま。`xml_part` による Raw→Parsed は Keep で無害。deferred は decline（決定 3）。
- メモリ（決定 4）: copy 部分の値は新ソースへ付け替え、それ以外は所有コピー。`SpanPlan` は適用後に drop、
  旧 archive は置き換えで解放。`fork()` した package は旧ソースを持ち続けるが、それは fork の所有物で正しい。
- コスト: release で再計測（10k: serialize 1.1-1.3 / for_rebase 6.1-6.5 / apply 4.8-5.2 ms; 100k: 5.2 / 56.6 / 46.8 ms）。
  計装すると 100k の `serialize_for_rebase` は歩行 22 ms + `Arc<str>::from(String)` 34 ms（37 MB を新しい領域へコピー、
  ページフォルト律速）、`walk.out == src` は長さ違いで即終了。歩行と `serialize` の差の一部は計測の割り当て順（新規ページ）による。
  `apply_rebase` の約 20 ns/ノードは絶対オフセットの span と決定 4 の付け替えに本質的。避けられるのは Arc へのコピーだけで、
  sequential `to_bytes`（659 ms）比 約 5%。2x 目標に対して許容。
- 変異（手書き、production コードを直接書き換え）: `SStr::relocate` の空値分岐を素通し → `rebase_equals_reparse` で死亡;
  `Rec::Node` の census 計数を削除 → 同テストで死亡。
- 公開 API: `RebaseDeclineReason`（`non_exhaustive`）、`Rebase`（不透明）、`RebaseDeclined`、`to_bytes_rebasable`、
  `rebase_after_save` のみ。`SpanPlan`/`serialize_for_rebase`/`apply_rebase` は `pub(crate)`。C6c に必要な範囲で過不足なし。
- 他の open PR との干渉: なし（#516/#531 は置き換え予定、ほかは別ファイル）。

## 判定
converged: no（Blocker 0 / Major 1 / Minor 2 / nit 0）

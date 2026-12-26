# ADR-0035 レビュー（Opus, round 2）

対象: PR #684 `plan/pptx-size-and-layouts` @ `234d1027`（draft 2、ADR 本文のみ）。

## 結論（先に）

round 1 の M1（notes master の `sldImg`）は解消した。draft 2 の再配置の規則は `slides/notes.rs` の `scaled_master`/`fit` と
同じ枠・同じ選び方なので、テンプレートを拡縮した notes master と、`set_slide_size` 後に作る notes master が一致する。
`p:notesSz` を変えないことと矛盾しない（枠は notesSz の中にある元の箱のまま）。Minor 4 件と nit も解消した。
新しい Blocker/Major は見つからない。**converged: yes**。

## 前ラウンドの解消状況

- M1 `sldImg`: 解消。§1 の規則（幅を保ち高さを `width·cy/cx`、はみ出せば高さを保つ、箱の中央）は `fit`（`notes.rs:291`）と同じ。
  `scaled_master` も同じテンプレートの箱（`685800,1143000 / 5486400×3086100`）を notesSz で拡縮してから `fit` するので、
  notesSz が既定のテンプレートでは結果が一致する。既定サイズでは `5486400·6858000/12192000 = 3086100` で割り切れ、byte-identical の条件も崩れない。
- m1 `chOff`/`chExt`: 解消（§1 に明記）。
- m2 `PresentationFormat`: 解消（`new_with` は既定以外で `Custom`、`set_slide_size` は触らないと明記）。
- m3 `NewOptions`: 解消（呼び出し元を `..NewOptions::default()` に直す）。`#[non_exhaustive]` を付けるかは書かれていない（nit へ）。
- m4 `p:sldSz` 無し・API の形: 解消（スキーマ位置に挿入、読み取りは `DeckRead::slide_size() -> Option<(i64, i64)>` のまま）。
- nit（doc comment）: 解消（§2）。

## 確かめたこと

- テンプレートの部品は master・11 layout・notes master・theme だけで、handout master は無い。拡縮の対象の書き漏れはない。
- notes master の他の placeholder は notes ページの座標で、slide size に依存しない。§1 が `sldImg` だけを直すのは正しい。
- `p:sldSz` の挿入位置（`sldIdLst` の後、必須の `notesSz` の前）は `CT_Presentation` の順序と合う。

## Findings

### nit
- §1 の `sldImg` の規則は、丸め（`fit` は切り捨て）を含めて `notes.rs` の `fit` を使うと書くと、2 つの経路で 1 EMU のずれが出ない。
- `NewOptions` に `#[non_exhaustive]` を付けるかどうかと、公開 API の変更としての記録先を一言書く（round 1 m3 の残り）。

## 判定
converged: yes（Blocker 0 / Major 0 / Minor 0 / nit 2）

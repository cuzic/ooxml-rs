# PR #719 review round 1 (g1b: SVG picture, crop, rounding)

対象: loop-g1b @ 9fc1a669

## 結論

Major 2 件。修正後に再レビューする。bindings/python/Cargo.lock の未更新（CI python 赤）は Claude が 9fc1a669 で直した。

## Findings

### M1（Major）: `src` 属性と foreignObject 経由の外部参照を通す

- `validate_svg` が URL を見るのは `href` と CSS 系の属性、`<style>` だけ。
  `<foreignObject><img xmlns="http://www.w3.org/1999/xhtml" src="https://example.org/t.png"/></foreignObject>`
  や `<iframe src=…>` は通る。ADR-0037 §2（round 2 m5）の「外部参照は拒否」に反する。
- 修正案: `foreignObject` 要素と `script` 要素は、名前空間によらず拒否する。`src` 属性は、値が `data:` で始まらないかぎり拒否する（`href` と同じ判定）。それぞれに byte-identical の拒否テストを付ける。

### M2（Major）: 既存 media の再利用で content type を見ていない（ループのレビューの P1 が未対応）

- `ensure_image_media` → `find_media(package, bytes)` は、バイト列が一致する `image/*` の part をすべて再利用する。
  SVG のバイト列が `image/png` で格納されているデッキ（ADR-0037 が記録する upstream の Node フォールバック）では、その part が svgBlip の参照先になる。`image/svg+xml` の part は作られない。PNG フォールバックでも、逆の向きで同じことが起きる。
- 修正案: 再利用は、part の content type が要求した `info.content_type` と（大文字小文字を無視して）一致するときに限る。テストでは、SVG のバイト列を `image/png` として持つデッキに `add_svg_picture` を行い、svgBlip の参照先が `image/svg+xml` の新しい part になることを確かめる。

## 判定

converged: no

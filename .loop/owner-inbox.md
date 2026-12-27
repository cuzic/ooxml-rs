# owner-inbox（キューに入れない作業）

ドライバがタスクを `blocked_owner` / `failed` にしたときも、ここに追記する。

1. **spike S1b（ADR-0037 §8、受け入れ基準 1）**: レンダリングの閾値、Wasm サイズ、初期化・build 時間、ブラウザとバンドラ、
   plan の受け渡し方式（serde-wasm-bindgen と JSON テキスト）、§8 の 5 つの確認項目。LibreOffice（docker）とネットワークが要る。
   #703 のマージ条件で、queue の `s1b`。m1u10 の media の渡し方もこれで決まる。
2. **レンダリング比較ジョブ（受け入れ基準 6）**: S1b の閾値が決まってから、LibreOffice のジョブをどこで回すか（CI の別ジョブか手元か）。
3. **PowerPoint での確認（受け入れ基準 9）**: M1・M2 の出力を PowerPoint が修復なしで開くか。g1b の SVG 画像も。
4. **PowerPoint で作った fixture（受け入れ基準 7）**: master が 2 つあり sections を持つデッキを 1 つ、reference/fixtures/pptx に追加する
   （m1u13 の既存デッキのテストで使う）。
5. **upstream のデモの vendoring（§ Conformance、セマンティック比較ハーネス）**: PptxGenJS v4.0.1 の `demos/modules` を
   `packages/pptx/test/pptxgenjs/upstream/` に取り込み、コードとしてレビューする作業と、Q6 の画像の差し替え。ダウンロードしたコードを
   実行することになるので worker に任せない。取り込んだ後なら、ハーネス（dump・比較・`known-differences.json`・スコアボード、
   受け入れ基準 5）は queue に入れられる。
6. **upstream の出力の癖をどこまで再現するか（#705 の Open questions）**: `folderCorner`、空や部分的な line、shape の txBody の省略、
   `rtlCol=0` と list style、run ごとの pPr と `buNone`、lang/dirty/pitchFamily、`endParaRPr`、object id、`lastModifiedBy` と
   created/modified、notes の無い slide にも notes を書く挙動。plan を広げて再現するか、既知の差にするか。セマンティック比較の点数に効く。

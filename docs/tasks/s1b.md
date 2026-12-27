# spike S1b の数値（ADR-0037 §8、受け入れ基準 1）

owner の作業の目印で、ドライバは着手しない（state は blocked_owner）。中身は `.loop/owner-inbox.md` の 1。

- 計測するもの: ADR-0037 §8 の一覧（レンダリングの閾値、Wasm サイズ、初期化と build の時間、ブラウザとバンドラ、
  plan の受け渡し方式、§8 の 5 つの確認項目）。結果は ADR-0037 の note に書く。
- 終わったら owner が queue.json のこのタスクを `merged` にする。#703（m1u1）のマージ条件。

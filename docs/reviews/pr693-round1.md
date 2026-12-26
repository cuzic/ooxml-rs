# PR #693 レビュー（Opus, round 1）

対象: spike/0037-s1a @ e63db49df33b3768e519507d51565a0e3096762f

## 結論（先に）
Blocker / Major は無し。converged: yes。安全規則（`python3 -I`、DTD を読まない XML パーサ、リポジトリ外への出力、root 所有ファイル）は守られており、NOTES.md の数値は /tmp/s1a-run の compare/*.json（実行済み出力）と一致し、compare.py の 2 つの指標の計算も記述どおり。使い捨て spike として、Minor 3 件は直さなくてよい。

## 前ラウンドの解消状況
なし（round 1）。

## 確認したこと
- 安全: `dump.py` の XMLParser は `resolve_entities=False, no_network=True, load_dtd=False`。`make-images.py` は upstream を読むだけで実行しない。全 Python は `-I`。`rm -rf` は `resave.sh` の `mktemp -d` 配下のみ。Docker の bind mount は WORKDIR だけ（`/work`）で、リポジトリや $HOME は渡さない。root 所有ファイルは OUT 配下の `input.pdf`・`slide-*.png`・再保存 pptx だけで、親ディレクトリは呼び出しユーザー所有のため削除できる。
- 数値: compare.py は平均絶対差を total/(n*3*255)、変化率を max チャネル差 > 25.5（= 0.1*255）で数えており、NOTES の (a)(b) の定義と一致。全 6 本の compare JSON で compared == slides（欠落・サイズ不一致なし）。text の per-slide 値（0.0029/0.0068 … 0.0063/0.0190 …）と表の max も一致。noise A が全 13 枚で 0 という記述も JSON と一致。

## Findings
### m1（Minor）: p95 列は n ≤ 19 では max と同一で、情報が無い
- 根拠: compare.py `percentile` は nearest-rank（ceil(n*0.95)-1）。n = 2/5/6 では常に最大要素を指す。NOTES の表は max と p95 を別の列に並べているが、全行で同値。計算自体は正しいが、「p95 でも 0.02 未満」という読み方は「max でも」と同じ主張にしかならない。
- 対応案: NOTES に「n < 20 のため p95 = max」と 1 行足す。ADR で p95 を予算に使うなら、スライド数の多いデッキで測る。

### m2（Minor）: OUT のリポジトリ外ガードが spike ディレクトリ配下だけを見る
- 根拠: run-all.sh / render.sh / resave.sh / fetch-upstream.sh の `case` は `$SPIKE_DIR` 配下のみ拒否。OUT がリポジトリ内の別ディレクトリ（例: リポジトリ直下の `target/`）でも通る。ファイルを消す処理は無いので、誤って成果物がリポジトリ内に出る程度。
- 対応案: 不要（使い捨て）。直すなら `git rev-parse --show-toplevel` と比較する。

### m3（Minor）: コンテナはネットワーク有効、Python 依存は版固定なし
- 根拠: lo-docker.sh の `docker run` に `--network none` が無い。run-all.sh の `pip install Pillow lxml` は版固定なし（python-pptx のみ 1.0.2）。入力は spike 自身が生成した pptx なので実害は小さい。
- 対応案: 不要。ADR-0037 の本ハーネスでは `--network none` と固定版を使う。

## 他の open PR との干渉
spikes/0037-pptxgenjs/ のみに触れる PR なので、他 PR との重複は無い。

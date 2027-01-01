# ooxml-rs — エージェント共通ガイド（Codex・Claude 共通）

Rust で xlsx / docx / pptx を **ロスレスに往復編集** するライブラリ。設計の出発点は
`docs/adr/0001-lossless-round-trip-architecture.md`。実装前に、担当フェーズの ADR
（`docs/adr/`、Accepted のもの）とその review ファイルを読むこと。

## 役割分担

| 担当 | 仕事 |
| --- | --- |
| Claude | ADR の設計と spike、owner への質問の整理、PR の敵対的レビュー（Blocker/Major 探し）、マージ判断 |
| Codex | Accepted ADR に沿った実装、レビュー指摘の修正、main の取り込みと衝突解消、テスト・fixture・fuzz target の追加 |
| CI / スクリプト | テスト、clippy、`codegen --check`、python-pptx オラクル、変異テストやコーパス走査などの機械的検証 |

仕事は「タスク仕様」（スコープ・受け入れ条件・触ってよいファイル）で渡す。新しい作業は `[codex] …` の Issue、
既存 PR への修正や main の取り込みはその PR の `## [codex] タスク仕様` コメントに書く。
レビュー指摘の根拠は PR ブランチにコミットされた `docs/reviews/prNN-roundK.md` を読む。
仕様に無い判断が要るときは、実装で決めずに PR 本文の「Open questions」に書いて止める。

## 完了の定義（どの PR も）

```sh
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo xtask codegen --check
```

- journal のテスト生成器や reach/coverage テストを変えた PR では、変更した操作やモジュールに関係する
  生成テストと reach/coverage テストだけをテスト名で絞り、手元で `OOXML_FULL_ORACLES=1` を付けて全件回す。
  例えば、保存後の再編集を検証する `bisim` モジュールを変えた場合は次を実行する。
  PR の CI は縮小版を使うため、journal 全体の全件実行は main の CI に任せる。

  ```sh
  OOXML_FULL_ORACLES=1 tools/heavy.sh cargo test -p ooxml-xlsx-oracles journal::bisim::
  ```

  `OOXML_FULL_ORACLES=1` で回すときは、テストのスレッド数を絞り（`-- --test-threads=2`）、
  `systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0` のようにメモリ上限を付ける。
  1 テストで数百 MB 使うものがあり、コア数ぶんの並列で他のセッションのメモリを圧迫しうる。
  オラクルが読む範囲は used range に比例させる（セルが最終行にあっても、全行を `Vec` に溜めない）。
- PR の **CI** では変更に関係するジョブだけを回し、`cargo test` は変更クレートとその逆依存に絞る。
  共通基盤の変更や影響範囲が不明な場合は workspace 全体をテストし、文書だけなら上記のテストを省略する。
  clippy と codegen のチェックは毎 PR 全範囲で回す。対象のチェックはすべて通すこと。
  手元で workspace 全体を回す必要はない。
  main と衝突している PR では CI が走らないので、先に main を取り込む。
- main への push では全ジョブを workspace 全体で回す。main の CI が落ちたら、Claude が失敗したテスト名と
  再現方法を記載した Issue を立て、修正 PR を最優先で出す。直るまで関係する PR のマージを止める。
- 開発中と修正ラウンド（Minor の修正、main の取り込み）では、触ったモジュールのテストだけを手元で回してよい。
  PR の最初の push の前には、次を通す（「手元のビルドの負荷」も読む）:
  - 触ったクレートのテストと clippy:
    `cargo test -p <crate> --all-features` と `cargo clippy -p <crate> --all-targets --all-features -- -D warnings`
  - `codegen/`、`xtask/`、生成物に触れたときは `cargo xtask codegen --check`
- PR 本文には、手元で回したものと CI に任せたものを分けて書く。CI が終わる前に「全部通った」と書かない。
- `ooxml-pptx` か `ooxml-core` に触れたら、CI の python-pptx オラクル（`.github/workflows/ci.yml`）も通ること。
  手元で回す場合（pip にネットワークが要る。無ければ CI に任せる）:

  ```sh
  T=$(mktemp -d)   # リポジトリの外
  python3 -m venv "$T/venv" && "$T/venv/bin/pip" install -r crates/ooxml-pptx/tests/oracle/requirements.txt
  cargo run --release -p ooxml-pptx --example oracle_cases -- "$T/cases"
  "$T/venv/bin/python" -I crates/ooxml-pptx/tests/oracle/check.py "$T/cases" reference/fixtures/pptx
  ```
- `bindings/python/` かその依存クレートに触れた PR は、CI の `python` ジョブも緑であること（手元では任意）。
- **拒否は無変更**: 編集 API が `Err` を返したら、保存結果は入力とバイト単位で同一（`Err ⇒ byte-identical`）。
  新しい拒否には必ずこのテストを付ける。
- **局所性**: 編集は触ったノードの span の外を変えない（ADR-0001 の T1/T1b/T2）。
- 新しい公開 API・拒否・挙動変更は、該当 ADR の post-acceptance note か PR 本文に記録する。
- 新しいコードには、それを壊す変異（手書きでよい）を最低 1 つ用意し、テストで落ちることを確かめる。

## 手元のビルドの負荷

同じマシンで複数のエージェントが同時に作業する。重いコマンドを重ねると全員が遅くなり、計測値も信用できなくなる。

- cargo の並列数は 8 を標準にする: `export CARGO_BUILD_JOBS=8`（CI には設定しない）。
- worktree 間で依存クレートのビルド結果を再利用したい場合は、任意で sccache を使える。
  初回は `cargo install --locked sccache` でインストールし、使うシェルで次を設定する。
  キャッシュは worktree 間で共有し、上限を 4 GiB にする。ユーザーやリポジトリの Cargo 設定は変更しない。

  ```sh
  export SCCACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sccache"
  export SCCACHE_CACHE_SIZE=4G
  export RUSTC_WRAPPER=sccache
  ```

  サーバーを初めて起動するときは `tools/heavy.sh` の外で `sccache --start-server` を実行する。
  ビルド後に `sccache --show-stats` でヒット率を確認できる。インクリメンタルビルドはキャッシュ対象外。
- workspace 全体のテストと clippy、ADR が求める長時間の oracle（20,000 ケースなど）、性能計測は、
  `tools/heavy.sh <コマンド>` で実行する。同じユーザーの中で 1 本ずつ順番に走る。
  `CARGO_BUILD_JOBS` が未設定なら 8 にする（設定済みの値はそのまま使う）。これはビルドの並列数で、テストのスレッド数は変えない。
- 順番待ちは長くなることがある。時間制限のある実行環境では、バックグラウンドで実行して完了を待つ。
- ロックは、起動したコマンドの子プロセスが残っている間も続く。待ちが終わらないときは
  `fuser -v "/tmp/ooxml-rs-heavy-$(id -u).lock"` で持ち主を調べる（ほかのエージェントのプロセスは止めず、報告する）。
  一覧には待っている側（`flock` とその親の `bash`）も出る。それ以外が持ち主。
  `heavy.sh` の中で常駐プロセスを起動するときは、その起動に `9>&-` を付けてロックを渡さない。
- `heavy.sh` が止めるのは `heavy.sh` どうしの重なりだけ。性能計測は負荷が下がるのを待たず、比べる 2 つ（main と PR など）を
  交互に 3 回ずつ測り、各回の開始と終了の負荷平均（`uptime`）を計測値と一緒に報告する（owner 2026-12-27）。
  性能計測は `-p ooxml-bench` だけで回す。`ooxml-xlsx-oracles` と同じコマンドに並べない（`test-support` の仕掛けが入ったライブラリを測ってしまう。ADR-0040）。

## 安全規則

- **第三者ファイルは信頼しない入力**。コーパスや fixture を読むスクリプトは `python3 -I`、
  エンティティ解決なし、DTD を含む part は読み飛ばす。ダウンロードしたものを実行しない。
- プローブや一時ファイルはリポジトリの外（スクラッチ領域）に置く。リポジトリに `PWNED` のような
  検証用の残骸を残さない。
- 作業が終わり、PR を作るか更新して報告を書いたら、**その作業のために自分で作った**一時クローン、`/tmp` の作業ディレクトリ、
  build target（`CARGO_TARGET_DIR`）を消す。1 つの作業で数十 GB になることがある。消す前に、すべて push 済みであること
  （`git status` が空で、`git log --all --not --remotes` も空）を確かめる。
  ほかのエージェントと共有している target や、タスク用の `git worktree` は消さない（worktree はマージ後に Claude が片付ける）。
  PR 本文で参照する成果物は残してよい。
- 生成物（`crates/ooxml-schema/src/generated/`、`crates/ooxml-core/src/generated/parts.rs`、
  `codegen/report.txt`）は手で直さず、
  `codegen/allowlist/*.toml` や `codegen/overrides.toml` を直して `cargo xtask codegen` で再生成する。
  生成型の公開名を変える変更は ADR-0002 の note に書く。
- コミットやコメントにマシン固有の情報（ユーザー名、uid、絶対パス）を入れない。

## Git の約束

- ブランチは `plan/… impl/… core/… fix/… test/… docs/… chore/… ci/… perf/… spike/…`。
  1 つの作業に 1 つの `git worktree`。共有 checkout でブランチを切り替えない。
- **merge で追従し、rebase / force-push はしない**。衝突した生成物は再生成する。
- PR ブランチには Claude のレビューファイルのコミットも入る。既存 PR で作業を始める前と、push が拒否されたときは
  `git pull --no-rebase origin <branch>` する（ブランチ名を必ず書く。上流が main のままだと main を取ってくる）。
  新しいブランチの最初の push は `git push -u origin <branch>`。
- main の取り込みで手書きの衝突解消をしたら、そのマージコミットのメッセージに、何をどう解いたかを書く
  （マージ前に `git show --remerge-diff` で確認される）。
- Codex は PR を作って更新するが、**マージはしない**。マージは Claude が `.claude/skills/merge-pr` の手順で
  行う（owner が行ってもよい）。レビューを担当した Claude は、レビューファイルのコミットだけを PR ブランチに push する。
- 積み上げ PR はタイトルに「stacked on #NN」と書く。
- コミット末尾に、使っているツールの `Co-Authored-By:` トレーラーを付ける
  （例: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`）。PR 本文の末尾はツールの既定の署名に従う。
- レビュー指摘を直すコミットのメッセージには指摘 ID（`M1` `m2` など）を書く。

## リポジトリの地図

| 場所 | 中身 |
| --- | --- |
| `crates/ooxml-core` | OPC パッケージ、Layer 2 の `XmlDocument`/`RawNode`/lens、`RegistryPlan`（part・関係の追加削除） |
| `crates/ooxml-schema` | `cargo xtask codegen` の生成物（`*View`/`*ViewMut`、`ChildOf`、slot） |
| `crates/ooxml-{xlsx,docx,pptx}` | 各形式の API。`examples/manual_check.rs` が owner 用の手動確認ファイルを書き、`cargo xtask manual-check <outdir>` が 3 形式分を zip と CHECKLIST.md にまとめる |
| `crates/ooxml-bench` | 性能計測 |
| `crates/ooxml-robustness`, `fuzz/` | fuzz target と oracle（**まだ main に無い**。PR #36 で入る予定） |
| `xtask/` | `cargo xtask codegen`（生成）と `cargo xtask manual-check` |
| `codegen/` | allowlist、overrides、生成レポート |
| `spikes/` | ADR ごとの計測用スクリプト（使い捨て。コーパスは信頼しない入力として読む） |
| `reference/` | 同梱した SDK データ・ECMA XSD・fixture（`reference/fixtures/<format>/`） |
| `docs/adr/`, `docs/reviews/` | 設計と、そのレビュー記録（`docs/reviews/prNN-roundK.md`） |
| `docs/process.md` | 開発プロセスの実態 |

## Rust バージョン方針

- MSRV は **1.99**、edition は **2024**（`Cargo.toml` の `[workspace.package]`）。
  古い Rust 向けの回避策（外部 crate による代替、手書きのポインタ演算など）は書かない。
- 新しい std API があるなら、それを第一候補にする。既存コードを触るときに古い書き方を見つけたら置き換える。
- 1.97 以降の機能はモデルの学習データにない可能性が高い。下の表を正とし、
  不明な API は `rustup doc --std` か <https://doc.rust-lang.org/stable/std/> で確認してから使う。

### 優先して使う API（ooxml-rs での用途つき）

| 用途 | 使うもの | 版 | 使わないもの |
| --- | --- | --- | --- |
| Layer 2 `ElementSpan` のオフセット計算（quick-xml が借用で返したスライス → 入力内の範囲） | `str::substr_range` / `<[T]>::subslice_range`（戻り値は `std::ops::Range` ではなく新しい `core::range::Range`） | 1.98 | `as_ptr()` の差分計算 |
| 数値属性（`r="B2"` の行番号、`s="3"`）の出力 | `<整数>::format_into` + `core::fmt::NumBuffer` | 1.98 | `itoa` crate、`to_string()` |
| 引用符・括弧で囲まれた値の除去 | `str::strip_circumfix` | 1.98 | `strip_prefix` と `strip_suffix` の連続呼び出し |
| `Option`/`Result` の既定値への変換 | `map_or_default` | 1.98 | `map_or(Default::default(), …)` |
| 子要素を挿入してすぐ編集（dirty フラグ設定） | `Vec::insert_mut` / `push_mut` | 1.95 | `insert` の後に `&mut v[i]` を取り直す |
| 名前空間ごとの feature による生成コードの切り替え | `cfg_select!` | 1.95 | `cfg-if` crate |
| QName による分岐 | match の腕での `if let` ガード、let chains | 1.95 / 1.88 | 入れ子の `if let` |
| エラー経路のヒント | `core::hint::cold_path` | 1.95 | — |
| タグ・属性を文字列化せずに出力 | `std::fmt::from_fn` | 1.93 | 中間の `String` を作ること |
| バイト位置を文字境界へ丸める（エラー表示での切り出し） | `str::floor_char_boundary` / `ceil_char_boundary` | 1.91 | 手書きのループ |
| 型の識別を const 文脈で行う（生成表の検証） | const な `TypeId::of` | 1.91 | — |
| 逆引き表などの遅延初期化 | `LazyLock`（`get` / `force_mut` は 1.94） | 1.80 | `once_cell`、`lazy_static` |
| テストでのパターン一致 | `std::assert_matches!`（prelude に無いのでパス指定か `use`） | 1.96 | `assert!(matches!(…))` |
| 型エラーの文言（`ChildOf` など生成 trait） | `#[diagnostic::on_unimplemented]`、`#[diagnostic::do_not_recommend]` | 1.78 / 1.85 | — |
| 生成表のコンパイル時検証 | インライン `const { … }` | 1.79 | 実行時の `assert!` |
| lint 抑制 | `#[expect(…)]` | 1.81 | `#[allow(…)]` |

### まだ使えないもの（1.99 時点で nightly 限定。回避策を作り込まない）

`macro_rules!` による derive / 属性マクロ（`macro_derive`）、const trait（`const_trait_impl`）、
`adt_const_params`、`generic_const_exprs`。

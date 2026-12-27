# .loop — 自律ループのキュー

`herdr-cocla loop <repo> --once`（herdr-cocla 0.7.1、herdr-cocla の ADR-0013）が読む作業キュー。
ドライバは 1 周ごとに、todo のタスクを `loop-<id>` ブランチの worktree で実装させ、verify が通ればその場で commit し、
review target のレビューを経て PR を作る。状態は todo / running / reviewing / pr_open / merged / blocked_owner / failed。
failed と blocked_owner は owner（か Claude）が原因を直して todo に戻すまで止まる。

- `queue.json`: タスクの一覧。各タスクの仕様は `docs/tasks/<id>.md`（最初の見出しが commit の題になる）。`verify` はドライバが
  worktree の中で実行するコマンド（手元の負荷の規則に従い `tools/heavy.sh` を通す）。PATH と `CARGO_BUILD_JOBS` は
  queue 全体の `env` で渡す。ワークスペース全体のテスト・clippy・python-pptx オラクル・
  pptx-node ジョブは CI に任せる（AGENTS.md の完了の定義）。
- `protect`: パスのパターン。既存の追跡ファイルの変更・削除が違反で、新しいファイルの追加は可。ドライバは常に `--keep-tests`
  も付け、`.rs` の `#[test]` が減ると違反にする。`allowed_paths`: worker が触ってよい範囲。
- `owner-inbox.md`: キューに入れない作業（実際の Office での確認、設計判断、owner の作業）。

## マージとの関係

- ドライバは PR を作るまで。**マージはしない**。マージは Claude の `.claude/skills/merge-pr` の手順か owner が行い、
  ドライバは `pr` の PR がマージされると、次の周でそのタスクを `merged` にする（依存するタスクはそれで動き出す）。
- ドライバが作る PR にも、リポジトリの規則どおり Claude の review-pr を通す。commit の `Co-Authored-By` などはドライバの形式のまま。
- `m1u1`–`m1u3` は既に PR になっている ADR-0037 M1 unit 1–3 の積み上げ（#703 ← #705 ← #708）で、`state: pr_open`、`pr` に番号。
  #703 のマージ条件は spike S1b の数値（ADR-0037 受け入れ基準 1）。`s1b` は owner-inbox 1 の目印で、終わったら owner が `merged` にする。
  M1 unit 4 以降はすべて `m1u3` に依存するので、#708 がマージされるまで動かない。
- レビューは `review` の target が読み取り専用で行う。リポジトリの規則どおり、マージ前の敵対的レビュー（review-pr）は Claude が別に行う。

## 入れていないもの

- xlsx Journal（#674 / #675）: ADR-0024 の系統は、マージごとに owner の承認が要る。
- 古い `[codex]` Issue（#371 #504 #595 #608 ほか）: 今も有効かの見直しが先。
- `[design]` Issue（#192 #202 #234 #376）と ADR-0037 の M3（チャート）・M4（メディア）: ADR が先。

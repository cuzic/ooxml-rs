# .loop — 自律ループのキュー

`herdr-cocla loop <repo> --once`（叩き台: `~/handoffs/autoloop-spec-20261227.md`）が読む作業キュー。
ドライバができるまでは、ここはキューの置き場所で、何も自動では動かない。

- `queue.json`: タスクの一覧。各タスクの仕様は `docs/tasks/<id>.md`。`verify` はドライバが worktree の中で実行するコマンド
  （手元の負荷の規則に従い `tools/heavy.sh` を通す）。ワークスペース全体のテスト・clippy・python-pptx オラクル・
  pptx-node ジョブは CI に任せる（AGENTS.md の完了の定義）。
- `protect`: 既存のファイルは変更も削除もしない（新しいテストファイルの追加は可）。`allowed_paths`: worker が触ってよい範囲。
- `owner-inbox.md`: キューに入れない作業（実際の Office での確認、設計判断、owner の作業）。

## マージとの関係

- ドライバは PR を作るまで。**マージはしない**。マージは Claude の `.claude/skills/merge-pr` の手順か owner が行い、
  終わったらそのタスクの `state` を `merged` にする（依存するタスクはそれで動き出す）。
- `m1u1`–`m1u3` は既に PR になっている ADR-0037 M1 unit 1–3 の積み上げ（#703 ← #705 ← #708）で、`state: pr_open`。
  #703 のマージ条件は spike S1b の数値（ADR-0037 受け入れ基準 1、`s1b` = owner-inbox 1）。ドライバはこれらに触らない。
  M1 unit 4 以降はすべて `m1u3` に依存するので、#708 がマージされるまで動かない。
- レビューは `review` の target が読み取り専用で行う。リポジトリの規則どおり、マージ前の敵対的レビュー（review-pr）は Claude が別に行う。

## 入れていないもの

- xlsx Journal（#674 / #675）: ADR-0024 の系統は、マージごとに owner の承認が要る。
- 古い `[codex]` Issue（#371 #504 #595 #608 ほか）: 今も有効かの見直しが先。
- `[design]` Issue（#192 #202 #234 #376）と ADR-0037 の M3（チャート）・M4（メディア）: ADR が先。

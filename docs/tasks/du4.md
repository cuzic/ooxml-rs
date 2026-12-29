# 段落と run の書式を契約全体へ（ADR-0038 M1 unit 4）

共通の規則は docs/tasks/du-common.md。du1–du3（plan v1・JS モデル・入口）の上に足す。plan・正規化・互換表・e2e・ADR note の 5 か所に同じ形で足すこと。

## スコープ
- `TextRun` の契約（ADR § Milestones の「contract list」）: caps、smallCaps、doubleStrike、characterSpacing、
  kern、language、border、shading、emphasisMark を除く G2 の RunFormat 全部、superScript/subScript、
  font の ascii/eastAsia/hAnsi/cs、`size` と `sizeComplexScript`、`break`（run の前の改行数、upstream の挙動）。
- `Paragraph`: border、shading、tabs（`TabStopType`/leader）、outlineLevel、widowControl、bidirectional、
  thematicBreak、`contextualSpacing`、indent の hanging/firstLine/left/right/start/end。
- 列挙（`BorderStyle`、`ShadingType`、`TabStopType`、`LeaderType`、`VerticalAlign`）を upstream の値で。
- Rust 側は G2 の `RunFormat`/`ParagraphFormat` で書く。

## 受け入れ条件
- 各オプションに upstream の行を引いた単体テストと、Rust の範囲外拒否のテスト（両側の境界）。
- e2e で python-docx から主要なものを読み戻す（python-docx が読めないものは XML で確かめる）。

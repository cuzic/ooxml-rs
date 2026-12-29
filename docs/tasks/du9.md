# 複数の節、ページ設定の全体、ヘッダー/フッターと PageNumber（ADR-0038 M1 unit 9）

共通の規則は docs/tasks/du-common.md。du1–du3（plan v1・JS モデル・入口）の上に足す。plan・正規化・互換表・e2e・ADR note の 5 か所に同じ形で足すこと。

## スコープ
- `sections[]` を複数に。各節の `properties`: page（size・orientation・margin・pageNumbers の start/formatType）、
  column（count・space・separate・equalWidth・children）、type（`SectionType`）、titlePage、lineNumbers は契約外。
- `headers`/`footers` の default/first/even と、`features` ではなく `evenAndOddHeaderAndFooters`（Document オプション）→
  settings。中身は段落と表（du7 があれば）。`PageNumber.CURRENT`/`TOTAL_PAGES`/`TOTAL_PAGES_IN_SECTION` の run。
- Rust 側は G4（`format_section`、`insert_section_break`）、G5（`add_header`/`add_footer`）、G11（settings）、
  既存の page/numPages フィールド。

## 受け入れ条件
- 2 節 + 各種ヘッダーの e2e（python-docx の sections、header/footer の文字列）、titlePage と even の組み合わせ。

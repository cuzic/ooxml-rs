# 複数の節、ページ設定の全体、ヘッダー/フッターと PageNumber（ADR-0038 M1 unit 9）

共通の規則は docs/tasks/du-common.md。du1–du3（plan v1・JS モデル・入口）の上に足す。plan・正規化・互換表・e2e・ADR note の 5 か所に同じ形で足すこと。

## スコープ
- `pageNumbers.formatType` の `NumberFormat.CUSTOM` は契約外（`UNSUPPORTED_OPTION`、既知の差。owner 決定 2026-12-31）。
- `sections[]` を複数に。各節の `properties`: page（size・orientation・margin・pageNumbers の start/formatType）、
  column（count・space・separate・equalWidth・children）、type（`SectionType`）、titlePage、lineNumbers は契約外。
- `headers`/`footers` の default/first/even と、`features` ではなく `evenAndOddHeaderAndFooters`（Document オプション）→
  settings。中身は段落と表（du7 があれば）。`PageNumber.CURRENT`/`TOTAL_PAGES`/`TOTAL_PAGES_IN_SECTION` の run。
- `SectionType.NEXT_COLUMN` は契約外のまま（`UNSUPPORTED_OPTION`、既知の差に理由つきで載せる。owner 決定 2026-12-31）。
  ほかの `SectionType` は G4 の kind で書く。
- この unit で契約内になる入力について、以前の拒否テストは成功結果の厳密な検証に置き換えてよい。契約外の入力の拒否テストは残す。
- Rust 側は G4（`format_section`、`insert_section_break`）、G5（`add_header`/`add_footer`）、G11（settings）、
  既存の page/numPages フィールド。

## 受け入れ条件
- 2 節 + 各種ヘッダーの e2e（python-docx の sections、header/footer の文字列）、titlePage と even の組み合わせ。

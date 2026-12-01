//! Structured-reference specifiers and grammar (ADR-0017 §6.3).

use std::ops::Range;

use super::lexer::{Prefix, TokKind, lex};
use super::precedents::fold;

pub(crate) fn specifier(name: &str, nested: bool) -> String {
    let double = !nested
        && (name.trim() != name
            || name.contains([
                '\t', '\n', '\r', ',', ':', '.', '[', ']', '#', '\'', '"', '{', '}', '$', '^', '&',
                '*', '+', '=', '-', '>', '<', '/', '@',
            ]));
    let mut result = String::from(if double { "[[" } else { "[" });
    for c in name.chars() {
        if matches!(c, '\'' | '#' | '[' | ']' | '@') {
            result.push('\'');
        }
        result.push(c);
    }
    result.push_str(if double { "]]" } else { "]" });
    result
}

#[derive(Default)]
pub(crate) struct Items {
    pub(crate) selectors: Vec<&'static str>,
    pub(crate) columns: Vec<String>,
    pub(crate) column_spans: Vec<Range<usize>>,
    pub(crate) table_span: Range<usize>,
}

impl Items {
    fn item(&mut self, text: &str, item: &str) -> Option<()> {
        match fold(item).as_str() {
            "#this row" | "@" => self.selectors.push("#This Row"),
            "#all" => self.selectors.push("#All"),
            "#data" => self.selectors.push("#Data"),
            "#headers" => self.selectors.push("#Headers"),
            "#totals" => self.selectors.push("#Totals"),
            _ if item.starts_with(['#', '@']) || item.is_empty() => return None,
            _ => {
                let mut decoded = String::new();
                let mut chars = item.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '\'' => decoded.push(
                            chars
                                .next()
                                .filter(|c| matches!(c, '\'' | '#' | '[' | ']' | '@'))?,
                        ),
                        '[' | ']' => return None,
                        _ => decoded.push(c),
                    }
                }
                self.columns.push(decoded);
                self.column_spans.push(text.substr_range(item)?.into());
            }
        }
        Some(())
    }
}

/// Takes a bracketed item, skipping closing brackets that are escaped.
fn take_item(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('[')?;
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\'' => {
                chars.next()?;
            }
            ']' => return Some((&text[..i], &text[i + 1..])),
            '[' => return None,
            _ => {}
        }
    }
    None
}

pub(crate) fn parse(text: &str) -> Option<Items> {
    let start = text.find('[')?;
    let mut rest = text[start..].strip_circumfix('[', ']')?;
    let mut result = Items {
        table_span: 0..start,
        ..Items::default()
    };
    if let Some(row) = rest.strip_prefix('@') {
        result.selectors.push("#This Row");
        rest = row;
        if rest.is_empty() {
            return Some(result);
        }
    }
    if !rest.trim_start().starts_with('[') {
        let selectors = result.selectors.len();
        result.item(text, rest)?;
        if selectors != 0 && result.columns.is_empty() {
            return None;
        }
        return Some(result);
    }
    rest = rest.trim_start();
    loop {
        let (item, tail) = take_item(rest)?;
        if !result.columns.is_empty() {
            return None;
        }
        result.item(text, item)?;
        let mut tail = tail.trim_start();
        if let Some(range) = tail.strip_prefix(':') {
            let (end, remaining) = take_item(range.trim_start())?;
            result.item(text, end)?;
            if result.columns.len() != 2 {
                return None;
            }
            tail = remaining.trim_start();
        }
        if tail.is_empty() {
            return match result.selectors.as_slice() {
                [] | [_] | ["#Headers", "#Data"] | ["#Data", "#Totals"] => Some(result),
                _ => None,
            };
        }
        rest = tail.strip_prefix(',')?.trim_start();
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Rename<'a> {
    Table {
        names: &'a [String],
        new: &'a str,
    },
    Column {
        tables: &'a [String],
        old: &'a str,
        new: &'a str,
        implicit: bool,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RewriteError {
    Lex,
    Column,
    Qualified,
}

/// Rewrites reference tokens while copying the surrounding decoded formula text.
pub(crate) fn rewrite_formula(
    text: &str,
    rename: Rename<'_>,
) -> Result<Option<String>, RewriteError> {
    let mut output = String::new();
    let mut copied = 0;
    let mut qualified_end = None;
    let aliases = match rename {
        Rename::Table { names, .. } => names,
        Rename::Column { tables, .. } => tables,
    };
    for token in lex(text).map_err(|_| RewriteError::Lex)? {
        let raw = &text[token.start..token.end];
        if qualified_end.take() == Some(token.start) && raw.starts_with('[') {
            qualified_end = Some(token.end);
            continue;
        }

        // The lexer can split `[1]!Sales[Q1]` into a qualified name and a
        // separately opaque bracket. That bracket cannot be table-less.
        let qualifier = match &token.kind {
            TokKind::Name { prefix, name } => Some((prefix, Some(name.as_str()))),
            TokKind::Ref(reference) => Some((&reference.prefix, None)),
            _ => None,
        };
        if let Some((prefix, name)) = qualifier
            && *prefix != Prefix::None
        {
            qualified_end = Some(token.end);
            let external = *prefix == Prefix::External && !names_current_workbook(raw);
            if !external
                && name.is_some_and(|name| aliases.contains(&fold(name)))
                && (matches!(rename, Rename::Table { .. }) || text[token.end..].starts_with('['))
            {
                return Err(RewriteError::Qualified);
            }
            continue;
        }

        let replacement = match (&token.kind, rename) {
            (
                TokKind::Name {
                    prefix: Prefix::None,
                    name,
                },
                Rename::Table { names, new },
            ) if names.contains(&fold(name)) => Some(new.to_owned()),
            (TokKind::Opaque, _) => rewrite_reference(raw, rename)?,
            _ => None,
        };
        if let Some(replacement) = replacement {
            output.push_str(&text[copied..token.start]);
            output.push_str(&replacement);
            copied = token.end;
        }
    }
    if copied == 0 {
        return Ok(None);
    }
    output.push_str(&text[copied..]);
    Ok(Some(output))
}

fn names_current_workbook(token: &str) -> bool {
    token
        .trim_start_matches('\'')
        .strip_prefix('[')
        .and_then(|token| token.split_once(']'))
        .is_some_and(|(index, _)| !index.is_empty() && index.bytes().all(|digit| digit == b'0'))
}

fn rewrite_reference(text: &str, rename: Rename<'_>) -> Result<Option<String>, RewriteError> {
    let Some((name, brackets)) = text.split_once('[') else {
        return Ok(None);
    };
    // An external [n]Table[Column] token has an empty prefix before the
    // first bracket, just like a table-less local reference. Keep it whole.
    if name.is_empty()
        && brackets.split_once(']').is_some_and(|(index, tail)| {
            !index.is_empty()
                && index.bytes().all(|byte| byte.is_ascii_digit())
                && tail
                    .split_once('[')
                    .is_some_and(|(table, _)| !table.is_empty())
        })
    {
        return Ok(None);
    }

    match rename {
        Rename::Table { names, new } if !name.is_empty() && names.contains(&fold(name)) => {
            Ok(Some(format!("{new}[{brackets}")))
        }
        Rename::Column {
            tables,
            old,
            new,
            implicit,
        } if (!name.is_empty() && tables.contains(&fold(name)))
            || (name.is_empty() && implicit) =>
        {
            let items = parse(text).ok_or(RewriteError::Column)?;
            Ok(rewrite_column_specifiers(text, items, old, new))
        }
        _ => Ok(None),
    }
}

fn rewrite_column_specifiers(text: &str, items: Items, old: &str, new: &str) -> Option<String> {
    let old = fold(old);
    let mut rewritten = String::new();
    let mut copied = 0;
    let outer = items.table_span.end;
    for (column, span) in items.columns.into_iter().zip(items.column_spans) {
        if fold(&column) != old {
            continue;
        }
        let prefix = &text[outer + 1..span.start];
        if matches!(prefix, "" | "@") {
            // A simple [Column] or [@Column] can require an extra bracket
            // pair after the rename. Keep @ in the outer item.
            let rendered = specifier(new, false);
            rewritten.push_str(&text[..outer]);
            if prefix.is_empty() {
                rewritten.push_str(&rendered);
            } else {
                rewritten.push_str("[@");
                rewritten.push_str(&rendered[1..rendered.len() - 1]);
                rewritten.push(']');
            }
            return Some(rewritten);
        }
        let rendered = specifier(new, true);
        rewritten.push_str(&text[copied..span.start]);
        rewritten.push_str(&rendered[1..rendered.len() - 1]);
        copied = span.end;
    }
    if copied == 0 {
        return None;
    }
    rewritten.push_str(&text[copied..]);
    Some(rewritten)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_rename_copies_brackets_and_nonlocal_tokens() {
        let rename = Rename::Table {
            names: &["sales".into()],
            new: "Revenue",
        };
        let input = r#"SUM(Sales[[#Headers],[Q1]], SALES, Sales2[Q1], [1]Sales[Q1], Other!Unrelated, "Sales[Q1]")"#;
        let expected = r#"SUM(Revenue[[#Headers],[Q1]], Revenue, Sales2[Q1], [1]Sales[Q1], Other!Unrelated, "Sales[Q1]")"#;
        assert_eq!(
            rewrite_formula(input, rename).unwrap().as_deref(),
            Some(expected)
        );
        assert_eq!(
            rewrite_formula("Other!Sales", rename),
            Err(RewriteError::Qualified)
        );
        // [0] refers to this workbook, so a structured form the lexer
        // cannot resolve must not be treated as an external reference.
        assert_eq!(
            rewrite_formula("[0]Sales[Q1]", rename),
            Err(RewriteError::Lex)
        );
    }

    #[test]
    fn column_rename_preserves_selector_spacing_and_rewrites_both_range_ends() {
        let rename = Rename::Column {
            tables: &["sales".into()],
            old: "q1",
            new: "#Q[1]",
            implicit: true,
        };
        let input =
            "Sales[[#Data], [Q1] : [q1]] + [@Q1] + [@[Q1]] + [Q1] + [1]Sales[Q1] + Other[Q1]";
        let expected = "Sales[[#Data], ['#Q'[1']] : ['#Q'[1']]] + [@['#Q'[1']]] + [@['#Q'[1']]] + [['#Q'[1']]] + [1]Sales[Q1] + Other[Q1]";
        assert_eq!(
            rewrite_formula(input, rename).unwrap().as_deref(),
            Some(expected)
        );
    }

    #[test]
    fn column_rename_requires_a_target_and_parseable_column_structure() {
        let rename = Rename::Column {
            tables: &["sales".into()],
            old: "q1",
            new: "Q2",
            implicit: false,
        };
        assert_eq!(rewrite_formula("[@Q1] + Other[Q1]", rename), Ok(None));
        assert_eq!(
            rewrite_formula("Sales[#Unknown]", rename),
            Err(RewriteError::Column)
        );
        assert_eq!(rewrite_formula("Sales[Q1", rename), Err(RewriteError::Lex));
    }

    #[test]
    fn token_spans_cover_the_original_spelling() {
        let text = "État[[#Headers],[First]:[Last']]]";
        let items = parse(text).unwrap();
        assert_eq!(&text[items.table_span], "État");
        let slices: Vec<_> = items
            .column_spans
            .into_iter()
            .map(|span| &text[span])
            .collect();
        assert_eq!(slices, ["First", "Last']"]);
        assert_eq!(items.columns, ["First", "Last]"]);
    }
}

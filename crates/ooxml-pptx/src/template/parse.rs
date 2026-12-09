//! Lexical analysis over the joined text of a single paragraph (ADR-0028 §1).

use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Tag<'a> {
    Value(&'a str),
    Current,
    Section(&'a str),
    Inverted(&'a str),
    End(Option<&'a str>),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum LexError {
    UnclosedTag,
    UnopenedTag,
    Whitespace { suggestion: String },
    InvalidTag,
    ReservedName,
}

pub(super) fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['@', '-'])
        && !name.chars().any(|c| {
            matches!(c, '{' | '}' | '#' | '^' | '/' | '.' | ':' | '(' | ')' | '|')
                || c.is_whitespace()
                || c.is_control()
        })
}

fn parse_body(body: &str) -> Result<Tag<'_>, LexError> {
    if body.chars().any(char::is_whitespace) {
        let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
        return Err(LexError::Whitespace {
            suggestion: format!("{{{{{compact}}}}}"),
        });
    }
    let (name, tag) = match body {
        "." => return Ok(Tag::Current),
        "/" => return Ok(Tag::End(None)),
        _ if let Some(name) = body.strip_prefix('#') => (name, Tag::Section(name)),
        _ if let Some(name) = body.strip_prefix('^') => (name, Tag::Inverted(name)),
        _ if let Some(name) = body.strip_prefix('/') => (name, Tag::End(Some(name))),
        _ => (body, Tag::Value(body)),
    };
    if !is_name(name) {
        return Err(LexError::InvalidTag);
    }
    if name == "length" || name.bytes().all(|b| b.is_ascii_digit()) {
        return Err(LexError::ReservedName);
    }
    Ok(tag)
}

fn delimiter(text: &str) -> usize {
    text.as_bytes()
        .windows(2)
        .position(|pair| matches!(pair, b"{{" | b"}}"))
        .unwrap_or(text.len())
}

/// Yields positions in the original UTF-8 text, including positions of errors.
/// A new opening delimiter gives the scanner a place to resume after a
/// malformed tag, so later tags in the same paragraph can still be analysed.
pub(super) fn tags(text: &str) -> impl Iterator<Item = (Range<usize>, Result<Tag<'_>, LexError>)> {
    let mut offset = 0;
    std::iter::from_fn(move || {
        let start = offset + delimiter(&text[offset..]);
        if start == text.len() {
            return None;
        }
        offset = start + 2;
        if text[start..].starts_with("}}") {
            return Some((start..offset, Err(LexError::UnopenedTag)));
        }

        let body = &text[offset..];
        let boundary = offset + delimiter(body);
        if !text[boundary..].starts_with("}}") {
            offset = boundary;
            return Some((start..offset, Err(LexError::UnclosedTag)));
        }
        let tag = parse_body(&text[offset..boundary]);
        offset = boundary + 2;
        Some((start..offset, tag))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_positions_and_tag_kinds() {
        let text = "前{{見出し}}{{#items}}{{.}}{{/}}{{^items}}なし{{/items}}後";
        let expected = [
            ("{{見出し}}", Tag::Value("見出し")),
            ("{{#items}}", Tag::Section("items")),
            ("{{.}}", Tag::Current),
            ("{{/}}", Tag::End(None)),
            ("{{^items}}", Tag::Inverted("items")),
            ("{{/items}}", Tag::End(Some("items"))),
        ];
        assert_eq!(
            tags(text)
                .map(|(range, tag)| (&text[range], tag.unwrap()))
                .collect::<Vec<_>>(),
            expected
        );
    }

    #[test]
    fn reports_every_malformed_tag_and_recovers() {
        let text =
            "{x} }} {{# x}} {{a.b}} {{x|y}} {{@x}} {{-x}} {{:x}} {{length}} {{123}} {{ {{ok}}";
        assert_eq!(
            tags(text).map(|(_, tag)| tag).collect::<Vec<_>>(),
            [
                Err(LexError::UnopenedTag),
                Err(LexError::Whitespace {
                    suggestion: "{{#x}}".into()
                }),
                Err(LexError::InvalidTag),
                Err(LexError::InvalidTag),
                Err(LexError::InvalidTag),
                Err(LexError::InvalidTag),
                Err(LexError::InvalidTag),
                Err(LexError::ReservedName),
                Err(LexError::ReservedName),
                Err(LexError::UnclosedTag),
                Ok(Tag::Value("ok")),
            ]
        );
    }
}
